//! The application-state store: the `window_state` and `project_state` tables of
//! `wolf.sqlite`, written through a coalescing writer thread.
//!
//! Each core posts its tab under its [`TabId`] ([`AppStateStore::set_tab`]), and the front-end
//! submits its windows, each naming its tabs by those IDs, plus, per window, its tabs'
//! selection recency, which is input to §4's rule and never persisted
//! ([`AppStateStore::submit`]). The store joins the two by [`app_state::join_windows`] on every
//! submit and every post, and writes the joined tree. The front-end also reports the window
//! holding the keyboard ([`AppStateStore::set_focused`]), which the store keeps for
//! [`AppStateStore::open_windows`] and never writes. Each write is one transaction that replaces
//! the window state, upserts the project state of every directory with an open tab, chosen by
//! [`app_state::project_states`], leaves every other project state untouched, and enforces
//! [`PROJECT_STATE_LIMIT`]. See `specs/application-state.md#4-saving` and
//! `specs/application-state.md#size-limits-and-pruning`.
//!
//! Both tables are state tables (see the `db` module): one written by a newer
//! build is neither read nor written by this store for the rest of the process,
//! and the other table still is.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};
use serde::Deserialize;

use crate::app_state::{
    self, Layout, Node, OpenWindow, Pane, ProjectState, Tab, TabEntry, Window, WindowEntry,
    WindowState,
};
use crate::db::{Table, TablePolicy, TableSpec};
use crate::ids::{TabId, WindowId};

/// The most rows `project_state` keeps; each write deletes the least recently
/// used beyond it.
pub const PROJECT_STATE_LIMIT: usize = 200;

/// How long the writer sleeps after being woken, so a burst of submits coalesces
/// into one write.
const WRITE_COALESCE_DELAY: Duration = Duration::from_millis(100);

/// The writer's idle re-check cadence, at which it notices that every
/// [`AppStateStore`] handle is gone and exits.
const WRITER_IDLE_POLL: Duration = Duration::from_millis(500);

/// The one-row window state table.
static WINDOW_STATE: TableSpec = TableSpec {
    name: "window_state",
    version: 1,
    columns: "id INTEGER PRIMARY KEY CHECK (id = 1), state TEXT NOT NULL",
    policy: TablePolicy::State { migrations: &[] },
};

/// The per-directory project state table. `last_used` is a counter, not a clock,
/// as `folder_mru.seq` is, so eviction is deterministic for same-millisecond writes.
static PROJECT_STATE: TableSpec = TableSpec {
    name: "project_state",
    version: 1,
    columns: "directory TEXT PRIMARY KEY, last_used INTEGER NOT NULL, state TEXT NOT NULL",
    policy: TablePolicy::State { migrations: &[] },
};

/// A tab a core posted, and whether its core has gone ([`AppStateStore::forget_tab`]).
struct Posted {
    tab: Tab,
    forgotten: bool,
}

/// What the writer thread and [`AppStateStore::flush`] rendezvous on: the windows and recency
/// last submitted, the posted tabs, and the joined, sanitized tree with its recency, which the
/// writer writes. `generation` counts changed trees; `written` is the highest generation whose
/// write was attempted, failures included, so `flush` cannot hang on a bad disk.
struct Cell {
    windows: Vec<WindowEntry>,
    submitted_recency: Vec<Vec<usize>>,
    focused: Option<WindowId>,
    tabs: HashMap<TabId, Posted>,
    state: Option<WindowState>,
    recency: Vec<Vec<usize>>,
    generation: u64,
    written: u64,
}

impl Cell {
    /// Whether the windows last submitted name tab `id`.
    fn names(&self, id: TabId) -> bool {
        self.windows
            .iter()
            .flat_map(|window| &window.tabs)
            .any(|entry| *entry == TabEntry::Core(id))
    }

    /// Joins the submitted windows with the posted tabs, and makes the joined tree the one to
    /// write when it differs from the last. Returns whether the writer has a new tree. A join
    /// with no window left changes nothing.
    fn join(&mut self) -> bool {
        let tabs: HashMap<TabId, Tab> = self
            .tabs
            .iter()
            .map(|(id, posted)| (*id, posted.tab.clone()))
            .collect();
        let Some((mut state, recency)) =
            app_state::join_windows(&self.windows, &tabs, &self.submitted_recency)
        else {
            return false;
        };
        sanitize(&mut state);
        self.recency = recency;
        if self.state.as_ref() == Some(&state) {
            return false;
        }
        self.state = Some(state);
        self.generation += 1;
        true
    }
}

/// The shared innards behind every clone of an [`AppStateStore`].
struct Inner {
    table: Table,
    cell: Mutex<Cell>,
    cond: Condvar,
}

/// A cloneable handle to the application-state tables of `wolf.sqlite`.
///
/// All operations are infallible: a failure logs at `debug` and reads as nothing
/// saved, or drops the write. Clones share one writer thread, which exits once
/// every handle is dropped and nothing is pending. The unchanged-tree check is per
/// store, so a front-end opens one per process.
#[derive(Clone)]
pub struct AppStateStore {
    inner: Arc<Inner>,
}

impl AppStateStore {
    /// Opens both tables of `dir/wolf.sqlite` on one connection and spawns the
    /// `wolf-app-state-writer` thread. Never fails: a store whose writer could not
    /// spawn still reads, and `flush` then times out.
    #[must_use]
    pub fn open(dir: &Path) -> AppStateStore {
        let inner = Arc::new(Inner {
            table: Table::open_all(dir, &[&WINDOW_STATE, &PROJECT_STATE]),
            cell: Mutex::new(Cell {
                windows: Vec::new(),
                submitted_recency: Vec::new(),
                focused: None,
                tabs: HashMap::new(),
                state: None,
                recency: Vec::new(),
                generation: 0,
                written: 0,
            }),
            cond: Condvar::new(),
        });
        let writer_inner = Arc::clone(&inner);
        let spawned = std::thread::Builder::new()
            .name("wolf-app-state-writer".to_string())
            .spawn(move || writer_loop(&writer_inner));
        if let Err(e) = spawned {
            tracing::warn!(
                "wolf-core: could not spawn the app-state writer thread: {e}; \
                 state changes will not be persisted"
            );
        }
        AppStateStore { inner }
    }

    /// The saved window state, for launch. `None` when nothing is saved, when the
    /// row is not a window state, or when `window_state` was written by a newer
    /// build. A window that does not parse is skipped, and the others are read.
    ///
    /// A window or tab with no ID, a malformed one, or one an earlier window or tab holds,
    /// reads with a fresh ID. A row written without IDs reads fresh ones at each read until a
    /// write saves them.
    #[must_use]
    pub fn window_state(&self) -> Option<WindowState> {
        let table = &self.inner.table;
        let text = table
            .with_conn(|conn| {
                if table.is_newer(&WINDOW_STATE) {
                    return Ok(None);
                }
                conn.query_row("SELECT state FROM window_state WHERE id = 1", [], |row| {
                    row.get::<_, String>(0)
                })
                .optional()
            })
            .flatten()?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| tracing::debug!(error = %e, "saved window state does not parse"))
            .ok()?;
        let windows = value
            .get("windows")?
            .as_array()?
            .iter()
            .filter_map(parse_window)
            .collect();
        let mut state = WindowState { windows };
        distinct_ids(&mut state);
        Some(state)
    }

    /// `directory`'s project state, for Open Folder, which also marks it the most
    /// recently used, as §1 says. `None` when there is none, when its row does
    /// not parse, which leaves the row as it is, or when `project_state` was
    /// written by a newer build, which touches nothing.
    #[must_use]
    pub fn project_state(&self, directory: &str) -> Option<ProjectState> {
        let table = &self.inner.table;
        table
            .with_conn(|conn| {
                if table.is_newer(&PROJECT_STATE) {
                    return Ok(None);
                }
                let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
                let text: Option<String> = tx
                    .query_row(
                        "SELECT state FROM project_state WHERE directory = ?1",
                        [directory],
                        |row| row.get(0),
                    )
                    .optional()?;
                let Some(state) = text.and_then(|text| parse_project(directory, &text)) else {
                    return Ok(None);
                };
                tx.execute(
                    "UPDATE project_state \
                     SET last_used = (SELECT MAX(last_used) FROM project_state) + 1 \
                     WHERE directory = ?1",
                    [directory],
                )?;
                tx.commit()?;
                Ok(Some(state))
            })
            .flatten()
    }

    /// Submits the front-end's windows, in stacking order, frontmost first, with `recency[w]`
    /// window `w`'s tab indices, most recently selected first.
    ///
    /// A window names the tabs its cores post by [`TabEntry::Core`] and carries a saved tab no
    /// core holds as [`TabEntry::Saved`]; [`app_state::join_windows`] says how the two join. A
    /// tab [`forget_tab`](Self::forget_tab) marked is dropped once `windows` do not name it.
    ///
    /// Wakes the writer only when the joined tree differs from the last one. A changed
    /// `recency` with an equal tree is kept for the next write and writes nothing, since
    /// recency is not persisted. A join with no window left writes nothing and leaves the
    /// last tree standing. The first joined tree always writes, and so does the first after
    /// a failed write.
    ///
    /// A number that is not finite is saved as `specs/application-state.md#4-saving`
    /// says, and the tree is compared after that cleaning.
    pub fn submit(&self, windows: Vec<WindowEntry>, recency: Vec<Vec<usize>>) {
        let mut cell = self.inner.cell.lock();
        cell.windows = windows;
        cell.submitted_recency = recency;
        let named: Vec<TabId> = cell
            .tabs
            .iter()
            .filter(|(id, posted)| posted.forgotten && !cell.names(**id))
            .map(|(id, _)| *id)
            .collect();
        for id in named {
            cell.tabs.remove(&id);
        }
        if cell.join() {
            self.inner.cond.notify_all();
        }
    }

    /// Records `window` as the window holding the keyboard focus, `None` for none, as
    /// `specs/wolf-command.md#3-commands` defines it. It writes nothing and wakes no writer; a
    /// front-end calls it on every change of the focused window.
    pub fn set_focused(&self, window: Option<WindowId>) {
        self.inner.cell.lock().focused = window;
    }

    /// The windows last submitted, as [`app_state::open_windows`] reads them, with the window
    /// last set focused by [`set_focused`](Self::set_focused).
    #[must_use]
    pub fn open_windows(&self) -> Vec<OpenWindow> {
        let cell = self.inner.cell.lock();
        app_state::open_windows(&cell.windows, cell.focused)
    }

    /// Records `tab` as the tab the core with ID `id` posts, and joins it with the windows
    /// last submitted, so a change writes with no submit.
    pub fn set_tab(&self, id: TabId, tab: Tab) {
        let mut cell = self.inner.cell.lock();
        cell.tabs.insert(
            id,
            Posted {
                tab,
                forgotten: false,
            },
        );
        if cell.join() {
            self.inner.cond.notify_all();
        }
    }

    /// Forgets the tab of the core with ID `id`, whose core has gone: at once when the windows
    /// last submitted do not name it, else at the first submit that does not, so the windows
    /// a front-end submits as it closes them still write the tabs they name.
    pub fn forget_tab(&self, id: TabId) {
        let mut cell = self.inner.cell.lock();
        if cell.names(id) {
            if let Some(posted) = cell.tabs.get_mut(&id) {
                posted.forgotten = true;
            }
            return;
        }
        if cell.tabs.remove(&id).is_some() && cell.join() {
            self.inner.cond.notify_all();
        }
    }

    /// Blocks until every submit so far has had its write attempted, failures
    /// included, or until `timeout` elapses. Returns whether everything pending
    /// was attempted in time.
    #[must_use]
    pub fn flush(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut cell = self.inner.cell.lock();
        while cell.written < cell.generation {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            self.inner.cond.wait_for(&mut cell, deadline - now);
        }
        true
    }
}

/// Parses one window of a stored window state, logging one that does not parse.
fn parse_window(value: &serde_json::Value) -> Option<Window> {
    Window::deserialize(value)
        .map_err(|e| tracing::debug!(error = %e, "a saved window does not parse; skipping it"))
        .ok()
}

/// Gives every window of `state` whose ID an earlier window holds a fresh ID, and every tab
/// whose ID an earlier tab holds, in any window, a fresh one, walking in stored order. A row
/// written without IDs reads fresh ones at each read until a write saves them.
fn distinct_ids(state: &mut WindowState) {
    let mut windows = HashSet::new();
    let mut tabs = HashSet::new();
    for window in &mut state.windows {
        while !windows.insert(window.id) {
            window.id = WindowId::random();
        }
        for tab in &mut window.tabs {
            while !tabs.insert(tab.id) {
                tab.id = TabId::random();
            }
        }
    }
}

/// Replaces every number of `state` that is not finite, which JSON cannot hold:
/// a frame's `x` and `y` and a preview's `scroll` with `None`, a frame's `width`
/// and `height` and a drawer's `share` with `0`, and the weights of a layout
/// holding one with equal weights.
fn sanitize(state: &mut WindowState) {
    for window in &mut state.windows {
        let frame = &mut window.frame;
        frame.x = frame.x.filter(|v| v.is_finite());
        frame.y = frame.y.filter(|v| v.is_finite());
        frame.width = finite_or_zero(frame.width);
        frame.height = finite_or_zero(frame.height);
        for tab in &mut window.tabs {
            if let Some(root) = &mut tab.content.root {
                sanitize_node(root);
            }
            if let Some(drawer) = &mut tab.content.drawer {
                drawer.share = finite_or_zero(drawer.share);
            }
        }
    }
}

/// [`sanitize`]'s rule for one node of a tab's tree and every node under it.
fn sanitize_node(node: &mut Node) {
    match node {
        Node::Layout(Layout {
            weights, children, ..
        }) => {
            if weights.iter().any(|w| !w.is_finite()) {
                // A zero weight collapses its pane, and all-zero weights are no layout.
                let equal = 1.0 / weights.len() as f64;
                weights.fill(equal);
            }
            children.iter_mut().for_each(sanitize_node);
        }
        Node::Pane(Pane::Preview { scroll, .. }) => {
            *scroll = scroll.filter(|v| v.is_finite());
        }
        Node::Pane(Pane::Edit { .. } | Pane::Terminal { .. }) => {}
    }
}

/// `v`, or `0` when it is not finite.
fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// Parses a stored project state, logging a row that does not parse.
fn parse_project(directory: &str, text: &str) -> Option<ProjectState> {
    serde_json::from_str(text)
        .map_err(|e| tracing::debug!(directory, error = %e, "saved project state does not parse"))
        .ok()
}

/// The `wolf-app-state-writer` thread body.
///
/// It waits for a pending generation, sleeps [`WRITE_COALESCE_DELAY`] with the
/// lock dropped, takes the latest tree and recency, writes them with no lock held,
/// then advances `written` and wakes any flusher. A failed write whose tree is
/// still the latest clears the submitted tree, so the next submit writes.
fn writer_loop(inner: &Arc<Inner>) {
    loop {
        {
            let mut cell = inner.cell.lock();
            while cell.generation <= cell.written {
                let timed_out = inner.cond.wait_for(&mut cell, WRITER_IDLE_POLL).timed_out();
                // Exit once every handle is gone. Re-check `generation <= written`: a last
                // handle can submit and drop between the timeout and the relock.
                if timed_out && Arc::strong_count(inner) == 1 && cell.generation <= cell.written {
                    return;
                }
            }
        }
        std::thread::sleep(WRITE_COALESCE_DELAY);
        let (state, recency, target) = {
            let cell = inner.cell.lock();
            (cell.state.clone(), cell.recency.clone(), cell.generation)
        };
        let written = state.is_none_or(|state| write(&inner.table, &state, &recency));
        let mut cell = inner.cell.lock();
        // A failed write clears the baseline, so the next submit of the same tree writes. A newer
        // tree pending is the baseline already, and the next pass writes it.
        if !written && cell.generation == target {
            cell.state = None;
        }
        if target > cell.written {
            cell.written = target;
        }
        inner.cond.notify_all();
    }
}

/// Writes `state` and its project states in one immediate transaction: the
/// window state first, then every chosen project state with one fresh
/// `last_used`, then the prune. A table written by a newer build is skipped.
///
/// The JSON is serialized up front, because `with_conn` may run its closure twice.
/// Returns whether the transaction committed: `false` when the window state does
/// not serialize or the database work fails.
fn write(table: &Table, state: &WindowState, recency: &[Vec<usize>]) -> bool {
    let window_json = match serde_json::to_string(state) {
        Ok(json) => json,
        Err(e) => {
            tracing::debug!(error = %e, "could not serialize the window state");
            return false;
        }
    };
    let projects: Vec<(String, String)> = app_state::project_states(state, recency)
        .into_iter()
        .filter_map(
            |(directory, project)| match serde_json::to_string(&project) {
                Ok(json) => Some((directory, json)),
                Err(e) => {
                    tracing::debug!(directory, error = %e, "could not serialize a project state");
                    None
                }
            },
        )
        .collect();
    let limit = i64::try_from(PROJECT_STATE_LIMIT).unwrap_or(i64::MAX);
    let committed = table.with_conn(|conn| {
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        if !table.is_newer(&WINDOW_STATE) {
            tx.execute(
                "INSERT INTO window_state (id, state) VALUES (1, ?1) \
                 ON CONFLICT(id) DO UPDATE SET state = excluded.state",
                [&window_json],
            )?;
        }
        if !table.is_newer(&PROJECT_STATE) {
            let next: i64 = tx.query_row(
                "SELECT COALESCE(MAX(last_used), 0) + 1 FROM project_state",
                [],
                |row| row.get(0),
            )?;
            for (directory, json) in &projects {
                tx.execute(
                    "INSERT INTO project_state (directory, last_used, state) VALUES (?1, ?2, ?3) \
                     ON CONFLICT(directory) DO UPDATE SET \
                     last_used = excluded.last_used, state = excluded.state",
                    rusqlite::params![directory, next, json],
                )?;
            }
            tx.execute(
                "DELETE FROM project_state WHERE directory NOT IN (\
                     SELECT directory FROM project_state \
                     ORDER BY last_used DESC, directory LIMIT ?1\
                 )",
                [limit],
            )?;
        }
        tx.commit()
    });
    committed.is_some()
}

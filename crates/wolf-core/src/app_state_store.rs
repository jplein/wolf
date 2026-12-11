//! The application-state store: the `window_state`, `session_state` and `project_state` tables
//! of `wolf.sqlite`, written through a coalescing writer thread.
//!
//! Each core posts its tab under its [`TabId`] ([`AppStateStore::set_tab`]), and the front-end
//! submits its windows, each naming its tabs by those IDs, plus, per window, its tabs'
//! selection recency, which is input to §4's rule and never persisted
//! ([`AppStateStore::submit`]). The store joins the two by [`app_state::join_windows`] on every
//! submit and every post, and writes the joined tree. The front-end also reports the window
//! holding the keyboard ([`AppStateStore::set_focused`]), which the store keeps for
//! [`AppStateStore::open_windows`] and never writes. Each write is one transaction that replaces
//! the window state, a [`app_state::TabReference`] per tab, writes each folder tab's saved tab as
//! its session's `session_state` row, deletes the row of each session the store's last write held
//! and this one does not, upserts the project state of every directory with an open tab, chosen
//! by [`app_state::project_states`], leaves every other project state untouched, and enforces
//! [`PROJECT_STATE_LIMIT`]. A row the store did not write, such as a session server's, is never
//! deleted. See `specs/application-state.md#4-saving` and
//! `specs/application-state.md#size-limits-and-pruning`.
//!
//! The store keeps each tab's session: the one its reference was read with, else one it mints the
//! first time it joins the tab. A tab a session server serves ([`AppStateStore::serve_tab`])
//! names that server's session, whose row and whose directory's project state the server writes,
//! so the store writes neither (`specs/application-state.md#4-saving`). A tab of another
//! machine's session ([`AppStateStore::serve_remote_tab`]) is served too, and its reference names
//! that machine. A version-1
//! `window_state`, which holds each tab whole, migrates in place to references and rows when the
//! store opens.
//!
//! The tables are state tables (see the `db` module): one written by a newer build is neither
//! read nor written by this store for the rest of the process. Two of its effects reach another
//! table: a newer `session_state` makes [`AppStateStore::window_state`] read nothing, and a newer
//! `window_state` stops the store writing or deleting any `session_state` row. The other tables
//! are otherwise still read and written.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};
use serde::Deserialize;

use crate::api::canonical_home;
use crate::app_state::{
    self, Frame, Layout, Node, OpenWindow, Pane, ProjectState, SavedWindow, SavedWindowState, Tab,
    TabContent, TabEntry, Window, WindowEntry, WindowState,
};
use crate::db::{Table, TablePolicy, TableSpec};
use crate::ids::{SessionId, TabId, WindowId};
use crate::session::store::{next_use, upsert_session, SESSION_STATE};

/// The most rows `project_state` keeps; each write deletes the least recently
/// used beyond it.
pub const PROJECT_STATE_LIMIT: usize = 200;

/// How long the writer sleeps after being woken, so a burst of submits coalesces
/// into one write.
const WRITE_COALESCE_DELAY: Duration = Duration::from_millis(100);

/// The writer's idle re-check cadence, at which it notices that every
/// [`AppStateStore`] handle is gone and exits.
const WRITER_IDLE_POLL: Duration = Duration::from_millis(500);

/// The one-row window state table. Version 1 holds each tab whole; version 2 a reference per
/// tab, which [`window_state_references`] migrates to.
pub(crate) static WINDOW_STATE: TableSpec = TableSpec {
    name: "window_state",
    version: 2,
    columns: "id INTEGER PRIMARY KEY CHECK (id = 1), state TEXT NOT NULL",
    policy: TablePolicy::State {
        migrations: &[window_state_references],
    },
};

/// The per-directory project state table. `last_used` is a counter, not a clock,
/// as `folder_mru.seq` is, so eviction is deterministic for same-millisecond writes.
pub(crate) static PROJECT_STATE: TableSpec = TableSpec {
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
/// write was attempted, failures included, so `flush` cannot hang on a bad disk. `sessions` is
/// each tab's session, `served` the tabs a session server serves, `machines` the machine of each
/// tab of another machine's session, and `saved_sessions` the sessions whose rows the last
/// committed write held.
struct Cell {
    windows: Vec<WindowEntry>,
    submitted_recency: Vec<Vec<usize>>,
    focused: Option<WindowId>,
    tabs: HashMap<TabId, Posted>,
    state: Option<WindowState>,
    recency: Vec<Vec<usize>>,
    generation: u64,
    written: u64,
    sessions: HashMap<TabId, SessionId>,
    served: HashSet<TabId>,
    machines: HashMap<TabId, String>,
    saved_sessions: HashSet<SessionId>,
}

impl Cell {
    /// Whether the windows last submitted name tab `id`.
    fn names(&self, id: TabId) -> bool {
        self.windows
            .iter()
            .flat_map(|window| &window.tabs)
            .any(|entry| *entry == TabEntry::Core(id))
    }

    /// The session of tab `id` when its core posted a tab on a directory, a folder tab; `None`
    /// for an empty tab.
    fn folder_session(&self, id: TabId) -> Option<SessionId> {
        self.tabs
            .get(&id)
            .filter(|posted| !posted.tab.directory.is_empty())
            .and_then(|_| self.sessions.get(&id).copied())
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
        for tab in state.windows.iter().flat_map(|window| &window.tabs) {
            self.sessions
                .entry(tab.id)
                .or_insert_with(SessionId::random);
        }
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
    /// Opens `session_state`, `window_state` and `project_state` in `dir/wolf.sqlite` on one
    /// connection, migrating a version-1 window state, and spawns the `wolf-app-state-writer`
    /// thread. Never fails: a store whose writer could not spawn still reads, and `flush` then
    /// times out.
    #[must_use]
    pub fn open(dir: &Path) -> AppStateStore {
        let inner = Arc::new(Inner {
            // `session_state` first: the window state's migration writes its rows.
            table: Table::open_all(dir, &[&SESSION_STATE, &WINDOW_STATE, &PROJECT_STATE]),
            cell: Mutex::new(Cell {
                windows: Vec::new(),
                submitted_recency: Vec::new(),
                focused: None,
                tabs: HashMap::new(),
                state: None,
                recency: Vec::new(),
                generation: 0,
                written: 0,
                sessions: HashMap::new(),
                served: HashSet::new(),
                machines: HashMap::new(),
                saved_sessions: HashSet::new(),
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

    /// The saved window state, for launch, each reference resolved to its session's saved tab.
    /// `None` when nothing is saved, when the row is not a window state, or when `window_state`
    /// or `session_state` was written by a newer build. A window that does not parse is
    /// skipped, and the others are read. A reference whose session has no row, or a row that
    /// does not parse, restores no tab, and a window left with no tab is skipped.
    ///
    /// A window or tab with no ID, a malformed one, or one an earlier window or tab holds,
    /// reads with a fresh ID. A row written without IDs reads fresh ones at each read until a
    /// write saves them. The store keeps the session each tab's reference names, so the next
    /// write keeps it, and a reference that names a machine reads as a tab on its directory
    /// served by that machine, as [`serve_remote_tab`](Self::serve_remote_tab) records one.
    #[must_use]
    pub fn window_state(&self) -> Option<WindowState> {
        let table = &self.inner.table;
        let (saved, tabs) = table
            .with_conn(|conn| {
                if table.is_newer(&WINDOW_STATE) || table.is_newer(&SESSION_STATE) {
                    return Ok(None);
                }
                let Some(text) = conn
                    .query_row("SELECT state FROM window_state WHERE id = 1", [], |row| {
                        row.get::<_, String>(0)
                    })
                    .optional()?
                else {
                    return Ok(None);
                };
                let Some(saved) = parse_saved_windows(&text) else {
                    return Ok(None);
                };
                let tabs = session_tabs(conn, &saved)?;
                Ok(Some((saved, tabs)))
            })
            .flatten()?;
        let read: Vec<(TabId, SessionId, Option<String>)> = saved
            .windows
            .iter()
            .flat_map(|window| &window.tabs)
            .filter_map(|reference| {
                Some((reference.id, reference.session?, reference.machine.clone()))
            })
            .collect();
        let mut cell = self.inner.cell.lock();
        for (tab, session, machine) in read {
            cell.sessions.insert(tab, session);
            if let Some(machine) = machine {
                cell.served.insert(tab);
                cell.machines.insert(tab, machine);
            }
        }
        drop(cell);
        Some(app_state::resolved_windows(&saved, &tabs))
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
    /// last set focused by [`set_focused`](Self::set_focused). A tab whose core posted a tab on a
    /// directory names the session the store holds for it.
    #[must_use]
    pub fn open_windows(&self) -> Vec<OpenWindow> {
        let cell = self.inner.cell.lock();
        let mut windows = app_state::open_windows(&cell.windows, cell.focused);
        for tab in windows.iter_mut().flat_map(|window| &mut window.tabs) {
            tab.session = cell.folder_session(tab.id);
        }
        windows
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

    /// Makes tab `id` name `session`, a session server's, and joins as [`set_tab`](Self::set_tab)
    /// does. The store writes neither that session's row nor the project state of a directory
    /// holding a served tab, since the server writes both, and never deletes the row.
    pub fn serve_tab(&self, id: TabId, session: SessionId) {
        let mut cell = self.inner.cell.lock();
        cell.sessions.insert(id, session);
        cell.served.insert(id);
        if cell.join() {
            self.inner.cond.notify_all();
        }
    }

    /// Makes tab `id` name `session`, which a session server on `machine`, the name given to
    /// `ssh`, serves, and joins as [`serve_tab`](Self::serve_tab) does. The tab's reference names
    /// `machine` and is titled `<machine>:<directory>`, and the store writes neither the session's
    /// row nor its directory's project state.
    pub fn serve_remote_tab(&self, id: TabId, session: SessionId, machine: &str) {
        self.inner
            .cell
            .lock()
            .machines
            .insert(id, machine.to_owned());
        self.serve_tab(id, session);
    }

    /// The machine of tab `id`'s session: the one its reference was read with by
    /// [`window_state`](Self::window_state), or the one
    /// [`serve_remote_tab`](Self::serve_remote_tab) gave it. `None` for a tab of this machine.
    #[must_use]
    pub fn tab_machine(&self, id: TabId) -> Option<String> {
        self.inner.cell.lock().machines.get(&id).cloned()
    }

    /// The session tab `id` names: the one its reference was read with by
    /// [`window_state`](Self::window_state), the one [`serve_tab`](Self::serve_tab) gave it, or
    /// the one the store minted for it. `None` before any.
    #[must_use]
    pub fn tab_session(&self, id: TabId) -> Option<SessionId> {
        self.inner.cell.lock().sessions.get(&id).copied()
    }

    /// Whether `session` runs inside the application: a folder tab the windows last submitted
    /// name holds it, and no session server serves that tab ([`serve_tab`](Self::serve_tab)). Such
    /// a session lists as saved, and its server takes no other tab.
    #[must_use]
    pub fn runs_inside(&self, session: SessionId) -> bool {
        let cell = self.inner.cell.lock();
        cell.sessions.keys().any(|&id| {
            let folder = cell.folder_session(id) == Some(session);
            let named = cell.names(id);
            let served = cell.served.contains(&id);
            folder && named && !served
        })
    }

    /// The session tab `id` names, as [`tab_session`](Self::tab_session) reads it, minting and
    /// recording one when it has none: the ID a tab whose server runs inside its application gives
    /// its terminals (`specs/cli-and-file-open.md#wolf_session_id`).
    #[must_use]
    pub fn session_of(&self, id: TabId) -> SessionId {
        *self
            .inner
            .cell
            .lock()
            .sessions
            .entry(id)
            .or_insert_with(SessionId::random)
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

/// The windows of a stored window state's JSON `text`, parsed as `W` with each window that does
/// not parse skipped, or `None` when `text` is not a window state.
fn parse_windows<W: for<'de> Deserialize<'de>>(text: &str) -> Option<Vec<W>> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| tracing::debug!(error = %e, "saved window state does not parse"))
        .ok()?;
    let windows = value
        .get("windows")?
        .as_array()?
        .iter()
        .filter_map(|window| {
            W::deserialize(window)
                .map_err(
                    |e| tracing::debug!(error = %e, "a saved window does not parse; skipping it"),
                )
                .ok()
        })
        .collect();
    Some(windows)
}

/// The saved window state of `text`, as [`parse_windows`] reads it, with distinct IDs.
fn parse_saved_windows(text: &str) -> Option<SavedWindowState> {
    let mut saved = SavedWindowState {
        windows: parse_windows::<SavedWindow>(text)?,
    };
    let ids = saved.windows.iter_mut().map(|window| {
        (
            &mut window.id,
            window.tabs.iter_mut().map(|tab| &mut tab.id).collect(),
        )
    });
    distinct_ids(ids);
    Some(saved)
}

/// The saved tab of each session `saved` references, from its `session_state` row. A row whose
/// tab does not parse is left out.
fn session_tabs(
    conn: &rusqlite::Connection,
    saved: &SavedWindowState,
) -> rusqlite::Result<HashMap<SessionId, Tab>> {
    let mut statement = conn.prepare("SELECT state FROM session_state WHERE session = ?1")?;
    let mut tabs = HashMap::new();
    let sessions = saved
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .filter_map(|reference| reference.session);
    for session in sessions {
        let text: Option<String> = statement
            .query_row([session.to_string()], |row| row.get(0))
            .optional()?;
        let tab = text.and_then(|text| {
            serde_json::from_str::<Tab>(&text)
                .map_err(|e| tracing::debug!(error = %e, "a saved session's tab does not parse"))
                .ok()
        });
        if let Some(tab) = tab {
            tabs.insert(session, tab);
        }
    }
    Ok(tabs)
}

/// Gives every window whose ID an earlier window holds a fresh ID, and every tab whose ID an
/// earlier tab holds, in any window, a fresh one, walking `windows` in stored order: each a
/// window's ID with its tabs' IDs. A row written without IDs reads fresh ones at each read until
/// a write saves them.
fn distinct_ids<'a>(windows: impl Iterator<Item = (&'a mut WindowId, Vec<&'a mut TabId>)>) {
    let mut window_ids = HashSet::new();
    let mut tab_ids = HashSet::new();
    for (window, tabs) in windows {
        while !window_ids.insert(*window) {
            *window = WindowId::random();
        }
        for tab in tabs {
            while !tab_ids.insert(*tab) {
                *tab = TabId::random();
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
/// lock dropped, takes the latest tree, recency and sessions, writes them with no lock held,
/// then advances `written` and wakes any flusher. A failed write whose tree is
/// still the latest clears the submitted tree, so the next submit writes. A committed write
/// records the sessions whose rows it held, which the next write deletes once it holds no tab
/// of theirs.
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
        let (state, recency, sessions, served, machines, saved_sessions, target) = {
            let cell = inner.cell.lock();
            (
                cell.state.clone(),
                cell.recency.clone(),
                cell.sessions.clone(),
                cell.served.clone(),
                cell.machines.clone(),
                cell.saved_sessions.clone(),
                cell.generation,
            )
        };
        let written = state.map(|state| {
            write(
                &inner.table,
                &state,
                &recency,
                &sessions,
                &served,
                &machines,
                &saved_sessions,
            )
        });
        let mut cell = inner.cell.lock();
        match written {
            Some(Some(rows)) => cell.saved_sessions = rows,
            // A failed write clears the baseline, so the next submit of the same tree writes. A
            // newer tree pending is the baseline already, and the next pass writes it.
            Some(None) if cell.generation == target => cell.state = None,
            Some(None) | None => {}
        }
        if target > cell.written {
            cell.written = target;
        }
        inner.cond.notify_all();
    }
}

/// One `session_state` row to write: the session, its directory, and its saved tab's JSON.
type SessionRow = (SessionId, String, String);

/// The `session_state` row of each reference of `saved` that names a session, with the tab of
/// `state` it was made from: `saved` is [`app_state::saved_windows`] of `state`.
fn session_rows(
    state: &WindowState,
    saved: &SavedWindowState,
) -> serde_json::Result<Vec<SessionRow>> {
    let tabs = state.windows.iter().flat_map(|window| &window.tabs);
    saved
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .zip(tabs)
        .filter_map(|(reference, tab)| Some((reference.session?, tab)))
        .map(|(session, tab)| Ok((session, tab.directory.clone(), serde_json::to_string(tab)?)))
        .collect()
}

/// Writes `state` in one immediate transaction: the window state first, as references to the
/// sessions `sessions` and the machines `machines` give its tabs, then each folder tab's
/// `session_state` row, sharing one fresh `last_used`, then the deletion of the row of each of
/// `saved_sessions` this write does not hold, then every chosen project state with one fresh
/// `last_used`, then the prune. A tab of `served` contributes no row and no project state, and
/// its session's row is never deleted. A table written by a newer build is skipped, and no row
/// is written or deleted while the window state is, since no reference of this store's would
/// name it.
///
/// The JSON is serialized up front, because `with_conn` may run its closure twice.
/// Returns the sessions whose rows the write held when the transaction committed, and `None`
/// when the window state or a row does not serialize or the database work fails.
fn write(
    table: &Table,
    state: &WindowState,
    recency: &[Vec<usize>],
    sessions: &HashMap<TabId, SessionId>,
    served: &HashSet<TabId>,
    machines: &HashMap<TabId, String>,
    saved_sessions: &HashSet<SessionId>,
) -> Option<HashSet<SessionId>> {
    let saved = app_state::saved_windows(state, sessions, machines, canonical_home());
    let served_sessions: HashSet<SessionId> = served
        .iter()
        .filter_map(|id| sessions.get(id))
        .copied()
        .collect();
    let served_dirs: HashSet<String> = state
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .filter(|tab| served.contains(&tab.id))
        .map(|tab| tab.directory.clone())
        .collect();
    let serialized = serde_json::to_string(&saved).and_then(|window_json| {
        let rows = if table.is_newer(&WINDOW_STATE) {
            Vec::new()
        } else {
            session_rows(state, &saved)?
        };
        Ok((window_json, rows))
    });
    let (window_json, mut rows) = match serialized {
        Ok(serialized) => serialized,
        Err(e) => {
            tracing::debug!(error = %e, "could not serialize the window state");
            return None;
        }
    };
    rows.retain(|(session, _, _)| !served_sessions.contains(session));
    let held: HashSet<SessionId> = rows.iter().map(|(session, _, _)| *session).collect();
    let stale: Vec<SessionId> = if table.is_newer(&WINDOW_STATE) {
        Vec::new()
    } else {
        saved_sessions
            .difference(&held)
            .filter(|session| !served_sessions.contains(session))
            .copied()
            .collect()
    };
    let mut projects: Vec<(String, String)> = app_state::project_states(state, recency)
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
    projects.retain(|(directory, _)| !served_dirs.contains(directory));
    let committed = table.with_conn(|conn| {
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        if !table.is_newer(&WINDOW_STATE) {
            tx.execute(
                "INSERT INTO window_state (id, state) VALUES (1, ?1) \
                 ON CONFLICT(id) DO UPDATE SET state = excluded.state",
                [&window_json],
            )?;
        }
        if !table.is_newer(&SESSION_STATE) {
            let next = next_use(&tx)?;
            for (session, directory, json) in &rows {
                upsert_session(&tx, *session, directory, next, json)?;
            }
            for session in &stale {
                tx.execute(
                    "DELETE FROM session_state WHERE session = ?1",
                    [session.to_string()],
                )?;
            }
        }
        if !table.is_newer(&PROJECT_STATE) {
            let next = next_project_use(&tx)?;
            for (directory, json) in &projects {
                upsert_project(&tx, directory, next, json)?;
            }
            prune_projects(&tx)?;
        }
        tx.commit()
    });
    committed.map(|()| held)
}

/// The `last_used` of a `project_state` row written in `tx`: one past the table's highest.
pub(crate) fn next_project_use(tx: &Transaction<'_>) -> rusqlite::Result<i64> {
    tx.query_row(
        "SELECT COALESCE(MAX(last_used), 0) + 1 FROM project_state",
        [],
        |row| row.get(0),
    )
}

/// Inserts or replaces `directory`'s project state in `tx`, its JSON `state` used at
/// `last_used`.
pub(crate) fn upsert_project(
    tx: &Transaction<'_>,
    directory: &str,
    last_used: i64,
    state: &str,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO project_state (directory, last_used, state) VALUES (?1, ?2, ?3) \
         ON CONFLICT(directory) DO UPDATE SET \
         last_used = excluded.last_used, state = excluded.state",
        rusqlite::params![directory, last_used, state],
    )?;
    Ok(())
}

/// Deletes the `project_state` rows past [`PROJECT_STATE_LIMIT`] in `tx`, least recently used
/// first.
pub(crate) fn prune_projects(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let limit = i64::try_from(PROJECT_STATE_LIMIT).unwrap_or(i64::MAX);
    tx.execute(
        "DELETE FROM project_state WHERE directory NOT IN (\
             SELECT directory FROM project_state \
             ORDER BY last_used DESC, directory LIMIT ?1\
         )",
        [limit],
    )?;
    Ok(())
}

/// Writes `content` as `directory`'s project state in `tx`, the most recently used, for a
/// session server: it keeps the frame the row holds, since a server knows no window.
pub(crate) fn upsert_project_tab(
    tx: &Transaction<'_>,
    directory: &str,
    content: &TabContent,
) -> rusqlite::Result<()> {
    let frame = kept_frame(tx, directory)?;
    let state = ProjectState {
        frame,
        tab: content.clone(),
    };
    upsert_project(tx, directory, next_project_use(tx)?, &to_json(&state)?)
}

/// The frame `directory`'s project state holds in `tx`, `None` when it has no row, or its row
/// holds no frame that parses.
fn kept_frame(tx: &Transaction<'_>, directory: &str) -> rusqlite::Result<Option<Frame>> {
    let text: Option<String> = tx
        .query_row(
            "SELECT state FROM project_state WHERE directory = ?1",
            [directory],
            |row| row.get(0),
        )
        .optional()?;
    Ok(text
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|mut value| value.get_mut("frame").map(serde_json::Value::take))
        .and_then(|frame| Frame::deserialize(frame).ok()))
}

/// `value` as JSON, a failure as the SQLite error that fails the transaction.
fn to_json<T: serde::Serialize>(value: &T) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(sql_error)
}

/// `e` as a [`rusqlite::Error`], so a JSON failure fails a transaction.
fn sql_error(e: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

/// Migrates `window_state` from version 1, which holds each tab whole, to version 2: each tab
/// with a directory becomes a `session_state` row under a new session, sharing one fresh
/// `last_used`, and the row a [`SavedWindowState`] of references. No row, or one that is not a
/// window state, is left as it is; a window that does not parse is dropped, as a read skips it.
fn window_state_references(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let text: Option<String> = tx
        .query_row("SELECT state FROM window_state WHERE id = 1", [], |row| {
            row.get(0)
        })
        .optional()?;
    let Some(windows) = text.and_then(|text| parse_windows::<Window>(&text)) else {
        return Ok(());
    };
    let mut state = WindowState { windows };
    let ids = state.windows.iter_mut().map(|window| {
        (
            &mut window.id,
            window.tabs.iter_mut().map(|tab| &mut tab.id).collect(),
        )
    });
    distinct_ids(ids);
    let sessions: HashMap<TabId, SessionId> = state
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .map(|tab| (tab.id, SessionId::random()))
        .collect();
    let saved = app_state::saved_windows(&state, &sessions, &HashMap::new(), canonical_home());
    let migrated = session_rows(&state, &saved).map_err(sql_error)?;
    let next = next_use(tx)?;
    for (session, directory, json) in &migrated {
        upsert_session(tx, *session, directory, next, json)?;
    }
    tx.execute(
        "UPDATE window_state SET state = ?1 WHERE id = 1",
        [to_json(&saved)?],
    )?;
    Ok(())
}

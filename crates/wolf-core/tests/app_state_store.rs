//! Headless tests of `wolf_core::AppStateStore`, the application-state store, over real SQLite
//! files in tempdirs. No mocks and no Neovim: each test passes a tempdir to
//! `AppStateStore::open` as the state directory.
//!
//! They pin `specs/application-state.md` §1 for the state class, §4 ("Saving") and §5
//! ("Restoring at launch"):
//!
//! - The window state round-trips through `window_state` in `wolf.sqlite`, and the three state
//!   tables are registered in `schema`.
//! - The window state saves a reference per tab, holding its ID, `machine` `null`, its session,
//!   its directory and its title, and an empty tab's sidebar but no session. Each folder tab's
//!   saved tab is its session's `session_state` row.
//! - A write deletes the row of a session its store's last write held and this one does not,
//!   and never a row the store did not write.
//! - A reference whose session has no row restores no tab, and a window left with none is
//!   skipped; a reopened store keeps the sessions its references name.
//! - An unchanged tree writes nothing, recency included, and a burst of submits writes once.
//!   `flush` returns only once the pending write was attempted.
//! - Each write upserts the project state of every directory with an open tab, chosen by §4's
//!   rule with the window's frame, and leaves every other row untouched. Empty tabs produce no
//!   row.
//! - `project_state` keeps at most `PROJECT_STATE_LIMIT` rows, evicting the least recently used,
//!   and reading a project state for Open Folder marks it used.
//! - A state table at a newer version is neither read nor written, and the other tables still
//!   are. A newer `session_state` reads no window state.
//! - The window state and the project states land in one transaction.
//! - After a write fails, the next submit writes, even of an unchanged tree.
//! - A number that is not finite is saved as unknown where the model allows it (a frame's `x` and
//!   `y`, a preview's `scroll`) and otherwise as `0`, except that a layout holding a weight that
//!   is not finite is saved with equal weights. So such a tree reads back, and resubmitting it
//!   writes nothing.
//! - A window whose saved JSON does not parse is skipped, and the other windows are read.
//! - The window state written is the windows a front-end submits joined with the tabs cores
//!   post: a post writes on its own; a core tab with nothing posted is left out, the active tab
//!   moving onto the entries left, and so is a window left with no tab; a saved tab is written
//!   as given; and a forgotten tab is written while the submitted windows still name it.
//! - Window and tab IDs survive a write and a reopened store. A row written without IDs reads
//!   fresh ones, which the next write saves, and an ID an earlier window or tab holds reads as a
//!   fresh one.
//! - `open_windows` lists the windows last submitted, never the joined tree, with the window
//!   `set_focused` last named: a saved entry is no open tab, a window with none is left out, the
//!   first window left is frontmost, and focus moves no window and survives a submit. These
//!   tests post no tab, so only the submitted windows can answer.
//! - A tab a session server serves names the server's session in its reference, and the store
//!   writes neither that session's row nor the project state of the tab's directory. `tab_session`
//!   answers the session a reference read at launch named.
//! - A tab of another machine's session names that machine in its reference and its title, and
//!   writes no row and no project state; read back, it is a tab on its directory under its ID,
//!   whose session and machine the store answers, and it writes as it was read.
//! - `runs_inside` answers true only for the session of a folder tab the submitted windows name
//!   and no session server serves.
//!
//! The tests of everything but the join submit each window with every tab a saved one, through
//! `WindowEntry::from`, so their trees are written as they were built. Their fixtures' IDs are
//! fixed by [`fixed_id`], so a tree built twice is equal.
//!
//! The database is read, seeded and tampered with through raw `rusqlite::Connection`s. The file
//! and table names are the spec's literals, and the column names (`id`, `state`, `directory`,
//! `last_used`, `session`) are the plan's. The versions a test tampers with are read from
//! `schema` after a normal open, never hard-coded. [`stored_window_state`] reads the raw window
//! state as the store reads it, each reference joined with its session's raw row.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension};
use wolf_core::app_state::{
    resolved_windows, tab_title, Cursor, Drawer, Frame, Layout, Node, OpenTab, OpenWindow, Pane,
    PaneOrientation, PaneRef, ProjectState, SavedWindow, SavedWindowState, Sidebar, SidebarMode,
    Tab, TabContent, TabEntry, TabReference, Window, WindowEntry, WindowState, EMPTY_TAB_TITLE,
};
use wolf_core::session::SessionStore;
use wolf_core::{AppStateStore, SessionId, TabId, WindowId, PROJECT_STATE_LIMIT};

/// The shared database's file name, from §1.
const DB_NAME: &str = "wolf.sqlite";

/// How long a test waits for the store's writer.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// How many distinct trees [`a_burst_writes_once`] submits back to back.
const BURST: usize = 10;

/// The text [`an_unchanged_tree_writes_nothing`] writes over the stored window state, which no
/// serialization of a window state can produce.
const SENTINEL: &str = "sentinel: not written by the store";

/// The machine of the tab on another machine N13 and N14 write.
const MACHINE: &str = "devbox";

/// The directory, on [`MACHINE`], of the tab N13 and N14 write.
const REMOTE_DIR: &str = "/remote/p";

/// The directory of the local tab beside it.
const LOCAL_DIR: &str = "/local";

/// The directory prefix of the rows [`seed_lru`] creates.
const LRU_PREFIX: &str = "/lru/";

/// A directory beyond the seeded rows.
const LRU_NEW: &str = "/lru/new";

fn frame(x: f64, width: f64) -> Frame {
    Frame {
        x: Some(x),
        y: Some(x + 1.0),
        width,
        height: width / 2.0,
    }
}

/// Tab content whose lone edit pane is `marker.md` under `directory`, so tabs differ by marker.
fn content(directory: &str, marker: &str) -> TabContent {
    TabContent {
        root: Some(Node::Pane(Pane::Edit {
            path: format!("{directory}/{marker}.md"),
            cursor: None,
            top_line: None,
            in_place: false,
            theme: wolf_core::PreviewTheme::Traditional,
        })),
        ..TabContent::default()
    }
}

/// A well-formed UUID fixed by `key`, so a fixture built twice from one key has one ID.
fn fixed_id(key: &str) -> String {
    let half = |salt: u8| {
        let mut hasher = DefaultHasher::new();
        (salt, key).hash(&mut hasher);
        hasher.finish()
    };
    let hex = format!("{:016x}{:016x}", half(0), half(1));
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn tab_id(key: &str) -> TabId {
    TabId::parse(&fixed_id(key)).expect("a fixed ID is a well-formed UUID")
}

fn window_id(key: &str) -> WindowId {
    WindowId::parse(&fixed_id(key)).expect("a fixed ID is a well-formed UUID")
}

/// A tab whose ID is fixed by `directory` and `marker`.
fn tab(directory: &str, marker: &str) -> Tab {
    Tab {
        id: tab_id(&format!("{directory} {marker}")),
        directory: directory.to_owned(),
        content: content(directory, marker),
    }
}

/// An empty tab, with a fixed ID, so a state holds at most one.
fn empty_tab() -> Tab {
    Tab {
        id: tab_id("empty"),
        directory: String::new(),
        content: TabContent::default(),
    }
}

/// A one-window state at `frame(0, width)` holding `tabs`, the first one active, its window's ID
/// fixed by `width`.
fn one_window(width: f64, tabs: Vec<Tab>) -> WindowState {
    WindowState {
        windows: vec![Window {
            id: window_id(&format!("one window {width}")),
            frame: frame(0.0, width),
            active_tab: 0,
            minimized: false,
            tabs,
        }],
    }
}

/// A two-window state that sets every field of the model at least once.
fn full_state() -> WindowState {
    let pane = |path: &str, line: u32| {
        Node::Pane(Pane::Edit {
            path: path.to_owned(),
            cursor: Some(Cursor { line, col: 2 }),
            top_line: Some(line - 1),
            in_place: false,
            theme: wolf_core::PreviewTheme::Traditional,
        })
    };
    let front = TabContent {
        root: Some(Node::Layout(Layout {
            orientation: PaneOrientation::Vertical,
            weights: vec![0.625, 0.375],
            children: vec![
                pane("/full/one/a.md", 12),
                Node::Layout(Layout {
                    orientation: PaneOrientation::Horizontal,
                    weights: vec![0.5, 0.5],
                    children: vec![
                        Node::Pane(Pane::Preview {
                            path: "/full/one/a.md".to_owned(),
                            scroll: Some(0.25),
                            theme: wolf_core::PreviewTheme::Traditional,
                        }),
                        Node::Pane(Pane::Terminal {
                            path: "/full/one/shell".to_owned(),
                            number: None,
                            name: None,
                        }),
                    ],
                }),
            ],
        })),
        focused: Some(PaneRef::Pane(1)),
        zoomed: Some(PaneRef::Pane(2)),
        sidebar: Sidebar {
            visible: false,
            mode: Some(SidebarMode::Search),
            query: Some("needle".to_owned()),
            case_sensitive: Some(true),
            use_regex: Some(false),
            all_files: Some(true),
        },
        drawer: Some(Drawer {
            open: true,
            share: 0.375,
        }),
        terminals: None,
    };
    let back = TabContent {
        root: Some(pane("/full/two/b.md", 40)),
        focused: Some(PaneRef::Drawer),
        zoomed: Some(PaneRef::Drawer),
        sidebar: Sidebar {
            visible: true,
            mode: Some(SidebarMode::Tree),
            ..Sidebar::default()
        },
        drawer: Some(Drawer {
            open: true,
            share: 0.5,
        }),
        terminals: None,
    };
    WindowState {
        windows: vec![
            Window {
                id: window_id("full front"),
                frame: frame(120.0, 1400.0),
                active_tab: 1,
                minimized: false,
                tabs: vec![
                    tab("/full/two", "first"),
                    Tab {
                        id: tab_id("full front"),
                        directory: "/full/one".to_owned(),
                        content: front,
                    },
                ],
            },
            Window {
                id: window_id("full back"),
                frame: Frame {
                    x: None,
                    y: None,
                    width: 1024.0,
                    height: 768.0,
                },
                active_tab: 0,
                minimized: true,
                tabs: vec![
                    empty_tab(),
                    Tab {
                        id: tab_id("full back"),
                        directory: "/full/two".to_owned(),
                        content: back,
                    },
                ],
            },
        ],
    }
}

/// `state`'s windows as a front-end submits them, every tab a saved one no core holds.
fn entries(state: &WindowState) -> Vec<WindowEntry> {
    state
        .windows
        .iter()
        .cloned()
        .map(WindowEntry::from)
        .collect()
}

/// Submits `state` with `recency` and asserts the write was attempted in time.
fn submit_and_flush(store: &AppStateStore, state: &WindowState, recency: Vec<Vec<usize>>) {
    store.submit(entries(state), recency);
    assert!(
        store.flush(FLUSH_TIMEOUT),
        "flush must return true within {FLUSH_TIMEOUT:?}: the writer never attempted the write"
    );
}

/// A raw connection to `dir/wolf.sqlite`, outside the store.
fn raw(dir: &Path) -> Connection {
    Connection::open(dir.join(DB_NAME)).expect("failed to open wolf.sqlite with a raw connection")
}

/// The version `schema` records for `table`, or `None` when it has no row.
fn schema_version(conn: &Connection, table: &str) -> Option<i64> {
    conn.query_row(
        "SELECT version FROM schema WHERE name = ?1",
        [table],
        |row| row.get(0),
    )
    .optional()
    .expect("failed to read the schema table of wolf.sqlite")
}

/// Raises `table`'s `schema` version by one, as a newer build would, and returns the new version.
fn bump_version(dir: &Path, table: &str) -> i64 {
    let conn = raw(dir);
    let current = schema_version(&conn, table)
        .unwrap_or_else(|| panic!("precondition: schema must hold a row for {table}"));
    conn.execute(
        "UPDATE schema SET version = ?1 WHERE name = ?2",
        rusqlite::params![current + 1, table],
    )
    .expect("failed to bump the schema version");
    current + 1
}

/// The stored window state's raw text, or `None` when there is no row.
fn window_row(conn: &Connection) -> Option<String> {
    conn.query_row("SELECT state FROM window_state WHERE id = 1", [], |row| {
        row.get(0)
    })
    .optional()
    .expect("failed to read the window_state table")
}

/// The raw `(state, last_used)` of `directory`'s project state, or `None` when it has no row.
fn project_row(conn: &Connection, directory: &str) -> Option<(String, i64)> {
    conn.query_row(
        "SELECT state, last_used FROM project_state WHERE directory = ?1",
        [directory],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .expect("failed to read the project_state table")
}

/// Every directory `project_state` holds, sorted.
fn directories(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT directory FROM project_state ORDER BY directory")
        .expect("wolf.sqlite must have a project_state table");
    stmt.query_map([], |row| row.get(0))
        .expect("failed to query project_state")
        .collect::<rusqlite::Result<_>>()
        .expect("failed to read a project_state row")
}

/// The references the raw row holds, parsed, or `None` when there is no row.
fn stored_references(conn: &Connection) -> Option<SavedWindowState> {
    window_row(conn).map(|text| {
        serde_json::from_str::<SavedWindowState>(&text).unwrap_or_else(|err| {
            panic!("the stored window state must parse as references: {err}\n{text}")
        })
    })
}

/// Every raw `session_state` row, as `session -> (directory, state)`.
fn session_rows(conn: &Connection) -> HashMap<String, (String, String)> {
    let mut stmt = conn
        .prepare("SELECT session, directory, state FROM session_state")
        .expect("wolf.sqlite must have a session_state table");
    stmt.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .expect("failed to query session_state")
        .collect::<rusqlite::Result<_>>()
        .expect("failed to read a session_state row")
}

/// Every raw `session_state` row, as `(session, directory, last_used, state)`, sorted by session.
fn session_rows_whole(conn: &Connection) -> Vec<(String, String, i64, String)> {
    let mut stmt = conn
        .prepare("SELECT session, directory, last_used, state FROM session_state ORDER BY session")
        .expect("wolf.sqlite must have a session_state table");
    stmt.query_map([], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })
    .expect("failed to query session_state")
    .collect::<rusqlite::Result<_>>()
    .expect("failed to read a session_state row")
}

/// The saved tab of every raw `session_state` row, by session.
fn session_tabs(conn: &Connection) -> HashMap<SessionId, Tab> {
    session_rows(conn)
        .into_iter()
        .map(|(session, (_, state))| {
            let id = SessionId::parse(&session).unwrap_or_else(|| {
                panic!("a session_state row's session must be a UUID: {session}")
            });
            let tab = serde_json::from_str(&state)
                .unwrap_or_else(|err| panic!("session {session}'s tab must parse: {err}\n{state}"));
            (id, tab)
        })
        .collect()
}

/// The window state the raw rows hold, each reference joined with its session's raw row as
/// `resolved_windows` joins them, or `None` when there is no window state row.
fn stored_window_state(conn: &Connection) -> Option<WindowState> {
    stored_references(conn).map(|saved| resolved_windows(&saved, &session_tabs(conn)))
}

/// The session each stored reference names, window by window, `None` for one that names none.
fn stored_sessions(conn: &Connection) -> Vec<Vec<Option<SessionId>>> {
    stored_references(conn)
        .expect("premise: the store must have written the window state row")
        .windows
        .iter()
        .map(|window| {
            window
                .tabs
                .iter()
                .map(|reference| reference.session)
                .collect()
        })
        .collect()
}

/// The home directory a reference's title is abbreviated by: `$HOME` canonicalized, as
/// `dirs::home_dir` reads it first.
fn home() -> Option<PathBuf> {
    dirs::home_dir().map(|home| std::fs::canonicalize(&home).unwrap_or(home))
}

/// The `/lru/NNN` directory of seeded row `i`.
fn lru_dir(i: usize) -> String {
    format!("{LRU_PREFIX}{i:03}")
}

/// The project state seeded for `directory`.
fn seeded_project(directory: &str) -> ProjectState {
    ProjectState {
        frame: Some(frame(5.0, 640.0)),
        tab: content(directory, "seeded"),
    }
}

/// Fills `project_state` to the limit: rows `/lru/000` to `/lru/199`, with `last_used` 1 to 200,
/// so `/lru/000` is the least recently used.
fn seed_lru(dir: &Path) {
    let mut conn = raw(dir);
    let tx = conn.transaction().expect("failed to begin the seed");
    for i in 0..PROJECT_STATE_LIMIT {
        let directory = lru_dir(i);
        let json = serde_json::to_string(&seeded_project(&directory))
            .expect("failed to serialize a seeded project state");
        tx.execute(
            "INSERT INTO project_state (directory, last_used, state) VALUES (?1, ?2, ?3)",
            rusqlite::params![directory, i as i64 + 1, json],
        )
        .expect("failed to seed a project_state row");
    }
    tx.commit().expect("failed to commit the seed");
}

#[test]
fn the_limit_is_the_spec_s() {
    assert_eq!(
        PROJECT_STATE_LIMIT, 200,
        "§1 sets PROJECT_STATE_LIMIT to 200 rows"
    );
}

#[test]
fn the_window_state_round_trips_through_the_store() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let state = full_state();
    {
        let store = AppStateStore::open(dir.path());
        assert_eq!(
            store.window_state(),
            None,
            "premise: a fresh state dir has no saved window state"
        );
        submit_and_flush(&store, &state, vec![vec![1, 0], vec![0, 1]]);
    }

    assert_eq!(
        AppStateStore::open(dir.path()).window_state(),
        Some(state),
        "a second store on the same dir must read back the submitted window state; None means \
         the writer never stored it, and a different state means a field is lost on the way"
    );
    let conn = raw(dir.path());
    for table in ["window_state", "project_state", "session_state"] {
        assert!(
            schema_version(&conn, table).is_some(),
            "schema must register {table}, so its version is tracked"
        );
    }
}

#[test]
fn an_unchanged_tree_writes_nothing() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let state = one_window(800.0, vec![tab("/same/a", "a"), tab("/same/a", "b")]);
    submit_and_flush(&store, &state, vec![vec![0, 1]]);

    let conn = raw(dir.path());
    let replaced = conn
        .execute(
            "UPDATE window_state SET state = ?1 WHERE id = 1",
            [SENTINEL],
        )
        .expect("failed to overwrite the stored window state");
    assert_eq!(
        replaced, 1,
        "premise: the first submit must have stored a row"
    );

    submit_and_flush(&store, &state, vec![vec![0, 1]]);
    assert_eq!(
        window_row(&conn).as_deref(),
        Some(SENTINEL),
        "resubmitting the same tree must write nothing; the row was rewritten"
    );

    submit_and_flush(&store, &state, vec![vec![1, 0]]);
    assert_eq!(
        window_row(&conn).as_deref(),
        Some(SENTINEL),
        "the same tree with another recency must write nothing, since recency is not persisted; \
         the row was rewritten"
    );
}

#[test]
fn a_burst_writes_once() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let conn = raw(dir.path());
    conn.execute_batch(
        "CREATE TABLE writes (n INTEGER);
         CREATE TRIGGER count_insert AFTER INSERT ON window_state BEGIN
             INSERT INTO writes (n) VALUES (1);
         END;
         CREATE TRIGGER count_update AFTER UPDATE ON window_state BEGIN
             INSERT INTO writes (n) VALUES (1);
         END;",
    )
    .expect("failed to install the write counter");

    let trees: Vec<WindowState> = (0..BURST)
        .map(|i| one_window(800.0 + i as f64, vec![tab("/burst", "a")]))
        .collect();
    for tree in &trees {
        store.submit(entries(tree), vec![vec![0]]);
    }
    assert!(store.flush(FLUSH_TIMEOUT), "flush must return true");

    let writes: i64 = conn
        .query_row("SELECT COUNT(*) FROM writes", [], |row| row.get(0))
        .expect("failed to count the writes");
    assert_eq!(
        writes, 1,
        "{BURST} submits in a tight loop must coalesce into one write of window_state; {writes} \
         means each submit wrote on its own, and 0 means nothing was written"
    );
    assert_eq!(
        stored_window_state(&conn).as_ref(),
        trees.last(),
        "the one write must store the last tree of the burst"
    );
}

#[test]
fn flush_returns_once_the_pending_write_is_attempted() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let state = one_window(900.0, vec![tab("/flush", "a")]);
    store.submit(entries(&state), vec![vec![0]]);
    assert!(store.flush(FLUSH_TIMEOUT), "flush must return true");
    assert_eq!(
        stored_window_state(&raw(dir.path())),
        Some(state),
        "right after flush returns the row must hold the submitted tree, with no poll; None \
         means flush returned before the writer ran"
    );
}

#[test]
fn a_directory_whose_tabs_close_keeps_its_row_untouched() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (d1, d2) = ("/close/one", "/close/two");
    submit_and_flush(
        &store,
        &one_window(800.0, vec![tab(d1, "a"), tab(d2, "b")]),
        vec![vec![0, 1]],
    );
    let conn = raw(dir.path());
    let before = project_row(&conn, d2).expect("premise: the first write must store D2's row");

    submit_and_flush(
        &store,
        &one_window(800.0, vec![tab(d1, "c")]),
        vec![vec![0]],
    );
    assert_eq!(
        project_row(&conn, d2),
        Some(before),
        "D2 has no open tab, so its row must be left byte for byte, last_used included; None \
         means absence deleted it, and a new last_used means the write touched every row"
    );
    assert_eq!(
        store.project_state(d2),
        Some(ProjectState {
            frame: Some(frame(0.0, 800.0)),
            tab: content(d2, "b"),
        }),
        "Open Folder on D2 must read back the tab it had when it was last open"
    );
}

#[test]
fn an_empty_tab_produces_no_project_state() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    submit_and_flush(
        &store,
        &one_window(800.0, vec![empty_tab(), tab("/only", "a")]),
        vec![vec![0, 1]],
    );
    assert_eq!(
        directories(&raw(dir.path())),
        ["/only"],
        "the empty tab, the active one, must produce no project state; a row for \"\" means \
         empty tabs are not skipped"
    );
}

#[test]
fn the_limit_evicts_the_least_recently_used() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    seed_lru(dir.path());
    let oldest = lru_dir(0);
    let next_oldest = lru_dir(1);

    submit_and_flush(
        &store,
        &one_window(800.0, vec![tab(&oldest, "open"), tab(LRU_NEW, "open")]),
        vec![vec![0, 1]],
    );
    let held = directories(&raw(dir.path()));
    assert_eq!(
        held.len(),
        PROJECT_STATE_LIMIT,
        "the write must prune project_state back to {PROJECT_STATE_LIMIT} rows; more means it \
         does not enforce the limit"
    );
    for kept in [oldest.as_str(), LRU_NEW] {
        assert!(
            held.iter().any(|d| d == kept),
            "{kept} was written just now, so it must be kept. A missing {oldest} means the write \
             did not refresh last_used on an existing row, or the prune keeps the oldest rows"
        );
    }
    assert!(
        !held.contains(&next_oldest),
        "{next_oldest} is the least recently used row after the write, so it must be evicted"
    );
}

#[test]
fn opening_a_folder_marks_its_project_state_used() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    seed_lru(dir.path());
    let oldest = lru_dir(0);
    let next_oldest = lru_dir(1);

    assert_eq!(
        store.project_state(&oldest),
        Some(seeded_project(&oldest)),
        "Open Folder must read back the seeded project state"
    );
    submit_and_flush(
        &store,
        &one_window(800.0, vec![tab(LRU_NEW, "open")]),
        vec![vec![0]],
    );
    let held = directories(&raw(dir.path()));
    assert!(
        held.contains(&oldest),
        "{oldest} was read by Open Folder, which marks it used, so the prune must keep it; its \
         eviction means the read did not set last_used"
    );
    assert!(
        !held.contains(&next_oldest),
        "{next_oldest} is then the least recently used row, so it must be evicted"
    );
}

#[test]
fn the_chosen_tab_and_its_window_frame_become_the_project_state() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let d = "/chosen";
    let state = WindowState {
        windows: vec![
            Window {
                id: window_id("chosen front"),
                frame: frame(10.0, 800.0),
                active_tab: 0,
                minimized: false,
                tabs: vec![tab("/x", "x"), tab(d, "a"), tab(d, "b")],
            },
            Window {
                id: window_id("chosen back"),
                frame: frame(500.0, 1200.0),
                active_tab: 0,
                minimized: false,
                tabs: vec![tab("/y", "y"), tab(d, "c")],
            },
        ],
    };
    submit_and_flush(&store, &state, vec![vec![0, 2, 1], vec![0, 1]]);
    assert_eq!(
        store.project_state(d),
        Some(ProjectState {
            frame: Some(frame(10.0, 800.0)),
            tab: content(d, "b"),
        }),
        "no active tab is in D, so the front window's most recent D tab, b, must be stored with \
         that window's frame. Tab a means the recency was not passed to the rule; tab c or the \
         second frame means the windows were searched from the back"
    );
}

#[test]
fn a_newer_window_state_table_is_neither_read_nor_written() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let d = "/newer/window";
    let first = one_window(800.0, vec![tab(d, "first")]);
    {
        let store = AppStateStore::open(dir.path());
        submit_and_flush(&store, &first, vec![vec![0]]);
    }
    let newer = bump_version(dir.path(), "window_state");
    let conn = raw(dir.path());
    let row = window_row(&conn).expect("premise: the first store must have written the row");

    let store = AppStateStore::open(dir.path());
    assert_eq!(
        store.window_state(),
        None,
        "window_state is at a newer version, so launch must read nothing saved"
    );
    let second = one_window(900.0, vec![tab(d, "second")]);
    submit_and_flush(&store, &second, vec![vec![0]]);
    assert_eq!(
        schema_version(&conn, "window_state"),
        Some(newer),
        "the newer build's version must survive; an older number means this build recorded its \
         own version over it"
    );
    assert_eq!(
        window_row(&conn),
        Some(row),
        "the newer build's window state must survive this build's write unchanged"
    );
    assert_eq!(
        store.project_state(d),
        Some(ProjectState {
            frame: Some(frame(0.0, 900.0)),
            tab: content(d, "second"),
        }),
        "project_state is at this build's version, so it must still be written; the first tab \
         means a newer window_state stopped the whole write"
    );
}

#[test]
fn a_newer_project_state_table_is_neither_read_nor_written() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let d = "/newer/project";
    let first = one_window(800.0, vec![tab(d, "first")]);
    {
        let store = AppStateStore::open(dir.path());
        submit_and_flush(&store, &first, vec![vec![0]]);
    }
    let newer = bump_version(dir.path(), "project_state");
    let conn = raw(dir.path());
    let row = project_row(&conn, d).expect("premise: the first store must have written D's row");

    let store = AppStateStore::open(dir.path());
    assert_eq!(
        store.project_state(d),
        None,
        "project_state is at a newer version, so Open Folder must read nothing saved"
    );
    let second = one_window(900.0, vec![tab(d, "second")]);
    submit_and_flush(&store, &second, vec![vec![0]]);
    assert_eq!(
        schema_version(&conn, "project_state"),
        Some(newer),
        "the newer build's version must survive; an older number means this build recorded its \
         own version over it"
    );
    assert_eq!(
        project_row(&conn, d),
        Some(row),
        "the newer build's row for D must survive unchanged, state and last_used, through this \
         build's read and write"
    );
    assert_eq!(
        AppStateStore::open(dir.path()).window_state(),
        Some(second),
        "window_state is at this build's version, so it must still be written; the first state \
         means a newer project_state stopped the whole write"
    );
}

#[test]
fn the_window_state_and_project_states_commit_in_one_transaction() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (d1, d2) = ("/tx/one", "/tx/two");
    let first = one_window(800.0, vec![tab(d1, "a")]);
    submit_and_flush(&store, &first, vec![vec![0]]);

    let conn = raw(dir.path());
    conn.execute_batch(
        "CREATE TRIGGER fail_project BEFORE INSERT ON project_state BEGIN
             SELECT RAISE(ABORT, 'test');
         END;",
    )
    .expect("failed to install the failing trigger");
    // The window state is written before the project states, so only a transaction undoes it.
    let second = one_window(900.0, vec![tab(d1, "b"), tab(d2, "c")]);
    submit_and_flush(&store, &second, vec![vec![0, 1]]);

    assert_eq!(
        AppStateStore::open(dir.path()).window_state(),
        Some(first),
        "a write whose project state insert fails must leave the window state as it was. The \
         second state means the statements ran outside one transaction; None means the failure \
         was taken for a broken file and the database was deleted"
    );
    assert_eq!(
        project_row(&conn, d2),
        None,
        "the failing insert must leave no row for D2"
    );
}

#[test]
fn a_failed_write_is_retried_by_the_next_identical_submit() {
    let dir = tempfile::tempdir().expect("failed to create the tempdir");
    // A regular file as the state dir fails every open, whatever the uid, unlike a mode bit.
    let state_dir = dir.path().join("state");
    std::fs::write(&state_dir, b"not a directory").expect("failed to write the blocking file");
    let store = AppStateStore::open(&state_dir);
    let tree = one_window(800.0, vec![tab("/retry", "a")]);
    submit_and_flush(&store, &tree, vec![vec![0]]);

    std::fs::remove_file(&state_dir).expect("failed to remove the blocking file");
    std::fs::create_dir(&state_dir).expect("failed to create the state dir");
    submit_and_flush(&store, &tree, vec![vec![0]]);

    assert_eq!(
        AppStateStore::open(&state_dir).window_state(),
        Some(tree),
        "the first write could not open wolf.sqlite, so the identical second submit must write \
         the tree once the state dir is usable. None means the failed write was taken for saved \
         state and the second submit was skipped as unchanged"
    );
}

/// Window 0 of [`non_finite_state`] before its numbers are cleaned: every float of the model is
/// set, and each of `x`, `y`, `width`, `height`, one layout weight, `scroll` and `share` is not
/// finite.
fn non_finite_window() -> Window {
    Window {
        id: window_id("non-finite zero"),
        frame: Frame {
            x: Some(f64::NAN),
            y: Some(f64::INFINITY),
            width: f64::INFINITY,
            height: f64::NAN,
        },
        active_tab: 0,
        minimized: false,
        tabs: vec![Tab {
            id: tab_id(NON_FINITE_DIR),
            directory: NON_FINITE_DIR.to_owned(),
            content: non_finite_content(f64::NAN, 0.25, Some(f64::NEG_INFINITY), f64::NAN),
        }],
    }
}

/// The directory of [`non_finite_window`]'s one tab.
const NON_FINITE_DIR: &str = "/non_finite/zero";

/// A tab content under [`NON_FINITE_DIR`]: a vertical layout of `weights` `[w0, w1]` over an edit
/// pane and a preview pane scrolled to `scroll`, and an open drawer at `share`.
fn non_finite_content(w0: f64, w1: f64, scroll: Option<f64>, share: f64) -> TabContent {
    TabContent {
        root: Some(Node::Layout(Layout {
            orientation: PaneOrientation::Vertical,
            weights: vec![w0, w1],
            children: vec![
                Node::Pane(Pane::Edit {
                    path: format!("{NON_FINITE_DIR}/a.md"),
                    cursor: None,
                    top_line: None,
                    in_place: false,
                    theme: wolf_core::PreviewTheme::Traditional,
                }),
                Node::Pane(Pane::Preview {
                    path: format!("{NON_FINITE_DIR}/a.md"),
                    scroll,
                    theme: wolf_core::PreviewTheme::Traditional,
                }),
            ],
        })),
        drawer: Some(Drawer { open: true, share }),
        ..TabContent::default()
    }
}

/// [`non_finite_window`] in front of an all-finite window.
fn non_finite_state() -> WindowState {
    WindowState {
        windows: vec![
            non_finite_window(),
            Window {
                id: window_id("non-finite one"),
                frame: frame(40.0, 1000.0),
                active_tab: 0,
                minimized: false,
                tabs: vec![tab("/non_finite/one", "b")],
            },
        ],
    }
}

/// The frame §4 saves for [`non_finite_window`]'s.
const SANITIZED_FRAME: Frame = Frame {
    x: None,
    y: None,
    width: 0.0,
    height: 0.0,
};

#[test]
fn non_finite_numbers_are_saved_finite_and_read_back() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let submitted = non_finite_state();
    submit_and_flush(&store, &submitted, vec![vec![0], vec![0]]);

    let sanitized = non_finite_content(0.5, 0.5, None, 0.0);
    let mut expected = submitted.clone();
    expected.windows[0].frame = SANITIZED_FRAME;
    expected.windows[0].tabs[0].content = sanitized.clone();
    assert_eq!(
        store.window_state(),
        Some(expected),
        "a tree holding NaN and infinities must be saved with x, y and scroll unknown, width, \
         height and share 0, and the broken layout's weights equal, and read back whole. None \
         means one bad number dropped the session; window 1 alone means window 0 was saved with \
         a null in a number; other numbers mean another cleaning rule"
    );
    assert_eq!(
        store.project_state(NON_FINITE_DIR),
        Some(ProjectState {
            frame: Some(SANITIZED_FRAME),
            tab: sanitized,
        }),
        "the project state of window 0's tab must be made from the cleaned tree; None means it \
         was saved with a null in a number, or not saved at all"
    );
}

#[test]
fn a_resubmitted_non_finite_tree_writes_nothing() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let state = non_finite_state();
    submit_and_flush(&store, &state, vec![vec![0], vec![0]]);

    let conn = raw(dir.path());
    let replaced = conn
        .execute(
            "UPDATE window_state SET state = ?1 WHERE id = 1",
            [SENTINEL],
        )
        .expect("failed to overwrite the stored window state");
    assert_eq!(
        replaced, 1,
        "premise: the first submit must have stored a row"
    );

    submit_and_flush(&store, &state, vec![vec![0], vec![0]]);
    assert_eq!(
        window_row(&conn).as_deref(),
        Some(SENTINEL),
        "resubmitting the same tree holding NaN must write nothing; the row was rewritten, so the \
         numbers are cleaned after the unchanged-tree check, where NaN never equals itself"
    );
}

#[test]
fn a_window_that_does_not_parse_is_skipped() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let state = full_state();
    submit_and_flush(&store, &state, vec![vec![1, 0], vec![0, 1]]);
    let text = window_row(&raw(dir.path())).expect("premise: the store must have written the row");
    let mut value: serde_json::Value =
        serde_json::from_str(&text).expect("the stored window state must be JSON");
    // What serde_json writes for a NaN width, in window 0's frame.
    *value
        .pointer_mut("/windows/0/frame/width")
        .expect("premise: window 0 must have a frame with a width") = serde_json::Value::Null;
    assert!(
        serde_json::from_value::<SavedWindowState>(value.clone()).is_err(),
        "premise: a null width must not parse as a saved window state, or the fixture breaks \
         nothing"
    );
    plant_window_row(dir.path(), &value);

    assert_eq!(
        store.window_state(),
        Some(WindowState {
            windows: vec![state.windows[1].clone()],
        }),
        "a window whose JSON does not parse must be skipped and the other window read. None means \
         one bad value dropped the whole session"
    );
}

/// Writes `value` as the stored window state, outside the store.
fn plant_window_row(dir: &Path, value: &serde_json::Value) {
    raw(dir)
        .execute(
            "INSERT INTO window_state (id, state) VALUES (1, ?1) \
             ON CONFLICT(id) DO UPDATE SET state = excluded.state",
            [value.to_string()],
        )
        .expect("failed to write the raw window state");
}

/// The ID of the window [`entry`] makes at `width`.
fn entry_id(width: f64) -> WindowId {
    window_id(&format!("entry {width}"))
}

/// A window at `frame(0, width)` holding `tabs`, with `active_tab` selected.
fn entry(width: f64, active_tab: usize, tabs: Vec<TabEntry>) -> WindowEntry {
    WindowEntry {
        id: entry_id(width),
        frame: frame(0.0, width),
        active_tab,
        minimized: false,
        tabs,
    }
}

/// Submits `windows` with `recency` and asserts the write was attempted in time.
fn submit_entries(store: &AppStateStore, windows: Vec<WindowEntry>, recency: Vec<Vec<usize>>) {
    store.submit(windows, recency);
    assert!(
        store.flush(FLUSH_TIMEOUT),
        "flush must return true within {FLUSH_TIMEOUT:?}: the writer never attempted the write"
    );
}

/// Waits for every post so far to have its write attempted.
fn flush_posts(store: &AppStateStore) {
    assert!(
        store.flush(FLUSH_TIMEOUT),
        "flush must return true within {FLUSH_TIMEOUT:?}: the writer never attempted the write"
    );
}

/// The tabs of each stored window, in window order; empty when nothing is stored.
fn stored_tabs(store: &AppStateStore) -> Vec<Vec<Tab>> {
    store
        .window_state()
        .map(|state| state.windows.into_iter().map(|w| w.tabs).collect())
        .unwrap_or_default()
}

/// SV15: a window naming the tabs cores post writes those tabs, and a later post writes with no
/// submit.
#[test]
fn a_window_writes_the_tabs_its_cores_post() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (a, b) = (TabId::random(), TabId::random());
    store.set_tab(a, tab("/post/a", "first"));
    store.set_tab(b, tab("/post/b", "first"));
    submit_entries(
        &store,
        vec![entry(800.0, 1, vec![TabEntry::Core(a), TabEntry::Core(b)])],
        vec![vec![1, 0]],
    );
    assert_eq!(
        store.window_state(),
        Some(WindowState {
            windows: vec![Window {
                id: entry_id(800.0),
                frame: frame(0.0, 800.0),
                active_tab: 1,
                minimized: false,
                tabs: vec![tab("/post/a", "first"), tab("/post/b", "first")],
            }],
        }),
        "a window naming two posted tabs must be written with both, in its order, the second \
         selected"
    );

    store.set_tab(a, tab("/post/a", "second"));
    flush_posts(&store);
    assert_eq!(
        stored_tabs(&store),
        vec![vec![tab("/post/a", "second"), tab("/post/b", "first")]],
        "a post that changes a submitted window's tab must be written with no submit; the first \
         tab still at its first post means a post waits for the front-end's next commit"
    );
}

/// SV16: a core tab with nothing posted is left out, the active tab moves onto the entries left,
/// and a window left with no tab is not written.
#[test]
fn a_core_tab_with_nothing_posted_is_left_out() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (a, unposted, b, alone) = (
        TabId::random(),
        TabId::random(),
        TabId::random(),
        TabId::random(),
    );
    store.set_tab(a, tab("/gap/a", "a"));
    store.set_tab(b, tab("/gap/b", "b"));
    submit_entries(
        &store,
        vec![
            entry(
                800.0,
                2,
                vec![
                    TabEntry::Core(a),
                    TabEntry::Core(unposted),
                    TabEntry::Core(b),
                ],
            ),
            entry(900.0, 0, vec![TabEntry::Core(alone)]),
        ],
        vec![vec![2, 1, 0], vec![0]],
    );

    let state = store
        .window_state()
        .expect("a window with posted tabs must be written");
    let first = state
        .windows
        .first()
        .expect("the first window must be written");
    assert_eq!(
        first.tabs,
        vec![tab("/gap/a", "a"), tab("/gap/b", "b")],
        "the window's tab with nothing posted must be left out, its posted tabs kept in order; \
         a third tab means an unposted entry was written as a tab of its own"
    );
    assert_eq!(
        first.active_tab, 1,
        "the selected tab, entry 2, must be written at its new index 1 once the unposted entry \
         before it is left out; 2 means active_tab was copied unchanged"
    );
    assert_eq!(
        state.windows.len(),
        1,
        "a window whose only tab has nothing posted must not be written; read {:?}",
        state.windows
    );
}

/// SV17: a saved tab no core holds is written as given beside a posted one.
#[test]
fn a_saved_entry_is_written_as_given() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let a = TabId::random();
    store.set_tab(a, tab("/saved/a", "posted"));
    submit_entries(
        &store,
        vec![entry(
            800.0,
            0,
            vec![
                TabEntry::Saved(tab("/saved/orphan", "orphan")),
                TabEntry::Core(a),
            ],
        )],
        vec![vec![0, 1]],
    );
    assert_eq!(
        stored_tabs(&store),
        vec![vec![
            tab("/saved/orphan", "orphan"),
            tab("/saved/a", "posted")
        ]],
        "a saved entry must be written as given, before the posted tab; the posted tab alone \
         means saved entries were dropped"
    );
}

/// SV18: a forgotten tab is written while the submitted windows name it, and left out from the
/// first submit that does not.
#[test]
fn a_forgotten_tab_is_written_while_a_window_names_it() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (a, b) = (TabId::random(), TabId::random());
    store.set_tab(a, tab("/forget/a", "a"));
    store.set_tab(b, tab("/forget/b", "b"));
    submit_entries(
        &store,
        vec![entry(800.0, 0, vec![TabEntry::Core(a)])],
        vec![vec![0]],
    );
    assert_eq!(
        stored_tabs(&store),
        vec![vec![tab("/forget/a", "a")]],
        "premise: the window naming the posted tab must be written with it"
    );

    store.forget_tab(a);
    submit_entries(
        &store,
        vec![entry(900.0, 0, vec![TabEntry::Core(a)])],
        vec![vec![0]],
    );
    let named = store.window_state();
    assert_eq!(
        named
            .as_ref()
            .map(|s| (s.windows[0].frame, s.windows[0].tabs.clone())),
        Some((frame(0.0, 900.0), vec![tab("/forget/a", "a")])),
        "a forgotten tab that the next submit still names must be written with that submit's \
         window; the first submit's frame means the window was dropped, its tab gone at the \
         forget"
    );

    submit_entries(
        &store,
        vec![entry(900.0, 0, vec![TabEntry::Core(b)])],
        vec![vec![0]],
    );
    submit_entries(
        &store,
        vec![entry(900.0, 0, vec![TabEntry::Core(a), TabEntry::Core(b)])],
        vec![vec![0, 1]],
    );
    assert_eq!(
        stored_tabs(&store),
        vec![vec![tab("/forget/b", "b")]],
        "a forgotten tab must be left out once a submit has not named it, even when a later one \
         names it again; tab a written means forget_tab kept its post"
    );
}

/// The window IDs of `state`, and each window's tab IDs, in stored order.
fn ids_of(state: &WindowState) -> (Vec<WindowId>, Vec<Vec<TabId>>) {
    (
        state.windows.iter().map(|w| w.id).collect(),
        state
            .windows
            .iter()
            .map(|w| w.tabs.iter().map(|t| t.id).collect())
            .collect(),
    )
}

/// S1: the IDs of a posted tab, a saved tab and their windows are read back by a reopened store.
#[test]
fn ids_survive_a_write_and_a_reopened_store() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let (w1, w2) = (WindowId::random(), WindowId::random());
    let (x, y, z) = (TabId::random(), TabId::random(), TabId::random());
    let with_id = |id: TabId, directory: &str| Tab {
        id,
        ..tab(directory, "ids")
    };
    {
        let store = AppStateStore::open(dir.path());
        store.set_tab(x, with_id(x, "/ids/x"));
        submit_entries(
            &store,
            vec![
                WindowEntry {
                    id: w1,
                    ..entry(
                        800.0,
                        0,
                        vec![TabEntry::Core(x), TabEntry::Saved(with_id(y, "/ids/y"))],
                    )
                },
                WindowEntry {
                    id: w2,
                    ..entry(900.0, 0, vec![TabEntry::Saved(with_id(z, "/ids/z"))])
                },
            ],
            vec![vec![0, 1], vec![0]],
        );
    }

    let read = AppStateStore::open(dir.path())
        .window_state()
        .expect("a reopened store must read the written window state");
    assert_eq!(
        ids_of(&read),
        (vec![w1, w2], vec![vec![x, y], vec![z]]),
        "a reopened store must read each window's and tab's ID as submitted: windows {:?}, tabs \
         {:?}. Other IDs mean an ID is not written or not read, so a relaunch would not keep it",
        [w1, w2],
        [vec![x, y], vec![z]]
    );
}

/// S2: a row written without IDs reads with an ID on every window and tab, and a write of what
/// was read saves those IDs.
#[test]
fn a_window_state_written_without_ids_takes_them_in_place() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let submitted = WindowState {
        windows: vec![
            Window {
                id: window_id("migrate front"),
                frame: frame(0.0, 800.0),
                active_tab: 0,
                minimized: false,
                tabs: vec![tab("/migrate/a", "a"), tab("/migrate/b", "b")],
            },
            Window {
                id: window_id("migrate back"),
                frame: frame(40.0, 900.0),
                active_tab: 0,
                minimized: false,
                tabs: vec![tab("/migrate/c", "c")],
            },
        ],
    };
    submit_and_flush(&store, &submitted, vec![vec![0, 1], vec![0]]);
    let text = window_row(&raw(dir.path())).expect("premise: the store must have written the row");
    let mut value: serde_json::Value =
        serde_json::from_str(&text).expect("the stored window state must be JSON");
    for window in value["windows"]
        .as_array_mut()
        .expect("premise: windows is an array")
    {
        let window = window
            .as_object_mut()
            .expect("premise: a window is an object");
        window.remove("id");
        for reference in window["tabs"]
            .as_array_mut()
            .expect("premise: tabs is an array")
        {
            reference
                .as_object_mut()
                .expect("premise: a reference is an object")
                .remove("id");
        }
    }
    assert!(
        !value.to_string().contains("\"id\""),
        "premise: the planted row must hold no \"id\" key; it is {value}"
    );
    plant_window_row(dir.path(), &value);

    let read = store.window_state().unwrap_or_else(|| {
        panic!("a window state written without IDs must be read; None means it no longer parses")
    });
    assert_eq!(
        read.windows
            .iter()
            .map(|w| w.tabs.len())
            .collect::<Vec<_>>(),
        [2, 1],
        "both windows and all three tabs written without IDs must be read; fewer means a window \
         without an \"id\" is skipped as unparsable. Read: {read:?}"
    );

    store.submit(
        read.windows
            .iter()
            .cloned()
            .map(WindowEntry::from)
            .collect(),
        vec![vec![0, 1], vec![0]],
    );
    flush_posts(&store);
    let written = stored_window_state(&raw(dir.path()))
        .expect("the submit of the read state must write the row");
    assert_eq!(
        ids_of(&written),
        ids_of(&read),
        "the write of the state read must save the IDs that read gave, so the row takes them in \
         place; other IDs mean the IDs read are not the ones written"
    );
}

/// S3: an ID an earlier window or tab holds reads as a fresh one on the later window or tab.
///
/// A submit keys its rows by tab ID, so the three tabs' rows are written as a server writes its
/// own, under three sessions, and the references repeating `w` and `t` are planted raw.
#[test]
fn a_repeated_id_reads_as_a_fresh_one() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (w, t) = (WindowId::random(), TabId::random());
    let sessions = SessionStore::open(dir.path());
    let reference = |directory: &str| {
        let session = SessionId::random();
        let written = Tab {
            id: t,
            ..tab(directory, "repeat")
        };
        assert!(
            sessions.write(session, directory, &written),
            "premise: the row of {directory}'s session must be written"
        );
        TabReference {
            id: t,
            machine: None,
            session: Some(session),
            directory: directory.to_owned(),
            title: directory.to_owned(),
            sidebar: None,
        }
    };
    let planted = SavedWindowState {
        windows: vec![
            SavedWindow {
                id: w,
                frame: frame(0.0, 800.0),
                active_tab: 0,
                minimized: false,
                tabs: vec![reference("/repeat/a0"), reference("/repeat/a1")],
            },
            SavedWindow {
                id: w,
                frame: frame(40.0, 900.0),
                active_tab: 0,
                minimized: false,
                tabs: vec![reference("/repeat/b0")],
            },
        ],
    };
    plant_window_row(
        dir.path(),
        &serde_json::to_value(&planted).expect("failed to serialize the window state"),
    );

    let read = store
        .window_state()
        .expect("a window state with repeated IDs must be read");
    let (windows, tabs) = ids_of(&read);
    assert_eq!(
        read.windows
            .iter()
            .flat_map(|w| w.tabs.iter().map(|t| t.directory.as_str()))
            .collect::<Vec<_>>(),
        ["/repeat/a0", "/repeat/a1", "/repeat/b0"],
        "premise: both windows and their tabs must be read in stored order"
    );
    assert_eq!(
        (windows[0], tabs[0][0]),
        (w, t),
        "the first window and its first tab must keep the IDs they were stored with, W {w} and T \
         {t}"
    );
    let all: HashSet<String> = windows
        .iter()
        .map(ToString::to_string)
        .chain(tabs.iter().flatten().map(ToString::to_string))
        .collect();
    assert_eq!(
        all.len(),
        5,
        "the second window and the two later tabs must read fresh IDs, so the five IDs differ; \
         {} distinct of windows {windows:?} and tabs {tabs:?} means a repeated ID was kept",
        all.len()
    );
}

/// An [`OpenWindow`] as `open_windows` must report it.
fn open_window(id: WindowId, frontmost: bool, focused: bool, tabs: Vec<OpenTab>) -> OpenWindow {
    OpenWindow {
        id,
        frontmost,
        focused,
        tabs,
    }
}

fn open_tab(id: TabId, active: bool) -> OpenTab {
    OpenTab {
        id,
        active,
        session: None,
    }
}

/// S1: `open_windows` lists the windows last submitted, in their order, the first frontmost, each
/// with its core tabs in order and its selected one active, though no core has posted a tab.
#[test]
fn open_windows_list_the_submitted_windows_frontmost_first() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (t1, t2, t3) = (TabId::random(), TabId::random(), TabId::random());
    store.submit(
        vec![
            entry(800.0, 1, vec![TabEntry::Core(t1), TabEntry::Core(t2)]),
            entry(900.0, 0, vec![TabEntry::Core(t3)]),
        ],
        vec![vec![1, 0], vec![0]],
    );
    let (w1, w2) = (entry_id(800.0), entry_id(900.0));
    assert_eq!(
        store.open_windows(),
        vec![
            open_window(
                w1,
                true,
                false,
                vec![open_tab(t1, false), open_tab(t2, true)]
            ),
            open_window(w2, false, false, vec![open_tab(t3, true)]),
        ],
        "the open windows must be W1 {w1} then W2 {w2} as submitted, W1 alone frontmost, neither \
         focused, W1's second tab active; an empty list means they were read from the joined \
         tree, which leaves out a tab no core has posted"
    );
}

/// S2: the focus setter marks the one window it names focused and moves none, an ID no window
/// holds marks none, and the focus survives a submit that reorders the windows.
#[test]
fn the_focus_setter_marks_one_window_and_moves_none() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (t1, t2, t3) = (TabId::random(), TabId::random(), TabId::random());
    let w1_entry = entry(800.0, 1, vec![TabEntry::Core(t1), TabEntry::Core(t2)]);
    let w2_entry = entry(900.0, 0, vec![TabEntry::Core(t3)]);
    store.submit(
        vec![w1_entry.clone(), w2_entry.clone()],
        vec![vec![1, 0], vec![0]],
    );
    let (w1, w2) = (entry_id(800.0), entry_id(900.0));
    let w1_tabs = vec![open_tab(t1, false), open_tab(t2, true)];
    let w2_tabs = vec![open_tab(t3, true)];
    let marks = |store: &AppStateStore| -> Vec<(WindowId, bool, bool)> {
        store
            .open_windows()
            .iter()
            .map(|open| (open.id, open.frontmost, open.focused))
            .collect()
    };

    store.set_focused(Some(w2));
    assert_eq!(
        store.open_windows(),
        vec![
            open_window(w1, true, false, w1_tabs.clone()),
            open_window(w2, false, true, w2_tabs.clone()),
        ],
        "after set_focused(W2 {w2}), W2 must be focused and still second, and W1 {w1} still \
         frontmost and not focused"
    );

    store.set_focused(None);
    assert_eq!(
        marks(&store),
        vec![(w1, true, false), (w2, false, false)],
        "after set_focused(None) no window may be focused, as (id, frontmost, focused)"
    );

    let unknown = WindowId::random();
    store.set_focused(Some(unknown));
    assert_eq!(
        marks(&store),
        vec![(w1, true, false), (w2, false, false)],
        "after set_focused({unknown}), an ID no window holds, no window may be focused, as (id, \
         frontmost, focused)"
    );

    store.set_focused(Some(w2));
    store.submit(vec![w2_entry, w1_entry], vec![vec![0], vec![1, 0]]);
    assert_eq!(
        store.open_windows(),
        vec![
            open_window(w2, true, true, w2_tabs),
            open_window(w1, false, false, w1_tabs),
        ],
        "after set_focused(W2 {w2}) then a submit of [W2, W1], W2 must be frontmost and still \
         focused, W1 {w1} neither"
    );
}

/// S3: a saved entry is no open tab, and a window holding only saved entries is left out, so
/// the first window that holds an open tab is frontmost.
#[test]
fn a_saved_tab_is_no_open_tab() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (t1, t2) = (TabId::random(), TabId::random());
    store.submit(
        vec![
            entry(700.0, 0, vec![TabEntry::Saved(tab("/open/w0", "s0"))]),
            entry(
                800.0,
                0,
                vec![TabEntry::Saved(tab("/open/w1", "s1")), TabEntry::Core(t1)],
            ),
            entry(900.0, 0, vec![TabEntry::Core(t2)]),
        ],
        vec![vec![0], vec![0, 1], vec![0]],
    );
    let (w0, w1, w2) = (entry_id(700.0), entry_id(800.0), entry_id(900.0));
    assert_eq!(
        store.open_windows(),
        vec![
            open_window(w1, true, false, vec![open_tab(t1, false)]),
            open_window(w2, false, false, vec![open_tab(t2, true)]),
        ],
        "W0 {w0}, holding only a saved entry, must be left out, so W1 {w1} is frontmost with its \
         core tab alone, not active since W1 selects its saved entry; W0 listed, or a saved tab \
         among W1's, means a saved entry was taken for an open tab"
    );
}

/// A sidebar unlike [`Sidebar::default`] in every field, told apart by `query`.
fn sidebar(query: &str) -> Sidebar {
    Sidebar {
        visible: true,
        mode: Some(SidebarMode::Search),
        query: Some(query.to_owned()),
        case_sensitive: Some(true),
        use_regex: Some(true),
        all_files: Some(true),
    }
}

/// The keys of `value`, a JSON object, sorted.
fn keys_of(value: &serde_json::Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .unwrap_or_else(|| panic!("a reference must be a JSON object; it is {value}"))
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

/// X2: a folder tab's reference holds its ID, `machine` `null`, its session, its directory and
/// its title, and its saved tab is that session's row; an empty tab's reference names no session,
/// is titled `Wolf` and keeps its sidebar, and has no row.
#[test]
fn a_tab_is_saved_as_a_reference_and_its_session_s_row() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let a = Tab {
        content: TabContent {
            sidebar: sidebar("folder"),
            ..content("/refs/a", "a")
        },
        ..tab("/refs/a", "a")
    };
    let e_sidebar = sidebar("empty");
    let e = Tab {
        content: TabContent {
            sidebar: e_sidebar.clone(),
            ..TabContent::default()
        },
        ..empty_tab()
    };
    let state = one_window(800.0, vec![a.clone(), e.clone()]);
    submit_and_flush(&store, &state, vec![vec![0, 1]]);

    let conn = raw(dir.path());
    let text = window_row(&conn).expect("the write must store the window state row");
    let value: serde_json::Value = serde_json::from_str(&text).expect("the row must be JSON");
    let (a_ref, e_ref) = (
        &value["windows"][0]["tabs"][0],
        &value["windows"][0]["tabs"][1],
    );
    let reference_keys = ["directory", "id", "machine", "session", "title"];
    assert_eq!(
        keys_of(a_ref),
        reference_keys,
        "a folder tab's reference must hold exactly these keys; a \"root\" or \"sidebar\" means \
         the tab is saved whole in the window state. Written: {a_ref}"
    );
    assert_eq!(
        a_ref["machine"],
        serde_json::Value::Null,
        "a tab of this machine must write \"machine\": null; written: {a_ref}"
    );
    let a_session = a_ref["session"]
        .as_str()
        .and_then(SessionId::parse)
        .unwrap_or_else(|| {
            panic!("a folder tab must name its session as a UUID; written: {a_ref}")
        });
    assert_eq!(
        (&a_ref["id"], &a_ref["directory"], &a_ref["title"]),
        (
            &serde_json::json!(a.id.to_string()),
            &serde_json::json!("/refs/a"),
            &serde_json::json!(tab_title("/refs/a", home().as_deref())),
        ),
        "a folder tab's reference must keep its tab ID, its directory and tab_title's title, as \
         (id, directory, title)"
    );

    let mut empty_keys = reference_keys.to_vec();
    empty_keys.push("sidebar");
    empty_keys.sort_unstable();
    assert_eq!(
        keys_of(e_ref),
        empty_keys,
        "an empty tab's reference must hold the reference's keys and its sidebar; written: {e_ref}"
    );
    assert_eq!(
        e_ref["session"],
        serde_json::Value::Null,
        "an empty tab has no session, so its reference must write \"session\": null; written: \
         {e_ref}"
    );
    assert_eq!(
        (&e_ref["directory"], &e_ref["title"]),
        (&serde_json::json!(""), &serde_json::json!(EMPTY_TAB_TITLE)),
        "an empty tab's reference must write directory \"\" and the title Wolf, as (directory, \
         title)"
    );
    assert_eq!(
        e_ref["sidebar"],
        serde_json::to_value(&e_sidebar).expect("a sidebar serializes"),
        "an empty tab's reference must keep its own sidebar, which no session holds; a default \
         sidebar means the tab's sidebar is not the one written"
    );

    let rows = session_rows(&conn);
    let keys: Vec<&String> = rows.keys().collect();
    assert_eq!(
        keys,
        [&a_session.to_string()],
        "session_state must hold exactly the folder tab's row, under its reference's session \
         {a_session}; no row means the saved tab is not written, and two mean the empty tab has \
         one too"
    );
    let (directory, state_json) = &rows[&a_session.to_string()];
    let saved: Tab = serde_json::from_str(state_json)
        .unwrap_or_else(|err| panic!("the row's state must parse as a tab: {err}\n{state_json}"));
    assert_eq!(
        (directory.as_str(), &saved),
        ("/refs/a", &a),
        "the row must hold the folder tab's directory and the tab itself, as (directory, tab)"
    );

    assert_eq!(
        AppStateStore::open(dir.path()).window_state(),
        Some(state),
        "a reopened store must read back the submitted state, each reference joined with its row"
    );
}

/// X11: with `session_state` at a newer version, no window state is read, since no reference can
/// be joined with its row, and a write leaves every row as the newer build wrote it.
#[test]
fn a_newer_session_state_table_reads_no_window_state_and_is_not_written() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    {
        let store = AppStateStore::open(dir.path());
        submit_and_flush(
            &store,
            &one_window(800.0, vec![tab("/newer/a", "a")]),
            vec![vec![0]],
        );
    }
    bump_version(dir.path(), "session_state");
    let conn = raw(dir.path());
    let rows = session_rows_whole(&conn);
    assert_eq!(rows.len(), 1, "premise: the first write must store A's row");

    let store = AppStateStore::open(dir.path());
    assert_eq!(
        store.window_state(),
        None,
        "session_state is at a newer version, so launch must read no window state; A's tab means \
         its row was read from a table this build cannot read"
    );
    submit_and_flush(
        &store,
        &one_window(800.0, vec![tab("/newer/b", "b")]),
        vec![vec![0]],
    );
    assert_eq!(
        session_rows_whole(&conn),
        rows,
        "the newer build's session_state rows must survive this build's write byte for byte, as \
         (session, directory, last_used, state); another row means this build wrote B's"
    );
}

/// X3: a write deletes the row of a tab its store's last write held and this one does not, and
/// leaves a row the store never wrote, such as a server's.
#[test]
fn a_closed_tab_s_row_is_deleted_and_a_server_s_row_is_kept() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let server = SessionId::random();
    let server_tab = tab("/srv", "server");
    assert!(
        SessionStore::open(dir.path()).write(server, "/srv", &server_tab),
        "premise: the server's row must be written"
    );

    let store = AppStateStore::open(dir.path());
    submit_and_flush(
        &store,
        &one_window(800.0, vec![tab("/close/a", "a"), tab("/close/b", "b")]),
        vec![vec![0, 1]],
    );
    let conn = raw(dir.path());
    let first = stored_sessions(&conn);
    let (Some(a), Some(b)) = (first[0][0], first[0][1]) else {
        panic!("premise: both folder tabs must name a session; the references name {first:?}");
    };
    submit_and_flush(
        &store,
        &one_window(800.0, vec![tab("/close/a", "a")]),
        vec![vec![0]],
    );

    let rows = session_rows(&conn);
    assert!(
        rows.contains_key(&server.to_string()),
        "the server's row {server}, which the store never wrote, must survive its writes; the \
         rows left are {:?}",
        rows.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        (
            rows.contains_key(&b.to_string()),
            rows.contains_key(&a.to_string())
        ),
        (false, true),
        "after B closes, its session {b}'s row must be deleted and A's {a} kept, as (B's row, \
         A's row)"
    );
}

/// X4: a reference whose session has no row restores no tab, the active tab moving onto the tabs
/// left, and a window left with no tab is skipped.
#[test]
fn a_reference_with_no_row_restores_no_tab() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let front = Window {
        id: window_id("gone front"),
        frame: frame(0.0, 800.0),
        active_tab: 1,
        minimized: false,
        tabs: vec![tab("/gone/a", "a"), tab("/gone/b", "b")],
    };
    let back = Window {
        id: window_id("gone back"),
        frame: frame(40.0, 900.0),
        active_tab: 0,
        minimized: false,
        tabs: vec![tab("/gone/c", "c")],
    };
    {
        let store = AppStateStore::open(dir.path());
        submit_and_flush(
            &store,
            &WindowState {
                windows: vec![front.clone(), back],
            },
            vec![vec![1, 0], vec![0]],
        );
    }
    let conn = raw(dir.path());
    let sessions = stored_sessions(&conn);
    for gone in [sessions[0][1], sessions[1][0]] {
        let gone = gone.expect("premise: every folder tab must name a session");
        let deleted = conn
            .execute(
                "DELETE FROM session_state WHERE session = ?1",
                [gone.to_string()],
            )
            .expect("failed to delete a session_state row");
        assert_eq!(
            deleted, 1,
            "premise: session {gone} must have a row to delete"
        );
    }

    assert_eq!(
        AppStateStore::open(dir.path()).window_state(),
        Some(WindowState {
            windows: vec![Window {
                active_tab: 0,
                tabs: vec![front.tabs[0].clone()],
                ..front
            }],
        }),
        "B and C, whose rows are gone, must restore no tab: the front window with A alone, \
         active, and no back window. A B or C tab means a reference with no row restores one; \
         active_tab 1 means it was not moved onto the tabs left"
    );
}

/// X5: a store reopened on a window state keeps the sessions its references name, so a relaunch
/// writes each tab's row under the session it had.
#[test]
fn a_reopened_store_keeps_each_tab_s_session() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    {
        let store = AppStateStore::open(dir.path());
        submit_and_flush(
            &store,
            &one_window(800.0, vec![tab("/keep/a", "a"), tab("/keep/b", "b")]),
            vec![vec![0, 1]],
        );
    }
    let conn = raw(dir.path());
    let before = stored_sessions(&conn);

    let store = AppStateStore::open(dir.path());
    let read = store
        .window_state()
        .expect("premise: the reopened store must read the window state");
    submit_and_flush(&store, &read, vec![vec![0, 1]]);
    let after = stored_sessions(&conn);
    assert_eq!(
        after, before,
        "the reopened store's write must name the sessions the references it read named; other \
         sessions mean each relaunch gives every tab a new session"
    );
    assert_eq!(
        session_rows(&conn).len(),
        2,
        "session_state must hold the two tabs' rows alone; more means the write added rows under \
         new sessions"
    );
}

/// N11: a tab served by a session server names the server's session, and the store writes neither
/// that session's row nor the project state of the tab's directory, while it writes both for the
/// tab beside it.
#[test]
fn a_served_tab_names_its_servers_session_and_writes_no_row_or_project() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (served, local) = (TabId::random(), TabId::random());
    let server = SessionId::random();
    store.serve_tab(served, server);
    store.set_tab(
        served,
        Tab {
            id: served,
            ..tab("/served", "s")
        },
    );
    store.set_tab(
        local,
        Tab {
            id: local,
            ..tab("/local", "l")
        },
    );
    submit_entries(
        &store,
        vec![entry(
            800.0,
            0,
            vec![TabEntry::Core(served), TabEntry::Core(local)],
        )],
        vec![vec![0, 1]],
    );

    let conn = raw(dir.path());
    let sessions = stored_sessions(&conn);
    let [references] = &sessions[..] else {
        panic!("premise: the store must write one window; the references name {sessions:?}");
    };
    let [Some(served_session), Some(local_session)] = references[..] else {
        panic!("premise: both folder tabs must name a session; the references name {sessions:?}");
    };
    assert_eq!(
        served_session, server,
        "the served tab's reference must name its server's session {server}; another session \
         means the store gave the served tab a session of its own"
    );
    let rows = session_rows(&conn);
    assert_eq!(
        (
            rows.contains_key(&server.to_string()),
            rows.contains_key(&local_session.to_string())
        ),
        (false, true),
        "the store must write the row of the session {local_session} of the tab served inside \
         the app and not the served session {server}'s, which its server writes, as (server's \
         row, the row of the tab served inside the app)"
    );
    assert_eq!(
        (
            project_row(&conn, "/served").is_some(),
            project_row(&conn, "/local").is_some()
        ),
        (false, true),
        "the store must write the project state of the directory /local of the tab served inside \
         the app and not the served tab's /served, which its server writes, as (/served, /local)"
    );
}

/// N12: `tab_session` answers the session a reference read with the window state named.
#[test]
fn tab_session_answers_a_read_references_session() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let saved = tab("/read/a", "a");
    {
        let store = AppStateStore::open(dir.path());
        submit_and_flush(
            &store,
            &one_window(800.0, vec![saved.clone()]),
            vec![vec![0]],
        );
    }
    let conn = raw(dir.path());
    let sessions = stored_sessions(&conn);
    let Some(Some(session)) = sessions.first().and_then(|window| window.first()).copied() else {
        panic!("premise: the folder tab must name a session; the references name {sessions:?}");
    };

    let store = AppStateStore::open(dir.path());
    let before = store.tab_session(saved.id);
    assert!(
        store.window_state().is_some(),
        "premise: the reopened store must read the window state"
    );
    let after = store.tab_session(saved.id);
    assert_eq!(
        (before, after),
        (None, Some(session)),
        "tab_session of the saved tab must answer nothing before the window state is read and \
         the session {session} its reference names after, as (before, after)"
    );
}

/// SX16d. `session_of` mints a tab's session once and answers it again, and `tab_session` reads
/// the session it minted.
#[test]
fn session_of_mints_once_and_tab_session_reads_it() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let tab = TabId::random();
    let first = store.session_of(tab);
    let second = store.session_of(tab);
    assert_eq!(
        (second, store.tab_session(tab)),
        (first, Some(first)),
        "session_of must mint tab {tab}'s session once, {first}, and answer it again, and \
         tab_session must read it, as (second session_of, tab_session); another session means \
         each call minted its own"
    );
}

/// Writes, through a store on `dir`, one window holding a tab on [`REMOTE_DIR`] whose session
/// runs on [`MACHINE`], then a local tab on [`LOCAL_DIR`], and returns (the tab on the machine,
/// its session, the local tab).
fn write_remote_and_local(dir: &Path) -> (TabId, SessionId, TabId) {
    let store = AppStateStore::open(dir);
    let (remote, local) = (TabId::random(), TabId::random());
    let session = SessionId::random();
    store.serve_remote_tab(remote, session, MACHINE);
    store.set_tab(
        remote,
        Tab {
            id: remote,
            ..tab(REMOTE_DIR, "r")
        },
    );
    store.set_tab(
        local,
        Tab {
            id: local,
            ..tab(LOCAL_DIR, "l")
        },
    );
    submit_entries(
        &store,
        vec![entry(
            800.0,
            0,
            vec![TabEntry::Core(remote), TabEntry::Core(local)],
        )],
        vec![vec![0, 1]],
    );
    (remote, session, local)
}

/// The stored reference of tab `id`, panicking when the window state holds none.
fn stored_reference(conn: &Connection, id: TabId) -> TabReference {
    let saved = stored_references(conn).expect("premise: the store must write the window state");
    saved
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .find(|reference| reference.id == id)
        .cloned()
        .unwrap_or_else(|| panic!("premise: the window state must hold a reference to tab {id}"))
}

/// N13: a tab on another machine's session names the machine in its reference and its title, and
/// the store writes neither its session's row nor its directory's project state, while it writes
/// both for the local tab beside it.
#[test]
fn a_tab_on_another_machine_names_it_and_writes_no_row_or_project() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let (remote, session, local) = write_remote_and_local(dir.path());

    let conn = raw(dir.path());
    let reference = stored_reference(&conn, remote);
    let beside = stored_reference(&conn, local);
    assert_eq!(
        (reference.machine.as_deref(), beside.machine.as_deref()),
        (Some(MACHINE), None),
        "the reference of the tab on {MACHINE} must name it, and the local tab's none, as (tab \
         on {MACHINE}, local tab)"
    );
    assert_eq!(
        reference.title,
        format!("{MACHINE}:{REMOTE_DIR}"),
        "the title of the tab on {MACHINE} must be <machine>:<directory>"
    );
    let Some(local_session) = beside.session else {
        panic!("premise: the local folder tab must name a session; its reference is {beside:?}");
    };
    let rows = session_rows(&conn);
    assert_eq!(
        (
            rows.contains_key(&session.to_string()),
            rows.contains_key(&local_session.to_string())
        ),
        (false, true),
        "the store must write the local tab's row, session {local_session}, and not the row of \
         session {session} on {MACHINE}, as (row of {session}, row of {local_session})"
    );
    assert_eq!(
        (
            project_row(&conn, REMOTE_DIR).is_some(),
            project_row(&conn, LOCAL_DIR).is_some()
        ),
        (false, true),
        "the store must write the project state of {LOCAL_DIR} and not of {REMOTE_DIR}, the \
         directory of the tab on {MACHINE}, as ({REMOTE_DIR}, {LOCAL_DIR})"
    );
}

/// N14: a store opened afresh reads the tab on another machine as a tab on its directory under
/// its ID, with no row, answers its session and machine, and writes its reference again with the
/// machine and no row.
#[test]
fn a_reference_on_another_machine_reads_back_with_its_machine_and_no_row() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let (remote, session, _) = write_remote_and_local(dir.path());

    let store = AppStateStore::open(dir.path());
    let read = store
        .window_state()
        .expect("premise: the reopened store must read the window state");
    let directory = read
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .find(|tab| tab.id == remote)
        .map(|tab| tab.directory.clone());
    assert_eq!(
        directory.as_deref(),
        Some(REMOTE_DIR),
        "the state read must hold the tab on {MACHINE} under its ID {remote}, on {REMOTE_DIR}; \
         None means its reference restored no tab"
    );
    assert_eq!(
        (store.tab_session(remote), store.tab_machine(remote)),
        (Some(session), Some(MACHINE.to_owned())),
        "the reopened store must answer the session and the machine the reference of tab \
         {remote} names, as (tab_session, tab_machine)"
    );

    submit_and_flush(&store, &read, vec![vec![0, 1]]);
    let conn = raw(dir.path());
    assert_eq!(
        (
            stored_reference(&conn, remote).machine.as_deref(),
            session_rows(&conn).contains_key(&session.to_string())
        ),
        (Some(MACHINE), false),
        "the write of the state read must name {MACHINE} in the reference of tab {remote} again \
         and write no row of its session {session}, as (machine, row)"
    );
}

/// AS1: `runs_inside` answers true for the session of a folder tab the submitted windows name and
/// no session server serves, and false for a served tab's, an empty tab's, the session of a
/// folder tab no window names, and a session no tab holds.
#[test]
fn runs_inside_names_a_folder_tab_no_server_serves() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(dir.path());
    let (a, b, c, d) = (
        TabId::random(),
        TabId::random(),
        TabId::random(),
        TabId::random(),
    );
    store.set_tab(a, tab("/inside/a", "a"));
    store.set_tab(b, tab("/inside/b", "b"));
    store.set_tab(c, empty_tab());
    store.set_tab(d, tab("/inside/d", "d"));
    let (sa, sc, sd) = (
        store.session_of(a),
        store.session_of(c),
        store.session_of(d),
    );
    let sb = SessionId::random();
    store.serve_tab(b, sb);
    submit_entries(
        &store,
        vec![entry(
            800.0,
            0,
            vec![TabEntry::Core(a), TabEntry::Core(b), TabEntry::Core(c)],
        )],
        vec![vec![0, 1, 2]],
    );

    let rows = [
        (
            "SA, folder tab A's, named and served by no server",
            sa,
            true,
        ),
        (
            "SB, folder tab B's, which a session server serves",
            sb,
            false,
        ),
        ("SC, empty tab C's", sc, false),
        (
            "SD, folder tab D's, which no submitted window names",
            sd,
            false,
        ),
        ("a fresh ID no tab holds", SessionId::random(), false),
    ];
    for (row, session, expected) in rows {
        assert_eq!(
            store.runs_inside(session),
            expected,
            "runs_inside of {row}, {session}, must answer {expected}; the opposite answer means \
             it reads the tabs' sessions without that row's distinction"
        );
    }
}

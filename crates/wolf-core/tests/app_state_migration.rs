//! Headless test of the migration of a version-1 `window_state`, which holds each tab whole, to
//! tab references, against `specs/application-state.md` §2 ("Window state") over a real SQLite
//! file in a tempdir. No mocks and no Neovim.
//!
//! The database is seeded with raw SQL in the shape the build before references leaves it:
//! `schema` rows for `window_state` and `project_state` at version 1, both tables with that
//! build's columns, and no `session_state`. The column lists are retyped from that build's
//! `app_state_store.rs`, so a change to today's columns cannot change the seed. Each tab with a
//! directory must become a `session_state` row under a new session and its entry a reference to
//! it, an empty tab a reference to no session that keeps its sidebar, and the project state is
//! left as it was.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};
use wolf_core::app_state::{
    tab_title, Cursor, Frame, Layout, Node, Pane, PaneOrientation, PaneRef, SavedWindowState,
    Sidebar, SidebarMode, Tab, TabContent, Window, WindowState, EMPTY_TAB_TITLE,
};
use wolf_core::{AppStateStore, SessionId, TabId, WindowId};

/// The shared database's file name, from §1.
const DB_NAME: &str = "wolf.sqlite";

/// The seeded `project_state` row's directory, which two seeded tabs share.
const DIR_A: &str = "/migrate/a";

/// The other seeded directory.
const DIR_B: &str = "/migrate/b";

/// The seeded `project_state` row's `state`, in the form the build before references writes.
const SEEDED_PROJECT: &str = r#"{"frame":{"x":5.0,"y":6.0,"width":640.0,"height":480.0},"tab":{"root":{"type":"pane","kind":"edit","path":"/migrate/a/seeded.md"},"zoomed":null,"sidebar":{"visible":true}}}"#;

/// The seeded `project_state` row's `last_used`.
const SEEDED_LAST_USED: i64 = 7;

/// A raw connection to `dir/wolf.sqlite`, outside the store.
fn raw(dir: &Path) -> Connection {
    Connection::open(dir.join(DB_NAME)).expect("failed to open wolf.sqlite with a raw connection")
}

/// The home directory a reference's title is abbreviated by: `$HOME` canonicalized, as
/// `dirs::home_dir` reads it first.
fn home() -> Option<PathBuf> {
    dirs::home_dir().map(|home| std::fs::canonicalize(&home).unwrap_or(home))
}

fn tab_id(text: &str) -> TabId {
    TabId::parse(text).expect("a fixture tab ID is a UUID")
}

fn window_id(text: &str) -> WindowId {
    WindowId::parse(text).expect("a fixture window ID is a UUID")
}

/// A sidebar unlike [`Sidebar::default`], told apart by `query`.
fn sidebar(query: &str) -> Sidebar {
    Sidebar {
        visible: true,
        mode: Some(SidebarMode::Search),
        query: Some(query.to_owned()),
        case_sensitive: Some(true),
        use_regex: Some(false),
        all_files: Some(true),
    }
}

/// A tab in `directory` whose lone edit pane is `marker.md`.
fn folder_tab(id: &str, directory: &str, marker: &str) -> Tab {
    Tab {
        id: tab_id(id),
        directory: directory.to_owned(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: format!("{directory}/{marker}.md"),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: wolf_core::PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    }
}

/// The window state the database is seeded with: W0 holding T0, a two-pane folder tab with a
/// focus and a sidebar of its own, and T1, an empty tab with a sidebar of its own; W1 holding T2
/// in [`DIR_B`] and T3 in [`DIR_A`], as T0 is.
fn old_state() -> WindowState {
    let t0 = Tab {
        id: tab_id("0d6b1f0e-6a43-4f8e-9a51-0b1e2c3d4e50"),
        directory: DIR_A.to_owned(),
        content: TabContent {
            root: Some(Node::Layout(Layout {
                orientation: PaneOrientation::Vertical,
                weights: vec![0.625, 0.375],
                children: vec![
                    Node::Pane(Pane::Edit {
                        path: format!("{DIR_A}/one.md"),
                        cursor: Some(Cursor { line: 4, col: 2 }),
                        top_line: Some(1),
                        in_place: false,
                        theme: wolf_core::PreviewTheme::Traditional,
                    }),
                    Node::Pane(Pane::Preview {
                        path: format!("{DIR_A}/one.md"),
                        scroll: Some(0.5),
                        theme: wolf_core::PreviewTheme::Traditional,
                    }),
                ],
            })),
            focused: Some(PaneRef::Pane(1)),
            sidebar: sidebar("t0"),
            ..TabContent::default()
        },
    };
    let t1 = Tab {
        id: tab_id("1d6b1f0e-6a43-4f8e-9a51-0b1e2c3d4e51"),
        directory: String::new(),
        content: TabContent {
            sidebar: sidebar("t1"),
            ..TabContent::default()
        },
    };
    WindowState {
        windows: vec![
            Window {
                id: window_id("a0a0a0a0-6a43-4f8e-9a51-0b1e2c3d4e50"),
                frame: Frame {
                    x: Some(10.0),
                    y: Some(20.0),
                    width: 800.0,
                    height: 600.0,
                },
                active_tab: 1,
                minimized: false,
                tabs: vec![t0, t1],
            },
            Window {
                id: window_id("a1a1a1a1-6a43-4f8e-9a51-0b1e2c3d4e51"),
                frame: Frame {
                    x: None,
                    y: None,
                    width: 1024.0,
                    height: 768.0,
                },
                active_tab: 0,
                minimized: true,
                tabs: vec![
                    folder_tab("2d6b1f0e-6a43-4f8e-9a51-0b1e2c3d4e52", DIR_B, "two"),
                    folder_tab("3d6b1f0e-6a43-4f8e-9a51-0b1e2c3d4e53", DIR_A, "three"),
                ],
            },
        ],
    }
}

/// Seeds `dir/wolf.sqlite` as the build before references leaves it, holding `old` as its
/// window state and one project state for [`DIR_A`].
fn seed(dir: &Path, old: &WindowState) {
    let conn = raw(dir);
    conn.execute_batch(
        "CREATE TABLE schema (name TEXT PRIMARY KEY, version INTEGER NOT NULL);
         INSERT INTO schema (name, version) VALUES ('window_state', 1), ('project_state', 1);
         CREATE TABLE window_state (id INTEGER PRIMARY KEY CHECK (id = 1), state TEXT NOT NULL);
         CREATE TABLE project_state (
             directory TEXT PRIMARY KEY, last_used INTEGER NOT NULL, state TEXT NOT NULL
         );",
    )
    .expect("failed to seed the version-1 tables");
    let json = serde_json::to_string(old).expect("failed to serialize the seeded window state");
    conn.execute(
        "INSERT INTO window_state (id, state) VALUES (1, ?1)",
        [json],
    )
    .expect("failed to seed the window state");
    conn.execute(
        "INSERT INTO project_state (directory, last_used, state) VALUES (?1, ?2, ?3)",
        rusqlite::params![DIR_A, SEEDED_LAST_USED, SEEDED_PROJECT],
    )
    .expect("failed to seed the project state");
}

/// The version `schema` records for `table`, or `None` when it has no row.
fn schema_version(conn: &Connection, table: &str) -> Option<i64> {
    conn.query_row(
        "SELECT version FROM schema WHERE name = ?1",
        [table],
        |row| row.get(0),
    )
    .optional()
    .expect("failed to read the schema table")
}

/// The stored window state's references, parsed.
fn references(conn: &Connection) -> SavedWindowState {
    let text: String = conn
        .query_row("SELECT state FROM window_state WHERE id = 1", [], |row| {
            row.get(0)
        })
        .expect("the window_state row must survive the migration");
    serde_json::from_str(&text).unwrap_or_else(|err| {
        panic!("the migrated window state must parse as references: {err}\n{text}")
    })
}

/// Every `session_state` row, as `session -> (directory, state)`.
fn session_rows(conn: &Connection) -> HashMap<String, (String, String)> {
    let mut stmt = conn
        .prepare("SELECT session, directory, state FROM session_state")
        .expect("the migration must leave a session_state table");
    stmt.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .expect("failed to query session_state")
        .collect::<rusqlite::Result<_>>()
        .expect("failed to read a session_state row")
}

/// The session each reference names, in window and tab order.
fn named_sessions(saved: &SavedWindowState) -> Vec<Option<SessionId>> {
    saved
        .windows
        .iter()
        .flat_map(|window| window.tabs.iter().map(|reference| reference.session))
        .collect()
}

/// X1: a version-1 window state migrates in place when a store opens it: the same windows and
/// tabs read back, each folder tab's saved tab becomes a row under a session of its own, its
/// entry a reference to it, an empty tab a reference to none with its sidebar, and the project
/// state is untouched. A second open migrates nothing again.
#[test]
fn a_version_1_window_state_migrates_to_references_and_rows() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let old = old_state();
    seed(dir.path(), &old);

    let store = AppStateStore::open(dir.path());
    assert_eq!(
        store.window_state(),
        Some(old.clone()),
        "the store must read back the seeded windows and tabs after migrating them. None means \
         the migration failed and the open with it, or a newer table was found; a tab missing or \
         another tab's layout in its place means a saved tab was not written under its own \
         session"
    );

    let conn = raw(dir.path());
    let version = schema_version(&conn, "window_state");
    assert!(
        version.is_some_and(|v| v > 1),
        "window_state must be recorded above version 1 once migrated; it reads {version:?}"
    );
    assert!(
        schema_version(&conn, "session_state").is_some(),
        "schema must register session_state, which the migration writes"
    );

    let saved = references(&conn);
    let home = home();
    let tabs: Vec<&Tab> = old.windows.iter().flat_map(|window| &window.tabs).collect();
    let refs: Vec<_> = saved
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .collect();
    assert_eq!(
        refs.len(),
        tabs.len(),
        "the migration must leave one reference per seeded tab; it left {refs:?}"
    );
    for (tab, reference) in tabs.iter().zip(&refs) {
        let empty = tab.directory.is_empty();
        assert_eq!(
            (
                reference.id,
                reference.machine.as_deref(),
                reference.directory.as_str()
            ),
            (tab.id, None, tab.directory.as_str()),
            "a reference must keep its tab's ID and directory and name this machine (None), as \
             (id, machine, directory)"
        );
        assert_eq!(
            reference.title,
            tab_title(&tab.directory, home.as_deref()),
            "the reference of tab {} must carry tab_title's title for {:?}",
            tab.id,
            tab.directory
        );
        assert_eq!(
            (reference.session.is_some(), reference.sidebar.clone()),
            (!empty, empty.then(|| tab.content.sidebar.clone())),
            "tab {} ({:?}) must name a session exactly when it has a directory, and carry a \
             sidebar, its own, exactly when it is empty, as (names a session, sidebar)",
            tab.id,
            tab.directory
        );
        if empty {
            assert_eq!(
                reference.title, EMPTY_TAB_TITLE,
                "an empty tab's reference must be titled Wolf"
            );
        }
    }

    let sessions: Vec<SessionId> = named_sessions(&saved).into_iter().flatten().collect();
    let distinct: HashSet<SessionId> = sessions.iter().copied().collect();
    assert_eq!(
        distinct.len(),
        3,
        "the three folder tabs, two of them in {DIR_A}, must each take a session of its own; the \
         references name {sessions:?}"
    );
    let rows = session_rows(&conn);
    let mut row_keys: Vec<&String> = rows.keys().collect();
    row_keys.sort();
    let mut expected_keys: Vec<String> = sessions.iter().map(ToString::to_string).collect();
    expected_keys.sort();
    assert_eq!(
        row_keys,
        expected_keys.iter().collect::<Vec<_>>(),
        "session_state must hold exactly the rows of the sessions the references name"
    );
    for (tab, reference) in tabs.iter().zip(&refs) {
        let Some(session) = reference.session else {
            continue;
        };
        let (directory, state) = &rows[&session.to_string()];
        let row_tab: Tab = serde_json::from_str(state)
            .unwrap_or_else(|err| panic!("session {session}'s row must parse: {err}\n{state}"));
        assert_eq!(
            (directory.as_str(), &row_tab),
            (tab.directory.as_str(), *tab),
            "session {session}'s row must hold the seeded tab {} and its directory, as \
             (directory, tab)",
            tab.id
        );
    }

    let project: Option<(String, i64)> = conn
        .query_row(
            "SELECT state, last_used FROM project_state WHERE directory = ?1",
            [DIR_A],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .expect("failed to read the project_state table");
    assert_eq!(
        project,
        Some((SEEDED_PROJECT.to_owned(), SEEDED_LAST_USED)),
        "the migration must leave {DIR_A}'s project state byte for byte, last_used included, as \
         (state, last_used)"
    );
    drop(store);

    let again = AppStateStore::open(dir.path());
    assert_eq!(
        again.window_state(),
        Some(old),
        "a second open must read the same windows and tabs"
    );
    assert_eq!(
        (
            named_sessions(&references(&conn)),
            session_rows(&conn).len()
        ),
        (named_sessions(&saved), 3),
        "a second open must migrate nothing again: the references name the same sessions and \
         session_state still holds three rows, as (sessions, rows)"
    );
}

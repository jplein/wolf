//! Headless tests of `wolf_core::session::SessionStore`, the `session_state` table a session
//! server writes, over real SQLite files in tempdirs. No mocks and no Neovim.
//!
//! They pin `specs/sessions.md` § "Saved state" and `specs/application-state.md` §4:
//!
//! - A server's write holds its row and its directory's project state, which keeps the frame
//!   the project state held and has none when it held none.
//! - That write enforces `PROJECT_STATE_LIMIT` as a front-end's does.
//! - `sessions` lists every row's session and directory, most recently written first.
//!
//! Project states are read through `AppStateStore::project_state`, Open Folder's reader, and
//! `project_state` is seeded with raw SQL.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use wolf_core::app_state::{Frame, Node, Pane, ProjectState, Tab, TabContent, Window, WindowEntry};
use wolf_core::session::SessionStore;
use wolf_core::{AppStateStore, PreviewTheme, SessionId, TabId, WindowId, PROJECT_STATE_LIMIT};

/// The shared database's file name, from §1.
const DB_NAME: &str = "wolf.sqlite";

/// How long a test waits for an application-state store's writer.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// The frame of the window that seeds a project state for a server's write to keep.
const FRAME: Frame = Frame {
    x: Some(30.0),
    y: Some(40.0),
    width: 1100.0,
    height: 700.0,
};

/// A tab in `directory` whose lone edit pane is `marker.md`, so tabs differ by marker.
fn tab(directory: &str, marker: &str) -> Tab {
    Tab {
        id: TabId::random(),
        directory: directory.to_owned(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: format!("{directory}/{marker}.md"),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    }
}

/// A raw connection to `dir/wolf.sqlite`, outside the stores.
fn raw(dir: &Path) -> Connection {
    Connection::open(dir.join(DB_NAME)).expect("failed to open wolf.sqlite with a raw connection")
}

/// Every directory `project_state` holds.
fn directories(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT directory FROM project_state ORDER BY directory")
        .expect("wolf.sqlite must have a project_state table");
    stmt.query_map([], |row| row.get(0))
        .expect("failed to query project_state")
        .collect::<rusqlite::Result<_>>()
        .expect("failed to read a project_state row")
}

/// X6: a server's write holds its directory's project state: with no frame when the directory
/// had no project state, and with the frame the project state held when it had one.
#[test]
fn a_server_writes_its_project_state_and_keeps_its_frame() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let sessions = SessionStore::open(dir.path());
    let fresh = tab("/proj/new", "server");
    assert!(
        sessions.write(SessionId::random(), "/proj/new", &fresh),
        "the server's write must commit"
    );
    assert_eq!(
        AppStateStore::open(dir.path()).project_state("/proj/new"),
        Some(ProjectState {
            frame: None,
            tab: fresh.content,
        }),
        "a server's write in a directory with no project state must write one holding its tab \
         and no frame; None means the write holds the row alone"
    );

    let framed = "/proj/framed";
    let store = AppStateStore::open(dir.path());
    store.submit(
        vec![WindowEntry::from(Window {
            id: WindowId::random(),
            frame: FRAME,
            active_tab: 0,
            minimized: false,
            tabs: vec![tab(framed, "front-end")],
        })],
        vec![vec![0]],
    );
    assert!(
        store.flush(FLUSH_TIMEOUT),
        "flush must return true within {FLUSH_TIMEOUT:?}: the writer never attempted the write"
    );
    let server_tab = tab(framed, "server");
    assert!(
        sessions.write(SessionId::random(), framed, &server_tab),
        "the server's write must commit"
    );
    assert_eq!(
        store.project_state(framed),
        Some(ProjectState {
            frame: Some(FRAME),
            tab: server_tab.content,
        }),
        "a server's write must replace {framed}'s tab with its own and keep the frame the \
         front-end wrote; no frame means the server dropped it, and the front-end's tab means \
         the server wrote no project state"
    );
}

/// X7: a server's write prunes `project_state` to `PROJECT_STATE_LIMIT`, least recently used
/// first, as a front-end's does.
#[test]
fn a_server_s_write_enforces_the_project_state_limit() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let sessions = SessionStore::open(dir.path());
    let mut conn = raw(dir.path());
    let seed = conn.transaction().expect("failed to begin the seed");
    for i in 0..PROJECT_STATE_LIMIT {
        let directory = format!("/lru/{i:03}");
        let state = serde_json::to_string(&ProjectState {
            frame: Some(FRAME),
            tab: tab(&directory, "seeded").content,
        })
        .expect("failed to serialize a seeded project state");
        seed.execute(
            "INSERT INTO project_state (directory, last_used, state) VALUES (?1, ?2, ?3)",
            rusqlite::params![directory, i as i64 + 1, state],
        )
        .expect("failed to seed a project_state row");
    }
    seed.commit().expect("failed to commit the seed");

    assert!(
        sessions.write(SessionId::random(), "/lru/new", &tab("/lru/new", "server")),
        "the server's write must commit"
    );
    let held = directories(&conn);
    assert_eq!(
        (
            held.len(),
            held.iter().any(|d| d == "/lru/new"),
            held.iter().any(|d| d == "/lru/000")
        ),
        (PROJECT_STATE_LIMIT, true, false),
        "a server's write over {PROJECT_STATE_LIMIT} seeded rows must add its own and evict the \
         least recently used, /lru/000, as (rows, /lru/new held, /lru/000 held); {} rows means \
         it does not prune",
        held.len()
    );
}

/// X8: `sessions` lists every row's session and directory, the most recently written first.
#[test]
fn sessions_lists_every_row_most_recently_written_first() {
    let dir = tempfile::tempdir().expect("failed to create the state tempdir");
    let sessions = SessionStore::open(dir.path());
    let (s1, s2) = (SessionId::random(), SessionId::random());
    for (session, directory) in [(s1, "/a"), (s2, "/b"), (s1, "/a")] {
        assert!(
            sessions.write(session, directory, &tab(directory, "row")),
            "premise: the write of {directory}'s row must commit"
        );
    }
    assert_eq!(
        sessions.sessions(),
        vec![(s1, "/a".to_owned()), (s2, "/b".to_owned())],
        "S1 {s1}, written last, must list before S2 {s2}, each once with its directory; S2 first \
         means the order is least recently written first"
    );
}

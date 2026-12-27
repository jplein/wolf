//! Headless tests of `wolf.sqlite` written by several processes at once, against
//! `specs/application-state.md` § "Versioning and recovery": every write waits out another
//! process's write rather than failing, and a connection left on a file another process's heal
//! deleted writes to the replacement and deletes nothing.
//!
//! A second process cannot be had in this one, so each visible test re-executes this binary on
//! an `#[ignore]`d payload in a child process, as `crates/wolf-ffi/tests/no_nvim.rs` does. The
//! parent hands a payload its state dir, session and directory, and for a writer its barrier
//! files, in the `STATE_PROCESSES_*` variables, then judges the child's exit status and libtest's
//! summary. A payload run with none of them set, as by a run of ignored tests, returns at once.
//!
//! The children write through `SessionStore::write`, the call a session server's writer thread
//! makes, rather than running servers, because a server writes too seldom to contend;
//! `session_server.rs` runs real servers on one state dir.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use wolf_core::app_state::{Node, Pane, Tab, TabContent};
use wolf_core::session::SessionStore;
use wolf_core::{PreviewTheme, SessionId, TabId};

/// The shared database's file name, from §1.
const DB_NAME: &str = "wolf.sqlite";

/// What libtest prints for a run of one test that passed.
const ONE_PASSED: &str = "test result: ok. 1 passed;";

/// The variable naming a payload's state dir.
const STATE_ENV: &str = "STATE_PROCESSES_DIR";

/// The variable naming a payload's session.
const SESSION_ENV: &str = "STATE_PROCESSES_SESSION";

/// The variable naming a payload's session's directory.
const DIRECTORY_ENV: &str = "STATE_PROCESSES_DIRECTORY";

/// The variable naming the file a writer creates once its store is open.
const READY_ENV: &str = "STATE_PROCESSES_READY";

/// The variable naming the file whose creation starts every writer's writes.
const GO_ENV: &str = "STATE_PROCESSES_GO";

/// The payload [`two_processes_write_one_database`] runs in each child.
const WRITER: &str = "writer_payload";

/// The payload [`a_heal_in_another_process_is_followed_and_kept`] runs in its child.
const HEALER: &str = "healer_payload";

/// How many writes each writer makes, enough that the two contend for the write lock.
const WRITES_PER_PROCESS: usize = 300;

/// How long the parent waits for its children, and a writer for the go file.
const CHILD_BOUND: Duration = Duration::from_secs(120);

/// How often a waiting process looks again.
const POLL: Duration = Duration::from_millis(5);

/// How many bytes that are not a database the parent writes at `wolf.sqlite`, as `tests/db.rs` does.
const GARBAGE_LEN: usize = 4096;

/// The first bytes of every SQLite database file.
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// The tab a writer writes at step `i`, its lone edit pane `<directory>/<i>.md`, its ID fixed by
/// `session` so the parent can rebuild it.
fn step_tab(session: SessionId, directory: &str, i: usize) -> Tab {
    Tab {
        id: TabId::parse(&session.to_string()).expect("a session ID is a well-formed UUID"),
        directory: directory.to_owned(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: format!("{directory}/{i}.md"),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    }
}

/// The payload's variable `name`, `None` when unset.
fn var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Polls until `path` exists, panicking with `what` after [`CHILD_BOUND`].
fn wait_for_file(path: &Path, what: &str) {
    let deadline = Instant::now() + CHILD_BOUND;
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "{what} did not appear within {CHILD_BOUND:?} at {}",
            path.display()
        );
        std::thread::sleep(POLL);
    }
}

/// Opens the store, signals ready, waits for go, then writes [`WRITES_PER_PROCESS`] tabs.
#[test]
#[ignore = "re-executed by two_processes_write_one_database in a child process"]
fn writer_payload() {
    let (Some(dir), Some(session), Some(directory), Some(ready), Some(go)) = (
        var(STATE_ENV),
        var(SESSION_ENV),
        var(DIRECTORY_ENV),
        var(READY_ENV),
        var(GO_ENV),
    ) else {
        return;
    };
    let session = SessionId::parse(&session).expect("the parent passes a session ID");
    let store = SessionStore::open(Path::new(&dir));
    fs::write(&ready, b"").expect("failed to create the ready file");
    wait_for_file(Path::new(&go), "the parent's go file");
    for i in 0..WRITES_PER_PROCESS {
        assert!(
            store.write(session, &directory, &step_tab(session, &directory, i)),
            "write {i} of {WRITES_PER_PROCESS} of session {session} returned false: it did not \
             commit while another process wrote the same database"
        );
    }
}

/// Opens the store on a `wolf.sqlite` that is not a database, which heals it, and writes a row.
#[test]
#[ignore = "re-executed by a_heal_in_another_process_is_followed_and_kept in a child process"]
fn healer_payload() {
    let (Some(dir), Some(session), Some(directory)) =
        (var(STATE_ENV), var(SESSION_ENV), var(DIRECTORY_ENV))
    else {
        return;
    };
    let session = SessionId::parse(&session).expect("the parent passes a session ID");
    let store = SessionStore::open(Path::new(&dir));
    assert!(
        store.write(session, &directory, &step_tab(session, &directory, 0)),
        "the healing process's write of session {session} returned false"
    );
}

/// A child running `payload`, its output going to files under `out`.
struct Payload {
    child: Child,
    stdout: PathBuf,
    stderr: PathBuf,
}

impl Payload {
    /// Re-executes this binary on `payload` with `vars` set, its stdout and stderr to files named
    /// for `name` under `out`.
    fn spawn(payload: &str, name: &str, out: &Path, vars: &[(&str, String)]) -> Payload {
        let exe = std::env::current_exe().expect("failed to resolve this test binary's path");
        let stdout = out.join(format!("{name}.stdout"));
        let stderr = out.join(format!("{name}.stderr"));
        let file = |path: &Path| {
            fs::File::create(path)
                .unwrap_or_else(|e| panic!("failed to create {}: {e}", path.display()))
        };
        let mut cmd = Command::new(exe);
        cmd.args([
            payload,
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .stdin(Stdio::null())
        .stdout(file(&stdout))
        .stderr(file(&stderr));
        for (name, value) in vars {
            cmd.env(name, value);
        }
        let child = cmd
            .spawn()
            .unwrap_or_else(|e| panic!("failed to re-execute the test binary for {payload}: {e}"));
        Payload {
            child,
            stdout,
            stderr,
        }
    }

    /// Whether the child has exited.
    fn exited(&mut self) -> bool {
        self.child
            .try_wait()
            .expect("try_wait on a payload failed")
            .is_some()
    }

    /// Waits until `deadline` for the child to exit, killing it past that. Returns its status,
    /// `None` when it had to be killed, and its stdout and stderr.
    fn finish(mut self, deadline: Instant) -> (Option<ExitStatus>, String, String) {
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("try_wait on a payload failed") {
                break Some(status);
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                break None;
            }
            std::thread::sleep(POLL);
        };
        let read = |path: &Path| fs::read_to_string(path).unwrap_or_default();
        (status, read(&self.stdout), read(&self.stderr))
    }
}

/// Asserts that a payload exited 0 having passed its one test.
fn assert_passed(name: &str, (status, stdout, stderr): &(Option<ExitStatus>, String, String)) {
    assert!(
        status.is_some_and(|s| s.success()) && stdout.contains(ONE_PASSED),
        "{name} must exit 0 having passed its payload (status {status:?}, None is killed at the \
         {CHILD_BOUND:?} bound; one passed: {}). A failure naming a write that returned false \
         means the process lost a write to the other's lock; a success with no passed test means \
         the payload no longer names an ignored test here.\n--- stdout ---\n{stdout}\n--- \
         stderr ---\n{stderr}",
        stdout.contains(ONE_PASSED)
    );
}

/// The inode `path` names, or `None` when nothing is there.
fn ino(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|meta| meta.ino())
}

/// The `(directory, state)` of `session`'s row, read through a raw connection.
fn raw_row(conn: &Connection, session: SessionId) -> Option<(String, String)> {
    conn.query_row(
        "SELECT directory, state FROM session_state WHERE session = ?1",
        [session.to_string()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .expect("failed to read the session_state table")
}

/// Y1: two processes each write their session's row [`WRITES_PER_PROCESS`] times into one
/// database at once, and every write commits.
#[test]
fn two_processes_write_one_database() {
    let base = tempfile::tempdir().expect("failed to create the tempdir");
    let base = fs::canonicalize(base.path()).expect("failed to canonicalize the tempdir");
    let state = base.join("state");
    let go = base.join("go");
    let writers: Vec<(SessionId, String)> = ["one", "two"]
        .into_iter()
        .map(|name| (SessionId::random(), format!("/processes/{name}")))
        .collect();

    let started = Instant::now();
    let mut children: Vec<(PathBuf, Payload)> = writers
        .iter()
        .enumerate()
        .map(|(i, (session, directory))| {
            let ready = base.join(format!("ready-{i}"));
            let vars = [
                (STATE_ENV, state.display().to_string()),
                (SESSION_ENV, session.to_string()),
                (DIRECTORY_ENV, directory.clone()),
                (READY_ENV, ready.display().to_string()),
                (GO_ENV, go.display().to_string()),
            ];
            let child = Payload::spawn(WRITER, &format!("writer-{i}"), &base, &vars);
            (ready, child)
        })
        .collect();
    let ready_by = Instant::now() + CHILD_BOUND;
    while !children.iter().all(|(ready, _)| ready.exists())
        && !children.iter_mut().any(|(_, child)| child.exited())
        && Instant::now() < ready_by
    {
        std::thread::sleep(POLL);
    }
    // Go even when a writer died or never got ready, so the summaries below show its output.
    fs::write(&go, b"").expect("failed to create the go file");
    let deadline = Instant::now() + CHILD_BOUND;
    let results: Vec<_> = children
        .into_iter()
        .map(|(_, child)| child.finish(deadline))
        .collect();
    let elapsed = started.elapsed();
    let _ = writeln!(
        std::io::stderr(),
        "two writers of {WRITES_PER_PROCESS} writes each took {elapsed:?}"
    );

    for (i, result) in results.iter().enumerate() {
        assert_passed(&format!("writer {i}"), result);
    }
    let store = SessionStore::open(&state);
    for (session, directory) in &writers {
        let last = step_tab(*session, directory, WRITES_PER_PROCESS - 1);
        let read = store.read(*session);
        assert_eq!(
            read.as_ref().map(|saved| (&saved.directory, &saved.tab)),
            Some((directory, &last)),
            "session {session}'s row must hold its directory and its last tab, {}/{}.md; None \
             means its writes were lost",
            directory,
            WRITES_PER_PROCESS - 1
        );
    }
}

/// Y2: a connection left on a `wolf.sqlite` that another process's heal deleted and replaced
/// writes its next row to the replacement, and deletes neither the replacement nor the healing
/// process's row.
///
/// The parent deletes the database files itself, as a heal does, and writes a file that is not a
/// database in their place, so the child's open meets `SQLITE_NOTADB` and heals. The parent's
/// store keeps the deleted file open, so the replacement cannot reuse its inode number.
///
/// Premise, as `tests/db.rs`'s `a_store_left_on_an_unlinked_file_writes_to_the_replacement`
/// states it for one process: in WAL mode a connection keeps writing to an unlinked database and
/// reports no error, so only the path check stops it.
#[test]
fn a_heal_in_another_process_is_followed_and_kept() {
    let base = tempfile::tempdir().expect("failed to create the tempdir");
    let base = fs::canonicalize(base.path()).expect("failed to canonicalize the tempdir");
    let state = base.join("state");
    let db = state.join(DB_NAME);
    let (left_session, child_session) = (SessionId::random(), SessionId::random());
    let (left_dir, child_dir) = ("/heal/left", "/heal/child");

    let left = SessionStore::open(&state);
    assert!(
        left.write(left_session, left_dir, &step_tab(left_session, left_dir, 1)),
        "premise: the left store's first write must commit"
    );
    let first = ino(&db).expect("premise: the left store must have created wolf.sqlite");
    for suffix in ["", "-wal", "-shm"] {
        let path = PathBuf::from(format!("{}{suffix}", db.display()));
        if path.exists() {
            fs::remove_file(&path).expect("failed to remove a database file");
        }
    }
    fs::write(&db, vec![b'Z'; GARBAGE_LEN]).expect("failed to write garbage at wolf.sqlite");

    let vars = [
        (STATE_ENV, state.display().to_string()),
        (SESSION_ENV, child_session.to_string()),
        (DIRECTORY_ENV, child_dir.to_owned()),
    ];
    let healed =
        Payload::spawn(HEALER, "healer", &base, &vars).finish(Instant::now() + CHILD_BOUND);
    assert_passed("the healing process", &healed);
    let replacement = ino(&db);
    let header = fs::read(&db).map(|bytes| bytes.starts_with(SQLITE_HEADER));
    assert!(
        replacement.is_some_and(|ino| ino != first) && header.as_ref().is_ok_and(|ok| *ok),
        "premise: the child's heal must leave a SQLite database at wolf.sqlite with a new inode; \
         the path names {replacement:?} where {first} is the left store's file, and it starts \
         with the SQLite header: {header:?}"
    );

    let second = step_tab(left_session, left_dir, 2);
    assert!(
        left.write(left_session, left_dir, &second),
        "the left store's write after the other process's heal must commit"
    );
    let conn = Connection::open(&db).expect("failed to open wolf.sqlite with a raw connection");
    let row = raw_row(&conn, left_session);
    let tab = row
        .as_ref()
        .map(|(_, state)| serde_json::from_str::<Tab>(state).expect("the row's tab parses"));
    assert_eq!(
        tab.as_ref(),
        Some(&second),
        "the left store's write must land in the replacement the path names, as its second tab; \
         None means it went to the deleted file it had open"
    );
    assert!(
        raw_row(&conn, child_session).is_some(),
        "the healing process's row of session {child_session} must survive the left store's \
         write; its absence means the left store deleted or replaced the healed file"
    );
    assert_eq!(
        ino(&db),
        replacement,
        "the path must still name the healed file, {replacement:?}; another inode means the left \
         store replaced it"
    );
    drop(left);
}

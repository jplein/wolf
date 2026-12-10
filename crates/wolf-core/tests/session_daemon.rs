//! Real-Neovim tests of a detached `wolf internal-server` against `specs/sessions.md`, "The
//! server process": a daemon outlives its starter and a signal to the starter's process group, and
//! `registry::start_server` returns once the daemon listens, whose end removes its socket and its
//! log.
//!
//! The binary is its own because the daemons take `WOLF_STATE_DIR`, `WOLF_NVIM_BIN` and
//! `WOLF_INIT_LUA` from the process environment, which [`daemon_env`] sets once, before any case
//! starts one. A daemon is no child of the test, so each case holds an [`EndsDaemons`], which on
//! drop, a panic's included, force-ends every session of its directory and, when its case panics,
//! every session the case learned the ID of once it listens, so none outlives the run, not even one
//! still starting.
//!
//! ## Premises about the components
//!
//! - A signal sent to a process group reaches every process still in it, and a process that has
//!   called `setsid` is in a group of its own.

mod common;

use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Once;
use std::time::{Duration, Instant};

use common::{
    enter_server_base, server_cwd, server_init_lua, wolf_bin, FLUSH_TIMEOUT, POLL_INTERVAL,
    SERVER_START_WAIT,
};
use wolf_core::session::{end_session, identify, registry};
use wolf_core::SessionId;

/// The daemons' state dir, relative to the base [`daemon_env`] enters.
const STATE: &str = "s";

/// How long V9 waits after the signals before it identifies the daemon, so a daemon they reached
/// has died.
const SIGNAL_SETTLE: Duration = Duration::from_millis(500);

/// The starter V9 runs: the detaching `wolf internal-server` with its stdout and stderr in files
/// of the case, then a `sleep` in the shell's place, so the process group outlives the starter.
const STARTER_SCRIPT: &str =
    "\"$0\" internal-server --dir \"$1\" > \"$2/id\" 2> \"$2/err\"; exec sleep 60";

/// Enters the base and points `WOLF_STATE_DIR` at [`STATE`], `WOLF_NVIM_BIN` at the pinned
/// Neovim and `WOLF_INIT_LUA` at the harness's `init.lua`, once, before any helper can set the
/// hermetic state dir.
fn daemon_env() {
    static ENV: Once = Once::new();
    ENV.call_once(|| {
        enter_server_base();
        std::env::set_var("WOLF_STATE_DIR", STATE);
        std::env::set_var("WOLF_INIT_LUA", server_init_lua());
    });
}

/// Force-ends, on drop, every session under [`STATE`] whose directory is `dir`. When its case
/// panics, it first waits up to [`SERVER_START_WAIT`] for each of `sessions` to accept a connect,
/// and force-ends each that does, since a daemon still starting is in no listing.
struct EndsDaemons {
    dir: PathBuf,
    sessions: Vec<SessionId>,
}

impl EndsDaemons {
    /// A guard over the sessions of `dir`, which knows no ID yet.
    fn new(dir: PathBuf) -> EndsDaemons {
        EndsDaemons {
            dir,
            sessions: Vec::new(),
        }
    }
}

impl Drop for EndsDaemons {
    fn drop(&mut self) {
        let state = Path::new(STATE);
        if std::thread::panicking() {
            let deadline = Instant::now() + SERVER_START_WAIT;
            for &session in &self.sessions {
                loop {
                    if let Ok(stream) = registry::connect(state, session) {
                        let _ = end_session(stream, true);
                        break;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(POLL_INTERVAL);
                }
            }
        }
        for found in registry::list(state) {
            if Path::new(&found.hello.dir) != self.dir.as_path() {
                continue;
            }
            if let Ok(stream) = registry::connect(state, found.hello.session) {
                let _ = end_session(stream, true);
            }
        }
    }
}

/// Polls until `path` is gone, failing with `desc` after [`FLUSH_TIMEOUT`].
fn wait_gone(path: &Path, desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while std::fs::symlink_metadata(path).is_ok() {
        assert!(
            Instant::now() < deadline,
            "{} still exists {FLUSH_TIMEOUT:?} after the forced end: {desc}",
            path.display()
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Force-ends `session` and asserts it answered ended.
fn force_end(session: SessionId) {
    let stream = registry::connect(Path::new(STATE), session)
        .unwrap_or_else(|e| panic!("registry::connect to session {session} failed: {e:?}"));
    let reply = end_session(stream, true)
        .unwrap_or_else(|e| panic!("a forced end of session {session} failed: {e:?}"));
    assert!(
        reply.ended,
        "a forced end must end session {session}; it answered {reply:?}"
    );
}

/// V9. A daemon goes on serving after its starter exits and its starter's process group is sent
/// SIGHUP, SIGTERM and SIGKILL.
#[test]
fn a_daemon_outlives_its_starter_and_a_signal_to_its_process_group() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let case = server_cwd();

    let mut shell = Command::new("/bin/sh")
        .arg("-c")
        .arg(STARTER_SCRIPT)
        .arg(wolf_bin())
        .arg(&dir)
        .arg(&case)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("failed to spawn the starter's shell");
    let id_file = case.join("id");
    let deadline = Instant::now() + SERVER_START_WAIT;
    let line = loop {
        let text = std::fs::read_to_string(&id_file).unwrap_or_default();
        if text.ends_with('\n') {
            break text;
        }
        assert!(
            Instant::now() < deadline,
            "the starter printed no whole ID line within {SERVER_START_WAIT:?}; its stdout reads \
             {text:?} and its stderr:\n{}",
            std::fs::read_to_string(case.join("err")).unwrap_or_default()
        );
        std::thread::sleep(POLL_INTERVAL);
    };
    let session = SessionId::parse(line.trim())
        .unwrap_or_else(|| panic!("the starter's ID line {line:?} names no session ID"));
    ends.sessions.push(session);

    let group = -i32::try_from(shell.id()).expect("a pid fits an i32");
    for signal in [libc::SIGHUP, libc::SIGTERM, libc::SIGKILL] {
        // SAFETY: kill takes no pointer; a negative pid names the shell's process group.
        let rc = unsafe { libc::kill(group, signal) };
        assert!(
            rc == 0,
            "kill({group}, {signal}) failed: {}",
            std::io::Error::last_os_error()
        );
    }
    shell.wait().expect("failed to reap the starter's shell");
    std::thread::sleep(SIGNAL_SETTLE);

    let reply = registry::connect(Path::new(STATE), session)
        .map_err(|e| format!("{e:?}"))
        .and_then(|stream| identify(stream).map_err(|e| format!("{e:?}")));
    assert!(
        matches!(&reply, Ok(hello) if hello.session == session),
        "session {session}'s daemon must answer after its starter's process group was sent \
         SIGHUP, SIGTERM and SIGKILL; identifying it gave {:?}",
        reply.map(|hello| hello.session)
    );

    force_end(session);
    let socket = registry::socket_path(Path::new(STATE), session)
        .unwrap_or_else(|e| panic!("registry::socket_path failed: {e:?}"));
    wait_gone(&socket, "the ended daemon must remove its socket");
}

/// V10. `registry::start_server` returns once its daemon listens, the daemon keeps a log beside
/// its socket, and its end removes both.
#[test]
fn start_server_returns_once_the_daemon_listens_and_its_end_removes_its_log() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let state = Path::new(STATE);

    let session = registry::start_server(&wolf_bin(), &dir, None)
        .unwrap_or_else(|e| panic!("registry::start_server failed: {e:?}"));
    ends.sessions.push(session);
    let stream = registry::connect(state, session).unwrap_or_else(|e| {
        panic!(
            "a connect right after start_server returned must reach session {session}, with no \
             retry; it failed: {e:?}"
        )
    });
    let reply = identify(stream).unwrap_or_else(|e| panic!("session::identify failed: {e:?}"));
    assert_eq!(
        reply.session, session,
        "the daemon start_server started must answer with the session it returned"
    );
    let log = registry::log_path(state, session);
    assert!(
        log.is_file(),
        "a running daemon must keep its log at {}",
        log.display()
    );

    force_end(session);
    let socket = registry::socket_path(state, session)
        .unwrap_or_else(|e| panic!("registry::socket_path failed: {e:?}"));
    wait_gone(&socket, "the ended daemon must remove its socket");
    wait_gone(&log, "a daemon that ended cleanly must remove its log");
}

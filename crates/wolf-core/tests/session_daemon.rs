//! Real-Neovim tests of a detached `wolf internal-server` against `specs/sessions.md`, "The
//! server process" and "The registry": a daemon outlives its starter and a signal to the
//! starter's process group; `registry::start_server` returns once the daemon listens, whose end
//! removes its socket and its log, and starts it with the starter's launch record undone;
//! `registry::open_dir` cold-starts a directory's saved session, then finds it running, and
//! says whether the session it answers is new; `registry::ensure` starts a session only when no
//! server runs it; a daemon closes every descriptor its starter handed down but, on macOS, the
//! version lock of `--version-lock`, which it holds while it runs; and `attach::Host` fails an
//! attach to a server of another protocol version and restarts its session in this version.
//!
//! The binary is its own because the daemons take `WOLF_STATE_DIR`, `WOLF_NVIM_BIN` and
//! `WOLF_INIT_LUA` from the process environment, which [`daemon_env`] sets once, before any case
//! starts one, with a launch record naming [`LAUNCH_PROBE`]. A daemon is no child of the test, so
//! each case holds an [`EndsDaemons`], which on drop, a panic's included, force-ends every session
//! of its directory and, when its case panics, every session the case learned the ID of once it
//! listens, so none outlives the run, not even one still starting.
//!
//! ## Premises about the components
//!
//! - A signal sent to a process group reaches every process still in it, and a process that has
//!   called `setsid` is in a group of its own.
//! - On macOS, `kill` of a process group whose one member, its leader, has exited and is not yet
//!   reaped answers `EPERM`. `trap '' HUP TERM` makes a shell ignore SIGHUP and SIGTERM, the
//!   ignored dispositions survive `exec`, and SIGKILL still ends the process.
//! - On macOS, `kill` of a process group whose every member is a zombie not yet reaped fails with
//!   `EPERM`, and on Linux it succeeds, and `ps` shows a zombie's state as `Z` on both: `perl -e
//!   'my $p = fork; if (!$p) { setpgrp; exit } sleep 1; system("ps", "-o", "stat=", "-p", $p);
//!   kill(TERM => -$p) or print "$!\n"'` printed `Z` and `Operation not permitted` on the macOS
//!   worker, and `Z` alone on the Linux one.
//! - A server's Neovim inherits the server's environment whole, launch record included: only a
//!   terminal's shell has the record undone, so what Neovim reads of a recorded variable is what
//!   the server was started with.
//! - A pipe's reader reads an end of file once every descriptor of its write end is closed, and
//!   a `flock` lock belongs to the open file, so it stays held while any process keeps a
//!   descriptor of it.

mod common;

use std::io::Read as _;
use std::os::fd::{AsRawFd as _, RawFd};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Once};
use std::time::{Duration, Instant};

use common::{
    config_in, enter_server_base, poll_until, probe_values, server_cwd, server_init_lua,
    wake_channel, wolf_bin, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT, POLL_INTERVAL,
    SERVER_START_WAIT,
};
use wolf_core::app_state::{Node, Pane, Tab, TabContent};
use wolf_core::session::attach::Host;
use wolf_core::session::protocol::PROTOCOL_VERSION;
use wolf_core::session::{end_session, identify, registry, SessionDaemon, SessionStore};
use wolf_core::{
    ClientOptions, CoreApi as _, PreviewTheme, ServerOptions, SessionClient, SessionId, TabId,
};

/// The daemons' state dir, relative to the base [`daemon_env`] enters.
const STATE: &str = "s";

/// How long V9 waits after the signals before it identifies the daemon, so a daemon they reached
/// has died.
const SIGNAL_SETTLE: Duration = Duration::from_millis(500);

/// The starter V9 runs: the detaching `wolf internal-server` with its stdout and stderr in files
/// of the case, then a `sleep` in the shell's place, so the process group outlives the starter.
/// Once the starter has exited, the shell ignores SIGHUP and SIGTERM and creates the file `$3`
/// before it `exec`s the `sleep`, so each of V9's signals finds the group's leader alive.
const STARTER_SCRIPT: &str = "\"$0\" internal-server --dir \"$1\" > \"$2/id\" 2> \"$2/err\"; \
                              trap '' HUP TERM; : > \"$3\"; exec sleep 60";

/// A variable the launch record [`daemon_env`] sets names, as a launcher names what it set.
const LAUNCH_PROBE: &str = "WOLF_LAUNCH_PROBE";

/// [`LAUNCH_PROBE`]'s value in this process, as the launcher set it.
const LAUNCH_VALUE: &str = "launch";

/// [`LAUNCH_PROBE`]'s value from before the launcher, which the launch record keeps.
const PRIOR_VALUE: &str = "prior";

/// Enters the base and points `WOLF_STATE_DIR` at [`STATE`], `WOLF_NVIM_BIN` at the pinned
/// Neovim and `WOLF_INIT_LUA` at the harness's `init.lua`, once, before any helper can set the
/// hermetic state dir. It also sets [`LAUNCH_PROBE`] to [`LAUNCH_VALUE`] and names it in the
/// launch record, `WOLF_LAUNCH_ENV`, with [`PRIOR_VALUE`] as its prior, as a launcher does
/// (`specs/terminal-panes.md#terminal-sessions`).
fn daemon_env() {
    static ENV: Once = Once::new();
    ENV.call_once(|| {
        enter_server_base();
        std::env::set_var("WOLF_STATE_DIR", STATE);
        std::env::set_var("WOLF_INIT_LUA", server_init_lua());
        std::env::set_var(LAUNCH_PROBE, LAUNCH_VALUE);
        std::env::set_var(format!("WOLF_LAUNCH_PRIOR_{LAUNCH_PROBE}"), PRIOR_VALUE);
        std::env::set_var("WOLF_LAUNCH_ENV", LAUNCH_PROBE);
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

/// The members of process group `pgid`, each as `ps -A -o pid=,pgid=,stat=` lists its pid, group
/// and state, or why `ps` could not run.
fn group_members(pgid: i32) -> Result<Vec<String>, String> {
    let out = Command::new("ps")
        .args(["-A", "-o", "pid=,pgid=,stat="])
        .output()
        .map_err(|e| format!("failed to run ps: {e}"))?;
    let pgid = pgid.to_string();
    let members = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.split_whitespace().nth(1) == Some(pgid.as_str()))
        .map(|line| line.trim().to_owned())
        .collect();
    Ok(members)
}

/// Whether `member`, a line of [`group_members`], is a zombie's: its state starts with `Z`.
fn is_zombie(member: &str) -> bool {
    member
        .split_whitespace()
        .nth(2)
        .is_some_and(|state| state.starts_with('Z'))
}

/// V9. A daemon goes on serving after its starter exits and its starter's process group is sent
/// SIGHUP, SIGTERM and SIGKILL. A signal that fails with `EPERM` while every member of the group
/// is a zombie counts as sent: that is how macOS answers a group already dead (see the premises).
#[test]
fn a_daemon_outlives_its_starter_and_a_signal_to_its_process_group() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let case = server_cwd();
    let held = case.join("held");

    let mut shell = Command::new("/bin/sh")
        .arg("-c")
        .arg(STARTER_SCRIPT)
        .arg(wolf_bin())
        .arg(&dir)
        .arg(&case)
        .arg(&held)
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
    while !held.exists() {
        assert!(
            Instant::now() < deadline,
            "{} did not appear within {SERVER_START_WAIT:?} of the starter's start: the shell \
             creates it once the starter has exited and it ignores SIGHUP and SIGTERM; the \
             starter's stderr reads:\n{}",
            held.display(),
            std::fs::read_to_string(case.join("err")).unwrap_or_default()
        );
        std::thread::sleep(POLL_INTERVAL);
    }

    let pgid = i32::try_from(shell.id()).expect("a pid fits an i32");
    let group = -pgid;
    for signal in [libc::SIGHUP, libc::SIGTERM, libc::SIGKILL] {
        // SAFETY: kill takes no pointer; a negative pid names the shell's process group.
        if unsafe { libc::kill(group, signal) } == 0 {
            continue;
        }
        let error = std::io::Error::last_os_error();
        let members = group_members(pgid);
        let dead = members
            .as_ref()
            .is_ok_and(|lines| !lines.is_empty() && lines.iter().all(|line| is_zombie(line)));
        assert!(
            error.raw_os_error() == Some(libc::EPERM) && dead,
            "kill({group}, {signal}) failed: {error}; the group's members, each as `ps` lists its \
             pid, group and state, are {members:?}"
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

/// Writes a `session_state` row for a fresh session in `dir`, whose saved tab is a lone edit pane
/// on a file of `dir`, as a server that was killed leaves it, and returns the session.
fn saved_session_in(dir: &Path) -> SessionId {
    let file = dir.join("saved.md");
    std::fs::write(&file, "# saved\n").expect("failed to write saved.md");
    let directory = dir.to_string_lossy().into_owned();
    let tab = Tab {
        id: TabId::random(),
        directory: directory.clone(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: file.to_string_lossy().into_owned(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    };
    let session = SessionId::random();
    assert!(
        SessionStore::open(Path::new(STATE)).write(session, &directory, &tab),
        "premise: session {session}'s row must be written"
    );
    session
}

/// The session the server on `session`'s socket answers a hello with, or why none answered.
fn answering(session: SessionId) -> Result<SessionId, String> {
    registry::connect(Path::new(STATE), session)
        .map_err(|e| format!("{e:?}"))
        .and_then(|stream| identify(stream).map_err(|e| format!("{e:?}")))
        .map(|hello| hello.session)
}

/// N8. A directory with a saved session and no server opens that session, cold-started under its
/// ID and not new, then finds it running; a directory with no session opens a new one.
#[test]
fn open_dir_cold_starts_a_saved_session_then_finds_it_running() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let state = Path::new(STATE);
    let saved = saved_session_in(&dir);
    ends.sessions.push(saved);

    let first = registry::open_dir(state, &wolf_bin(), &dir)
        .unwrap_or_else(|e| panic!("open_dir of a directory with a saved session failed: {e:?}"));
    assert_eq!(
        (first.session, first.fresh),
        (saved, false),
        "open_dir of a directory whose saved session {saved} no server runs must start that \
         session and say it is not new, as (session, fresh); another session means the saved \
         one was passed over, and fresh true means a front-end would seed it over its restore"
    );
    assert_eq!(
        answering(saved),
        Ok(saved),
        "the server open_dir started must answer as the saved session {saved}"
    );

    let second = registry::open_dir(state, &wolf_bin(), &dir)
        .unwrap_or_else(|e| panic!("a second open_dir failed: {e:?}"));
    assert_eq!(
        (second.session, second.fresh),
        (saved, false),
        "a second open_dir must find the running session {saved}, not new, as (session, fresh)"
    );

    let other = server_cwd();
    let mut ends_other = EndsDaemons::new(other.clone());
    let opened = registry::open_dir(state, &wolf_bin(), &other)
        .unwrap_or_else(|e| panic!("open_dir of a directory with no session failed: {e:?}"));
    ends_other.sessions.push(opened.session);
    assert!(
        opened.fresh && opened.session != saved,
        "open_dir of a directory with no session must start a new one and say so; it answered \
         session {} (the saved one is {saved}) and fresh {}",
        opened.session,
        opened.fresh
    );

    force_end(saved);
    force_end(opened.session);
}

/// N9. `ensure` starts a session under its ID when no server runs it, and starts nothing when
/// one does.
#[test]
fn ensure_starts_only_a_session_no_server_runs() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let state = Path::new(STATE);
    let session = saved_session_in(&dir);
    ends.sessions.push(session);
    assert!(
        !registry::running(state, session),
        "premise: no server runs session {session} before ensure"
    );

    let started = registry::ensure(state, &wolf_bin(), session, &dir).map_err(|e| format!("{e:?}"));
    assert_eq!(
        started,
        Ok(true),
        "ensure of session {session}, which no server runs, must start it"
    );
    assert_eq!(
        answering(session),
        Ok(session),
        "the server ensure started must answer as session {session}"
    );

    let again = registry::ensure(state, &wolf_bin(), session, &dir).map_err(|e| format!("{e:?}"));
    assert_eq!(
        again,
        Ok(false),
        "ensure of session {session}, which a server runs, must start nothing; Ok(true) or a \
         refused start means it started a second server of the session"
    );

    force_end(session);
}

/// N10. A server `start_server` starts runs with its starter's launch record undone, so its
/// Neovim reads each recorded variable's prior value.
#[test]
fn a_started_server_undoes_its_starters_launch_record() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let state = Path::new(STATE);
    assert_eq!(
        std::env::var(LAUNCH_PROBE).as_deref(),
        Ok(LAUNCH_VALUE),
        "premise: the starter runs with the launcher's {LAUNCH_PROBE}"
    );

    let session = registry::start_server(&wolf_bin(), &dir, None)
        .unwrap_or_else(|e| panic!("registry::start_server failed: {e:?}"));
    ends.sessions.push(session);
    let stream = registry::connect(state, session)
        .unwrap_or_else(|e| panic!("registry::connect to session {session} failed: {e:?}"));
    let (wake, waiter) = wake_channel();
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .unwrap_or_else(|e| panic!("SessionClient::connect to session {session} failed: {e:?}"));
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);

    let probe = server_cwd().join("probe");
    let read = probe_values(&client, &[&format!("${LAUNCH_PROBE}")], &probe);
    assert_eq!(
        read,
        vec![PRIOR_VALUE.to_owned()],
        "the started server's Neovim must read {LAUNCH_PROBE} as its prior {PRIOR_VALUE:?}; \
         {LAUNCH_VALUE:?} means the server kept its starter's launch record, so a server an app \
         starts runs with what the app's launcher set, and \"\" that the variable was removed"
    );

    drop(client);
    drop(waiter);
    force_end(session);
}

/// Runs `wolf internal-server --dir <dir>` detached, with `fd` cleared of close-on-exec in the
/// starter alone and `extra` after `--dir`, waits for the starter to exit, and returns the session
/// its stdout names.
fn start_handing_down(dir: &Path, fd: RawFd, extra: &[String]) -> SessionId {
    let mut cmd = Command::new(wolf_bin());
    cmd.arg("internal-server")
        .arg("--dir")
        .arg(dir)
        .args(extra)
        .stdin(Stdio::null());
    // SAFETY: the closure calls `fcntl` alone, which is async-signal-safe and takes no pointer.
    unsafe {
        cmd.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let out = cmd.output().expect("failed to run the starter");
    assert!(
        out.status.success(),
        "the starter must exit 0 once its daemon listens; it exited {} with stderr:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let line = String::from_utf8_lossy(&out.stdout).into_owned();
    SessionId::parse(line.trim())
        .unwrap_or_else(|| panic!("the starter's stdout {line:?} names no session ID"))
}

/// D-a. A detached daemon closes a descriptor its starter handed down, so a reader of a pipe
/// whose write end the starter inherited reads its end once the starter and the test close
/// theirs, while the daemon goes on serving.
#[test]
fn a_daemon_closes_the_descriptors_its_starter_passed_down() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let (mut reader, writer) = std::io::pipe().expect("failed to make a pipe");

    let session = start_handing_down(&dir, writer.as_raw_fd(), &[]);
    ends.sessions.push(session);
    drop(writer);
    let (read_tx, read) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = read_tx.send(reader.read_to_end(&mut bytes).map(|_| bytes));
    });
    let got = read.recv_timeout(FLUSH_TIMEOUT);
    assert!(
        matches!(&got, Ok(Ok(bytes)) if bytes.is_empty()),
        "the pipe must read an end of file, with no bytes, within {FLUSH_TIMEOUT:?} of the starter's \
         exit and the test's close: a timeout means a process the starter started still holds \
         its write end; it got {got:?}"
    );
    assert_eq!(
        answering(session),
        Ok(session),
        "session {session}'s daemon must still answer once the pipe read its end"
    );
}

/// D-b. A detached daemon keeps the version lock it was handed: an exclusive lock on the file
/// fails while the daemon runs, after the starter and the test closed theirs, and succeeds once
/// the daemon is ended.
#[cfg(target_os = "macos")]
#[test]
fn a_daemon_keeps_its_version_lock() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let lock_path = server_cwd().join("version.lock");
    let held = std::fs::File::create(&lock_path).expect("failed to create the lock file");
    // SAFETY: flock takes no pointer; the descriptor is the open file's.
    let rc = unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_SH) };
    assert!(
        rc == 0,
        "premise: a shared lock on {} must be taken: {}",
        lock_path.display(),
        std::io::Error::last_os_error()
    );

    let fd = held.as_raw_fd();
    let session = start_handing_down(&dir, fd, &["--version-lock".to_owned(), fd.to_string()]);
    ends.sessions.push(session);
    drop(held);

    let probe = std::fs::File::open(&lock_path).expect("failed to open the lock file");
    let try_exclusive = || {
        // SAFETY: flock takes no pointer; the descriptor is the open file's.
        let rc = unsafe { libc::flock(probe.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().raw_os_error())
        }
    };
    let refused = try_exclusive();
    assert_eq!(
        refused,
        Err(Some(libc::EWOULDBLOCK)),
        "an exclusive lock must fail EWOULDBLOCK ({}) while session {session}'s daemon holds its \
         version lock; Ok(()) means no process holds a shared lock on the file",
        libc::EWOULDBLOCK
    );

    force_end(session);
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let got = try_exclusive();
        if got.is_ok() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "an exclusive lock must succeed within {FLUSH_TIMEOUT:?} of the daemon's forced end; \
             the last try failed with errno {got:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// RS1. A front-end's attach on this machine to a session whose server speaks another protocol
/// version fails as one of another version; the unforced restart of the session, which holds no
/// unsaved buffer or program, ends that server and starts the session again under its ID, and
/// the attach then reaches it in this version with its saved tab.
#[test]
fn an_attach_restarts_a_clean_session_of_another_version() {
    daemon_env();
    let dir = server_cwd();
    let mut ends = EndsDaemons::new(dir.clone());
    let session = saved_session_in(&dir);
    ends.sessions.push(session);
    let file = dir.join("saved.md");
    let other = PROTOCOL_VERSION + 1;
    let daemon = SessionDaemon::start(
        Path::new(STATE),
        config_in(dir.clone(), DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            session,
            protocol: other,
            ..ServerOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("the daemon of protocol {other} did not start: {e:?}"));
    let (ran_tx, ran) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = ran_tx.send(daemon.run());
    });
    let wolf = wolf_bin();
    let host = Host::Local {
        state_dir: Path::new(STATE),
        wolf: Some(&wolf),
    };

    let (wake, _refused_waiter) = wake_channel();
    let refused = host.connect(session, wake, ClientOptions::default());
    let Err(error) = refused else {
        panic!(
            "Host::connect to session {session}, whose server speaks protocol {other}, must fail; \
             it attached a client of protocol {PROTOCOL_VERSION}"
        );
    };
    let message = error.to_string();
    assert!(
        error.other_version() && message.contains(&format!("protocol {other}")),
        "Host::connect to a server of protocol {other} must fail as one of another version, \
         naming protocol {other} in its message; it failed with other_version() {} and message \
         {message:?} ({error:?})",
        error.other_version()
    );

    let reply = host.restart(session, false).unwrap_or_else(|e| {
        panic!("the unforced restart of session {session} failed: {e} ({e:?})")
    });
    assert!(
        reply.ended,
        "the unforced restart of session {session}, which holds no unsaved buffer or program, \
         must answer ended; it answered {reply:?}"
    );
    assert!(
        ran.recv_timeout(FLUSH_TIMEOUT).is_ok(),
        "the daemon of protocol {other} must stop serving once the restart answered ended; its \
         run had not returned {FLUSH_TIMEOUT:?} later"
    );

    let (wake, waiter) = wake_channel();
    let client = host
        .connect(session, wake, ClientOptions::default())
        .unwrap_or_else(|e| {
            panic!("Host::connect to the restarted session {session} failed: {e} ({e:?})")
        });
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    assert_eq!(
        (client.hello().protocol, client.hello().session),
        (PROTOCOL_VERSION, session),
        "the restarted server must speak protocol {PROTOCOL_VERSION} as session {session}, as \
         (protocol, session)"
    );
    poll_until(
        &waiter,
        "the restarted session to reopen its saved tab's file saved.md",
        || client.open_files().map(|files| files.files),
        |files| files.as_ref().is_some_and(|files| files.contains(&file)),
    );

    drop(client);
    drop(waiter);
    force_end(session);
}

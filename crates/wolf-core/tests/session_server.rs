//! Real-Neovim tests of `wolf internal-server` and the registry against `specs/sessions.md`, "The
//! server process", "The registry", "Saved state" and "Finding the runtime": the socket and its
//! directory, a listing and its stale sockets, find-or-create under its lock, a directory's most
//! recent session, the end, the saved tab, the project state written beside it, the listing of
//! running and saved sessions, where the runtime comes from, and a handler's panic.
//!
//! Each server is a `wolf internal-server --foreground` child of its case ([`ServerChild`]), under
//! a state dir relative to the base the binary entered once ([`enter_server_base`]), and the case
//! ends it. A panic kills it through the handle's drop. The panic case runs a `SessionServer` in
//! process instead, because the seam that makes a handler panic, `ServerOptions::panic_on`, is
//! no flag of the binary.
//!
//! ## Premises about the components
//!
//! - `utimes(2)` sets a bound socket file's modification time on both platforms. V13 asserts the
//!   order it sets before it relies on it.
//! - Dropping a `std` `UnixListener` leaves its socket file, which then refuses a connect: the
//!   stale socket a server that died leaves.
//! - A copy of `init.lua` outside the checkout starts Neovim as the checkout's does, since its
//!   vendored siblings are absent from a checkout too.
//! - A terminal's shell inherits its server's environment but what the launch record names, as
//!   `terminal_env.rs` measures for the app's.
//! - On macOS, making a hard link to a file moves the change time that each of its links reports,
//!   which the per-version copy's fingerprint reads: on the macOS worker, `printf x > a && stat -f
//!   %Fc a && ln a b && stat -f %Fc a` printed two times. A clone `cp -c` makes has an inode of its
//!   own: `cp -c a c && stat -f '%i %l' a c` then printed two inodes, `c`'s with one link.

mod common;

#[cfg(target_os = "macos")]
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Barrier, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{
    config, enter_server_base, internal_server, link_wolf_copy, open_session, poll_layout,
    poll_until, serve, server_cwd, server_state_dir, sh_script, split_by_op, wait_first_pane,
    wolf_bin, write_marked_init_lua, write_nvim_script, RawConnection, ServerChild, DEFAULT_COLS,
    DEFAULT_ROWS, FLUSH_TIMEOUT, POLL_INTERVAL, RUNTIME_VARS,
};
use wolf_core::app_state::{ProjectState, Tab};
use wolf_core::session::protocol::{ClientMessage, End, Hello, ServerMessage, PROTOCOL_VERSION};
use wolf_core::session::{identify, list_sessions, registry, SessionStore};
use wolf_core::{
    AppStateStore, CoreApi, Liveness, ServerOptions, SessionId, SplitOrientation, TerminalTarget,
    OPEN_SOCKET_PATH_MAX,
};

/// The size V5's client gives the session, whose `attach` then outgrows any socket buffer.
const HUGE_COLS: u16 = 400;
/// See [`HUGE_COLS`].
const HUGE_ROWS: u16 = 200;

/// How long V5's raw connection waits before it reads: under the server's 2 s wait for its
/// writers at the end, so a writer still writing when the process exits shows as a short read.
const SLOW_READ: Duration = Duration::from_millis(500);

/// How long V14 waits after its listing before it reads the socket's time, so a touch the
/// listing caused has landed.
const LIST_SETTLE: Duration = Duration::from_millis(500);

/// An mtime, in seconds since the epoch, older than any a server sets.
const PAST: libc::time_t = 1_000_000_000;

/// A later mtime than [`PAST`], still older than any a server sets.
const LESS_PAST: libc::time_t = PAST + 100;

/// The first [`registry::SOCKET_NAME_LEN`] hex digits of `session`'s 32-digit form, retyped from
/// `specs/sessions.md`'s "The registry" rather than read from the registry.
fn expected_socket_name(session: SessionId) -> String {
    session.to_string().replace('-', "")[..12].to_owned()
}

/// A foreground server from the built `wolf` in `dir` under `state`.
fn start_in(state: &Path, dir: &Path, session: Option<SessionId>) -> ServerChild {
    ServerChild::start(internal_server(&wolf_bin(), state, dir, session), state)
}

/// The permission bits of `path`.
fn mode_of(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap_or_else(|e| panic!("failed to stat {}: {e}", path.display()))
        .permissions()
        .mode()
        & 0o777
}

/// Sets `path`'s access and modification times to `secs` seconds since the epoch.
fn set_mtime(path: &Path, secs: libc::time_t) {
    let c_path = CString::new(path.as_os_str().as_bytes()).expect("a path holds no NUL");
    let time = libc::timeval {
        tv_sec: secs,
        tv_usec: 0,
    };
    let times = [time, time];
    // SAFETY: `c_path` is NUL-terminated and `times` holds the two entries utimes reads.
    let rc = unsafe { libc::utimes(c_path.as_ptr(), times.as_ptr()) };
    assert!(
        rc == 0,
        "utimes on {} failed: {}",
        path.display(),
        std::io::Error::last_os_error()
    );
}

/// `path`'s modification time, in whole seconds since the epoch.
fn mtime_secs(path: &Path) -> u64 {
    std::fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or_else(|e| panic!("failed to read {}'s mtime: {e}", path.display()))
        .duration_since(UNIX_EPOCH)
        .expect("an mtime after the epoch")
        .as_secs()
}

/// The panes of `tab`'s layout.
fn pane_count(tab: &Tab) -> usize {
    tab.content
        .root
        .as_ref()
        .map_or(0, |root| root.panes().len())
}

/// Polls until every one of `markers` exists, failing with `desc` after [`FLUSH_TIMEOUT`].
fn wait_for_markers(markers: &[&Path], desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let missing: Vec<&Path> = markers.iter().copied().filter(|m| !m.exists()).collect();
        if missing.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; still missing: {missing:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The macOS layout's Neovim, retyped from `specs/sessions.md#finding-the-runtime`.
#[cfg(target_os = "macos")]
const NVIM_BESIDE: &str = "../nvim/bin/nvim";
/// The macOS layout's `init.lua`, as [`NVIM_BESIDE`].
#[cfg(target_os = "macos")]
const INIT_LUA_BESIDE: &str = "../init.lua";
/// The Linux packages' Neovim, retyped from `specs/sessions.md#finding-the-runtime`.
#[cfg(target_os = "linux")]
const NVIM_BESIDE: &str = "../libexec/wolf/nvim";
/// The Linux packages' `init.lua`, as [`NVIM_BESIDE`].
#[cfg(target_os = "linux")]
const INIT_LUA_BESIDE: &str = "../share/wolf/nvim/init.lua";

/// The marker files of V7 and V8: `a_*` written by the runtime the variables name, `b_*` by the
/// one beside the binary.
struct Markers {
    a_nvim: PathBuf,
    a_init: PathBuf,
    b_nvim: PathBuf,
    b_init: PathBuf,
}

/// Writes a platform layout under `case/layout`, not inside a `.app`: a copy of `wolf` in `bin/`,
/// and beside it a Neovim and an `init.lua` that write the `b_*` markers. Returns the copy.
fn write_layout(case: &Path, markers: &Markers) -> PathBuf {
    let bin = case.join("layout").join("bin");
    let wolf = bin.join("wolf");
    link_wolf_copy(&wolf);
    write_nvim_script(&bin.join(NVIM_BESIDE), Some(&markers.b_nvim));
    write_marked_init_lua(&bin.join(INIT_LUA_BESIDE), &markers.b_init);
    wolf
}

/// The markers of a case in `case`.
fn markers_in(case: &Path) -> Markers {
    Markers {
        a_nvim: case.join("marker-a-nvim"),
        a_init: case.join("marker-a-init"),
        b_nvim: case.join("marker-b-nvim"),
        b_init: case.join("marker-b-init"),
    }
}

/// V1. A server's socket is private, in a private directory, and named for its ID, and its hello
/// names the session, its canonical directory and the protocol, with no client attached; a server
/// whose socket path would be 104 bytes exits 2 naming the 103-byte limit.
#[test]
fn a_server_answers_a_hello_on_a_private_socket_named_for_its_id() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let server = start_in(&state, &dir, None);
    let session = server.session();

    let sessions = state.join("sessions");
    let dir_mode = mode_of(&sessions);
    assert_eq!(
        dir_mode,
        0o700,
        "{} must have mode 0700; it has {dir_mode:o}",
        sessions.display()
    );
    let socket = sessions.join(expected_socket_name(session));
    assert!(
        std::fs::symlink_metadata(&socket).is_ok(),
        "session {session}'s socket must be named for the first 12 hex digits of its ID, {}; \
         sessions/ holds {:?}",
        socket.display(),
        std::fs::read_dir(&sessions).map(|d| d
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .collect::<Vec<_>>())
    );
    let socket_mode = mode_of(&socket);
    assert_eq!(
        socket_mode,
        0o600,
        "{} must have mode 0600; it has {socket_mode:o}",
        socket.display()
    );

    let stream = registry::connect(&state, session)
        .unwrap_or_else(|e| panic!("registry::connect failed: {e:?}"));
    let reply = identify(stream).unwrap_or_else(|e| panic!("session::identify failed: {e:?}"));
    assert!(
        reply.session == session
            && Path::new(&reply.dir) == dir.as_path()
            && reply.protocol == PROTOCOL_VERSION
            && reply.clients.is_empty(),
        "the hello must answer session {session}, the canonical --dir {}, protocol \
         {PROTOCOL_VERSION} and no client; it answered session {}, {:?}, protocol {} and clients \
         {:?}",
        dir.display(),
        reply.session,
        reply.dir,
        reply.protocol,
        reply.clients
    );

    let long_len = OPEN_SOCKET_PATH_MAX - registry::SOCKET_NAME_LEN - "/sessions/".len() + 1;
    let long_state = PathBuf::from("v".repeat(long_len));
    let long_session =
        SessionId::parse("aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa").expect("a well-formed ID");
    let (code, stderr) = ServerChild::refusal(
        internal_server(&wolf_bin(), &long_state, &dir, Some(long_session)),
        &long_state,
    );
    let limit = OPEN_SOCKET_PATH_MAX.to_string();
    assert!(
        code == Some(2) && stderr.contains(&limit),
        "a server whose socket path is {} bytes must exit 2 naming the {limit}-byte limit; it \
         exited {code:?} with stderr:\n{stderr}",
        OPEN_SOCKET_PATH_MAX + 1
    );

    server.end();
}

/// V2. Two clients finding one directory at once start one server, and both find it.
#[test]
fn two_clients_finding_one_directory_start_one_server() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let starts = AtomicUsize::new(0);
    let started: Mutex<Vec<ServerChild>> = Mutex::new(Vec::new());
    let barrier = Barrier::new(2);

    let found: Vec<_> = std::thread::scope(|scope| {
        let finders: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    registry::find_or_create(&state, &dir, || {
                        starts.fetch_add(1, Ordering::SeqCst);
                        let server = start_in(&state, &dir, None);
                        let session = server.session();
                        started.lock().expect("the started list").push(server);
                        Ok(session)
                    })
                })
            })
            .collect();
        finders
            .into_iter()
            .map(|finder| finder.join().expect("a finder thread panicked"))
            .collect()
    });

    let count = starts.load(Ordering::SeqCst);
    let sessions: Vec<_> = found
        .iter()
        .map(|f| {
            f.as_ref()
                .map(|f| f.hello.session)
                .map_err(|e| format!("{e:?}"))
        })
        .collect();
    assert!(
        count == 1 && matches!(&sessions[..], [Ok(a), Ok(b)] if a == b),
        "two find_or_create calls on one directory must start one server and both find its \
         session; they started {count} and found {sessions:?}"
    );

    for server in started.into_inner().expect("the started list") {
        server.end();
    }
}

/// V3. A listing removes a stale socket named like a session, leaves a regular file named like
/// one, and lists the live server alone.
#[test]
fn a_listing_removes_a_stale_socket_and_leaves_other_files() {
    enter_server_base();
    let state = server_state_dir();
    let server = start_in(&state, &server_cwd(), None);
    let sessions = state.join("sessions");

    let stale = sessions.join(expected_socket_name(SessionId::random()));
    drop(UnixListener::bind(&stale).expect("failed to bind the stale socket"));
    assert!(
        std::fs::symlink_metadata(&stale).is_ok(),
        "premise: a dropped listener leaves its socket file at {}",
        stale.display()
    );
    let regular = sessions.join(expected_socket_name(SessionId::random()));
    std::fs::write(&regular, "not a socket").expect("failed to write the regular file");

    let listed: Vec<SessionId> = registry::list(&state)
        .into_iter()
        .map(|found| found.hello.session)
        .collect();
    assert_eq!(
        listed,
        vec![server.session()],
        "the listing must hold the live session alone"
    );
    assert!(
        std::fs::symlink_metadata(&stale).is_err(),
        "the listing must remove the stale socket {}, whose connect is refused",
        stale.display()
    );
    assert!(
        regular.is_file(),
        "the listing must leave {}, a regular file named like a session",
        regular.display()
    );

    server.end();
}

/// V4. A server refuses its ID while a live server holds the socket, which goes on answering,
/// and replaces the socket a killed server left.
#[test]
fn a_server_refuses_a_live_socket_of_its_id_and_replaces_a_stale_one() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let session = SessionId::random();
    let first = start_in(&state, &dir, Some(session));

    let (code, stderr) = ServerChild::refusal(
        internal_server(&wolf_bin(), &state, &dir, Some(session)),
        &state,
    );
    assert_eq!(
        code,
        Some(2),
        "a second server of session {session} while the first serves must exit 2; its stderr \
         reads:\n{stderr}"
    );
    let reply = first.identify();
    assert_eq!(
        reply.session, session,
        "the first server must still answer on its socket after the refused start"
    );

    first.kill();
    let third = start_in(&state, &dir, Some(session));
    let reply = third.identify();
    assert_eq!(
        reply.session, session,
        "a server of session {session} started after the first was killed must answer on the \
         socket the first left"
    );
    third.end();
}

/// V5. A forced `end` reaches a client that reads slowly, after an `attach` larger than any socket
/// buffer, and the server then exits 0 and removes its socket.
#[test]
fn ending_a_session_ends_its_server_and_removes_its_socket() {
    enter_server_base();
    let state = server_state_dir();
    let mut server = start_in(&state, &server_cwd(), None);
    let socket = server.socket();

    let (client, waiter) = server.client();
    client.resize(HUGE_COLS, HUGE_ROWS);
    poll_until(
        &waiter,
        &format!("premise: a grid {HUGE_COLS} columns wide after the resize"),
        || {
            client
                .read_snapshot()
                .grids
                .values()
                .map(|grid| grid.cols)
                .max()
        },
        |widest| widest.is_some_and(|cols| cols >= usize::from(HUGE_COLS)),
    );

    let mut raw = RawConnection::over(server.connect());
    raw.send(&ClientMessage::Hello(Hello {
        machine: "slow reader".to_owned(),
        protocol: PROTOCOL_VERSION,
        tab: None,
    }));
    raw.send(&ClientMessage::End(End { force: true }));
    std::thread::sleep(SLOW_READ);
    let mut before = 0usize;
    let ended = loop {
        match raw.read_frame().map(ServerMessage::decode) {
            Ok(Ok(ServerMessage::Ended(reply))) => break reply,
            Ok(Ok(_)) => before += 1,
            other => panic!(
                "the slow reader must read `ended` after its forced end; it read {before} other \
                 messages, then {other:?}"
            ),
        }
    };
    assert!(
        ended.ended,
        "a forced end must answer ended true; it answered {ended:?}"
    );
    drop(client);

    let status = server.wait_exit(FLUSH_TIMEOUT);
    assert!(
        status.is_some_and(|s| s.success()),
        "the server must exit 0 within {FLUSH_TIMEOUT:?} of the end; its exit status is \
         {status:?} (None is still running), and its stderr reads:\n{}",
        server.stderr_text()
    );
    assert!(
        std::fs::symlink_metadata(&socket).is_err(),
        "the ended server must remove its socket {}",
        socket.display()
    );
}

/// V16. A forced `end` from a client that never reads, after an `attach` larger than any socket
/// buffer, still ends the server, which exits 0 and removes its socket.
#[test]
fn a_client_that_reads_nothing_does_not_hold_the_end() {
    enter_server_base();
    let state = server_state_dir();
    let mut server = start_in(&state, &server_cwd(), None);
    let socket = server.socket();

    let (client, waiter) = server.client();
    client.resize(HUGE_COLS, HUGE_ROWS);
    poll_until(
        &waiter,
        &format!("premise: a grid {HUGE_COLS} columns wide after the resize"),
        || {
            client
                .read_snapshot()
                .grids
                .values()
                .map(|grid| grid.cols)
                .max()
        },
        |widest| widest.is_some_and(|cols| cols >= usize::from(HUGE_COLS)),
    );

    let mut raw = RawConnection::over(server.connect());
    raw.send(&ClientMessage::Hello(Hello {
        machine: "no reader".to_owned(),
        protocol: PROTOCOL_VERSION,
        tab: None,
    }));
    raw.send(&ClientMessage::End(End { force: true }));
    drop(client);

    let status = server.wait_exit(FLUSH_TIMEOUT);
    assert!(
        status.is_some_and(|s| s.success()),
        "the server must exit 0 within {FLUSH_TIMEOUT:?} of a forced end from a client that \
         reads nothing; its exit status is {status:?} (None is still running), and its stderr \
         reads:\n{}",
        server.stderr_text()
    );
    assert!(
        std::fs::symlink_metadata(&socket).is_err(),
        "the ended server must remove its socket {}",
        socket.display()
    );
    drop(raw);
}

/// V6. A server saves its tab as it changes, keeps the row when it is killed, restores it when
/// started again under its ID, and deletes it when the session ends.
#[test]
fn a_session_saves_its_tab_and_a_start_under_its_id_restores_it() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let session = SessionId::random();
    let store = SessionStore::open(&state);

    let first = start_in(&state, &dir, Some(session));
    let (client, waiter) = first.client();
    wait_first_pane(&client, &waiter);
    split_by_op(&client, &waiter, SplitOrientation::Vertical);
    poll_until(
        &waiter,
        "the saved row of the session to hold the split's 2 panes",
        || store.read(session).map(|saved| pane_count(&saved.tab)),
        |panes| *panes == Some(2),
    );
    drop(client);
    drop(waiter);

    first.kill();
    let kept = store.read(session);
    assert!(
        kept.as_ref().is_some_and(
            |saved| pane_count(&saved.tab) == 2 && Path::new(&saved.directory) == dir.as_path()
        ),
        "the saved row must outlive a killed server with its 2 panes and the directory {}; it \
         reads {:?}",
        dir.display(),
        kept.as_ref()
            .map(|saved| (pane_count(&saved.tab), &saved.directory))
    );

    let second = start_in(&state, &dir, Some(session));
    let (client, waiter) = second.client();
    poll_layout(
        &client,
        &waiter,
        "the server started under the saved ID to restore the tab's 2 panes",
        |layout| layout.leaves().len() == 2,
    );
    drop(client);
    drop(waiter);

    second.end();
    let left = store.read(session);
    assert!(
        left.is_none(),
        "the end of the session must delete its saved row; it reads {:?}",
        left.as_ref()
            .map(|saved| (pane_count(&saved.tab), &saved.directory))
    );
}

/// The sessions `list_sessions` lists under `state`, as `(id, dir, running)`.
fn listed(state: &Path) -> Vec<(SessionId, String, bool)> {
    list_sessions(state)
        .into_iter()
        .map(|listing| (listing.id, listing.dir, listing.running))
        .collect()
}

/// The entries of `listing` for `session`.
fn entries_of(
    listing: &[(SessionId, String, bool)],
    session: SessionId,
) -> Vec<(SessionId, String, bool)> {
    listing
        .iter()
        .filter(|(id, _, _)| *id == session)
        .cloned()
        .collect()
}

/// J1. Two servers on one state dir each write their row and their directory's project state,
/// with no frame, and `list_sessions` lists both running, then a killed server's session as saved
/// and, once ended, not at all.
#[test]
fn two_servers_share_a_state_dir_and_a_killed_one_lists_as_saved() {
    enter_server_base();
    let state = server_state_dir();
    let (dir_a, dir_b) = (server_cwd(), server_cwd());
    let a = start_in(&state, &dir_a, None);
    let b = start_in(&state, &dir_b, None);
    let (session_a, session_b) = (a.session(), b.session());
    let (client_a, waiter_a) = a.client();
    wait_first_pane(&client_a, &waiter_a);
    let (client_b, waiter_b) = b.client();
    wait_first_pane(&client_b, &waiter_b);
    let (text_a, text_b) = (
        dir_a.to_string_lossy().into_owned(),
        dir_b.to_string_lossy().into_owned(),
    );
    let servers = [
        (session_a, &text_a, &waiter_a),
        (session_b, &text_b, &waiter_b),
    ];

    let rows = SessionStore::open(&state);
    for (session, dir, waiter) in servers {
        poll_until(
            waiter,
            &format!("session {session}'s row to name its directory {dir}"),
            || rows.read(session).map(|saved| saved.directory),
            |read| read.as_deref() == Some(dir.as_str()),
        );
    }
    let projects = AppStateStore::open(&state);
    for (session, dir, waiter) in servers {
        poll_until(
            waiter,
            &format!(
                "{dir}'s project state to hold session {session}'s saved tab and no frame, as \
                 (project state, the row's tab); a project state of None means the server writes \
                 its row alone"
            ),
            || {
                (
                    projects.project_state(dir),
                    rows.read(session).map(|saved| saved.tab.content),
                )
            },
            |(project, row)| {
                row.as_ref().is_some_and(|tab| {
                    project.as_ref()
                        == Some(&ProjectState {
                            frame: None,
                            tab: tab.clone(),
                        })
                })
            },
        );
    }

    let running = listed(&state);
    assert_eq!(
        (
            entries_of(&running, session_a),
            entries_of(&running, session_b)
        ),
        (
            vec![(session_a, text_a.clone(), true)],
            vec![(session_b, text_b.clone(), true)]
        ),
        "with both servers up, list_sessions must list A {session_a} and B {session_b} once each, \
         running, with their directories; it lists {running:?}"
    );

    drop(client_a);
    drop(waiter_a);
    a.kill();
    let after_kill = listed(&state);
    assert_eq!(
        (
            entries_of(&after_kill, session_a),
            entries_of(&after_kill, session_b)
        ),
        (
            vec![(session_a, text_a.clone(), false)],
            vec![(session_b, text_b.clone(), true)]
        ),
        "with A {session_a}'s server killed, its row must list A once as a saved session, not \
         running, with its directory, and B {session_b} still running; it lists {after_kill:?}"
    );

    drop(client_b);
    drop(waiter_b);
    b.end();
    let after_end = listed(&state);
    assert_eq!(
        after_end,
        vec![(session_a, text_a, false)],
        "with B {session_b} ended, its row is gone, so list_sessions must list A {session_a} \
         alone, saved"
    );
}

/// V7. The runtime the variables name wins over the one beside the binary.
#[test]
fn the_runtime_comes_from_the_variables_before_the_binarys_path() {
    enter_server_base();
    let state = server_state_dir();
    let case = server_cwd();
    let markers = markers_in(&case);
    let wolf = write_layout(&case, &markers);
    let named_nvim = case.join("named").join("nvim");
    let named_init = case.join("named").join("init.lua");
    write_nvim_script(&named_nvim, Some(&markers.a_nvim));
    write_marked_init_lua(&named_init, &markers.a_init);

    let mut cmd = internal_server(&wolf, &state, &server_cwd(), None);
    cmd.env("WOLF_NVIM_BIN", &named_nvim)
        .env("WOLF_INIT_LUA", &named_init);
    let server = ServerChild::start(cmd, &state);
    wait_for_markers(
        &[&markers.a_nvim, &markers.a_init],
        "the Neovim and init.lua WOLF_NVIM_BIN and WOLF_INIT_LUA name to run",
    );
    let beside: Vec<&PathBuf> = [&markers.b_nvim, &markers.b_init]
        .into_iter()
        .filter(|m| m.exists())
        .collect();
    assert!(
        beside.is_empty(),
        "with the variables set, the Neovim and init.lua beside the binary must not run; these \
         markers exist: {beside:?}"
    );
    server.end();
}

/// V8. With no runtime variable set, the runtime comes from beside the binary, and what the
/// server takes from there never reaches a terminal's shell.
#[test]
fn the_runtime_comes_from_beside_the_binary_and_stays_out_of_its_shells() {
    enter_server_base();
    let state = server_state_dir();
    let case = server_cwd();
    let markers = markers_in(&case);
    let wolf = write_layout(&case, &markers);

    let mut cmd = internal_server(&wolf, &state, &server_cwd(), None);
    for var in RUNTIME_VARS {
        cmd.env_remove(var);
    }
    let server = ServerChild::start(cmd, &state);
    wait_for_markers(
        &[&markers.b_nvim, &markers.b_init],
        "the Neovim and init.lua beside the binary to run",
    );

    let env_file = case.join("shell-env");
    let (client, waiter) = server.client();
    open_session(
        &client,
        TerminalTarget::Window(0),
        sh_script(&format!("env > '{}'; sleep 30", env_file.display())),
    );
    let env = poll_until(
        &waiter,
        "the terminal's shell to write its environment",
        || std::fs::read_to_string(&env_file).unwrap_or_default(),
        |text| text.lines().any(|l| l == "TERM_PROGRAM=Wolf"),
    );
    let leaked: Vec<&str> = env
        .lines()
        .filter(|l| l.starts_with("WOLF_NVIM_BIN=") || l.starts_with("WOLF_LAUNCH_ENV="))
        .collect();
    assert!(
        leaked.is_empty(),
        "a terminal's shell must not inherit the Neovim the server took from beside its binary, \
         nor the launch record; its environment holds {leaked:?}"
    );
    drop(client);
    drop(waiter);
    server.end();
}

/// V11. A handler's panic is answered with the request's fallback, and the server goes on
/// serving.
#[test]
fn a_panic_in_a_handler_leaves_the_server_serving() {
    enter_server_base();
    let served = serve(
        config(DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            panic_on: Some("Ignorecase".into()),
            ..ServerOptions::default()
        },
    );

    let asked = Instant::now();
    let _ = served.client.ignorecase();
    let took = asked.elapsed();
    assert!(
        took < FLUSH_TIMEOUT,
        "ignorecase(), whose handler panics, must be answered within {FLUSH_TIMEOUT:?}, under \
         the request timeout; it took {took:?}"
    );

    let buffers = served.client.list_buffers();
    let liveness = served.client.liveness();
    assert!(
        !buffers.is_empty() && liveness != Liveness::Dead,
        "after a handler's panic the server must go on serving: list_buffers() listed {} \
         buffers and the client's liveness is {liveness:?}",
        buffers.len()
    );
    let stream = served
        .server
        .connect()
        .expect("SessionServer::connect failed");
    let reply = identify(stream)
        .unwrap_or_else(|e| panic!("identify after a handler's panic failed: {e:?}"));
    assert_eq!(
        reply.session,
        served.server.session(),
        "a new connection after a handler's panic must be answered with the server's session"
    );
    served.end();
}

/// The copies under `state`'s `versions/`: its directories.
#[cfg(target_os = "macos")]
fn version_copies(state: &Path) -> Vec<PathBuf> {
    let versions = state.join("versions");
    let mut copies: Vec<PathBuf> = std::fs::read_dir(&versions)
        .unwrap_or_else(|e| panic!("failed to list {}: {e}", versions.display()))
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_dir())
        .collect();
    copies.sort();
    copies
}

/// Writes a fake bundle's `Contents/Resources` at `resources`: a clone of `wolf`, a copy of
/// `init.lua` whose marker is `init_marker`, and a Neovim that is `nvim_body`, or else `exec`s the
/// pinned one. The marker lies outside the bundle, since a file a run adds there would change the
/// bundle a later server copies. The `wolf` is a clone and not a link to the shared copy, since
/// any process's link to that copy changes the state of each of its links.
#[cfg(target_os = "macos")]
fn write_bundle(resources: &Path, init_marker: &Path, nvim_body: Option<&str>) {
    wolf_test_support::clone_executable(&resources.join("bin").join("wolf"), &wolf_bin());
    write_marked_init_lua(&resources.join("init.lua"), init_marker);
    let nvim = resources.join("nvim").join("bin").join("nvim");
    match nvim_body {
        None => write_nvim_script(&nvim, None),
        Some(body) => {
            std::fs::create_dir_all(nvim.parent().expect("nvim has a directory"))
                .expect("failed to create the bundle's nvim dir");
            common::write_executable(&nvim, body.as_bytes());
        }
    }
}

/// What the per-version copy's fingerprint (`crates/wolf-core/src/bin/wolf/versions.rs`) reads of
/// an entry, and its link count, which it does not read: its kind as `l`, `d` or `f`, its size, its
/// inode, and its modification and change times, each in seconds and nanoseconds.
#[cfg(target_os = "macos")]
#[derive(Debug, PartialEq)]
struct EntryState {
    kind: char,
    size: u64,
    ino: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
    nlink: u64,
}

/// The [`EntryState`] of every entry under `root`, by its path relative to `root`, symlinks not
/// followed.
#[cfg(target_os = "macos")]
fn bundle_entries(root: &Path) -> BTreeMap<PathBuf, EntryState> {
    let mut entries = BTreeMap::new();
    add_entries(root, Path::new(""), &mut entries);
    entries
}

/// Adds the entries under `root`'s `relative` to `entries`, depth first.
#[cfg(target_os = "macos")]
fn add_entries(root: &Path, relative: &Path, entries: &mut BTreeMap<PathBuf, EntryState>) {
    use std::os::unix::fs::MetadataExt as _;
    let dir = root.join(relative);
    let listing =
        std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("failed to list {}: {e}", dir.display()));
    for entry in listing {
        let entry = entry.unwrap_or_else(|e| panic!("failed to read {}: {e}", dir.display()));
        let path = relative.join(entry.file_name());
        let meta = std::fs::symlink_metadata(entry.path())
            .unwrap_or_else(|e| panic!("failed to stat {}: {e}", path.display()));
        let kind = if meta.file_type().is_symlink() {
            'l'
        } else if meta.is_dir() {
            'd'
        } else {
            'f'
        };
        if kind == 'd' {
            add_entries(root, &path, entries);
        }
        let state = EntryState {
            kind,
            size: meta.size(),
            ino: meta.ino(),
            mtime: (meta.mtime(), meta.mtime_nsec()),
            ctime: (meta.ctime(), meta.ctime_nsec()),
            nlink: meta.nlink(),
        };
        entries.insert(path, state);
    }
}

/// Each path whose state differs between `before` and `after`, with both states, `None` where the
/// path is missing.
#[cfg(target_os = "macos")]
fn changed_entries(
    before: &BTreeMap<PathBuf, EntryState>,
    after: &BTreeMap<PathBuf, EntryState>,
) -> Vec<String> {
    let paths: BTreeSet<&PathBuf> = before.keys().chain(after.keys()).collect();
    paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .map(|path| {
            let (was, is) = (before.get(path), after.get(path));
            format!("{}: {was:?} then {is:?}", path.display())
        })
        .collect()
}

/// A foreground server from the bundle's `wolf` in `dir` under `state`, with no runtime variable
/// set, so that it finds its runtime beside the copy it runs from.
#[cfg(target_os = "macos")]
fn start_bundled(wolf: &Path, state: &Path, dir: &Path) -> ServerChild {
    let mut cmd = internal_server(wolf, state, dir, None);
    for var in RUNTIME_VARS {
        cmd.env_remove(var);
    }
    ServerChild::start(cmd, state)
}

/// The one copy under `state`'s `versions/` that the servers started from the bundle at
/// `resources` run from. When there is not one, the failure lists each entry of the bundle whose
/// state differs from `before`, read before the first of them started.
#[cfg(target_os = "macos")]
fn sole_copy(state: &Path, resources: &Path, before: &BTreeMap<PathBuf, EntryState>) -> PathBuf {
    let copies = version_copies(state);
    assert_eq!(
        copies.len(),
        1,
        "two servers from one bundle must run from one copy under versions/; it holds {copies:?}, \
         and the bundle's entries whose state differs from before the first start, each as its \
         path, its state then and its state now, are {:?}",
        changed_entries(before, &bundle_entries(resources))
    );
    copies.into_iter().next().expect("the one copy")
}

/// V12. Servers started from a bundle run from one copy of its resources, which outlives the
/// bundle's replacement and goes once the last of them ends.
#[cfg(target_os = "macos")]
#[test]
fn a_bundled_server_runs_from_a_copy_that_outlives_its_replaced_bundle() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let case = server_cwd();
    let app = case.join("W.app");
    let resources = app.join("Contents").join("Resources");
    write_bundle(&resources, &case.join("init-ran"), None);
    let wolf = resources.join("bin").join("wolf");
    let before = bundle_entries(&resources);
    let first = start_bundled(&wolf, &state, &dir);
    let second = start_bundled(&wolf, &state, &dir);

    let copy = &sole_copy(&state, &resources, &before);

    std::fs::remove_dir_all(&app).expect("failed to remove the bundle");
    write_bundle(
        &resources,
        &case.join("init-ran"),
        Some("#!/bin/sh\nexit 1\n"),
    );
    let (client, waiter) = first.client();
    let restarted = client.restart_nvim();
    assert!(
        restarted.is_ok(),
        "restart_nvim() in a server whose bundle was replaced by one whose Neovim fails must \
         start Neovim from the copy; it answered {restarted:?}"
    );
    poll_until(
        &waiter,
        "the restarted Neovim to be Alive",
        || client.liveness(),
        |l| *l == Liveness::Alive,
    );
    drop(client);
    drop(waiter);

    first.end();
    assert!(
        copy.is_dir(),
        "the copy {} must stay while the second server runs from it",
        copy.display()
    );
    second.end();
    assert!(
        !copy.exists(),
        "the copy {} must go once the last server running from it ends",
        copy.display()
    );
}

/// V17. A link to the shared `wolf` made between two starts from a bundle, as any test's
/// `link_wolf_copy` can make one, changes nothing the bundle's fingerprint reads, so the second
/// start runs from the first's copy.
#[cfg(target_os = "macos")]
#[test]
fn a_link_made_to_the_shared_wolf_between_two_bundled_starts_leaves_one_copy() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let case = server_cwd();
    let resources = case.join("W.app").join("Contents").join("Resources");
    write_bundle(&resources, &case.join("init-ran"), None);
    let wolf = resources.join("bin").join("wolf");
    let before = bundle_entries(&resources);
    let first = start_bundled(&wolf, &state, &dir);
    link_wolf_copy(&case.join("elsewhere").join("wolf"));
    let second = start_bundled(&wolf, &state, &dir);

    sole_copy(&state, &resources, &before);
    first.end();
    second.end();
}

/// V13. A directory's session is the one a client attached to last, by its socket's time.
#[test]
fn a_directory_finds_its_most_recently_attached_session() {
    enter_server_base();
    let state = server_state_dir();
    let dir = server_cwd();
    let older = start_in(&state, &dir, None);
    let newer = start_in(&state, &dir, None);
    set_mtime(&older.socket(), PAST);
    set_mtime(&newer.socket(), LESS_PAST);
    let found = registry::find(&state, &dir).map(|f| f.hello.session);
    assert_eq!(
        found,
        Some(newer.session()),
        "premise: with neither attached since, find names the session whose socket's time is \
         later; {} is older, {} newer",
        older.session(),
        newer.session()
    );

    let (client, waiter) = older.client();
    poll_until(
        &waiter,
        &format!(
            "find to name session {}, which a client attached to after both sockets' times \
             were set; {} is the other",
            older.session(),
            newer.session()
        ),
        || registry::find(&state, &dir).map(|f| f.hello.session),
        |found| *found == Some(older.session()),
    );
    drop(client);
    drop(waiter);
    older.end();
    newer.end();
}

/// V14. Listing the sessions attaches no client, so it leaves a socket's time alone.
#[test]
fn a_listing_attaches_nothing() {
    enter_server_base();
    let state = server_state_dir();
    let server = start_in(&state, &server_cwd(), None);
    let socket = server.socket();
    set_mtime(&socket, PAST);

    let listed: Vec<SessionId> = registry::list(&state)
        .into_iter()
        .map(|found| found.hello.session)
        .collect();
    assert_eq!(
        listed,
        vec![server.session()],
        "premise: the listing identifies the live server"
    );
    std::thread::sleep(LIST_SETTLE);
    let after = mtime_secs(&socket);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("now is after the epoch")
        .as_secs();
    assert_eq!(
        after,
        u64::try_from(PAST).expect("PAST is positive"),
        "the listing must leave the socket's time at {PAST}; it reads {after}, and now is {now}"
    );
    server.end();
}

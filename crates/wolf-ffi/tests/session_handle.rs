//! Real-Neovim tests of a handle attached to a session server through `wolf_ffi_attach`, against
//! `specs/application-state.md` §9 and `specs/sessions.md`, "The client": the handle's `shutdown`,
//! its `kill` and a caught panic in one of its calls detach it and leave the session running;
//! `end_session` refuses an unsaved buffer unless forced, and a forced one ends the session, as
//! does the ender `session_ender` gives, used on another thread; a server that stops reads as a
//! lost connection, not an ended session; an attached tab is written
//! as a reference to its server's session; the session ID a handle's terminals carry is its
//! server's when attached, and in process or served inside the app the one the shared store saves
//! its tab under; a handle on another machine names it, searches its session's files, is
//! written naming the machine and records its folders with it; Open Remote Folder's and the
//! reconnect's broker calls answer what a machine's broker says, and a handle attached through
//! another machine's relay names it; a machine `ssh` cannot reach answers with what `ssh` said;
//! and an attach to a server of another protocol version answers no handle and says so, and the
//! session's restart answers the server's refusal, or why it did not start the session again.
//!
//! Each case of an attached handle serves a session from a `SessionDaemon` in process, on a socket
//! under the state dir [`STATE`], relative to a short base the binary enters once
//! ([`session_env`]), for the reason
//! `notes/crates-wolf-core-tests-decisions.md#relative-socket-paths` gives. A [`Daemon`] serves
//! on a thread of its own, as `wolf internal-server` does, so its socket goes once its session
//! ends, and its drop force-ends a session still running, a panic's included.
//!
//! The binary is its own because it sets the process-global `WOLF_STATE_DIR`, once, before any
//! helper can point it at the hermetic dir, and the shared app-state store opens there. It points
//! `WOLF_SSH_BIN` there too, at a stand-in for `ssh` that replays the frames a case wrote for a
//! machine's broker or relay, and refuses a machine with none written, as F12's.
//!
//! The broker calls and the remote attach run over that replay rather than a real broker, since
//! a real one needs the `wolf` binary, which Cargo builds only for wolf-core's own tests, and a
//! relay cannot be scripted in `sh` without a socket tool both workers share.
//! `crates/wolf-core/tests/session_remote.rs` runs the real broker and relay. Each case that
//! writes frames names a machine of its own, since the process keeps one broker channel per
//! machine. Every other handle on another machine is attached over a local socket with the
//! machine named, so no `ssh` runs.
//!
//! The cases that commit the shared window state hold [`commits`], since each commit replaces
//! the windows of the last.
//!
//! ## Premises about the components
//!
//! - `session::identify` attaches nothing, so asking a session who is attached changes nothing,
//!   and it fails on the socket of a session that has ended, whose daemon has stopped accepting.
//! - Typing into the startup buffer leaves it modified and unsaved, as `session_client.rs` in
//!   wolf-core measures.
//! - A session server's hello and attach frames, replayed on a connection that then stays open
//!   and silent, are all a client reads before its handle returns, so F14 needs no live server
//!   behind the relay. F14 measures it: a relay this does not hold for answers no handle.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use common::{
    char_key, esc_key, frame_text, init_lua_path, poll, poll_until, start_core, type_str,
    wait_for_attach, DEFAULT_COLS, DEFAULT_ROWS,
};
use wolf_core::session::broker::BrokerReply;
use wolf_core::session::protocol::{
    ClientInfo, ClientMessage, Hello, ServerMessage, PROTOCOL_VERSION,
};
use wolf_core::session::registry::Opened;
use wolf_core::session::remote::{ATTACH_COMMAND, READY};
use wolf_core::session::{end_session, identify, registry, wire, SessionDaemon, SessionListing};
use wolf_core::{
    AppStateStore, ClientOptions, CoreApi as _, CoreConfig, InputEvent, Key, KeyEvent,
    ServerOptions, SessionClient, SessionId, TabId,
};
use wolf_ffi::{
    attach_stream, guarded, wolf_ffi_app_state_add_core_tab, wolf_ffi_app_state_add_window,
    wolf_ffi_app_state_begin, wolf_ffi_app_state_commit, wolf_ffi_app_state_flush,
    wolf_ffi_app_state_push_recency, wolf_ffi_app_state_tab_machine,
    wolf_ffi_app_state_tab_session, wolf_ffi_attach, wolf_ffi_attach_remote,
    wolf_ffi_recent_folders, wolf_ffi_remote_ensure, wolf_ffi_remote_open, wolf_ffi_remote_running,
    wolf_ffi_session_restart, wolf_ffi_session_running, wolf_ffi_start_served, WolfCoreHandle,
};
use wolf_test_support::{ssh_stand_in, write_executable};

/// The state dir, relative to the base [`session_env`] enters.
const STATE: &str = "s";

/// Text typed into a buffer to leave it unsaved; nothing else on screen holds it.
const UNSAVED: &str = "QXUNSAVEDQX";

/// The ID of the window F8 commits.
const WINDOW_ID: &str = "3c2b1a09-8f7e-4d6c-9b5a-4f3e2d1c0b9a";

/// The frame of the window F8 commits, as (x, y, width, height).
const WIN_FRAME: (f64, f64, f64, f64) = (100.0, 200.0, 800.0, 600.0);

/// The machine a handle on another machine names.
const MACHINE: &str = "devbox";

/// The file in the folder of F15's session, which the searches of a handle on another machine
/// list.
const LISTED_FILE: &str = "listed.md";

/// What the `ssh` stand-in writes on stderr before it exits 255, as `ssh` does when a machine
/// refuses the connection.
const SSH_REFUSED: &str = "ssh: connect to host devbox port 22: Connection refused";

/// The stand-in for `ssh`, under the base.
const SSH_STAND_IN: &str = "ssh-replay";

/// The machine of F13, whose broker answers.
const ANSWERING: &str = "answering";

/// The machine of F14, whose relay replays a session server's attach.
const RELAYING: &str = "relaying";

/// The directory F13's broker answers for [`TYPED_PATH`], which differs from it.
const REMOTE_DIR: &str = "/remote/project";

/// The path F13 types, which its broker answers as [`REMOTE_DIR`].
const TYPED_PATH: &str = "~/project";

/// The directory F13's broker lists its saved session in, which differs from [`REMOTE_DIR`].
const SAVED_DIR: &str = "/remote/saved";

/// The machine F14's recorded hello names.
const RECORDER: &str = "recorder";

/// How long F14 waits for each frame of the attach it records.
const RECORD_TIMEOUT: Duration = Duration::from_secs(30);

/// Points `WOLF_STATE_DIR` at [`STATE`], resolves the pinned Neovim and the captive `init.lua`,
/// then enters a fresh canonical base dir and points `WOLF_SSH_BIN` at a stand-in for `ssh`
/// there, once per binary, and returns `init.lua`, canonical. `None` when no Neovim resolves and
/// the skip is allowed.
///
/// The stand-in, written with [`ssh_stand_in`], takes the machine and the remote command. Its
/// frames are the file [`write_frames`] wrote for that machine's relay, for a command that runs
/// [`ATTACH_COMMAND`], else for its broker. With the file there, it writes a line of [`READY`],
/// the file, then reads its input to the end; with none, it writes [`SSH_REFUSED`] on stderr and
/// exits 255, as `ssh` does for a machine that refuses the connection.
///
/// The variable is set first, so the harness leaves it, and the runfiles resolve before the base
/// is entered, since a runfiles path can be relative to the directory left.
fn session_env() -> Option<PathBuf> {
    static INIT_LUA: OnceLock<Option<PathBuf>> = OnceLock::new();
    INIT_LUA
        .get_or_init(|| {
            std::env::set_var("WOLF_STATE_DIR", STATE);
            common::nvim_bin_or_skip()?;
            let path = init_lua_path();
            let init_lua = std::fs::canonicalize(&path)
                .unwrap_or_else(|e| panic!("init.lua {} does not resolve: {e}", path.display()));
            let kept = tempfile::Builder::new()
                .prefix("wolf-hdl")
                .tempdir()
                .expect("failed to create the base dir")
                .keep();
            let base = std::fs::canonicalize(&kept).expect("failed to canonicalize the base dir");
            std::env::set_current_dir(&base).expect("failed to enter the base dir");
            let stand_in = base.join(SSH_STAND_IN);
            let after = format!(
                "case \"$1\" in\n\
                 *{ATTACH_COMMAND}*) frames='{base}/'\"$machine\".attach ;;\n\
                 *) frames='{base}/'\"$machine\".broker ;;\n\
                 esac\n\
                 if [ -f \"$frames\" ]; then\n\
                 printf '%s\\n' '{READY}'\n\
                 cat \"$frames\"\n\
                 exec cat > /dev/null\n\
                 fi\n\
                 printf '%s\\n' '{SSH_REFUSED}' >&2\n\
                 exit 255\n",
                base = base.display(),
            );
            write_executable(&stand_in, ssh_stand_in("", &after).as_bytes());
            std::env::set_var("WOLF_SSH_BIN", &stand_in);
            Some(init_lua)
        })
        .clone()
}

/// A daemon serving a session in `cwd` under [`STATE`], with Neovim over `init_lua`, accepting
/// but not yet run.
fn start_daemon(init_lua: &Path, cwd: &Path) -> SessionDaemon {
    start_daemon_with(init_lua, cwd, ServerOptions::default())
}

/// [`start_daemon`]'s daemon, started with `opts`.
fn start_daemon_with(init_lua: &Path, cwd: &Path, opts: ServerOptions) -> SessionDaemon {
    let cfg = CoreConfig {
        init_lua: init_lua.to_path_buf(),
        cols: DEFAULT_COLS,
        rows: DEFAULT_ROWS,
        cwd: cwd.to_path_buf(),
        terminfo_dir: None,
    };
    SessionDaemon::start(Path::new(STATE), cfg, opts)
        .unwrap_or_else(|e| panic!("SessionDaemon::start failed (is the Neovim valid?): {e:?}"))
}

/// A session daemon run on a thread of its own until its session ends.
struct Daemon {
    session: SessionId,
    serving: Option<JoinHandle<bool>>,
}

impl Daemon {
    /// Starts a daemon as [`start_daemon`] does and runs it.
    fn serve(init_lua: &Path, cwd: &Path) -> Daemon {
        Daemon::run(start_daemon(init_lua, cwd))
    }

    /// Runs `daemon` on a thread of its own.
    fn run(daemon: SessionDaemon) -> Daemon {
        let session = daemon.session();
        Daemon {
            session,
            serving: Some(std::thread::spawn(move || daemon.run())),
        }
    }

    /// Force-ends the session, when it still runs, and joins the daemon's thread.
    fn end(mut self) {
        self.finish();
    }

    /// [`end`](Self::end)'s body, which the drop runs too. A session no forced end reaches is
    /// left running on its thread, rather than joined forever.
    fn finish(&mut self) {
        let Some(serving) = self.serving.take() else {
            return;
        };
        let ended = match registry::connect(Path::new(STATE), self.session) {
            Ok(stream) => end_session(stream, true).is_ok_and(|reply| reply.ended),
            Err(_) => true,
        };
        if ended || serving.is_finished() {
            let _ = serving.join();
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.finish();
    }
}

/// A handle attached to `session` with tab ID `tab`, once its replica holds a frame.
fn attach_handle(session: SessionId, tab: &str) -> WolfCoreHandle {
    let attach = wolf_ffi_attach(session.to_string(), tab.to_owned());
    let handle = attach.take_handle().unwrap_or_else(|| {
        panic!(
            "wolf_ffi_attach to session {session} answered no handle; its error reads {:?}",
            attach.error()
        )
    });
    wait_for_attach(&handle);
    handle
}

/// A handle attached over a connection of its own to `session` through `attach_stream`, with
/// tab ID `tab` and `machine`, once its replica holds a frame.
fn attach_over(session: SessionId, machine: Option<&str>, tab: &str) -> WolfCoreHandle {
    let stream = registry::connect(Path::new(STATE), session)
        .unwrap_or_else(|e| panic!("premise: session {session} must answer a connect: {e:?}"));
    let handle =
        attach_stream(stream, session, machine.map(str::to_owned), tab).unwrap_or_else(|| {
            panic!("attach_stream to session {session} on {machine:?} answered no handle")
        });
    wait_for_attach(&handle);
    handle
}

/// Held by a case from its commit of the shared window state until it read the commit back.
fn commits() -> MutexGuard<'static, ()> {
    static COMMITS: Mutex<()> = Mutex::new(());
    COMMITS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Commits through the bridge one window, [`WINDOW_ID`] at [`WIN_FRAME`], holding the core tab
/// `id`.
fn commit_window(id: &str) {
    wolf_ffi_app_state_begin();
    wolf_ffi_app_state_add_window(
        WINDOW_ID.to_owned(),
        true,
        WIN_FRAME.0,
        WIN_FRAME.1,
        WIN_FRAME.2,
        WIN_FRAME.3,
        0,
    );
    wolf_ffi_app_state_add_core_tab(id.to_owned());
    wolf_ffi_app_state_push_recency(0);
    wolf_ffi_app_state_commit();
}

/// What a store opened afresh on [`STATE`] reads for `tab`, as (session, machine), once
/// `handle` posted its tab and the shared store's write was attempted.
fn read_afresh(handle: &WolfCoreHandle, tab: TabId) -> (Option<SessionId>, Option<String>) {
    handle.sync_panes();
    assert!(
        wolf_ffi_app_state_flush(),
        "premise: the window state's write must be attempted within the flush timeout"
    );
    let fresh = AppStateStore::open(Path::new(STATE));
    let _ = fresh.window_state();
    (fresh.tab_session(tab), fresh.tab_machine(tab))
}

/// The clients `session`'s server lists as attached, or why it did not answer.
fn attached_clients(session: SessionId) -> Result<Vec<ClientInfo>, String> {
    registry::connect(Path::new(STATE), session)
        .map_err(|e| format!("{e:?}"))
        .and_then(|stream| identify(stream).map_err(|e| format!("{e:?}")))
        .map(|hello| hello.clients)
}

/// Asserts that `session` still runs, with no client attached, after the handle's `what`.
fn assert_left_running(session: SessionId, what: &str) {
    let _attached = poll_until(
        &format!(
            "session {session} to answer with no client attached after the handle's {what}, as \
             its attached clients; an error means the session ended or stopped answering, so \
             {what} ended it rather than detaching"
        ),
        || attached_clients(session),
        |clients| clients.as_ref().is_ok_and(Vec::is_empty),
    );
    assert!(
        wolf_ffi_session_running(session.to_string()),
        "wolf_ffi_session_running must read session {session} running after the handle's \
         {what}, which detaches"
    );
}

/// F1. A handle's `shutdown` detaches it, and the session goes on.
#[test]
fn shutdown_detaches_from_a_daemon() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let handle = attach_handle(daemon.session, "");

    handle.shutdown();
    assert_left_running(daemon.session, "shutdown()");
    daemon.end();
}

/// F2. A handle's `kill` detaches it, and the session goes on.
#[test]
fn kill_detaches_from_a_daemon() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let handle = attach_handle(daemon.session, "");

    handle.kill();
    assert_left_running(daemon.session, "kill()");
    daemon.end();
}

/// F3. `end_session` without force refuses an unsaved buffer and leaves the session running;
/// with force it ends the session.
#[test]
fn end_session_refuses_unsaved_then_ends_forced() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let session = daemon.session;
    let handle = attach_handle(session, "");
    handle.send_key(char_key('i'));
    type_str(&handle, UNSAVED);
    handle.send_key(esc_key());
    poll_until(
        &format!("premise: the typed {UNSAVED} to show in the handle's frame"),
        || frame_text(&handle.read_frame()),
        |text| text.contains(UNSAVED),
    );

    let refused = handle.end_session(false);
    assert!(
        !refused.ended() && refused.unsaved(),
        "end_session(false) with an unsaved buffer must answer unsaved and not ended; it \
         answered ended {} and unsaved {}. ended true means the end was sent forced",
        refused.ended(),
        refused.unsaved()
    );
    assert!(
        wolf_ffi_session_running(session.to_string()),
        "session {session} must still run after a refused end"
    );

    let ended = handle.end_session(true);
    assert!(
        ended.ended(),
        "end_session(true) must end the session; it answered ended false, unsaved {}, waiting \
         {} and programs {:?}",
        ended.unsaved(),
        ended.waiting(),
        ended.programs()
    );
    poll(
        &format!("session {session} to stop running once end_session(true) answered ended"),
        || !wolf_ffi_session_running(session.to_string()),
    );
    handle.shutdown();
    daemon.end();
}

/// F16. The ender a handle gives answers `end_session` on another thread as the handle's own
/// does: without force it refuses an unsaved buffer, and with force it ends the session.
#[test]
fn a_session_ender_ends_from_another_thread() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let session = daemon.session;
    let handle = attach_handle(session, "");
    handle.send_key(char_key('i'));
    type_str(&handle, UNSAVED);
    handle.send_key(esc_key());
    poll_until(
        &format!("premise: the typed {UNSAVED} to show in the handle's frame"),
        || frame_text(&handle.read_frame()),
        |text| text.contains(UNSAVED),
    );

    let ender = handle.session_ender();
    let (ended, unsaved) = std::thread::spawn(move || {
        let reply = ender.end_session(false);
        (reply.ended(), reply.unsaved())
    })
    .join()
    .expect("the thread of the unforced end panicked");
    assert!(
        !ended && unsaved,
        "an ender's end_session(false) on another thread, with an unsaved buffer, must answer \
         unsaved and not ended; it answered ended {ended} and unsaved {unsaved}. Both false is \
         FfiEndReply's default"
    );
    assert!(
        wolf_ffi_session_running(session.to_string()),
        "session {session} must still run after an ender's refused end"
    );

    let ender = handle.session_ender();
    let (ended, unsaved, waiting, programs) = std::thread::spawn(move || {
        let reply = ender.end_session(true);
        (
            reply.ended(),
            reply.unsaved(),
            reply.waiting(),
            reply.programs(),
        )
    })
    .join()
    .expect("the thread of the forced end panicked");
    assert!(
        ended,
        "a second ender's end_session(true) on another thread must end the session; it \
         answered ended false, unsaved {unsaved}, waiting {waiting} and programs {programs:?}"
    );
    poll(
        &format!("session {session} to stop running once an ender's end_session(true) answered"),
        || !wolf_ffi_session_running(session.to_string()),
    );
    handle.shutdown();
    daemon.end();
}

/// F5. A server that stops without ending its session, as a crash does, reads as a lost
/// connection and not as an ended session.
#[test]
fn a_stopped_server_reads_lost_not_ended() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = start_daemon(&init_lua, cwd.path());
    let handle = attach_handle(daemon.session(), "");
    assert!(
        !handle.connection_lost() && !handle.session_ended(),
        "premise: an attached handle reads its connection not lost and its session not ended; \
         it reads lost {} and ended {}",
        handle.connection_lost(),
        handle.session_ended()
    );

    drop(daemon);
    let (lost, ended) = poll_until(
        "the handle to read its connection lost or its session ended once its server stopped, \
         as (lost, ended)",
        || (handle.connection_lost(), handle.session_ended()),
        |(lost, ended)| *lost || *ended,
    );
    assert_eq!(
        (lost, ended),
        (true, false),
        "a server that stopped without ending its session must read as a lost connection, not \
         an ended session, as (lost, ended); ended true would close the tab where a reconnect \
         is due"
    );
    handle.shutdown();
}

/// A bridged entry point whose body panics, with the frame shape of a swift-bridge shim calling a
/// guarded `WolfCoreHandle` method, as `panic_guard.rs` declares its own.
extern "C" fn panicking_call(handle: &WolfCoreHandle) {
    guarded(Some(handle), (), || {
        panic!("session_handle: a deliberate panic")
    });
}

/// F7. A panic caught in a call of an attached handle detaches it, and the handle reads its
/// connection lost while the session goes on.
#[test]
fn a_panic_detaches_and_reads_lost() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let handle = attach_handle(daemon.session, "");

    panicking_call(&handle);
    assert!(
        handle.connection_lost(),
        "after a caught panic the attached handle must read its connection lost, so its tab \
         reconnects; it reads lost false and ended {}",
        handle.session_ended()
    );
    assert_left_running(daemon.session, "caught panic");
    daemon.end();
}

/// F8. An attached tab committed through the bridge is written as a reference to its server's
/// session, which a store opened afresh reads back.
#[test]
fn an_attached_tab_is_written_as_its_sessions_reference() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let session = daemon.session;
    let tab = TabId::random();
    let handle = attach_handle(session, &tab.to_string());
    let id = handle.assign_tab_id(tab.to_string());
    assert_eq!(
        id,
        tab.to_string(),
        "premise: assign_tab_id must give the attached handle the tab ID it was handed"
    );
    handle.set_has_folder(true);

    let _commits = commits();
    commit_window(&id);
    let (read, _) = poll_until(
        &format!(
            "premise: a store opened afresh on {STATE} to read a session for tab {tab}, which \
             the commit's write names, as (session, machine); None means the window state holds \
             no reference to it"
        ),
        || read_afresh(&handle, tab),
        |(session, _)| session.is_some(),
    );
    assert_eq!(
        read,
        Some(session),
        "the attached tab {tab} must be written as a reference to its server's session \
         {session}; another session means the store gave the tab one of its own, whose row \
         would stand beside the server's"
    );

    handle.shutdown();
    daemon.end();
}

/// SX17e. An in-process handle's terminals carry the session its tab is saved under in the
/// shared store, which `assign_tab_id` mints.
#[test]
fn an_in_process_handles_terminal_session_id_is_its_tabs_session() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the core's cwd");
    let handle = start_core(&init_lua, cwd.path());
    wait_for_attach(&handle);
    let tab = TabId::random().to_string();
    let id = handle.assign_tab_id(tab.clone());
    let carried = handle.terminal_session_id();
    let saved = wolf_ffi_app_state_tab_session(id.clone());
    assert!(
        !carried.is_empty() && carried == saved,
        "after assign_tab_id({id}), an in-process handle's terminals must carry the session the \
         shared store saves tab {id} under; they carry {carried:?} and the store names {saved:?} \
         (\"\" is none). A store with none means the core's ID was not taken from the store"
    );
    handle.shutdown();
}

/// IP3a. A handle served inside the app, whose server it owns, carries the session its tab is
/// saved under in the shared store, as SX17e's in-process handle does.
#[test]
fn a_served_handles_terminal_session_id_is_its_tabs_session() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the core's cwd");
    let handle = wolf_ffi_start_served(
        init_lua.to_string_lossy().into_owned(),
        cwd.path().to_string_lossy().into_owned(),
        DEFAULT_COLS,
        DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start_served should return a handle (is WOLF_NVIM_BIN a valid nvim?)");
    wait_for_attach(&handle);
    let tab = TabId::random().to_string();
    let id = handle.assign_tab_id(tab.clone());
    let carried = handle.terminal_session_id();
    let saved = wolf_ffi_app_state_tab_session(id.clone());
    assert!(
        !carried.is_empty() && carried == saved,
        "after assign_tab_id({id}), a served handle's terminals must carry the session the shared \
         store saves tab {id} under; they carry {carried:?} and the store names {saved:?} (\"\" \
         is none). A store with none means the handle's ID was not taken from the store"
    );
    handle.shutdown();
}

/// SX17f. An attached handle's terminals carry its server's session.
#[test]
fn an_attached_handles_terminal_session_id_is_its_sessions() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let session = daemon.session;
    let handle = attach_handle(session, &TabId::random().to_string());
    let carried = handle.terminal_session_id();
    assert_eq!(
        carried,
        session.to_string(),
        "an attached handle's terminals must carry its server's session {session}; \"\" means \
         the handle reads no session from its core"
    );
    handle.shutdown();
    daemon.end();
}

/// F15. A handle attached over a session of another machine names the machine, and its file,
/// tree and content searches list the session's file, as its server reads it.
///
/// The content search runs `rg` only where `WOLF_RG_BIN` is set, as under Cargo, so the file and
/// tree searches are the check on every worker.
#[test]
fn a_handle_on_another_machine_names_it_and_searches_its_sessions_files() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    std::fs::write(cwd.path().join(LISTED_FILE), "# listed\n")
        .unwrap_or_else(|e| panic!("failed to write {LISTED_FILE}: {e}"));
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let session = daemon.session;
    let remote = attach_over(session, Some(MACHINE), "");
    assert_eq!(
        (remote.machine(), remote.detaches()),
        (MACHINE.to_owned(), true),
        "the handle attached on {MACHINE} must name it and detach from its session, as \
         (machine, detaches)"
    );

    let files = remote.start_file_search();
    let tree = remote.start_tree_search();
    poll_until(
        &format!(
            "the file search of the handle on {MACHINE} to list {LISTED_FILE}, as its displays"
        ),
        || displays(&files),
        |displays| displays.iter().any(|d| d == LISTED_FILE),
    );
    poll_until(
        &format!(
            "the tree search of the handle on {MACHINE} to hold {LISTED_FILE} at its root, as \
             the root's paths"
        ),
        || {
            tree.children_of(String::new())
                .iter()
                .map(|node| node.rel_path())
                .collect::<Vec<_>>()
        },
        |paths| paths.iter().any(|p| p == LISTED_FILE),
    );
    if std::env::var_os("WOLF_RG_BIN").is_some() {
        let content = remote.start_search("listed".to_owned(), false, false, true);
        poll_until(
            &format!(
                "the content search of the handle on {MACHINE} to find listed on line 1 of \
                 {LISTED_FILE}, as (its rows' text holds the file, its line numbers)"
            ),
            || {
                let projection = content.projection(SEARCH_BUDGET);
                (
                    projection.text().contains(LISTED_FILE),
                    projection.line_numbers(),
                )
            },
            |(holds, lines)| *holds && lines == &[1],
        );
    }

    remote.shutdown();
    daemon.end();
}

/// The character budget F15 reads its content search's rows at, past any line it finds.
const SEARCH_BUDGET: u32 = 200;

/// The most entries [`displays`] asks a search for, past the files any case writes.
const MAX_RESULTS: usize = 200;

/// The entries `search` lists for an empty query, by their display, up to [`MAX_RESULTS`].
fn displays(search: &wolf_ffi::FfiFileSearch) -> Vec<String> {
    search
        .ranked(String::new(), MAX_RESULTS)
        .iter()
        .map(|entry| entry.display())
        .collect()
}

/// F10. A tab on another machine committed through the bridge is written naming the machine,
/// which a store opened afresh and the shared store both answer.
#[test]
fn a_tab_on_another_machine_is_written_naming_it() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let session = daemon.session;
    let tab = TabId::random();
    let handle = attach_over(session, Some(MACHINE), &tab.to_string());
    let id = handle.assign_tab_id(tab.to_string());
    assert_eq!(
        id,
        tab.to_string(),
        "premise: assign_tab_id must give the attached handle the tab ID it was handed"
    );
    handle.set_has_folder(true);

    let _commits = commits();
    commit_window(&id);
    let read = poll_until(
        &format!(
            "premise: a store opened afresh on {STATE} to read a session for tab {tab}, as \
             (session, machine)"
        ),
        || read_afresh(&handle, tab),
        |(session, _)| session.is_some(),
    );
    assert_eq!(
        read,
        (Some(session), Some(MACHINE.to_owned())),
        "a store opened afresh must read tab {tab} on session {session} of {MACHINE}, as \
         (session, machine)"
    );
    assert_eq!(
        wolf_ffi_app_state_tab_machine(id.clone()),
        MACHINE,
        "the shared store must answer {MACHINE} as the machine of tab {id} (\"\" is none)"
    );

    handle.shutdown();
    daemon.end();
}

/// F11. A folder a tab on another machine records is listed with that machine.
#[test]
fn a_folder_a_tab_on_another_machine_records_carries_it() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let handle = attach_over(daemon.session, Some(MACHINE), "");
    let folder = "/srv/f11-project".to_owned();

    handle.record_recent_dir(folder.clone());
    let folders: Vec<(String, String)> = wolf_ffi_recent_folders()
        .iter()
        .map(|recent| (recent.machine(), recent.path()))
        .collect();
    assert!(
        folders.contains(&(MACHINE.to_owned(), folder.clone())),
        "the folder {folder} the handle on {MACHINE} recorded must be listed with {MACHINE}, as \
         (machine, path), \"\" for this machine; the recent folders are {folders:?}"
    );

    handle.shutdown();
    daemon.end();
}

/// F12. Open Remote Folder's and the reconnect's broker calls to a machine `ssh` cannot reach
/// answer with no session, as unreached, with what `ssh` wrote.
#[test]
fn a_machine_ssh_cannot_reach_answers_what_ssh_said() {
    if session_env().is_none() {
        return;
    }
    let opened = wolf_ffi_remote_open(MACHINE.to_owned(), "~/project".to_owned());
    let error = opened.error();
    assert!(
        error.contains(SSH_REFUSED),
        "wolf_ffi_remote_open's error must hold what ssh wrote, {SSH_REFUSED:?}; it is {error:?}"
    );
    assert_eq!(
        (opened.session(), opened.reached()),
        (String::new(), false),
        "wolf_ffi_remote_open of a machine ssh cannot reach must answer no session, unreached, as \
         (session, reached)"
    );

    let checked = wolf_ffi_remote_running(MACHINE.to_owned(), SessionId::random().to_string());
    let error = checked.error();
    assert_eq!(
        (
            checked.running(),
            checked.reached(),
            error.contains(SSH_REFUSED)
        ),
        (false, false, true),
        "wolf_ffi_remote_running of a machine ssh cannot reach must answer not running, \
         unreached, with what ssh wrote, as (running, reached, holds it); its error is {error:?}"
    );
}

/// Writes `frames` as what the `ssh` stand-in of [`session_env`] replays on `machine`'s
/// `channel`, `broker` or `attach`, in the base the binary entered.
fn write_frames(machine: &str, channel: &str, frames: &[u8]) {
    let path = format!("{machine}.{channel}");
    std::fs::write(&path, frames).unwrap_or_else(|e| panic!("failed to write {path}: {e}"));
}

/// `replies` as the frames a broker sends, in order.
fn broker_frames(replies: &[BrokerReply]) -> Vec<u8> {
    let mut frames = Vec::new();
    for reply in replies {
        let value = reply
            .encode()
            .unwrap_or_else(|e| panic!("the broker reply {reply:?} does not encode: {e:?}"));
        wire::write_frame(&mut frames, &value).expect("failed to write a frame into memory");
    }
    frames
}

/// F13 and FH2. Open Remote Folder's and the reconnect's broker calls to a machine whose broker
/// answers carry its answers through the bridge: the directory it checked rather than the typed
/// path, the session it opened and whether it is fresh, whether its listing runs a session and
/// the directory it lists the session in, none for a session it does not list, and the session
/// `ensure` started.
#[test]
fn a_machine_whose_broker_answers_is_answered_through_the_bridge() {
    if session_env().is_none() {
        return;
    }
    let running = SessionId::random();
    let saved = SessionId::random();
    let listed = BrokerReply::Listed {
        sessions: vec![
            SessionListing {
                id: running,
                dir: REMOTE_DIR.to_owned(),
                running: true,
            },
            SessionListing {
                id: saved,
                dir: SAVED_DIR.to_owned(),
                running: false,
            },
        ],
    };
    let replies = [
        BrokerReply::Hello {
            protocol: PROTOCOL_VERSION,
        },
        BrokerReply::CheckedDir {
            dir: Some(REMOTE_DIR.to_owned()),
        },
        BrokerReply::OpenedDir(Opened {
            session: running,
            fresh: true,
        }),
        listed.clone(),
        listed.clone(),
        listed,
        BrokerReply::Ensured { started: false },
    ];
    write_frames(ANSWERING, "broker", &broker_frames(&replies));

    let opened = wolf_ffi_remote_open(ANSWERING.to_owned(), TYPED_PATH.to_owned());
    assert_eq!(
        (
            opened.dir(),
            opened.session(),
            opened.fresh(),
            opened.reached(),
            opened.error()
        ),
        (
            REMOTE_DIR.to_owned(),
            running.to_string(),
            true,
            true,
            String::new()
        ),
        "wolf_ffi_remote_open of {TYPED_PATH} on {ANSWERING} must answer the directory its broker \
         checked, the session it opened, fresh, reached and no error, as (dir, session, fresh, \
         reached, error); \"\" is none"
    );

    for (session, runs, dir) in [(running, true, REMOTE_DIR), (saved, false, SAVED_DIR)] {
        let checked = wolf_ffi_remote_running(ANSWERING.to_owned(), session.to_string());
        assert_eq!(
            (
                checked.running(),
                checked.dir(),
                checked.reached(),
                checked.error()
            ),
            (runs, dir.to_owned(), true, String::new()),
            "wolf_ffi_remote_running of session {session}, which {ANSWERING}'s broker lists with \
             running {runs} in {dir}, must answer it so, reached with no error, as (running, dir, \
             reached, error); dir \"\" means the listed directory is dropped, and another \
             listed directory that another row's was taken"
        );
    }
    let unlisted = SessionId::random();
    let checked = wolf_ffi_remote_running(ANSWERING.to_owned(), unlisted.to_string());
    assert_eq!(
        (checked.running(), checked.dir(), checked.reached()),
        (false, String::new(), true),
        "wolf_ffi_remote_running of session {unlisted}, which {ANSWERING}'s broker does not list, \
         must answer not running with dir \"\", reached, as (running, dir, reached); a dir \
         means another row's was taken"
    );

    let ensured = wolf_ffi_remote_ensure(
        ANSWERING.to_owned(),
        running.to_string(),
        REMOTE_DIR.to_owned(),
    );
    assert_eq!(
        (ensured.session(), ensured.reached(), ensured.error()),
        (running.to_string(), true, String::new()),
        "wolf_ffi_remote_ensure of session {running} on {ANSWERING}, which its broker ensured, \
         must answer the session, reached with no error, as (session, reached, error); \"\" is \
         none"
    );
}

/// The frames `session`'s server sends a client that says hello with no tab, its hello then
/// its attach, as a server writes them.
fn record_attach(session: SessionId) -> Vec<u8> {
    let mut stream = registry::connect(Path::new(STATE), session)
        .unwrap_or_else(|e| panic!("premise: session {session} must answer a connect: {e:?}"));
    stream
        .set_read_timeout(Some(RECORD_TIMEOUT))
        .expect("failed to set the recording's read timeout");
    let hello = ClientMessage::Hello(Hello {
        machine: RECORDER.to_owned(),
        protocol: PROTOCOL_VERSION,
        tab: None,
    })
    .encode()
    .expect("a client hello must encode");
    wire::write_frame(&mut stream, &hello).expect("failed to send the recording's hello");
    let mut frames = Vec::new();
    let mut decoded = Vec::new();
    for _ in 0..2 {
        let frame = wire::read_frame(&mut stream).unwrap_or_else(|e| {
            panic!("premise: session {session} must answer a hello with two frames: {e}")
        });
        decoded.push(ServerMessage::decode(frame.clone()));
        wire::write_frame(&mut frames, &frame).expect("failed to write a frame into memory");
    }
    assert!(
        matches!(
            decoded.as_slice(),
            [Ok(ServerMessage::Hello(_)), Ok(ServerMessage::Attach(_))]
        ),
        "premise: session {session} must answer a hello with its hello then its attach; the two \
         frames decode as hello {} and attach {}",
        matches!(decoded.first(), Some(Ok(ServerMessage::Hello(_)))),
        matches!(decoded.get(1), Some(Ok(ServerMessage::Attach(_))))
    );
    frames
}

/// F14. A handle attached through another machine's relay names the machine and detaches from
/// its session, as one attached over a local socket with the machine named does.
#[test]
fn a_handle_attached_through_another_machines_relay_names_it() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let daemon = Daemon::serve(&init_lua, cwd.path());
    let session = daemon.session;
    let hello = [BrokerReply::Hello {
        protocol: PROTOCOL_VERSION,
    }];
    write_frames(RELAYING, "broker", &broker_frames(&hello));
    write_frames(RELAYING, "attach", &record_attach(session));

    let attach = wolf_ffi_attach_remote(
        RELAYING.to_owned(),
        session.to_string(),
        TabId::random().to_string(),
    );
    let handle = attach.take_handle().unwrap_or_else(|| {
        panic!(
            "wolf_ffi_attach_remote of session {session} on {RELAYING} answered no handle; its \
             error reads {:?}",
            attach.error()
        )
    });
    assert_eq!(
        (handle.machine(), handle.detaches()),
        (RELAYING.to_owned(), true),
        "the handle attached through {RELAYING}'s relay must name it and detach from its \
         session, as (machine, detaches); \"\" is no machine"
    );

    handle.shutdown();
    daemon.end();
}

/// A press of `key` with no modifier.
fn pressed(key: Key) -> InputEvent {
    InputEvent::Key(KeyEvent {
        key,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    })
}

/// F17. An attach to a session whose server speaks another protocol version answers no handle,
/// saying the server's version is another; the session's unforced restart is refused for its
/// unsaved buffer with no error, and the forced one ends the session, then fails to start it
/// again, saying why.
///
/// The restart is given a `wolf` that does not exist, since no `wolf` binary is built for this
/// crate's tests: the end succeeds and only the start fails.
#[test]
fn an_attach_of_another_version_answers_it_and_its_restart_says_why() {
    let Some(init_lua) = session_env() else {
        return;
    };
    let cwd = tempfile::tempdir().expect("failed to create the session's cwd");
    let other = PROTOCOL_VERSION + 1;
    let daemon = Daemon::run(start_daemon_with(
        &init_lua,
        cwd.path(),
        ServerOptions {
            protocol: other,
            ..ServerOptions::default()
        },
    ));
    let session = daemon.session;
    let stream = registry::connect(Path::new(STATE), session)
        .unwrap_or_else(|e| panic!("premise: session {session} must answer a connect: {e:?}"));
    let client = SessionClient::connect(
        stream,
        Arc::new(|| {}),
        ClientOptions {
            protocol: other,
            ..ClientOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("premise: a client of protocol {other} must attach: {e:?}"));
    client.send_input(pressed(Key::Char('i')));
    for c in UNSAVED.chars() {
        client.send_input(pressed(Key::Char(c)));
    }
    client.send_input(pressed(Key::Esc));
    poll_until(
        &format!("premise: the typed {UNSAVED} to show on row 0 of the client of protocol {other}"),
        || client.read_snapshot().active_grid().row_text(0),
        |row| row.contains(UNSAVED),
    );
    client.detach();
    let _detached = poll_until(
        &format!("premise: session {session} to list no client once the client detached"),
        || attached_clients(session),
        |clients| clients.as_ref().is_ok_and(Vec::is_empty),
    );

    let attach = wolf_ffi_attach(session.to_string(), TabId::random().to_string());
    let error = attach.error();
    let other_version = attach.other_version();
    let handle = attach.take_handle();
    assert!(
        other_version && error.contains(&format!("protocol {other}")) && handle.is_none(),
        "wolf_ffi_attach to a server of protocol {other} must answer no handle, other_version() \
         true and an error naming protocol {other}; it answered other_version() {other_version}, \
         error {error:?} and a handle {}",
        handle.is_some()
    );

    let refused = wolf_ffi_session_restart(
        "/nonexistent/wolf".to_owned(),
        String::new(),
        session.to_string(),
        false,
    );
    assert_eq!(
        (refused.ended(), refused.unsaved(), refused.error()),
        (false, true, String::new()),
        "the unforced restart of session {session}, whose buffer is unsaved, must be refused for \
         it with no error, as (ended, unsaved, error); ended true means it was sent forced, and \
         both false with an error that the server gave no answer"
    );

    let forced = wolf_ffi_session_restart(
        "/nonexistent/wolf".to_owned(),
        String::new(),
        session.to_string(),
        true,
    );
    assert!(
        !forced.error().is_empty(),
        "the forced restart of session {session}, with a wolf that does not exist, must answer \
         why the session did not start again; it answered ended {} and error \"\"",
        forced.ended()
    );
    poll(
        &format!("the daemon of protocol {other} to stop serving once the forced restart ended it"),
        || daemon.serving.as_ref().is_some_and(JoinHandle::is_finished),
    );
    daemon.end();
}

//! Real-Neovim tests of a handle attached to a session server through `wolf_ffi_attach`, against
//! `specs/application-state.md` §9 and `specs/sessions.md`, "The client": the handle's `shutdown`,
//! its `kill` and a caught panic in one of its calls detach it and leave the session running;
//! `end_session` refuses an unsaved buffer unless forced, and a forced one ends the session; a
//! server that stops reads as a lost connection, not an ended session; an attached tab is written
//! as a reference to its server's session; and the session ID a handle's terminals carry is its
//! server's when attached, and in process or served inside the app the one the shared store saves
//! its tab under.
//!
//! Each case of an attached handle serves a session from a `SessionDaemon` in process, on a socket
//! under the state dir [`STATE`], relative to a short base the binary enters once
//! ([`session_env`]), for the reason
//! `notes/crates-wolf-core-tests-decisions.md#relative-socket-paths` gives. A [`Daemon`] serves
//! on a thread of its own, as `wolf internal-server` does, so its socket goes once its session
//! ends, and its drop force-ends a session still running, a panic's included.
//!
//! The binary is its own because it sets the process-global `WOLF_STATE_DIR`, once, before any
//! helper can point it at the hermetic dir, and the shared app-state store opens there.
//!
//! ## Premises about the components
//!
//! - `session::identify` attaches nothing, so asking a session who is attached changes nothing,
//!   and it fails on the socket of a session that has ended, whose daemon has stopped accepting.
//! - Typing into the startup buffer leaves it modified and unsaved, as `session_client.rs` in
//!   wolf-core measures.

mod common;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread::JoinHandle;

use common::{
    char_key, esc_key, frame_text, init_lua_path, poll, poll_until, start_core, type_str,
    wait_for_attach, DEFAULT_COLS, DEFAULT_ROWS,
};
use wolf_core::session::protocol::ClientInfo;
use wolf_core::session::{end_session, identify, registry, SessionDaemon};
use wolf_core::{AppStateStore, CoreConfig, ServerOptions, SessionId, TabId};
use wolf_ffi::{
    guarded, wolf_ffi_app_state_add_core_tab, wolf_ffi_app_state_add_window,
    wolf_ffi_app_state_begin, wolf_ffi_app_state_commit, wolf_ffi_app_state_flush,
    wolf_ffi_app_state_push_recency, wolf_ffi_app_state_tab_session, wolf_ffi_attach,
    wolf_ffi_session_running, wolf_ffi_start_served, WolfCoreHandle,
};

/// The state dir, relative to the base [`session_env`] enters.
const STATE: &str = "s";

/// Text typed into a buffer to leave it unsaved; nothing else on screen holds it.
const UNSAVED: &str = "QXUNSAVEDQX";

/// The ID of the window F8 commits.
const WINDOW_ID: &str = "3c2b1a09-8f7e-4d6c-9b5a-4f3e2d1c0b9a";

/// The frame of the window F8 commits, as (x, y, width, height).
const WIN_FRAME: (f64, f64, f64, f64) = (100.0, 200.0, 800.0, 600.0);

/// Points `WOLF_STATE_DIR` at [`STATE`], resolves the pinned Neovim and the captive `init.lua`,
/// then enters a fresh canonical base dir, once per binary, and returns `init.lua`, canonical.
/// `None` when no Neovim resolves and the skip is allowed.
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
            Some(init_lua)
        })
        .clone()
}

/// A daemon serving a session in `cwd` under [`STATE`], with Neovim over `init_lua`, accepting
/// but not yet run.
fn start_daemon(init_lua: &Path, cwd: &Path) -> SessionDaemon {
    let cfg = CoreConfig {
        init_lua: init_lua.to_path_buf(),
        cols: DEFAULT_COLS,
        rows: DEFAULT_ROWS,
        cwd: cwd.to_path_buf(),
        terminfo_dir: None,
    };
    SessionDaemon::start(Path::new(STATE), cfg, ServerOptions::default())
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
        let daemon = start_daemon(init_lua, cwd);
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
    let handle = wolf_ffi_attach(session.to_string(), tab.to_owned())
        .unwrap_or_else(|| panic!("wolf_ffi_attach to session {session} answered no handle"));
    wait_for_attach(&handle);
    handle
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
    wolf_ffi_app_state_add_core_tab(id);
    wolf_ffi_app_state_push_recency(0);
    wolf_ffi_app_state_commit();

    let read = poll_until(
        &format!(
            "premise: a store opened afresh on {STATE} to read a session for tab {tab}, which \
             the commit's write names; None means the window state holds no reference to it"
        ),
        || {
            handle.sync_panes();
            assert!(
                wolf_ffi_app_state_flush(),
                "premise: the window state's write must be attempted within the flush timeout"
            );
            let fresh = AppStateStore::open(Path::new(STATE));
            let _ = fresh.window_state();
            fresh.tab_session(tab)
        },
        Option::is_some,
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

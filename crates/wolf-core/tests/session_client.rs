//! Real-Neovim tests of a session server and its clients beyond the replica: what the frozen
//! hello and `end` answer, how a server answers a client of another protocol version, and the
//! routes a `SessionClient` takes for commands, waits, the saved tab, a request that changes the
//! layout, and the working directory; and that a search a client or a closed connection ends
//! ends on the server.
//!
//! Each case starts a `SessionServer` in process, with a `SessionClient` on it where the case
//! drives one, and speaks to it on further connections through `session::identify`,
//! `session::end_session` or a raw connection.
//!
//! ## Premises about the components
//!
//! - At an interactive `/bin/sh`'s prompt `terminal_list` reports no program running in its
//!   terminal, and while `sleep` runs from it one, as `terminal_list.rs` measures.
//! - Typing into the startup buffer leaves it modified and unsaved, and a terminal makes no
//!   buffer unsaved; each case that rests on either asserts it before it relies on it.
//! - `:bd` of the waited buffer in the tab's only window ends a `wolf --wait` with `0`, the
//!   status `specs/cli-and-file-open.md` gives a closed buffer, as `wolf_wait.rs`'s `bd_exits_0`
//!   asserts.

mod common;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use common::{
    busy_terminal, config, config_in, ex_command, fresh_cwd, hermetic_state_dir, insert_text,
    interactive_sh, join_within, open_session, poll_until, run_line, serve, split_by_op,
    start_served_panes, wait_for_text, wait_running, wake_channel, RawConnection, Served,
    DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::app_state::{Frame, Tab, TabEntry, WindowEntry};
use wolf_core::session::protocol::{
    Call, ClientInfo, ClientMessage, End, Hello, HelloReply, ServerMessage, PROTOCOL_VERSION,
};
use wolf_core::session::{end_session, identify};
use wolf_core::{
    AppStateStore, ClientOptions, Command, CoreApi, InputEvent, Liveness, OpenClient, OpenListener,
    OpenReply, OpenRequest, PaneOp, ServerOptions, SessionClient, SessionId, SessionServer,
    SplitOrientation, TabId, TerminalTarget, WakeFn, WindowId,
};

/// A terminal split beside the current window.
const SPLIT_CURRENT: TerminalTarget = TerminalTarget::Split {
    win: 0,
    orientation: SplitOrientation::Vertical,
};

/// How long a test waits for the store's writer.
const STORE_FLUSH: Duration = Duration::from_secs(10);

/// The frame of the window C7 submits to its store.
const FRAME: Frame = Frame {
    x: Some(10.0),
    y: Some(20.0),
    width: 800.0,
    height: 600.0,
};

/// Makes a canonical temp dir and enters it, once per binary, so that an `OpenListener`'s socket
/// path can be relative and short: on regina's macOS worker no path under the temp dir fits
/// `OPEN_SOCKET_PATH_MAX`, and `/tmp` is refused (`notes/gates.sh.md#temporary-directory`).
///
/// Every case calls it first, so that none runs while the working directory changes.
fn enter_base() {
    static BASE: Once = Once::new();
    BASE.call_once(|| {
        let kept = tempfile::Builder::new()
            .prefix("wolf-session")
            .tempdir()
            .expect("failed to create the base temp dir")
            .keep();
        let dir = std::fs::canonicalize(&kept).expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&dir).expect("failed to enter the base dir");
    });
}

/// A fresh state dir for an `OpenListener`, relative to the dir [`enter_base`] entered, that
/// does not exist yet.
fn short_state_dir() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    PathBuf::from(format!("s{}", COUNTER.fetch_add(1, Ordering::Relaxed)))
}

/// A fresh canonical cwd.
fn canonical_cwd() -> PathBuf {
    std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd")
}

/// A server on a core in `cwd` with `opts`, and a client connected to it.
fn serve_in(cwd: PathBuf, opts: ServerOptions) -> Served {
    serve(config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS), opts)
}

/// `session::identify` on a fresh connection to `server`.
fn identify_server(server: &SessionServer) -> HelloReply {
    let stream = server.connect().expect("SessionServer::connect failed");
    identify(stream).unwrap_or_else(|e| panic!("session::identify failed: {e:?}"))
}

/// C1. `identify` answers the server's protocol, session and canonical directory, lists an
/// attached client by its machine and tab, and names the program of a terminal running one.
#[test]
fn identify_answers_the_session_its_clients_and_running_programs() {
    enter_base();
    let cwd = canonical_cwd();
    let session = SessionId::random();
    let served = serve_in(
        cwd.clone(),
        ServerOptions {
            session,
            ..ServerOptions::default()
        },
    );

    let reply = identify_server(&served.server);
    assert!(
        reply.protocol == PROTOCOL_VERSION
            && reply.session == session
            && Path::new(&reply.dir) == cwd.as_path(),
        "identify must answer protocol {PROTOCOL_VERSION}, session {session} and the core's \
         canonical directory {}; it answered protocol {}, session {} and {:?}",
        cwd.display(),
        reply.protocol,
        reply.session,
        reply.dir
    );

    let tab = TabId::random();
    let (wake, _other_waiter) = wake_channel();
    let stream = served
        .server
        .connect()
        .expect("SessionServer::connect failed");
    let _other = SessionClient::connect(
        stream,
        wake,
        ClientOptions {
            tab: Some(tab),
            machine: "m".to_owned(),
            ..ClientOptions::default()
        },
    )
    .expect("a second SessionClient::connect failed");
    let listed = ClientInfo {
        machine: "m".to_owned(),
        tab: Some(tab),
    };
    poll_until(
        &served.waiter,
        "identify to list the attached client of machine m by its machine and tab; the last \
         observed is the list it answered",
        || identify_server(&served.server).clients,
        |clients| clients.contains(&listed),
    );

    let idle = open_session(&served.client, TerminalTarget::Window(0), interactive_sh());
    run_line(&served.client, idle, "echo idle-$((3+3))");
    wait_for_text(&served.client, &served.waiter, idle, "idle-6");
    busy_terminal(&served.client, &served.waiter, SPLIT_CURRENT);
    wait_running(&served.client, &served.waiter, idle, false);
    let programs = identify_server(&served.server).programs;
    assert_eq!(
        programs.len(),
        1,
        "with one terminal at its prompt and one running sleep, identify must name one program; \
         it named {programs:?}. Two means a terminal at its prompt counts, none that the running \
         one does not"
    );

    served.end();
}

/// C2. `end` without force refuses while a buffer is unsaved, and the session goes on; with force
/// it ends the session, the server joins, and the client reads the session as dead.
#[test]
fn end_refuses_an_unsaved_buffer_unless_forced() {
    enter_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    insert_text(&served.client, &served.waiter, "unsaved words");
    poll_until(
        &served.waiter,
        "premise: the typed text to show on row 0",
        || served.client.read_snapshot().active_grid().row_text(0),
        |row| row.contains("unsaved words"),
    );

    let stream = served
        .server
        .connect()
        .expect("SessionServer::connect failed");
    let refused = end_session(stream, false)
        .unwrap_or_else(|e| panic!("session::end_session without force failed: {e:?}"));
    assert!(
        !refused.ended && refused.unsaved && !refused.waiting,
        "end without force on a session with an unsaved buffer must answer ended false and \
         unsaved true, with no wait on the user; it answered {refused:?}"
    );

    insert_text(&served.client, &served.waiter, "still editing");
    poll_until(
        &served.waiter,
        "the session refused an end to keep taking edits through the client",
        || served.client.read_snapshot().active_grid().row_text(0),
        |row| row.contains("still editing"),
    );

    let stream = served
        .server
        .connect()
        .expect("SessionServer::connect failed");
    let ended = end_session(stream, true)
        .unwrap_or_else(|e| panic!("session::end_session with force failed: {e:?}"));
    assert!(
        ended.ended,
        "end with force must end the session; it answered {ended:?}"
    );
    let Served {
        client,
        waiter,
        server,
    } = served;
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of a forced end that answered ended"
    );
    poll_until(
        &waiter,
        "the client's liveness to read Dead once the server ended the session and closed its \
         connections",
        || client.liveness(),
        |l| *l == Liveness::Dead,
    );
}

/// C3. `end` without force refuses while a terminal runs a program, with nothing unsaved.
#[test]
fn end_refuses_a_running_program_unless_forced() {
    enter_base();
    common::pin_default_shell();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    busy_terminal(&served.client, &served.waiter, TerminalTarget::Window(0));

    let stream = served
        .server
        .connect()
        .expect("SessionServer::connect failed");
    let refused = end_session(stream, false)
        .unwrap_or_else(|e| panic!("session::end_session without force failed: {e:?}"));
    assert!(
        !refused.unsaved && !refused.waiting,
        "premise: a session whose only change is a terminal has nothing unsaved and no wait on \
         the user, so only the running program can refuse the end; it answered {refused:?}"
    );
    assert!(
        !refused.ended && !refused.programs.is_empty(),
        "end without force while a terminal runs sleep must answer ended false and name the \
         program; it answered {refused:?}"
    );
    served.end();
}

/// Sends a hello of the protocol after [`PROTOCOL_VERSION`] on a fresh raw connection to
/// `server`, and returns the connection with the server's answer.
fn future_hello(server: &SessionServer) -> (RawConnection, HelloReply) {
    let mut raw = RawConnection::connect(server);
    raw.send(&ClientMessage::Hello(Hello {
        machine: "future".to_owned(),
        protocol: PROTOCOL_VERSION + 1,
        tab: None,
    }));
    match raw.read() {
        ServerMessage::Hello(reply) => (raw, reply),
        other => panic!("a server must answer any hello with its own; got {other:?}"),
    }
}

/// C4. A server answers a client of another protocol version with its own version and no
/// attach, then ends on its `end`; and it closes such a connection on any other message.
#[test]
fn a_mismatched_hello_gets_the_servers_version_and_only_end() {
    enter_base();
    let server = SessionServer::start(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default())
        .expect("SessionServer::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    let (mut raw, reply) = future_hello(&server);
    assert_eq!(
        reply.protocol, PROTOCOL_VERSION,
        "a server must answer a hello of another version with its own"
    );
    raw.send(&ClientMessage::End(End { force: true }));
    let answer = raw.read_frame().map(ServerMessage::decode);
    assert!(
        matches!(&answer, Ok(Ok(ServerMessage::Ended(reply))) if reply.ended),
        "after a hello of another version, a forced end must be answered ended true, with no \
         attach before it; got {answer:?}. An end of file means the server closed the \
         connection after its hello"
    );
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of the forced end it answered"
    );

    let other = SessionServer::start(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default())
        .expect("SessionServer::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    let (mut raw, _) = future_hello(&other);
    raw.send(&ClientMessage::Op(Call::Paste {
        text: "from the future".to_owned(),
    }));
    let next = raw.read_frame();
    assert!(
        matches!(&next, Err(e) if matches!(e.kind(), ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset)),
        "after a hello of another version, a message other than end must find the connection \
         closed; the next read gave {next:?}. A timeout means the server kept it open"
    );
}

/// C5. A command typed in Neovim reaches the client's command queue.
#[test]
fn a_command_typed_in_neovim_reaches_the_client() {
    enter_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    ex_command(&served.client, "WolfCloseWindow");
    let mut drained: Vec<Command> = Vec::new();
    poll_until(
        &served.waiter,
        "the CloseWindow command :WolfCloseWindow queues to reach the client's drain_commands",
        || {
            drained.extend(served.client.drain_commands());
            drained.clone()
        },
        |drained| drained.contains(&Command::CloseWindow),
    );
    served.end();
}

/// C6. A `wolf --wait` handed to the client ends with a closed buffer's status once the waited
/// buffer is closed through the client.
#[test]
fn a_wait_handed_to_the_client_ends_when_its_buffer_closes() {
    enter_base();
    let cwd = canonical_cwd();
    let file = cwd.join("waited.md");
    std::fs::write(&file, "# waited\n").expect("failed to write waited.md");
    let served = serve_in(cwd, ServerOptions::default());

    let state = short_state_dir();
    let noop: WakeFn = std::sync::Arc::new(|| {});
    let listener = OpenListener::bind(&state, noop)
        .unwrap_or_else(|e| panic!("OpenListener::bind failed: {e:?}"));
    let mut command =
        OpenClient::connect(&state).unwrap_or_else(|e| panic!("OpenClient::connect failed: {e:?}"));
    command
        .set_read_timeout(Some(FLUSH_TIMEOUT))
        .expect("set_read_timeout failed");
    command
        .send(&OpenRequest {
            path: Some(file.clone()),
            wait: true,
            session_id: None,
            ..OpenRequest::default()
        })
        .expect("sending the waiting request failed");
    let taken = command.read_reply();
    assert!(
        matches!(taken, Ok(Some(OpenReply::Taken))),
        "premise: the listener answers a waiting request Taken first; got {taken:?}"
    );

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let wait = loop {
        if let Some(taken) = listener.drain_taken().into_iter().next() {
            break taken
                .wait
                .expect("premise: a waiting request drains holding its OpenWait");
        }
        assert!(
            Instant::now() < deadline,
            "premise: the listener queued the waiting request within {FLUSH_TIMEOUT:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    };

    served.client.place_file(file.clone(), None, Some(wait));
    poll_until(
        &served.waiter,
        "the waited file to be current through the client",
        || served.client.read_snapshot().current_file.clone(),
        |current| current.as_deref() == Some(file.as_path()),
    );
    ex_command(&served.client, "bd");
    let ended = command.read_reply();
    assert!(
        matches!(ended, Ok(Some(OpenReply::WaitEnded { status: 0 }))),
        "closing the waited buffer through the client must end the command's wait with 0, a \
         closed buffer's status; got {ended:?}. A status of 1 that came before the :bd means \
         the wait ended without its buffer closing; a timeout that it never ended"
    );
    served.end();
}

/// The tab the store wrote for its one window, after a flush; `None` when no window was written.
fn written(store: &AppStateStore) -> Option<Tab> {
    assert!(
        store.flush(STORE_FLUSH),
        "flush must return true within {STORE_FLUSH:?}: the writer never attempted the write"
    );
    store
        .window_state()
        .and_then(|state| state.windows.into_iter().next())
        .and_then(|window| window.tabs.into_iter().next())
}

/// Whether `tab` holds a pane on `file`.
fn holds_file(tab: &Tab, file: &Path) -> bool {
    let file = file.to_string_lossy();
    tab.content
        .root
        .as_ref()
        .is_some_and(|root| root.panes().iter().any(|pane| pane.path() == file))
}

/// C7. A client handed a store saves its tab there under the given ID, as a core does.
#[test]
fn the_client_saves_its_tab_to_the_store_it_is_handed() {
    enter_base();
    let cwd = canonical_cwd();
    let file = cwd.join("saved.md");
    std::fs::write(&file, "# saved\n").expect("failed to write saved.md");
    let served = serve_in(cwd, ServerOptions::default());
    let state = tempfile::tempdir_in(hermetic_state_dir())
        .expect("failed to create the store's dir in the throwaway state dir");
    let store = AppStateStore::open(state.path());
    let id = TabId::random();
    served.client.save_tab_to(store.clone(), id);
    store.submit(
        vec![WindowEntry {
            id: WindowId::random(),
            frame: FRAME,
            active_tab: 0,
            minimized: false,
            tabs: vec![TabEntry::Core(id)],
        }],
        vec![vec![0]],
    );

    served
        .client
        .send_input(InputEvent::Open { path: file.clone() });
    poll_until(
        &served.waiter,
        "the client's saved_tab to carry its ID and the opened file",
        || served.client.saved_tab(),
        |tab| {
            tab.as_ref()
                .is_some_and(|tab| tab.id == id && holds_file(tab, &file))
        },
    );
    poll_until(
        &served.waiter,
        "the store to hold the client's tab under its ID with the opened file",
        || written(&store),
        |tab| {
            tab.as_ref()
                .is_some_and(|tab| tab.id == id && holds_file(tab, &file))
        },
    );
    served.end();
}

/// C8. A pane operation the client sends as a request, as Toggle Zoom, returns once the server
/// applied it, so the layout read right after it holds its effect.
#[test]
fn a_pane_op_through_the_client_is_in_the_layout_when_it_returns() {
    enter_base();
    let (client, waiter, _cwd, _layout) = start_served_panes();
    let (_second, layout) = split_by_op(&client, &waiter, SplitOrientation::Vertical);
    assert!(
        layout.zoomed.is_none() && layout.leaves().len() == 2,
        "premise: two panes, none zoomed; the layout is {layout:?}"
    );
    client.pane_op(PaneOp::ToggleZoom);
    let layout = client.pane_layout();
    assert!(
        layout.zoomed.is_some(),
        "pane_layout() read right after pane_op(ToggleZoom) returned must have a zoomed pane, \
         since the request returns once the server applied it; the layout is {layout:?}"
    );
    client.shutdown().expect("shutdown should be Ok");
}

/// C9. A `:cd` typed through the client moves its live working directory.
#[test]
fn a_typed_cd_moves_the_clients_live_cwd() {
    enter_base();
    let cwd = canonical_cwd();
    let sub = cwd.join("sub");
    std::fs::create_dir(&sub).expect("failed to create the subdirectory");
    let served = serve_in(cwd.clone(), ServerOptions::default());
    poll_until(
        &served.waiter,
        "premise: live_cwd() to read the starting directory",
        || served.client.live_cwd(),
        |dir| dir.as_deref() == Some(cwd.as_path()),
    );
    ex_command(&served.client, &format!("cd {}", sub.display()));
    poll_until(
        &served.waiter,
        "live_cwd() to read the subdirectory after the typed :cd",
        || served.client.live_cwd(),
        |dir| dir.as_deref() == Some(sub.as_path()),
    );
    served.end();
}

/// C10. `:WolfOpenRemoteFolder`, `:WolfSessions` and `:WolfEndSession` typed in a session's
/// Neovim each reach the client's command queue as their own command, so the client's front-end
/// runs them.
#[test]
fn the_session_commands_typed_in_neovim_reach_the_client() {
    enter_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    for (ex, expected) in [
        ("WolfOpenRemoteFolder", Command::OpenRemoteFolder),
        ("WolfSessions", Command::Sessions),
        ("WolfEndSession", Command::EndSession),
    ] {
        ex_command(&served.client, ex);
        let mut drained: Vec<Command> = Vec::new();
        let drained = poll_until(
            &served.waiter,
            &format!("the {expected:?} command :{ex} queues to reach the client's drain_commands"),
            || {
                drained.extend(served.client.drain_commands());
                drained.clone()
            },
            |drained| drained.contains(&expected),
        );
        assert_eq!(
            drained,
            vec![expected],
            "the client must drain exactly [{expected:?}] after :{ex}; it drained {drained:?} \
             (an extra command means the server sent one this case did not type)"
        );
    }
    served.end();
}

/// TE3. `:WolfToggleEditInPlace` typed in a session's Neovim reaches the client's command queue
/// as Toggle Edit in Place, the route of the other `:Wolf…` commands.
#[test]
fn the_toggle_edit_in_place_ex_command_reaches_the_client() {
    enter_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    ex_command(&served.client, "WolfToggleEditInPlace");
    let mut drained: Vec<Command> = Vec::new();
    let drained = poll_until(
        &served.waiter,
        "the ToggleEditInPlace command :WolfToggleEditInPlace queues to reach the client's \
         drain_commands",
        || {
            drained.extend(served.client.drain_commands());
            drained.clone()
        },
        |drained| drained.contains(&Command::ToggleEditInPlace),
    );
    assert_eq!(
        drained,
        vec![Command::ToggleEditInPlace],
        "the client must drain exactly [ToggleEditInPlace] after :WolfToggleEditInPlace; it \
         drained {drained:?} (an extra command means the server sent one this case did not type)"
    );
    served.end();
}

/// A wake that does nothing, for a search whose updates a case reads by polling.
fn no_wake() -> WakeFn {
    Arc::new(|| {})
}

/// SX28. A search a client ends, by dropping its handle, ends on its server, and so does every
/// search of a connection that closes; a handle dropped after its client is gone does not panic.
#[test]
fn a_search_a_client_ends_or_a_closed_connection_ends_on_its_server() {
    enter_base();
    let served = serve_in(canonical_cwd(), ServerOptions::default());
    let Served {
        client,
        waiter,
        server,
    } = served;
    assert_eq!(
        server.served_searches(),
        0,
        "premise: a server whose client started no search runs none for it"
    );

    let search = client.start_file_search(no_wake());
    poll_until(
        &waiter,
        "the server to run the one search the client started, as 1",
        || server.served_searches(),
        |count| *count == 1,
    );
    drop(search);
    poll_until(
        &waiter,
        "the server to run no search once the client dropped its handle, as 0; 1 is the server \
         still running the dropped search",
        || server.served_searches(),
        |count| *count == 0,
    );

    let held = client.start_file_search(no_wake());
    poll_until(
        &waiter,
        "the server to run the held search, as 1",
        || server.served_searches(),
        |count| *count == 1,
    );
    drop(client);
    poll_until(
        &waiter,
        "the server to run no search once the client's connection closed, as 0; 1 is the server \
         still running the closed connection's search",
        || server.served_searches(),
        |count| *count == 0,
    );
    drop(held);

    let stream = server.connect().expect("SessionServer::connect failed");
    let ended = end_session(stream, true)
        .unwrap_or_else(|e| panic!("session::end_session with force failed: {e:?}"));
    assert!(
        ended.ended,
        "end with force must end the session; it answered {ended:?}"
    );
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of a forced end that answered ended"
    );
    drop(waiter);
}

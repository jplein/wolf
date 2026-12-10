//! Real-Neovim tests of attaching to, detaching from and ending a session, against
//! `specs/sessions.md`: `ended` reaching every attached client, from an `end` or a `kill`, a
//! detach leaving the session and its unsaved buffer, a refused `end` answering its sender alone,
//! the driver and the commands sent to it alone, and a client's tab posted under its own ID; and,
//! in a `wolf internal-server`, `:q` on the tab's last pane detaching unasked, the
//! `:qa` family ending the session or refusing a running program, and `WOLF_SESSION_SERVER`
//! staying out of the server's shells (`specs/init-lua-contract.md`, "Ending from Neovim" in
//! `specs/sessions.md`).
//!
//! The cases of the server endpoint and the client run a `SessionServer` in process, with clients
//! on it. The cases of a quit typed in Neovim run a `wolf internal-server --foreground` child
//! ([`ServerChild`]), since only that process marks its Neovim a session server's, under a state
//! dir relative to the base the binary entered once ([`enter_server_base`]). Every case enters
//! that base first, so none runs while the working directory changes.
//!
//! ## Premises about the components
//!
//! - Typing into the startup buffer leaves it modified and unsaved, and a terminal makes no buffer
//!   unsaved, as `session_client.rs` measures.
//! - At an interactive `/bin/sh`'s prompt `terminal_list` reports no program running in its
//!   terminal, and while `sleep` runs from it one, as `terminal_list.rs` measures.
//! - A server's core carries the tab ID of the client that called `save_tab_to` last, so every
//!   client's `saved_tab` reads that ID. [`a_client_posts_its_tab_under_its_own_id`] asserts it
//!   before it relies on it.
//! - A terminal's shell inherits its server's environment but what the launch record names, as
//!   `session_server.rs` measures for the runtime the server takes from beside its binary.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    busy_terminal, config, config_in, enter_server_base, ex_command, insert_text, internal_server,
    join_within, open_session, pin_default_shell, poll_until, probe_values, serve, server_cwd,
    server_state_dir, settle_for, sh_script, wake_channel, wolf_bin, FlushWaiter, Served,
    ServerChild, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT,
};
use wolf_core::app_state::{Frame, Tab, TabEntry, WindowEntry};
use wolf_core::{
    AppStateStore, ClientOptions, Command, CoreApi, InputEvent, ServerOptions, SessionClient,
    SessionServer, TabId, TerminalTarget, UnsavedAnswer, WindowId,
};

/// How long a case watches for something that must not arrive, after what it waits for arrived.
const ABSENCE_SETTLE: Duration = Duration::from_millis(1000);

/// How long a case waits for its stores' writers.
const STORE_FLUSH: Duration = Duration::from_secs(10);

/// The frame of the window each store in [`a_client_posts_its_tab_under_its_own_id`] is given.
const FRAME: Frame = Frame {
    x: Some(10.0),
    y: Some(20.0),
    width: 800.0,
    height: 600.0,
};

/// Text typed into a buffer to leave it unsaved; nothing else on screen holds it.
const UNSAVED: &str = "QXUNSAVEDQX";

/// A second client of `served`'s server, with its own waiter, once its replica holds the first
/// flush.
fn second_client(served: &Served) -> (SessionClient, FlushWaiter) {
    client_of(&served.server)
}

/// A client of `server`, with its own waiter, once its replica holds the first flush.
fn client_of(server: &SessionServer) -> (SessionClient, FlushWaiter) {
    let (wake, waiter) = wake_channel();
    let stream = server.connect().expect("SessionServer::connect failed");
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .unwrap_or_else(|e| panic!("another SessionClient::connect failed: {e:?}"));
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    (client, waiter)
}

/// The text of `core`'s toast, its lines joined with `\n`.
fn toast_of<C: CoreApi + ?Sized>(core: &C) -> String {
    let snap = core.read_snapshot();
    snap.toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A foreground `wolf internal-server` in a fresh directory, under a fresh state dir.
fn start_server_child() -> ServerChild {
    let state = server_state_dir();
    ServerChild::start(
        internal_server(&wolf_bin(), &state, &server_cwd(), None),
        &state,
    )
}

/// Types [`UNSAVED`] into `client`'s current buffer and waits for it on row 0.
fn leave_unsaved(client: &SessionClient, waiter: &FlushWaiter) {
    insert_text(client, waiter, UNSAVED);
    poll_until(
        waiter,
        &format!("premise: the typed {UNSAVED} to show on row 0"),
        || client.read_snapshot().active_grid().row_text(0),
        |row| row.contains(UNSAVED),
    );
}

/// N1. A session ended through one client's `end` reaches another attached client as ended, not
/// as a dropped connection.
#[test]
fn ended_reaches_every_client() {
    enter_server_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = second_client(&served);
    assert!(
        !b.ended() && b.connected(),
        "premise: an attached client of a running session reads not ended and connected; it \
         reads ended {} and connected {}",
        b.ended(),
        b.connected()
    );

    let Served {
        client: a,
        waiter: _a_waiter,
        server,
    } = served;
    let reply = a
        .end(true)
        .unwrap_or_else(|e| panic!("client A's forced end failed: {e:?}"));
    assert!(
        reply.ended,
        "client A's forced end must answer ended; it answered {reply:?}"
    );
    poll_until(
        &b_waiter,
        "client B to read the session ended and its connection gone, as (ended, connected); \
         (false, false) means B saw only the connection drop, so the server sent `ended` to A \
         alone",
        || (b.ended(), b.connected()),
        |seen| *seen == (true, false),
    );
    drop(a);
    drop(b);
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of a forced end that answered ended"
    );
}

/// N2. An `end` refused for an unsaved buffer answers its sender, which stays attached, and a
/// forced `end` after it ends the session.
#[test]
fn a_refused_end_answers_its_sender_and_keeps_the_session() {
    enter_server_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    leave_unsaved(&served.client, &served.waiter);

    let refused = served
        .client
        .end(false)
        .unwrap_or_else(|e| panic!("end(false) failed: {e:?}"));
    assert!(
        !refused.ended && refused.unsaved,
        "end(false) with an unsaved buffer must answer unsaved and not ended; it answered \
         {refused:?}. ended true means the end was sent forced"
    );
    settle_for(&served.waiter, ABSENCE_SETTLE);
    assert!(
        served.client.connected() && !served.client.ended(),
        "after a refused end the client must stay attached and read the session not ended; it \
         reads connected {} and ended {}",
        served.client.connected(),
        served.client.ended()
    );

    let Served {
        client,
        waiter: _waiter,
        server,
    } = served;
    let ended = client
        .end(true)
        .unwrap_or_else(|e| panic!("end(true) failed: {e:?}"));
    assert!(
        ended.ended,
        "end(true) after the refusal must end the session; it answered {ended:?}"
    );
    drop(client);
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of a forced end that answered ended"
    );
}

/// N16. A session killed through one client's `kill` reaches another attached client as ended,
/// not as a dropped connection, as N1's `end` does.
#[test]
fn a_kill_reaches_every_client_as_ended() {
    enter_server_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = second_client(&served);
    assert!(
        !b.ended() && b.connected(),
        "premise: an attached client of a running session reads not ended and connected; it \
         reads ended {} and connected {}",
        b.ended(),
        b.connected()
    );

    let Served {
        client: a,
        waiter: _a_waiter,
        server,
    } = served;
    a.kill();
    poll_until(
        &b_waiter,
        "client B to read the session ended and its connection gone after A's kill, as (ended, \
         connected); (false, false) means B saw only the connection drop, so a kill sent no \
         `ended`, and a tab on B would offer to restart a session killed on purpose",
        || (b.ended(), b.connected()),
        |seen| *seen == (true, false),
    );
    drop(b);
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of a kill"
    );
}

/// N17. A client that detaches leaves the session running with its unsaved buffer: a client
/// that attaches after it reads the typed text and an unsaved answer.
#[test]
fn a_detach_leaves_the_session_and_its_unsaved_buffer() {
    enter_server_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    leave_unsaved(&served.client, &served.waiter);

    let Served {
        client: a,
        waiter: a_waiter,
        server,
    } = served;
    a.detach();
    drop(a_waiter);

    let (b, b_waiter) = client_of(&server);
    poll_until(
        &b_waiter,
        &format!(
            "client B, attached after A detached, to read A's typed {UNSAVED} on row 0; a row \
             without it means the detach discarded the edit or B reached another Neovim"
        ),
        || b.read_snapshot().active_grid().row_text(0),
        |row| row.contains(UNSAVED),
    );
    let unsaved = b.request_unsaved();
    assert_eq!(
        unsaved,
        UnsavedAnswer::Unsaved,
        "the session must still hold A's unsaved buffer after A detached; Clean means the detach \
         wrote or discarded it, and NoAnswer that the session's Neovim is gone"
    );

    b.shutdown().expect("B's shutdown, a forced end, failed");
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of its last client's shutdown"
    );
}

/// N3. The client that attached last drives; another takes the driver back with `drive`; and
/// when the driver detaches, the remaining client drives again.
#[test]
fn the_newest_client_drives_and_the_driver_can_be_taken_back() {
    enter_server_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = second_client(&served);
    let Served {
        client: a,
        waiter: a_waiter,
        server,
    } = served;

    poll_until(
        &b_waiter,
        "with B attached after A, A not to drive and B to drive, as (A, B); (true, true) means \
         no attach claimed the driver",
        || (a.is_driver(), b.is_driver()),
        |seen| *seen == (false, true),
    );

    a.take_driver();
    poll_until(
        &a_waiter,
        "after A's take_driver, A to drive and B not, as (A, B); (false, true) means `drive` \
         claimed nothing",
        || (a.is_driver(), b.is_driver()),
        |seen| *seen == (true, false),
    );

    a.detach();
    poll_until(
        &b_waiter,
        "after the driver A detached, B, the client left, to drive; false means the driver was \
         not handed over",
        || b.is_driver(),
        |driver| *driver,
    );

    drop(a_waiter);
    b.shutdown()
        .expect("the remaining client's shutdown, a forced end, failed");
    assert!(
        join_within(server, FLUSH_TIMEOUT),
        "the server must join within {FLUSH_TIMEOUT:?} of its last client's shutdown"
    );
}

/// N4. A command typed in Neovim reaches the driver alone.
#[test]
fn commands_reach_the_driver_alone() {
    enter_server_base();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = second_client(&served);
    poll_until(
        &b_waiter,
        "premise: B, attached last, to drive and A not, as (A, B)",
        || (served.client.is_driver(), b.is_driver()),
        |seen| *seen == (false, true),
    );
    let earlier = served.client.drain_commands();

    ex_command(&b, "WolfGoToFile");
    let mut drained: Vec<Command> = Vec::new();
    poll_until(
        &b_waiter,
        "the GoToFile command :WolfGoToFile queues to reach the driver B's drain_commands",
        || {
            drained.extend(b.drain_commands());
            drained.clone()
        },
        |drained| drained.contains(&Command::GoToFile),
    );
    settle_for(&served.waiter, ABSENCE_SETTLE);
    let reached_a = served.client.drain_commands();
    assert!(
        !reached_a.contains(&Command::GoToFile),
        "A, which does not drive, must be sent no command; within {ABSENCE_SETTLE:?} of B's \
         GoToFile it drained {reached_a:?}, and before the command {earlier:?}"
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// The tab `store` wrote for its one window, after a flush; `None` when no window was written.
fn first_written_tab(store: &AppStateStore) -> Option<Tab> {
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
fn shows_file(tab: &Tab, file: &Path) -> bool {
    let file = file.to_string_lossy();
    tab.content
        .root
        .as_ref()
        .is_some_and(|root| root.panes().iter().any(|pane| pane.path() == file))
}

/// A store in a fresh directory of the throwaway state dir, with one window naming tab `id`.
fn store_naming(id: TabId) -> (tempfile::TempDir, AppStateStore) {
    let dir = tempfile::tempdir_in(common::hermetic_state_dir())
        .expect("failed to create a store's dir in the throwaway state dir");
    let store = AppStateStore::open(dir.path());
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
    (dir, store)
}

/// N15. Two clients each saving the session's tab to a store of its own: once B called
/// `save_tab_to` last, A still writes the tab under A's ID.
#[test]
fn a_client_posts_its_tab_under_its_own_id() {
    enter_server_base();
    let cwd = server_cwd();
    let file = cwd.join("posted.md");
    std::fs::write(&file, "# posted\n").expect("failed to write posted.md");
    let served = serve(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let (b, b_waiter) = second_client(&served);
    let (id_a, id_b) = (TabId::random(), TabId::random());
    let (_dir_a, store_a) = store_naming(id_a);
    let (_dir_b, store_b) = store_naming(id_b);
    served.client.save_tab_to(store_a.clone(), id_a);
    b.save_tab_to(store_b.clone(), id_b);

    b.send_input(InputEvent::Open { path: file.clone() });
    poll_until(
        &served.waiter,
        &format!(
            "premise: A's saved_tab to carry B's ID {id_b}, the ID the server's core was given \
             last, with the opened file; A's own ID is {id_a}"
        ),
        || served.client.saved_tab(),
        |tab| {
            tab.as_ref()
                .is_some_and(|tab| tab.id == id_b && shows_file(tab, &file))
        },
    );
    let written = poll_until(
        &served.waiter,
        "A's store to write its window's tab with the opened file",
        || first_written_tab(&store_a),
        |tab| tab.as_ref().is_some_and(|tab| shows_file(tab, &file)),
    );
    let written_id = written.map(|tab| tab.id);
    assert_eq!(
        written_id,
        Some(id_a),
        "A's store must write the tab under A's ID {id_a}, the ID its window names; B's ID \
         {id_b} means A posted the session's tab with the ID B gave the server's core"
    );

    drop(b);
    drop(b_waiter);
    drop(store_b);
    served.end();
}

/// N5. In a session server's Neovim, `:q` on the tab's last pane with an unsaved buffer closes
/// the tab with no check, and the buffer stays modified in the session.
#[test]
fn a_servers_last_pane_quit_detaches_unasked() {
    enter_server_base();
    let server = start_server_child();
    let (client, waiter) = server.client();
    leave_unsaved(&client, &waiter);

    ex_command(&client, "q");
    let mut drained: Vec<Command> = Vec::new();
    poll_until(
        &waiter,
        "`:q` on the last pane to queue CloseTab with no unsaved check, as (drained commands, \
         toast); a toast holding E37 means the quit checked the unsaved buffer and refused",
        || {
            drained.extend(client.drain_commands());
            (drained.clone(), toast_of(&client))
        },
        |(drained, _)| drained.contains(&Command::CloseTab),
    );
    settle_for(&waiter, ABSENCE_SETTLE);
    let toast = toast_of(&client);
    assert!(
        !toast.contains("E37") && !toast.contains("E162"),
        "`:q` in a session server must refuse nothing; the toast reads {toast:?}"
    );
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let modified = probe_values(&client, &["&modified"], &probe_dir.path().join("modified"));
    assert_eq!(
        modified,
        vec!["1".to_owned()],
        "the buffer must stay modified in the session after `:q` detached its tab; 0 means the \
         quit wrote or discarded it"
    );

    drop(client);
    drop(waiter);
    server.end();
}

/// N6. In a session server's Neovim, `:qa` with a terminal running a program refuses, naming the
/// program, and the session goes on; `:qa!` then ends it, and the server exits 0.
#[test]
fn a_servers_qa_refuses_a_running_program_and_qa_bang_ends() {
    enter_server_base();
    pin_default_shell();
    let mut server = start_server_child();
    let (client, waiter) = server.client();
    busy_terminal(&client, &waiter, TerminalTarget::Window(0));

    ex_command(&client, "qa");
    let (connected, ended, toast) = poll_until(
        &waiter,
        "`:qa` with sleep running to show a refusal naming sleep, or to end the session, as \
         (connected, ended, toast); a timeout while connected means no refusal was shown",
        || (client.connected(), client.ended(), toast_of(&client)),
        |(connected, ended, toast)| !*connected || *ended || toast.contains("sleep"),
    );
    assert!(
        connected && !ended,
        "`:qa` while a terminal runs sleep must leave the session running; the client reads \
         connected {connected} and ended {ended}, so the end was not refused"
    );
    assert!(
        toast.contains("sleep"),
        "the refused `:qa` must name the running program sleep; the toast reads {toast:?}"
    );

    ex_command(&client, "qa!");
    poll_until(
        &waiter,
        "`:qa!` to end the session, as the client's (ended, connected); (false, true) means \
         the server took no end from Neovim",
        || (client.ended(), client.connected()),
        |seen| seen.0,
    );
    let status = server.wait_exit(FLUSH_TIMEOUT);
    assert!(
        status.is_some_and(|s| s.success()),
        "the server must exit 0 within {FLUSH_TIMEOUT:?} of `:qa!`; its exit status is \
         {status:?} (None is still running), and its stderr reads:\n{}",
        server.stderr_text()
    );
}

/// N7. In a session server's Neovim, `:qa` with nothing unsaved and no program running ends the
/// session, and the server exits 0.
#[test]
fn a_clean_qa_ends_the_session() {
    enter_server_base();
    let mut server = start_server_child();
    let (client, waiter) = server.client();

    ex_command(&client, "qa");
    let mut drained: Vec<Command> = Vec::new();
    let (ended, _, _) = poll_until(
        &waiter,
        "`:qa` to end the session, as the client's (ended, connected, drained commands); a \
         CloseTab drained means `:qa` closed the tab as outside a server",
        || {
            drained.extend(client.drain_commands());
            (client.ended(), client.connected(), drained.clone())
        },
        |(ended, _, drained)| *ended || drained.contains(&Command::CloseTab),
    );
    assert!(
        ended,
        "a clean `:qa` in a session server must end the session; drained {drained:?}"
    );
    let status = server.wait_exit(FLUSH_TIMEOUT);
    assert!(
        status.is_some_and(|s| s.success()),
        "the server must exit 0 within {FLUSH_TIMEOUT:?} of `:qa`; its exit status is \
         {status:?} (None is still running), and its stderr reads:\n{}",
        server.stderr_text()
    );
}

/// N13. A session server marks its own Neovim with `WOLF_SESSION_SERVER`, and no terminal's
/// shell inherits it.
#[test]
fn a_servers_marker_stays_out_of_its_shells() {
    enter_server_base();
    let server = start_server_child();
    let (client, waiter) = server.client();
    let case: PathBuf = server_cwd();

    let marked = probe_values(&client, &["$WOLF_SESSION_SERVER"], &case.join("marker"));
    assert_eq!(
        marked,
        vec!["1".to_owned()],
        "premise: the server's Neovim must see WOLF_SESSION_SERVER=1, or the shell's lack of it \
         proves nothing"
    );

    let env_file = case.join("shell-env");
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
        .filter(|l| l.starts_with("WOLF_SESSION_SERVER="))
        .collect();
    assert!(
        leaked.is_empty(),
        "a terminal's shell must not inherit the server's WOLF_SESSION_SERVER; its environment \
         holds {leaked:?}"
    );

    drop(client);
    drop(waiter);
    server.end();
}

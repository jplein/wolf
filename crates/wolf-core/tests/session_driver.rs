//! Real-Neovim tests of the session's driver with two clients on one server
//! (`specs/sessions.md`, "The driver"): input making its sender the driver while a call that is
//! not input claims nothing, the session's sizes and appearance following the driver and dropped
//! from a client that does not drive, a command reaching the client that typed it, a terminal's
//! mouse and scroll events read at their sender's cell size, and an `end` that claims nothing,
//! whether a client's own or one from a connection that only ends the session.
//!
//! Each case runs a `SessionServer` in process with a `SessionClient` A on its first connection,
//! and a second `SessionClient` B or a [`RawConnection`] R. R reads its messages in order and
//! skips those a case does not look for, the server's digests among them. A round trip on R
//! ([`round_trip`]) ends once the server has applied every message R sent before it.
//!
//! ## Premises about the components
//!
//! - `&columns` reads the cols of the last resize the core applied, and the start size
//!   [`DEFAULT_COLS`] before any, as `nvim_restart.rs` measures with its `STALE_COLS`.
//! - `&background` reads `light` after `set_background(false)` and `dark` by default, as
//!   `appearance.rs` measures through a marker that branches on `&background ==# 'light'`.
//! - A [`common::open_cat`] session that printed `"\033[?1000h\033[?1006h"`, at 10 by 20 pixel
//!   cells, reports a left press at the centre of cell (2, 3) as `^[[<0;3;4M` and a one-line
//!   wheel up there as `^[[<64;3;4M`, as `terminal_input.rs` measures.
//! - [`probe_values`] and [`ex_command`] type keys, which are input, so a case probes only through
//!   the client that already drives.
//! - Typing into the startup buffer leaves it modified and unsaved, as `session_client.rs`
//!   measures.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{
    cat_output, config, ex_command, frame_of, insert_text, interactive_sh, key, open_cat,
    open_session, poll_frame, poll_until, probe_values, serve, settle_for, term_key, wake_channel,
    FlushWaiter, RawConnection, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT,
};
use wolf_core::session::end_session;
use wolf_core::session::protocol::{Call, ClientMessage, ServerMessage};
use wolf_core::{
    ClientOptions, Command, CoreApi, Key, MouseButton, ScrollDirection, ServerOptions,
    SessionClient, SessionServer, TerminalId, TerminalMouseEvent, TerminalMouseKind,
    TerminalScrollEvent, TerminalTarget,
};

/// How long a case watches for something that must not arrive, after what it waits for arrived.
const ABSENCE_SETTLE: Duration = Duration::from_millis(1000);

/// Text typed into a buffer to leave it unsaved; nothing else on screen holds it.
const UNSAVED: &str = "QXDRIVERUNSAVEDQX";

/// The width a terminal is given in the cases that size one: not the default 80, so the frame
/// shows when the size has been applied.
const TERMINAL_COLS: u16 = 81;

/// The rows a terminal is given with [`TERMINAL_COLS`].
const TERMINAL_ROWS: u16 = 24;

/// The prelude that turns on a [`open_cat`] session's mouse tracking with SGR reports.
const TRACKING: &str = "\\033[?1000h\\033[?1006h";

/// The pixel position, in B's 20 by 40 cells, of the centre of cell (2, 3).
const AT_B_CELL: (f32, f32) = (50.0, 140.0);

/// A client of `server`, with its own waiter, once its replica holds the first flush.
fn client_of(server: &SessionServer) -> (SessionClient, FlushWaiter) {
    let (wake, waiter) = wake_channel();
    let stream = server.connect().expect("SessionServer::connect failed");
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .unwrap_or_else(|e| panic!("another SessionClient::connect failed: {e:?}"));
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    (client, waiter)
}

/// Whether A and B each read itself the driver, as `(A, B)`.
fn drivers(a: &SessionClient, b: &SessionClient) -> (bool, bool) {
    (a.is_driver(), b.is_driver())
}

/// Polls until A and B read themselves the driver as `want`, `(A, B)`; `desc` says why.
fn poll_drivers(
    waiter: &FlushWaiter,
    a: &SessionClient,
    b: &SessionClient,
    want: (bool, bool),
    desc: &str,
) {
    poll_until(waiter, desc, || drivers(a, b), |seen| *seen == want);
}

/// Sends `ignorecase` as request `id` on `raw` and reads until its reply, returning every message
/// that came before it. The server applies a connection's messages in order, so once the reply
/// arrives every message `raw` sent before the request has been applied.
fn round_trip(raw: &mut RawConnection, id: u64) -> Vec<ServerMessage> {
    raw.send(&ClientMessage::Request {
        id,
        call: Call::Ignorecase,
    });
    let mut before = Vec::new();
    loop {
        match raw.read() {
            ServerMessage::Reply { id: got, .. } if got == id => return before,
            other => before.push(other),
        }
    }
}

/// `&columns` and `&background`, read through `client`, which must drive, into `dir`.
fn columns_and_background(client: &SessionClient, dir: &Path) -> Vec<String> {
    probe_values(client, &["&columns", "&background"], &dir.join("probe"))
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

/// What a cat session `id` printed once some output shows through `client` and a settle passed.
fn cat_report(client: &SessionClient, waiter: &FlushWaiter, id: TerminalId, desc: &str) -> String {
    poll_frame(client, waiter, id, desc, |frame| {
        !cat_output(frame).is_empty()
    });
    settle_for(waiter, ABSENCE_SETTLE);
    cat_output(&frame_of(client, id))
}

/// A tracking cat session opened through A, which drives, and sized by A to [`TERMINAL_COLS`] at
/// 10 by 20 pixel cells; then B, which does not drive, gives the terminal 20 by 40 pixel cells.
fn cat_sized_by_both(
    a: &SessionClient,
    a_waiter: &FlushWaiter,
    b: &SessionClient,
    b_waiter: &FlushWaiter,
) -> TerminalId {
    a.take_driver();
    poll_drivers(
        a_waiter,
        a,
        b,
        (true, false),
        "premise: after A's take_driver, A to drive and B not, as (A, B)",
    );
    let id = open_cat(a, a_waiter, TerminalTarget::Window(0), TRACKING);
    a.resize_terminal(id, TERMINAL_COLS, TERMINAL_ROWS, 10, 20);
    poll_frame(
        a,
        a_waiter,
        id,
        "premise: the cat session to take A's width",
        |frame| frame.cols == TERMINAL_COLS,
    );
    b.resize_terminal(id, TERMINAL_COLS, TERMINAL_ROWS, 20, 40);
    poll_until(
        b_waiter,
        "premise: B to hold the cat session's frame",
        || b.terminal_frame(id).is_some(),
        |held| *held,
    );
    id
}

/// DR1. A client that does not drive becomes the driver when it sends input, to Neovim or to a
/// terminal, and stays as it is when it sends a call that is neither input nor a size.
#[test]
fn input_makes_its_sender_the_driver() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = client_of(&served.server);
    let a = &served.client;
    poll_drivers(
        &b_waiter,
        a,
        &b,
        (false, true),
        "premise: with B attached after A, A not to drive and B to drive, as (A, B)",
    );

    a.set_ui_focus(true);
    let _ = a.ignorecase();
    assert!(
        !a.is_driver(),
        "A, which does not drive, sent set_ui_focus and an ignorecase request; once the request \
         answered, A must still not drive, and it reads itself the driver"
    );

    a.send_input(key(Key::Esc));
    poll_drivers(
        &served.waiter,
        a,
        &b,
        (true, false),
        "after A, which did not drive, sent an Esc key, A to drive and B not, as (A, B)",
    );

    let id = open_session(a, TerminalTarget::Window(0), interactive_sh());
    b.terminal_key(id, term_key(Key::Char('x')));
    poll_drivers(
        &b_waiter,
        a,
        &b,
        (false, true),
        "after B, which did not drive, sent a key to a terminal, B to drive and A not, as (A, B)",
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// DR2. The session takes its size and appearance from the driver: a client's that does not
/// drive have no effect, and a client that becomes the driver gives the session its own.
#[test]
fn sizes_and_appearance_follow_the_driver() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = client_of(&served.server);
    let a = &served.client;
    poll_drivers(
        &b_waiter,
        a,
        &b,
        (false, true),
        "premise: with B attached after A, A not to drive and B to drive, as (A, B)",
    );
    let probes = tempfile::tempdir().expect("failed to create the probe dir");
    let (a_cols, b_cols) = (DEFAULT_COLS + 10, DEFAULT_COLS + 20);

    b.resize(b_cols, DEFAULT_ROWS + 6);
    b.set_background(true);
    a.resize(a_cols, DEFAULT_ROWS + 4);
    a.set_background(false);
    let seen = columns_and_background(&b, probes.path());
    assert_eq!(
        seen,
        vec![b_cols.to_string(), "dark".to_owned()],
        "with B driving, the session's [&columns, &background] must be B's [{b_cols}, dark], \
         not A's [{a_cols}, light]; A, which does not drive, resized and set light after B"
    );

    a.send_input(key(Key::Esc));
    poll_until(
        &served.waiter,
        "A to drive after its Esc",
        || a.is_driver(),
        |driver| *driver,
    );
    let seen = columns_and_background(a, probes.path());
    assert_eq!(
        seen,
        vec![a_cols.to_string(), "light".to_owned()],
        "once A drives, the session's [&columns, &background] must be the [{a_cols}, light] A \
         gave while it did not drive, not B's [{b_cols}, dark]"
    );

    b.send_input(key(Key::Esc));
    poll_until(
        &b_waiter,
        "B to drive again after its Esc",
        || b.is_driver(),
        |driver| *driver,
    );
    let seen = columns_and_background(&b, probes.path());
    assert_eq!(
        seen,
        vec![b_cols.to_string(), "dark".to_owned()],
        "once B drives again, the session's [&columns, &background] must be B's [{b_cols}, \
         dark] again, not A's [{a_cols}, light]"
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// DR3. A connection that does not drive sizes nothing: its `resize`, `set_background` and
/// `resize_terminal` leave the session's size, appearance and terminal as the driver left them.
#[test]
fn a_client_that_does_not_drive_sizes_nothing() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (mut raw, _hello, _attach) = RawConnection::attach(&served.server, "R");
    let a = &served.client;
    a.send_input(key(Key::Esc));
    poll_until(
        &served.waiter,
        "premise: A to drive after its Esc, R having attached after it",
        || a.is_driver(),
        |driver| *driver,
    );
    let probes = tempfile::tempdir().expect("failed to create the probe dir");

    let r_cols = DEFAULT_COLS + 10;
    raw.send(&ClientMessage::Op(Call::Resize {
        cols: r_cols,
        rows: DEFAULT_ROWS + 4,
    }));
    raw.send(&ClientMessage::Op(Call::SetBackground { dark: false }));
    round_trip(&mut raw, 1);
    let seen = columns_and_background(a, probes.path());
    assert_eq!(
        seen,
        vec![DEFAULT_COLS.to_string(), "dark".to_owned()],
        "R, which does not drive, sent a resize to {r_cols} cols and set_background light, and \
         the server applied both; the session's [&columns, &background] must stay the start's \
         [{DEFAULT_COLS}, dark]"
    );

    let id = open_session(a, TerminalTarget::Window(0), interactive_sh());
    a.resize_terminal(id, TERMINAL_COLS, TERMINAL_ROWS, 10, 20);
    poll_frame(
        a,
        &served.waiter,
        id,
        "premise: the terminal to take A's width",
        |frame| frame.cols == TERMINAL_COLS,
    );
    raw.send(&ClientMessage::Op(Call::ResizeTerminal {
        id,
        cols: 50,
        rows: 10,
        cell_w_px: 10,
        cell_h_px: 20,
    }));
    round_trip(&mut raw, 2);
    settle_for(&served.waiter, ABSENCE_SETTLE);
    let cols = frame_of(a, id).cols;
    assert_eq!(
        cols, TERMINAL_COLS,
        "R, which does not drive, resized the terminal to 50 cols, and the server applied it; \
         {ABSENCE_SETTLE:?} later the terminal must keep A's {TERMINAL_COLS} cols"
    );

    drop(raw);
    served.end();
}

/// DR4. A command raised by a key a client that did not drive typed reaches that client, and no
/// other.
#[test]
fn a_command_reaches_the_client_that_typed_it() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = client_of(&served.server);
    let a = &served.client;
    poll_drivers(
        &b_waiter,
        a,
        &b,
        (false, true),
        "premise: with B attached after A, A not to drive and B to drive, as (A, B)",
    );
    let earlier = (a.drain_commands(), b.drain_commands());

    ex_command(a, "WolfGoToFile");
    let mut drained: Vec<Command> = Vec::new();
    poll_until(
        &served.waiter,
        "the GoToFile command A's :WolfGoToFile queues to reach A, which typed it while B drove",
        || {
            drained.extend(a.drain_commands());
            drained.clone()
        },
        |drained| drained.contains(&Command::GoToFile),
    );
    settle_for(&b_waiter, ABSENCE_SETTLE);
    let reached_b = b.drain_commands();
    assert!(
        !reached_b.contains(&Command::GoToFile),
        "B must be sent no command A typed; within {ABSENCE_SETTLE:?} of A's GoToFile B drained \
         {reached_b:?}, and before the command (A, B) drained {earlier:?}"
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// DR5. A terminal click from a client lands on the cell that client showed under the pointer,
/// read at the cell size it gave the terminal, though another client sized the terminal last.
#[test]
fn a_terminal_click_lands_at_its_senders_cell() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = client_of(&served.server);
    let id = cat_sized_by_both(&served.client, &served.waiter, &b, &b_waiter);

    b.terminal_mouse(
        id,
        TerminalMouseEvent {
            kind: TerminalMouseKind::Press,
            button: Some(MouseButton::Left),
            x: AT_B_CELL.0,
            y: AT_B_CELL.1,
            shift: false,
            ctrl: false,
            alt: false,
        },
    );
    let report = cat_report(&b, &b_waiter, id, "the report of B's left press");
    assert_eq!(
        report, "^[[<0;3;4M",
        "B's left press at the centre of its cell (2, 3), at its 20 by 40 pixel cells, must be \
         reported at cell (2, 3); ^[[<0;6;8M is the press read at A's 10 by 20 pixel cells"
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// DR6. A terminal wheel scroll from a client lands on the cell that client showed under the
/// pointer, as DR5's click does.
#[test]
fn a_terminal_wheel_lands_at_its_senders_cell() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = client_of(&served.server);
    let id = cat_sized_by_both(&served.client, &served.waiter, &b, &b_waiter);

    b.terminal_scroll(
        id,
        TerminalScrollEvent {
            direction: ScrollDirection::Up,
            lines: 1,
            x: AT_B_CELL.0,
            y: AT_B_CELL.1,
            shift: false,
            ctrl: false,
            alt: false,
        },
    );
    let report = cat_report(&b, &b_waiter, id, "the report of B's wheel scroll");
    assert_eq!(
        report, "^[[<64;3;4M",
        "B's one-line wheel up at the centre of its cell (2, 3), at its 20 by 40 pixel cells, \
         must be reported at cell (2, 3); ^[[<64;6;8M is the wheel read at A's 10 by 20 pixel \
         cells"
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// DR7. `session::end_session`, a connection that only ends the session, takes the driver from
/// no attached client, even when its `end` is refused.
#[test]
fn a_connection_that_only_ends_claims_nothing() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    leave_unsaved(&served.client, &served.waiter);
    let (mut raw, _hello, _attach) = RawConnection::attach(&served.server, "R");

    let stream = served
        .server
        .connect()
        .expect("SessionServer::connect failed");
    let reply = end_session(stream, false)
        .unwrap_or_else(|e| panic!("end_session on the in-process server failed: {e:?}"));
    assert!(
        !reply.ended && reply.unsaved,
        "premise: end_session(false) with an unsaved buffer must answer unsaved and not ended; \
         it answered {reply:?}"
    );

    let before = round_trip(&mut raw, 1);
    let lost: Vec<&ServerMessage> = before
        .iter()
        .filter(|m| matches!(m, ServerMessage::Driver(false)))
        .collect();
    assert!(
        lost.is_empty(),
        "R, the driver, must be told it lost the driver by no message before the reply to a \
         request sent once end_session returned; of {} messages before the reply, {} were \
         driver false",
        before.len(),
        lost.len()
    );

    drop(raw);
    served.end();
}

/// DR8. A client's own `end`, refused for an unsaved buffer, does not make it the driver.
#[test]
fn a_clients_own_end_claims_nothing() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    leave_unsaved(&served.client, &served.waiter);
    let (b, b_waiter) = client_of(&served.server);
    let a = &served.client;
    poll_drivers(
        &b_waiter,
        a,
        &b,
        (false, true),
        "premise: with B attached after A, A not to drive and B to drive, as (A, B)",
    );

    let reply = a
        .end(false)
        .unwrap_or_else(|e| panic!("A's end(false) failed: {e:?}"));
    assert!(
        !reply.ended,
        "premise: A's end(false) with an unsaved buffer must answer not ended; it answered \
         {reply:?}"
    );
    assert!(
        !a.is_driver(),
        "A, which did not drive, sent a refused end; once it answered, A must still not drive, \
         and it reads itself the driver"
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

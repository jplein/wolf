//! Real-Neovim tests of the session's driver with two clients on one server
//! (`specs/sessions.md`, "The driver"): input making its sender the driver while a call that is
//! not input claims nothing, the session's sizes and appearance following the driver and dropped
//! from a client that does not drive, the pane area a client that does not drive gives dropped,
//! a command reaching the client that typed it, a page's mouse event claiming the driver as input,
//! a terminal's mouse and scroll events read at their sender's cell size, an `end` that claims
//! nothing, whether a client's own or one from a connection that only ends the session, and a
//! terminal shown while either client shows it (`specs/sessions.md`, "Operations").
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
//! - A resize of a root pair spanning the pane area keeps each side at least `MIN_PANE_COLS`
//!   wide, so in 100 columns a resize to 0.0 gives the left side `MIN_PANE_COLS / 100`, as
//!   wolf-ffi's `pane_layout.rs` F2 asserts; 20 columns hold no two such sides, which gives 0.5.
//! - A hidden terminal builds no frame, as wolf-ffi's `terminal_bridge.rs` asserts, but goes on
//!   taking its program's output, and showing it again publishes a frame at once
//!   (`crates/wolf-core/src/terminal/session.rs`, `set_shown`).
//! - `session::identify` attaches nothing, so asking the server who is attached changes nothing.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{
    active_window, cat_output, config, ex_command, frame_of, insert_text, interactive_sh, key,
    open_cat, open_session, poll_frame, poll_until, probe_values, serve, settle_for, split_by_op,
    term_key, wait_first_pane, wake_channel, FlushWaiter, RawConnection, DEFAULT_COLS,
    DEFAULT_ROWS, FLUSH_TIMEOUT,
};
use wolf_core::session::protocol::{Call, ClientMessage, ServerMessage};
use wolf_core::session::{end_session, identify};
use wolf_core::{
    ClientOptions, Command, CoreApi, InputEvent, Key, LayoutNode, MouseAction, MouseButton,
    PaneLayout, PaneOp, ScrollDirection, ServerOptions, SessionClient, SessionServer,
    SplitOrientation, TerminalId, TerminalMouseEvent, TerminalMouseKind, TerminalScrollEvent,
    TerminalTarget, MIN_PANE_COLS,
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

/// The pane area the driver gives in DR9, as (cols, rows).
const DRIVER_AREA: (u16, u16) = (100, 30);

/// The pane area a client that does not drive gives in DR9: too narrow for two panes.
const OTHER_AREA: (u16, u16) = (20, 30);

/// The tolerance on a weight.
const EPS: f64 = 1e-9;

/// Text typed into SH1's cat session, which one client shows and the other hides.
const SHOWN_TEXT: &str = "QXSHOWNQX";

/// Text typed into SH2's cat session while the client that showed it is still attached.
const BEFORE_DROP: &str = "QXBEFOREQX";

/// Text typed into SH2's cat session once the client that showed it has gone.
const AFTER_DROP: &str = "QXAFTERQX";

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
/// terminal, a scrollbar's scroll to a row or an offset among it, and stays as it is when it
/// sends a call that is neither input nor a size.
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

    let win = active_window(a, &served.waiter);
    a.scroll_to_row(win, 0);
    poll_drivers(
        &served.waiter,
        a,
        &b,
        (true, false),
        "SD1: after A, which did not drive, asked to scroll a window to a row, A to drive and B \
         not, as (A, B)",
    );

    b.terminal_scroll_to(id, 0);
    poll_drivers(
        &b_waiter,
        a,
        &b,
        (false, true),
        "SD1: after B, which did not drive, asked to scroll a terminal to an offset, B to drive \
         and A not, as (A, B)",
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

/// The left child's weight of the root split, `None` when the root is no split.
fn left_weight(layout: &PaneLayout) -> Option<f64> {
    match &layout.root {
        Some(LayoutNode::Split { weights, .. }) => weights.first().copied(),
        _ => None,
    }
}

/// How many clients the server lists as attached, by `session::identify`.
fn attached_count(server: &SessionServer) -> usize {
    let stream = server.connect().expect("SessionServer::connect failed");
    identify(stream)
        .unwrap_or_else(|e| panic!("session::identify failed: {e:?}"))
        .clients
        .len()
}

/// DR9. The pane area is a size the session takes from the driver: one a client that does not
/// drive gives is dropped, so a resize keeps the smallest pane in the driver's area.
#[test]
fn the_pane_area_follows_the_driver() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let a = &served.client;
    wait_first_pane(a, &served.waiter);
    let (mut raw, _hello, _attach) = RawConnection::attach(&served.server, "R");
    poll_until(
        &served.waiter,
        "premise: A not to drive once R attached after it",
        || a.is_driver(),
        |driver| !*driver,
    );
    a.take_driver();
    poll_until(
        &served.waiter,
        "premise: A to drive after its take_driver",
        || a.is_driver(),
        |driver| *driver,
    );

    a.pane_op(PaneOp::SetArea {
        cols: DRIVER_AREA.0,
        rows: DRIVER_AREA.1,
    });
    let _ = a.ignorecase();
    raw.send(&ClientMessage::Op(Call::PaneOp {
        op: PaneOp::SetArea {
            cols: OTHER_AREA.0,
            rows: OTHER_AREA.1,
        },
    }));
    round_trip(&mut raw, 1);
    split_by_op(a, &served.waiter, SplitOrientation::Vertical);
    a.pane_op(PaneOp::Resize {
        path: Vec::new(),
        boundary: 0,
        fraction: 0.0,
    });
    let _ = a.ignorecase();

    let floor = f64::from(MIN_PANE_COLS) / f64::from(DRIVER_AREA.0);
    let left = left_weight(&a.pane_layout());
    assert!(
        left.is_some_and(|left| (left - floor).abs() < EPS),
        "A, the driver, gave a {}x{} pane area, then R, which does not drive, a {}x{} one; once \
         the server answered A's resize to 0.0, A's left weight must be {floor}, MIN_PANE_COLS \
         of A's {} columns. It read {left:?}; 0.5 is what R's {} columns give, as is a resize \
         that did not apply",
        DRIVER_AREA.0,
        DRIVER_AREA.1,
        OTHER_AREA.0,
        OTHER_AREA.1,
        DRIVER_AREA.0,
        OTHER_AREA.0
    );

    drop(raw);
    served.end();
}

/// DR10. A mouse event over a page that edits in place is input, so a client that does not drive
/// becomes the driver when it sends one, as DR1's key makes it. The press answers no target on
/// the page, `null`, so it makes the driver and applies nothing.
#[test]
fn a_page_click_makes_its_sender_the_driver() {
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

    let win = a
        .read_snapshot()
        .active_win
        .expect("premise: the first flush names an active window");
    a.send_input(InputEvent::PageMouse {
        win,
        hit: "null".to_owned(),
        button: MouseButton::Left,
        action: MouseAction::Press,
        clicks: 1,
        ctrl: false,
        shift: false,
        alt: false,
    });
    poll_drivers(
        &served.waiter,
        a,
        &b,
        (true, false),
        "after A, which did not drive, sent a press over a page, A to drive and B not, as (A, B); \
         (false, true) is a page's mouse event taken for no input",
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// SH1. A terminal one client shows goes on sending frames though another client hides it
/// after.
#[test]
fn a_terminal_one_client_shows_stays_shown() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = client_of(&served.server);
    let a = &served.client;
    let id = open_cat(a, &served.waiter, TerminalTarget::Window(0), "");

    a.set_terminal_shown(id, true);
    let _ = a.ignorecase();
    b.set_terminal_shown(id, false);
    let _ = b.ignorecase();
    a.terminal_text(id, SHOWN_TEXT);
    poll_frame(
        a,
        &served.waiter,
        id,
        &format!(
            "the {SHOWN_TEXT} A typed into the cat session to show in A's frame, A having shown \
             the session and B, after it, hidden it"
        ),
        |frame| cat_output(frame).contains(SHOWN_TEXT),
    );

    drop(b);
    drop(b_waiter);
    served.end();
}

/// SH2. A client's word that it shows a terminal goes with its detach: the terminal another
/// client hides stops sending frames, and sends them again once that client shows it.
#[test]
fn a_detached_clients_shown_word_goes_with_it() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (b, b_waiter) = client_of(&served.server);
    let a = &served.client;
    let id = open_cat(a, &served.waiter, TerminalTarget::Window(0), "");

    a.set_terminal_shown(id, false);
    let _ = a.ignorecase();
    b.set_terminal_shown(id, true);
    let _ = b.ignorecase();
    a.terminal_text(id, BEFORE_DROP);
    poll_frame(
        a,
        &served.waiter,
        id,
        &format!(
            "premise: the {BEFORE_DROP} A typed to show in A's frame, A having hidden the cat \
             session and B, after it, shown it"
        ),
        |frame| cat_output(frame).contains(BEFORE_DROP),
    );

    drop(b);
    drop(b_waiter);
    poll_until(
        &served.waiter,
        "premise: the server to list one attached client once B dropped",
        || attached_count(&served.server),
        |count| *count == 1,
    );
    a.terminal_text(id, AFTER_DROP);
    settle_for(&served.waiter, ABSENCE_SETTLE);
    let shown = cat_output(&frame_of(a, id));
    assert!(
        !shown.contains(AFTER_DROP),
        "with B, which showed the cat session, detached and A hiding it, the {AFTER_DROP} A typed \
         must be absent from A's frame {ABSENCE_SETTLE:?} later; the frame's output reads \
         {shown:?}"
    );

    a.set_terminal_shown(id, true);
    poll_frame(
        a,
        &served.waiter,
        id,
        &format!(
            "the {AFTER_DROP} A typed while the cat session was hidden to show once A shows it, \
             which proves the text reached the session"
        ),
        |frame| cat_output(frame).contains(AFTER_DROP),
    );

    served.end();
}

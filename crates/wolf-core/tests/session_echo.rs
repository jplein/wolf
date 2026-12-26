//! Headless tests of a session client's layout echo (`specs/sessions.md#the-layout-echo`) and of
//! the pane area as a size the client gives only while it drives (`specs/sessions.md#the-driver`):
//! a resize presented at once and sent as a request the call does not wait for, the layout of
//! each `state` ignored until the reply to the client's latest resize, the echo clamped in the
//! pane area the client gave, and that area held while the client does not drive and sent as it
//! becomes the driver.
//!
//! A scripted server stands on the other end of a `UnixStream::pair()`: a thread reads the
//! client's hello and answers it with a hello and an `attach` whose state holds two panes side by
//! side ([`two_panes`]), and the case then holds the server's end, reads the client's frames and
//! writes the messages it scripts. Nothing answers a request the case does not answer, so a call
//! that waits for its reply blocks for the client's request timeout, [`ECHO_TIMEOUT`].
//!
//! No Neovim runs. The client opens the recency stores, so each case points `WOLF_STATE_DIR` at
//! the binary's throwaway directory first.
//!
//! ## Premises
//!
//! - The pane model keeps each side of a root pair that spans the pane area at least
//!   `MIN_PANE_COLS` columns wide, and the editor above the drawer at least `MIN_PANE_ROWS` rows
//!   high. So in a 100 by 30 area a resize to 0.0 gives the left side `MIN_PANE_COLS / 100`, and
//!   a drawer share of 0.99 comes to `1 - MIN_PANE_ROWS / 30`, as wolf-ffi's `pane_layout.rs` F2
//!   asserts through a served handle. With no area given, the model applies a fraction as given.
//! - A server sends the `state` a request caused before the request's `reply`
//!   (`specs/sessions.md#requests`), so a script sends them in that order.
//! - `live_terminals` reads the session state, so a `state` whose `live_terminals` changed is the
//!   marker that the client took it.

use std::io::ErrorKind;
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::{Duration, Instant};

use rmpv::Value;
use wolf_core::session::protocol::{
    Attach, Call, ClientMessage, HelloReply, ServerMessage, SessionState, PROTOCOL_VERSION,
};
use wolf_core::session::wire;
use wolf_core::{
    ClientOptions, CoreApi, LayoutNode, PaneBinding, PaneLayout, PaneOp, SessionClient, SessionId,
    Snapshot, SplitOrientation, TerminalId, DRAWER_SHARE, MIN_PANE_COLS, MIN_PANE_ROWS,
};
use wolf_test_support::{
    hermetic_state_dir, wake_channel, FlushWaiter, FLUSH_TIMEOUT, POLL_INTERVAL,
};

/// The bound on a call the client answers from what it holds, with no reply.
const LOCAL_BOUND: Duration = Duration::from_secs(1);

/// The client's request timeout: far past [`LOCAL_BOUND`], so a call that waits for a reply the
/// script never sends fails the bound.
const ECHO_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a case watches for a frame that must not come.
const QUIET: Duration = Duration::from_millis(300);

/// The tolerance on a weight or a share.
const EPS: f64 = 1e-9;

/// The layout version of the scripted server's attach.
const ATTACH_VERSION: u64 = 3;

/// The pane area a case gives, as (cols, rows).
const AREA: (u16, u16) = (100, 30);

/// A client connected to a scripted server, and the server's end.
struct Script {
    /// The client. Declared first, so it drops, and joins its reader, before the server's end.
    client: SessionClient,
    /// The server's end of the socket pair.
    server: UnixStream,
    /// The client's waiter, held so its wakes have somewhere to go.
    _waiter: FlushWaiter,
    /// The layout version of the last layout the script sent.
    version: u64,
    /// The weights of the last layout the script sent.
    last: [f64; 2],
}

/// Two panes side by side, 1 and 2, with `weights`, both bound, pane 1 active.
fn two_panes(weights: [f64; 2], version: u64) -> PaneLayout {
    PaneLayout {
        version,
        root: Some(LayoutNode::Split {
            orientation: SplitOrientation::Vertical,
            weights: weights.to_vec(),
            children: vec![LayoutNode::Leaf(1), LayoutNode::Leaf(2)],
        }),
        panes: vec![
            PaneBinding {
                id: 1,
                win: 1000,
                grid: Some(2),
                terminal: None,
                theme: None,
                edit_mode: None,
            },
            PaneBinding {
                id: 2,
                win: 1001,
                grid: Some(3),
                terminal: None,
                theme: None,
                edit_mode: None,
            },
        ],
        active: Some(1),
        ..PaneLayout::default()
    }
}

/// Starts a scripted server on one end of a socket pair, as the module doc describes, and
/// connects a client with [`ECHO_TIMEOUT`] to the other.
fn scripted_server() -> Script {
    hermetic_state_dir();
    let (client_end, mut server_end) = UnixStream::pair().expect("UnixStream::pair failed");
    let handshake = thread::spawn(move || {
        let hello = wire::read_frame(&mut server_end).expect("the scripted server read no hello");
        let hello = ClientMessage::decode(hello).expect("the client's first frame did not decode");
        assert!(
            matches!(hello, ClientMessage::Hello(_)),
            "a client's first message must be its hello; got {hello:?}"
        );
        let attach = Attach {
            fold: Snapshot::new(80, 24),
            published: Snapshot::new(80, 24),
            cols: 80,
            rows: 24,
            cwd: None,
            state: SessionState {
                pane_layout: two_panes([0.5, 0.5], ATTACH_VERSION),
                ..SessionState::default()
            },
        };
        let reply = HelloReply {
            clients: Vec::new(),
            dir: "/".into(),
            programs: Vec::new(),
            protocol: PROTOCOL_VERSION,
            session: SessionId::random(),
        };
        for message in [
            ServerMessage::Hello(reply),
            ServerMessage::Attach(Box::new(attach)),
        ] {
            write_message(&mut server_end, &message);
        }
        server_end
    });
    let (wake, waiter) = wake_channel();
    let opts = ClientOptions {
        request_timeout: ECHO_TIMEOUT,
        ..ClientOptions::default()
    };
    let client = SessionClient::connect(client_end, wake, opts)
        .expect("SessionClient::connect to the scripted server failed");
    let server = handshake
        .join()
        .expect("the scripted server's handshake panicked");
    Script {
        client,
        server,
        _waiter: waiter,
        version: ATTACH_VERSION,
        last: [0.5, 0.5],
    }
}

/// Encodes `message` and writes it as one frame on `stream`.
fn write_message(stream: &mut UnixStream, message: &ServerMessage) {
    let value = message
        .encode()
        .unwrap_or_else(|e| panic!("the scripted server's {message:?} did not encode: {e:?}"));
    wire::write_frame(stream, &value)
        .unwrap_or_else(|e| panic!("the scripted server's write of {message:?} failed: {e}"));
}

impl Script {
    /// Sends `message` to the client.
    fn send(&mut self, message: &ServerMessage) {
        write_message(&mut self.server, message);
    }

    /// Sends a `state` of [`two_panes`] at `weights`, with `live` the running terminals. Its
    /// layout version rises when the weights differ from the last sent, as a server's does.
    fn send_state(&mut self, weights: [f64; 2], live: &[u64]) {
        if weights != self.last {
            self.version += 1;
            self.last = weights;
        }
        let state = SessionState {
            pane_layout: two_panes(weights, self.version),
            live_terminals: live.iter().map(|&id| TerminalId(id)).collect(),
            ..SessionState::default()
        };
        self.send(&ServerMessage::State(Box::new(state)));
    }

    /// Sends the `reply` to request `id`, with the nil a method that returns nothing answers.
    fn send_reply(&mut self, id: u64) {
        self.send(&ServerMessage::Reply {
            id,
            value: Value::Nil,
        });
    }

    /// The next message the client sent within `within`, or `None` when none came.
    fn next_message(&mut self, within: Duration) -> Option<ClientMessage> {
        if within.is_zero() {
            return None;
        }
        self.server
            .set_read_timeout(Some(within))
            .expect("failed to set the scripted server's read timeout");
        match wire::read_frame(&mut self.server) {
            Ok(frame) => Some(
                ClientMessage::decode(frame)
                    .unwrap_or_else(|e| panic!("a frame from the client did not decode: {e:?}")),
            ),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => None,
            Err(e) => panic!(
                "reading the client's next frame failed: {e} ({:?})",
                e.kind()
            ),
        }
    }

    /// Reads the client's messages until `wanted` accepts one, which it returns. Panics naming
    /// `desc` and every message read when none does within [`FLUSH_TIMEOUT`].
    fn read_until(&mut self, desc: &str, wanted: impl Fn(&ClientMessage) -> bool) -> ClientMessage {
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        let mut skipped = Vec::new();
        while let Some(message) =
            self.next_message(deadline.saturating_duration_since(Instant::now()))
        {
            if wanted(&message) {
                return message;
            }
            skipped.push(message);
        }
        panic!("the client sent no {desc} within {FLUSH_TIMEOUT:?}; it sent {skipped:?}");
    }

    /// Resizes the root pair to `fraction` through the client, and returns the ID of the
    /// request that carried it to the server.
    fn resize(&mut self, fraction: f64) -> u64 {
        self.client.pane_op(resize_to(fraction));
        let message = self.read_until(&format!("request carrying the resize to {fraction}"), |m| {
            resize_request(m, fraction).is_some()
        });
        resize_request(&message, fraction).expect("read_until returned only a matching request")
    }
}

/// The resize of the root pair's divider to `fraction`.
fn resize_to(fraction: f64) -> PaneOp {
    PaneOp::Resize {
        path: Vec::new(),
        boundary: 0,
        fraction,
    }
}

/// The ID of `message` when it is a request carrying [`resize_to`]`(fraction)`.
fn resize_request(message: &ClientMessage, fraction: f64) -> Option<u64> {
    match message {
        ClientMessage::Request {
            id,
            call: Call::PaneOp { op },
        } if *op == resize_to(fraction) => Some(*id),
        _ => None,
    }
}

/// Whether `message` carries a `SetArea`, as an operation or a request.
fn carries_area(message: &ClientMessage) -> bool {
    matches!(
        message,
        ClientMessage::Op(Call::PaneOp {
            op: PaneOp::SetArea { .. }
        }) | ClientMessage::Request {
            call: Call::PaneOp {
                op: PaneOp::SetArea { .. }
            },
            ..
        }
    )
}

/// The root split's weights, `None` when the root is no split.
fn root_weights(layout: &PaneLayout) -> Option<Vec<f64>> {
    match &layout.root {
        Some(LayoutNode::Split { weights, .. }) => Some(weights.clone()),
        _ => None,
    }
}

/// Whether `weights`, as [`root_weights`] reads them, are a pair of `want`.
fn near(weights: &Option<Vec<f64>>, want: [f64; 2]) -> bool {
    weights.as_ref().is_some_and(|w| {
        w.len() == 2 && (w[0] - want[0]).abs() < EPS && (w[1] - want[1]).abs() < EPS
    })
}

/// The root weights `client` presents.
fn presented(client: &SessionClient) -> Option<Vec<f64>> {
    root_weights(&client.pane_layout())
}

/// Polls `observe` until `done` accepts it, and returns it. Panics naming `desc` and the last
/// value after [`FLUSH_TIMEOUT`].
fn poll_client<T: std::fmt::Debug>(
    desc: &str,
    mut observe: impl FnMut() -> T,
    done: impl Fn(&T) -> bool,
) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = observe();
        if done(&seen) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; last observed: {seen:?}"
        );
        thread::sleep(POLL_INTERVAL);
    }
}

/// LE1. A resize returns without waiting for the server, presented at once under a new layout
/// version, and goes to the server as a request.
#[test]
fn a_resize_is_presented_at_once_and_sent_as_a_request() {
    let mut script = scripted_server();
    let before = script.client.pane_layout();
    script.client.sync_panes();
    assert!(
        !script.client.sync_panes(),
        "premise: a second sync_panes() with nothing presented between must read false, or its \
         true after the resize proves nothing"
    );

    let started = Instant::now();
    script.client.pane_op(resize_to(0.25));
    let took = started.elapsed();
    let after = script.client.pane_layout();
    let moved = script.client.sync_panes();
    assert!(
        took < LOCAL_BOUND,
        "pane_op(Resize to 0.25) took {took:?} against a server that answers nothing, not under \
         {LOCAL_BOUND:?}; about {ECHO_TIMEOUT:?}, the client's request timeout, means the call \
         waited for a reply"
    );
    let weights = root_weights(&after);
    assert!(
        near(&weights, [0.25, 0.75]),
        "pane_layout() read right after pane_op(Resize to 0.25) returned must have root weights \
         [0.25, 0.75], the attach's being [0.5, 0.5]; it read {weights:?}"
    );
    assert!(
        moved && after.version != before.version,
        "the resize presented a new layout, so sync_panes() must read true and the version must \
         move; sync_panes() read {moved}, and the version read {} before and {} after",
        before.version,
        after.version
    );
    script.read_until("request carrying the resize to 0.25", |m| {
        resize_request(m, 0.25).is_some()
    });
}

/// LE2. A `state` that arrives before the reply to the client's resize changes the session state
/// the client holds, but not the layout it presents.
#[test]
fn a_state_during_the_echo_keeps_the_clients_layout() {
    let mut script = scripted_server();
    script.resize(0.25);

    script.send_state([0.6, 0.4], &[7]);
    let live = poll_client(
        "live_terminals() to read [7] from the state sent after the resize",
        || script.client.live_terminals(),
        |live| *live == [TerminalId(7)],
    );
    let weights = presented(&script.client);
    assert!(
        near(&weights, [0.25, 0.75]),
        "once the client took the state of weights [0.6, 0.4] (live_terminals read {live:?}), \
         sent before the reply to its resize, it must still present its own [0.25, 0.75]; it \
         presents {weights:?}"
    );
}

/// LE3. The reply to the client's resize, behind the `state` the resize caused, makes the client
/// present the server's layout again.
#[test]
fn the_reply_to_the_resize_presents_the_servers_layout() {
    let mut script = scripted_server();
    let id = script.resize(0.25);

    script.send_state([0.3, 0.7], &[]);
    script.send_reply(id);
    poll_client(
        "the client to present the server's weights [0.3, 0.7] after the resize's reply, as \
         root weights; [0.25, 0.75] is its own resize's",
        || presented(&script.client),
        |weights| near(weights, [0.3, 0.7]),
    );
}

/// LE4. The reply to an earlier resize leaves the echo of a later one standing, and the later
/// one's reply ends it.
#[test]
fn only_the_reply_to_the_latest_resize_ends_the_echo() {
    let mut script = scripted_server();
    let first = script.resize(0.25);
    let second = script.resize(0.4);

    script.send_state([0.25, 0.75], &[]);
    script.send_reply(first);
    script.send_state([0.25, 0.75], &[9]);
    let live = poll_client(
        "live_terminals() to read [9] from the state sent after the first resize's reply",
        || script.client.live_terminals(),
        |live| *live == [TerminalId(9)],
    );
    let weights = presented(&script.client);
    assert!(
        near(&weights, [0.4, 0.6]),
        "after the reply to the first resize, request {first}, the client must still present \
         its second resize's [0.4, 0.6], whose request {second} is unanswered (live_terminals \
         read {live:?}); it presents {weights:?}, where [0.25, 0.75] is the server's"
    );

    script.send_state([0.45, 0.55], &[9]);
    script.send_reply(second);
    poll_client(
        "the client to present the server's [0.45, 0.55] after the second resize's reply, as \
         root weights; [0.4, 0.6] is its own resize's",
        || presented(&script.client),
        |weights| near(weights, [0.45, 0.55]),
    );
}

/// LE5. The echo clamps a resize and a drawer resize in the pane area the client gave, as the
/// server's pane model does.
#[test]
fn the_echo_clamps_in_the_area_the_client_gave() {
    let script = scripted_server();
    let floor = f64::from(MIN_PANE_COLS) / f64::from(AREA.0);
    let ceiling = 1.0 - f64::from(MIN_PANE_ROWS) / f64::from(AREA.1);

    script.client.pane_op(PaneOp::SetArea {
        cols: AREA.0,
        rows: AREA.1,
    });
    script.client.pane_op(resize_to(0.0));
    let left = presented(&script.client).map(|w| w[0]);
    script.client.pane_op(PaneOp::ResizeDrawer(0.99));
    let share = script.client.pane_layout().drawer_share;

    assert!(
        left.is_some_and(|left| (left - floor).abs() < EPS),
        "in the {}x{} area the client gave, a resize to 0.0 must present a left weight of \
         {floor}, {MIN_PANE_COLS} columns; it read {left:?}, where 0.0 is the fraction \
         unclamped and 0.5 the attach's",
        AREA.0,
        AREA.1
    );
    assert!(
        (share - ceiling).abs() < EPS,
        "in the {}x{} area the client gave, a drawer resize to 0.99 must present a share of \
         {ceiling}, the editor kept {MIN_PANE_ROWS} rows; it read {share}, where 0.99 is the \
         share unclamped and {DRAWER_SHARE} the attach's",
        AREA.0,
        AREA.1
    );
}

/// HA1. A client that does not drive holds the pane area it is given and sends it as it becomes
/// the driver.
#[test]
fn the_pane_area_is_held_while_the_client_does_not_drive() {
    let mut script = scripted_server();
    script.send(&ServerMessage::Driver(false));
    poll_client(
        "is_driver() to read false after the server's driver false",
        || script.client.is_driver(),
        |driver| !*driver,
    );

    script.client.pane_op(PaneOp::SetArea {
        cols: AREA.0,
        rows: AREA.1,
    });
    let deadline = Instant::now() + QUIET;
    let mut sent = Vec::new();
    while let Some(message) =
        script.next_message(deadline.saturating_duration_since(Instant::now()))
    {
        sent.push(message);
    }
    let areas: Vec<&ClientMessage> = sent.iter().filter(|m| carries_area(m)).collect();
    assert!(
        areas.is_empty(),
        "a client that does not drive must send no SetArea; within {QUIET:?} of pane_op(SetArea \
         {}x{}) it sent {areas:?}, of {} messages",
        AREA.0,
        AREA.1,
        sent.len()
    );

    script.send(&ServerMessage::Driver(true));
    script.read_until(
        &format!(
            "op giving the held pane area {}x{} once the server made it the driver",
            AREA.0, AREA.1
        ),
        |m| {
            *m == ClientMessage::Op(Call::PaneOp {
                op: PaneOp::SetArea {
                    cols: AREA.0,
                    rows: AREA.1,
                },
            })
        },
    );
}

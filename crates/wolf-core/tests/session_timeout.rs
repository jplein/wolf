//! Headless tests of a session client's requests against a server that never answers them: each
//! blocking query answers the fallback `WolfCore`'s method gives on an error, after the client's
//! own request timeout, and a request pending when the connection ends answers at once.
//!
//! A fake server stands on the other end of a `UnixStream::pair()`: it reads the client's hello,
//! answers it, sends an `attach` of an empty 80x24 snapshot and a default session state, and then
//! reads and drops every frame without answering. It hangs up [`FAKE_LIFETIME`] after the attach,
//! so a client that waits with no deadline fails its bound rather than hanging the binary; or, in
//! [`a_request_pending_when_the_connection_ends_answers_at_once`], as it reads the first request.
//!
//! No Neovim runs. The client opens the recency stores, so each case points `WOLF_STATE_DIR` at
//! the binary's throwaway directory first.

use std::os::unix::net::UnixStream;
use std::thread;
use std::time::{Duration, Instant};

use wolf_core::session::protocol::{
    Attach, ClientMessage, HelloReply, ServerMessage, SessionState, PROTOCOL_VERSION,
};
use wolf_core::session::wire;
use wolf_core::{
    ClientOptions, CloseTabAnswer, CoreApi, Liveness, OtherSide, SessionClient, SessionId,
    Snapshot, TerminalTarget, UnsavedAnswer,
};
use wolf_test_support::{hermetic_state_dir, wake_channel, FLUSH_TIMEOUT, POLL_INTERVAL};

/// How long the fake server keeps the connection after its attach.
const FAKE_LIFETIME: Duration = Duration::from_secs(5);

/// The request timeout of [`each_blocking_query_answers_its_fallback_on_a_timeout`]'s client.
const SHORT_TIMEOUT: Duration = Duration::from_millis(100);

/// The bound on all of that case's calls together: far under [`FAKE_LIFETIME`], so no call can
/// have returned at the hang-up instead.
const ALL_CALLS_BOUND: Duration = Duration::from_secs(3);

/// The request timeout of the pending-request case's client: far past its bound.
const LONG_TIMEOUT: Duration = Duration::from_secs(30);

/// The bound on the pending request's answer once the connection ends.
const PENDING_BOUND: Duration = Duration::from_secs(2);

/// How long the pending-request case lets the attach's wakes land before it drains them.
const ATTACH_SETTLE: Duration = Duration::from_millis(300);

/// When the fake server hangs up.
#[derive(Clone, Copy)]
enum HangUp {
    /// [`FAKE_LIFETIME`] after its attach.
    Later,
    /// As it reads the first request.
    AtFirstRequest,
}

/// Starts a fake server on one end of a socket pair, as the module doc describes, and returns the
/// other end.
fn fake_server(hang_up: HangUp) -> UnixStream {
    let (client_end, mut server_end) = UnixStream::pair().expect("UnixStream::pair failed");
    thread::spawn(move || {
        let hello = wire::read_frame(&mut server_end).expect("the fake server read no hello");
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
            state: SessionState::default(),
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
            let value = message
                .encode()
                .expect("the fake server's message did not encode");
            wire::write_frame(&mut server_end, &value).expect("the fake server's write failed");
        }
        let deadline = Instant::now() + FAKE_LIFETIME;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            server_end
                .set_read_timeout(Some(left))
                .expect("failed to set the fake server's read timeout");
            let Ok(frame) = wire::read_frame(&mut server_end) else {
                return;
            };
            let request = matches!(
                ClientMessage::decode(frame),
                Ok(ClientMessage::Request { .. })
            );
            if request && matches!(hang_up, HangUp::AtFirstRequest) {
                return;
            }
        }
    });
    client_end
}

/// Runs `call` and returns its result with how long it took.
fn timed<T>(call: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let result = call();
    (result, start.elapsed())
}

/// Q1. With a short request timeout and a server that never answers, each blocking query
/// answers its fallback after the timeout, and all of them well before the server hangs up.
#[test]
fn each_blocking_query_answers_its_fallback_on_a_timeout() {
    hermetic_state_dir();
    let (wake, _waiter) = wake_channel();
    let opts = ClientOptions {
        request_timeout: SHORT_TIMEOUT,
        ..ClientOptions::default()
    };
    let client = SessionClient::connect(fake_server(HangUp::Later), wake, opts)
        .expect("SessionClient::connect to the fake server failed");

    let started = Instant::now();
    let mut answers: Vec<(&str, bool, String, Duration)> = Vec::new();
    let (got, took) = timed(|| client.list_buffers());
    answers.push((
        "list_buffers, empty",
        got.is_empty(),
        format!("{got:?}"),
        took,
    ));
    let (got, took) = timed(|| client.copy_visual_selection());
    answers.push((
        "copy_visual_selection, None",
        got.is_none(),
        format!("{got:?}"),
        took,
    ));
    let (got, took) = timed(|| client.request_close_tab());
    let ok = got == CloseTabAnswer::NoAnswer;
    answers.push(("request_close_tab, NoAnswer", ok, format!("{got:?}"), took));
    let (got, took) = timed(|| client.request_unsaved());
    let ok = got == UnsavedAnswer::NoAnswer;
    answers.push(("request_unsaved, NoAnswer", ok, format!("{got:?}"), took));
    let (got, took) = timed(|| client.open_preview());
    answers.push(("open_preview, 0", got == 0, format!("{got:?}"), took));
    let (got, took) = timed(|| client.rebuild_layout("{}"));
    answers.push((
        "rebuild_layout, empty",
        got.is_empty(),
        format!("{got:?}"),
        took,
    ));
    let (got, took) = timed(|| client.open_terminal(TerminalTarget::Window(0), None));
    answers.push((
        "open_terminal, None",
        got.is_none(),
        format!("{got:?}"),
        took,
    ));
    let (got, took) = timed(|| client.toggle_terminal());
    answers.push(("toggle_terminal, false", !got, format!("{got:?}"), took));
    let (got, took) = timed(|| client.other_pane_window(OtherSide::Left));
    answers.push((
        "other_pane_window, None",
        got.is_none(),
        format!("{got:?}"),
        took,
    ));
    let (got, took) = timed(|| client.terminal_list());
    answers.push((
        "terminal_list, empty",
        got.is_empty(),
        format!("{got:?}"),
        took,
    ));
    let (got, took) = timed(|| client.restart_nvim());
    answers.push(("restart_nvim, Err", got.is_err(), format!("{got:?}"), took));
    let all = started.elapsed();

    for (what, ok, got, took) in &answers {
        assert!(
            *ok,
            "{what} is the fallback a request that timed out must answer; it answered {got}"
        );
        assert!(
            *took >= SHORT_TIMEOUT,
            "{what} answered in {took:?}, before the request timeout of {SHORT_TIMEOUT:?}: an \
             answer the server never sent came from somewhere other than the timeout"
        );
    }
    assert!(
        all < ALL_CALLS_BOUND,
        "the calls took {all:?} together, not under {ALL_CALLS_BOUND:?}; each took {:?}. A call \
         near {FAKE_LIFETIME:?} means it waited for the server's hang-up, not its own timeout",
        answers
            .iter()
            .map(|(what, _, _, took)| (*what, *took))
            .collect::<Vec<_>>()
    );
}

/// Q2. A request pending when the connection ends answers its fallback at once, and the client
/// reads the end as a dead session and wakes.
#[test]
fn a_request_pending_when_the_connection_ends_answers_at_once() {
    hermetic_state_dir();
    let (wake, waiter) = wake_channel();
    let opts = ClientOptions {
        request_timeout: LONG_TIMEOUT,
        ..ClientOptions::default()
    };
    let client = SessionClient::connect(fake_server(HangUp::AtFirstRequest), wake, opts)
        .expect("SessionClient::connect to the fake server failed");
    thread::sleep(ATTACH_SETTLE);
    waiter.drain();
    assert_eq!(
        client.liveness(),
        Liveness::Alive,
        "premise: the client reads the fake server's default state as Alive before the hang-up"
    );

    let (got, took) = timed(|| client.list_buffers());
    assert!(
        got.is_empty(),
        "list_buffers must answer its empty fallback when the connection ends under it; got \
         {got:?}"
    );
    assert!(
        took < PENDING_BOUND,
        "list_buffers answered {took:?} after the server hung up on its request, not under \
         {PENDING_BOUND:?}; about {LONG_TIMEOUT:?} means the request waited out its timeout \
         though the connection had ended"
    );
    assert!(
        waiter.wait_for_wake(FLUSH_TIMEOUT),
        "the connection's end must wake the front-end, so it reads the dead session; no wake \
         came within {FLUSH_TIMEOUT:?}"
    );
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while client.liveness() != Liveness::Dead {
        assert!(
            Instant::now() < deadline,
            "liveness() must become Dead once the connection ended; it still reads {:?} after \
             {FLUSH_TIMEOUT:?}",
            client.liveness()
        );
        thread::sleep(POLL_INTERVAL);
    }
}

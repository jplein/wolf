//! A headless test for a host that keeps `SIGPIPE` at its default action, as the Swift app and
//! its XCTest runner do: input a session client sends after its server hung up must not kill the
//! host.
//!
//! A fake server stands on the other end of a `UnixStream::pair()`: it reads the client's hello,
//! answers it, sends an `attach` of an empty snapshot and a default session state, and closes its
//! end. No Neovim runs. The client opens the recency stores, so the case points
//! `WOLF_STATE_DIR` at the binary's throwaway directory first.
//!
//! ## Why this lives in its own binary
//!
//! The test sets the process-wide `SIGPIPE` disposition back to `SIG_DFL` before the client
//! connects. libtest runs a binary's tests on parallel threads of one process, so it must be the
//! binary's only test.
//!
//! ## Premises
//!
//! - Rust's runtime sets `SIGPIPE` to `SIG_IGN` before `main`, libtest's included; resetting it to
//!   `SIG_DFL` recreates a Swift host, which keeps the default, as `sigpipe.rs` does for core.
//! - A write to a stream socket whose peer has closed raises `SIGPIPE` unless the write asks it
//!   not to, so a client write that reaches the closed socket kills a host left at the default.
//!
//! ## The red
//!
//! No assertion can report it: a client that leaves `SIGPIPE` at the default kills the test
//! binary with signal 13 at the first `send_input` after the hang-up, and the log stops there.

use std::os::unix::net::UnixStream;
use std::thread;
use std::time::Instant;

use wolf_core::session::protocol::{
    Attach, ClientMessage, HelloReply, ServerMessage, SessionState, PROTOCOL_VERSION,
};
use wolf_core::session::wire;
use wolf_core::{
    ClientOptions, CoreApi, InputEvent, Key, KeyEvent, Liveness, SessionClient, SessionId, Snapshot,
};
use wolf_test_support::{hermetic_state_dir, wake_channel, FLUSH_TIMEOUT, POLL_INTERVAL};

/// Starts a fake server on one end of a socket pair, as the module doc describes, and returns the
/// other end.
fn hanging_up_server() -> UnixStream {
    let (client_end, mut server_end) = UnixStream::pair().expect("UnixStream::pair failed");
    thread::spawn(move || {
        let hello = wire::read_frame(&mut server_end).expect("the fake server read no hello");
        let hello = ClientMessage::decode(hello).expect("the client's first frame did not decode");
        assert!(
            matches!(hello, ClientMessage::Hello(_)),
            "a client's first message must be its hello; got {hello:?}"
        );
        let reply = HelloReply {
            clients: Vec::new(),
            dir: "/".into(),
            programs: Vec::new(),
            protocol: PROTOCOL_VERSION,
            session: SessionId::random(),
        };
        let attach = Attach {
            fold: Snapshot::new(80, 24),
            published: Snapshot::new(80, 24),
            cols: 80,
            rows: 24,
            cwd: None,
            state: SessionState::default(),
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
    });
    client_end
}

/// A plain `x` key press.
fn x_key() -> InputEvent {
    InputEvent::Key(KeyEvent {
        key: Key::Char('x'),
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    })
}

/// G1. A host with `SIGPIPE` at its default survives input its client sends after the server
/// hung up, and still reads the session as dead.
#[test]
fn input_after_the_server_hung_up_does_not_kill_a_host_with_default_sigpipe() {
    // SAFETY: setting a disposition to `SIG_DFL` installs no handler, and no other thread runs.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    hermetic_state_dir();

    let (wake, _waiter) = wake_channel();
    let client = SessionClient::connect(hanging_up_server(), wake, ClientOptions::default())
        .expect("SessionClient::connect to the fake server failed");
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while client.liveness() != Liveness::Dead {
        assert!(
            Instant::now() < deadline,
            "premise: liveness() must become Dead once the fake server closed its end; it still \
             reads {:?} after {FLUSH_TIMEOUT:?}, so the writes below may not meet a closed socket",
            client.liveness()
        );
        thread::sleep(POLL_INTERVAL);
    }

    // Both writes reach the socket the server closed. A host killed by SIGPIPE ends here.
    client.send_input(x_key());
    client.send_input(x_key());
    assert_eq!(
        client.liveness(),
        Liveness::Dead,
        "after input to a server that hung up, the client must still read the session as Dead; \
         another state means a failed write was read as a live session"
    );
}

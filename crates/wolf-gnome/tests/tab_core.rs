//! Real-Neovim tests of `wolf_gnome::tab_core::TabCore` on a session server: closing a tab's core
//! detaches from a session that goes on, checked or unchecked, and ends a session of the app's own
//! server; and a session ended by another client reads as ended, not as a lost connection
//! (`specs/application-state.md` §8 and §9).
//!
//! Each case runs a `SessionServer` in process over `common::config`, with client A, the core
//! under test, and client B, a witness attached before A closes, which reads the session's state.
//! Requires `WOLF_NVIM_BIN`; `common::require_nvim_bin` panics rather than skipping. No display
//! and no compositor.

mod common;

use std::time::{Duration, Instant};

use wolf_core::{ClientOptions, CoreApi, ServerOptions, SessionClient, SessionServer};
use wolf_gnome::tab_core::TabCore;

use common::{config, wake_channel, FlushWaiter, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT};

/// How long a case watches the witness for an end that must not arrive.
const ABSENCE_SETTLE: Duration = Duration::from_millis(1000);

/// How often a case reads the witness again.
const POLL: Duration = Duration::from_millis(50);

/// A client of `server`, with its own waiter, once its replica holds the first flush.
fn attach(server: &SessionServer) -> (SessionClient, FlushWaiter) {
    let (wake, waiter) = wake_channel();
    let stream = server.connect().expect("SessionServer::connect failed");
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .unwrap_or_else(|e| panic!("SessionClient::connect to an in-process server failed: {e:?}"));
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    (client, waiter)
}

/// A server with client A, as a core attached to the session when `attached` and as one of a
/// server of the app's own when not, and the witness B, attached after A.
fn served(
    attached: bool,
) -> (
    SessionServer,
    TabCore,
    FlushWaiter,
    SessionClient,
    FlushWaiter,
) {
    let server = SessionServer::start(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default())
        .expect("SessionServer::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    let (a, a_waiter) = attach(&server);
    let session = attached.then(|| a.hello().session);
    let core = TabCore::Session {
        client: Box::new(a),
        session,
    };
    let (b, b_waiter) = attach(&server);
    assert_eq!(
        (b.ended(), b.connected()),
        (false, true),
        "premise: the witness of a running session reads (ended, connected) (false, true)"
    );
    (server, core, a_waiter, b, b_waiter)
}

/// Reads `observe` until `done` accepts it or [`FLUSH_TIMEOUT`] passes, draining `waiter`, and
/// returns the last reading.
fn read_until<T: Copy>(
    waiter: &FlushWaiter,
    observe: impl Fn() -> T,
    done: impl Fn(T) -> bool,
) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = observe();
        if done(seen) || Instant::now() >= deadline {
            return seen;
        }
        waiter.drain();
        std::thread::sleep(POLL);
    }
}

/// Drains `waiter` for [`ABSENCE_SETTLE`].
fn watch(waiter: &FlushWaiter) {
    let deadline = Instant::now() + ABSENCE_SETTLE;
    while Instant::now() < deadline {
        waiter.drain();
        std::thread::sleep(POLL);
    }
}

/// Whether `server` joins within [`FLUSH_TIMEOUT`], waited for on a thread of its own, so a
/// server that never ends fails the case rather than hanging it.
fn joins(server: SessionServer) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = server.join();
        let _ = tx.send(());
    });
    rx.recv_timeout(FLUSH_TIMEOUT).is_ok()
}

/// Ends the session through the witness and waits for the server to join.
fn end_through(witness: SessionClient, server: SessionServer) {
    witness
        .shutdown()
        .expect("the witness's shutdown, a forced end, failed");
    assert!(
        joins(server),
        "the server must join within {FLUSH_TIMEOUT:?} of the witness's forced end"
    );
}

/// Closes an attached core with `unchecked` and asserts the witness still reads the session
/// running.
fn closing_detaches(unchecked: bool) {
    let (server, core, a_waiter, b, b_waiter) = served(true);
    core.close(unchecked);
    drop(a_waiter);
    watch(&b_waiter);
    assert_eq!(
        (b.ended(), b.connected()),
        (false, true),
        "after an attached tab's core closed with unchecked {unchecked}, the witness must read \
         the session running, as (ended, connected); (true, false) means the close ended the \
         session a detaching tab leaves running, and (false, false) that the server went away"
    );
    end_through(b, server);
}

/// K1.
#[test]
fn closing_an_attached_core_leaves_its_session_running() {
    closing_detaches(false);
}

/// K2.
#[test]
fn closing_an_attached_core_unchecked_leaves_its_session_running() {
    closing_detaches(true);
}

/// K3.
#[test]
fn closing_a_served_core_ends_its_session() {
    let (server, core, a_waiter, b, b_waiter) = served(false);
    core.close(false);
    drop(a_waiter);
    let seen = read_until(
        &b_waiter,
        || (b.ended(), b.connected()),
        |seen| seen == (true, false),
    );
    assert_eq!(
        seen,
        (true, false),
        "after closing the core of a server of the app's own, the witness must read the session \
         ended within {FLUSH_TIMEOUT:?}, as (ended, connected); (false, true) means the close \
         detached and left the app's server running behind a closed tab"
    );
    drop(b);
    assert!(
        joins(server),
        "the server must join within {FLUSH_TIMEOUT:?} of its session's end"
    );
}

/// K4. The core is read once its own client has read the end and its connection closed, so a
/// `connection_lost` that ignores the end reads lost on every run.
#[test]
fn a_session_ended_elsewhere_reads_ended_not_lost() {
    let (server, core, a_waiter, b, b_waiter) = served(true);
    let reply = b
        .end(true)
        .unwrap_or_else(|e| panic!("the witness's forced end failed: {e:?}"));
    assert!(
        reply.ended,
        "premise: the witness's forced end must answer ended; it answered {reply:?}"
    );
    let TabCore::Session { client, .. } = &core else {
        panic!("premise: served(true) builds a session core");
    };
    let closed = read_until(
        &a_waiter,
        || (client.ended(), client.connected()),
        |seen| seen == (true, false),
    );
    assert_eq!(
        closed,
        (true, false),
        "premise: the attached client of a session another client ended must read (ended, \
         connected) (true, false) within {FLUSH_TIMEOUT:?}, so the core is read below once its \
         connection has closed"
    );
    assert_eq!(
        (core.ended(), core.connection_lost()),
        (true, false),
        "the attached core of a session another client ended, its connection closed, must read \
         (ended, connection_lost) (true, false); (false, false) means its tab never reads the end \
         and stays open on an ended session, and (true, true) that it is taken for lost as well \
         as ended"
    );
    drop(core);
    drop(b);
    drop(b_waiter);
    assert!(
        joins(server),
        "the server must join within {FLUSH_TIMEOUT:?} of its session's end"
    );
}

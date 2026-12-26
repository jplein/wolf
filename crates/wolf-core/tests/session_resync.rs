//! A real-Neovim test that a session server resynchronizes a client that falls behind: once the
//! editor records queued for a connection that reads nothing pass the server's backlog bound, the
//! connection is sent a `resync`, and a replica made from the last one and folded with everything
//! after it reaches the server's states.
//!
//! The server runs with a backlog of [`BACKLOG`]. A raw connection reads its attach and then
//! nothing, while a `SessionClient` on a second connection drives Neovim through a loop that
//! redraws a changed line on each of [`ITERATIONS`] passes. Each pass makes at least one redraw
//! record of a few hundred bytes, so the loop's records pass the bound, and the raw connection's
//! socket buffer, many times over.
//!
//! A second case attaches clients one after another while records pass the bound, and checks that
//! each reads the answer to its hello and its `attach` first.
//!
//! The digest cases run a server that sends a digest every [`DIGEST`], with two `SessionClient`s
//! and a raw connection on it. One client's replica is made to disagree with the server through
//! `SessionClient::diverge`: that client counts the divergence and is resynchronized, and no
//! other connection is. A session edited through both clients counts no divergence.

mod common;

use std::time::Duration;

use common::{
    config, ex_command, insert_text, poll_replica_states_match, poll_resynced_states_match,
    poll_states_match, poll_until, serve, settle_for, wake_channel, FlushWaiter, RawConnection,
    DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT,
};
use wolf_core::session::protocol::ServerMessage;
use wolf_core::session::Replica;
use wolf_core::{ClientOptions, CoreApi, ServerOptions, SessionClient, SessionServer, Snapshot};

/// The server's backlog bound, in bytes.
const BACKLOG: usize = 64 * 1024;

/// The passes of the redraw loop.
const ITERATIONS: usize = 5000;

/// The text each pass writes on line 1, before its pass number.
const LINE_PREFIX: &str = "resync pass line padded so each redraw carries a long grid line";

/// S1. A connection that reads nothing while the backlog bound is passed is sent a `resync`, from
/// which its replica reaches the server's states.
#[test]
fn a_client_past_the_backlog_bound_is_resynchronized() {
    let served = serve(
        config(DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            backlog: BACKLOG,
            ..ServerOptions::default()
        },
    );
    let (raw, _hello, _attach) = RawConnection::attach(&served.server, "stalled reader");

    let last = format!("{LINE_PREFIX} {}", ITERATIONS - 1);
    ex_command(
        &served.client,
        &format!(
            "for i in range({ITERATIONS}) | call setline(1, '{LINE_PREFIX} ' . i) | redraw | endfor"
        ),
    );
    poll_until(
        &served.waiter,
        "the redraw loop's last pass on the client's row 0",
        || served.client.read_snapshot().active_grid().row_text(0),
        |row| row.contains(&last),
    );

    let reader = raw.into_reader();
    let mut before = 0usize;
    let first = loop {
        match reader.recv(FLUSH_TIMEOUT) {
            Some(ServerMessage::Resync(attach)) => break *attach,
            Some(_) => before += 1,
            None => panic!(
                "the stalled connection must be sent a resync once its records passed the \
                 {BACKLOG}-byte backlog; reading it from its attach on found {before} other \
                 messages and then none within {FLUSH_TIMEOUT:?}"
            ),
        }
    };

    let mut replica = Replica::new(first);
    poll_replica_states_match(
        &served.waiter,
        &served.server,
        "the replica made from the last resync to reach the server's states",
        || {
            for message in reader.drain() {
                match message {
                    ServerMessage::Resync(attach) => replica = Replica::new(*attach),
                    other => {
                        let _ = replica.apply(other);
                    }
                }
            }
            (
                replica.fold_state().clone(),
                Snapshot::clone(&replica.published()),
            )
        },
        |s| s.active_grid().row_text(0).contains(&last),
    );
    drop(reader);
    served.end();
}

/// The `RawConnection::attach`es S2 makes while Neovim redraws.
const ATTACHES: usize = 30;

/// S2. A client attaching while editor records pass the backlog bound reads the answer to its
/// hello and then its `attach` before any `resync`. A 1 ms timer redraws Neovim throughout, so
/// with a backlog of 0 a record passes the bound while each attach is taken and sent.
#[test]
fn a_resync_never_goes_ahead_of_a_new_clients_hello() {
    let served = serve(
        config(DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            backlog: 0,
            ..ServerOptions::default()
        },
    );
    ex_command(
        &served.client,
        "lua vim.fn.timer_start(1, function() vim.cmd('redraw!') end, {['repeat'] = -1})",
    );
    for attempt in 0..ATTACHES {
        let (raw, _hello, _attach) =
            RawConnection::attach(&served.server, &format!("attach {attempt}"));
        drop(raw);
    }
    served.end();
}

/// The interval at which the digest cases' server sends a digest.
const DIGEST: Duration = Duration::from_millis(100);

/// How long a digest case watches for something that must not arrive, after what it waits for
/// arrived.
const ABSENCE_SETTLE: Duration = Duration::from_millis(1000);

/// The digests the raw connection counts in DG2 once the clients match the server, so each
/// client has checked several taken at rest.
const DIGESTS_AT_REST: usize = 5;

/// A server whose digest interval is [`DIGEST`], with a client on its first connection.
fn serve_digesting() -> common::Served {
    serve(
        config(DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            digest: Some(DIGEST),
            ..ServerOptions::default()
        },
    )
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

/// How many of `messages` are `resync`s.
fn resyncs(messages: &[ServerMessage]) -> usize {
    messages
        .iter()
        .filter(|m| matches!(m, ServerMessage::Resync(_)))
        .count()
}

/// DG1. A client whose replica disagrees with its server counts the divergence and asks a resync,
/// which brings its replica back to the server's states; no other connection is resynchronized,
/// and no other client counts a divergence.
#[test]
fn a_diverged_client_resyncs_itself_alone() {
    let served = serve_digesting();
    let (b, b_waiter) = client_of(&served.server);
    let (raw, _hello, _attach) = RawConnection::attach(&served.server, "bystander");
    let bystander = raw.into_reader();

    b.diverge();
    poll_until(
        &b_waiter,
        &format!("B, made to diverge, to count a divergence from a digest sent every {DIGEST:?}"),
        || b.divergences(),
        |count| *count >= 1,
    );
    poll_resynced_states_match(
        &b_waiter,
        &served.server,
        &b,
        "B's replica, which counted its divergence, to reach the server's states again",
        |_| true,
    );

    settle_for(&served.waiter, ABSENCE_SETTLE);
    let seen = bystander.drain();
    assert_eq!(
        resyncs(&seen),
        0,
        "the raw connection, which never fell behind, must be sent no resync when B asks one: \
         the left is the resyncs among the {} messages it read from its attach on",
        seen.len()
    );
    assert_eq!(
        served.client.divergences(),
        0,
        "A, whose replica was never made to diverge, must count no divergence"
    );

    drop(bystander);
    drop(b);
    drop(b_waiter);
    served.end();
}

/// DG2. A session edited through two clients, typing in both, a split opened and closed and the
/// background set light, counts no divergence in either client across the digests sent once both
/// match the server.
#[test]
fn a_healthy_session_shows_no_divergence() {
    let served = serve_digesting();
    let (b, b_waiter) = client_of(&served.server);
    let (raw, _hello, _attach) = RawConnection::attach(&served.server, "digest counter");
    let counter = raw.into_reader();
    let a = &served.client;

    insert_text(a, &served.waiter, "alphaedit ");
    insert_text(&b, &b_waiter, "betaedit ");
    let windows = b.read_snapshot().win_buffers.len();
    ex_command(&b, "vsplit");
    poll_until(
        &b_waiter,
        "the :vsplit's second window, as the count of windows with a buffer",
        || b.read_snapshot().win_buffers.len(),
        |count| *count == windows + 1,
    );
    ex_command(&b, "close");
    poll_until(
        &b_waiter,
        "the :close of the split, as the count of windows with a buffer",
        || b.read_snapshot().win_buffers.len(),
        |count| *count == windows,
    );
    let dark = b.read_snapshot().highlights.defaults;
    b.set_background(false);

    let edited = |s: &Snapshot| {
        let row = s.active_grid().row_text(0);
        row.contains("alphaedit") && row.contains("betaedit") && s.highlights.defaults != dark
    };
    poll_states_match(
        &served.waiter,
        &served.server,
        a,
        "A's replica to match the server's states after the edits",
        edited,
    );
    poll_states_match(
        &b_waiter,
        &served.server,
        &b,
        "B's replica to match the server's states after the edits",
        edited,
    );

    let _ = counter.drain();
    let mut digests = 0usize;
    poll_until(
        &served.waiter,
        &format!("the raw connection to count {DIGESTS_AT_REST} digests sent at rest"),
        || {
            digests += counter
                .drain()
                .iter()
                .filter(|m| matches!(m, ServerMessage::Digest(_)))
                .count();
            digests
        },
        |count| *count >= DIGESTS_AT_REST,
    );
    assert_eq!(
        (a.divergences(), b.divergences()),
        (0, 0),
        "neither client of a session edited only through its clients may count a divergence, \
         as (A, B), after {digests} digests sent at rest"
    );

    drop(counter);
    drop(b);
    drop(b_waiter);
    served.end();
}

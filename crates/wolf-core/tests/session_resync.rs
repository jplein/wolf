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

mod common;

use common::{
    config, ex_command, poll_states_match, poll_until, serve, RawConnection, DEFAULT_COLS,
    DEFAULT_ROWS, FLUSH_TIMEOUT,
};
use wolf_core::session::protocol::ServerMessage;
use wolf_core::session::Replica;
use wolf_core::{CoreApi, ServerOptions, Snapshot};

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
    poll_states_match(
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

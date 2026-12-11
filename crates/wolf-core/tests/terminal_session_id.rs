//! Integration tests of `WOLF_SESSION_ID` in a terminal's environment, from
//! `specs/cli-and-file-open.md` §3 and `specs/terminal-panes.md`, "Terminal sessions": a core
//! given a session ID by `set_session_id` passes it to every terminal it starts, pane and drawer
//! alike, and across a Neovim restart; a core with none removes the variable; a session server
//! gives its core its session's ID, which the `set_session_id` of a client of a server it does not
//! own does not change; and a client that owns its server gives that server's core the ID.
//! A real `/bin/sh` runs in a real pty beside a real, hermetic Neovim, and the shell itself prints
//! what it sees.
//!
//! ## Premises about the components
//!
//! - A terminal's shell inherits the app's environment, so the decoy set before any core starts
//!   reaches it unless core sets or removes the variable, as `terminal_terminfo.rs` measures for
//!   `TERM`.
//! - `/bin/sh` on a tty echoes what it is typed, so the drawer's typed line spells the marker
//!   in two quoted halves and only the shell's output holds it whole.
//! - `lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)` kills the captive Neovim, which the
//!   core reports as `Liveness::Dead`, as `terminal_lifecycle.rs` does.

mod common;

use std::sync::Once;
use std::time::Duration;

use common::{
    config_in, ex_command, frame_text, fresh_cwd, open_session, pin_default_shell, poll_until,
    run_line, serve, settle_for, sh_script, start_core_at, start_served_at, wait_for_text,
    FlushWaiter, DEFAULT_COLS, DEFAULT_ROWS,
};
use wolf_core::{
    CoreApi, Liveness, ServerOptions, SessionId, TerminalId, TerminalTarget, WolfCore,
};

/// A `WOLF_SESSION_ID` the app inherited: a well-formed UUID no core is given, so a shell showing
/// it inherited the test's value.
const DECOY_SESSION_ID: &str = "0badc0de-0000-4000-8000-00000000dec0";

/// The marker the shell prints after the value, once the whole line is on the row.
const DONE: &str = "|done";

/// The script a pane terminal runs: the value in brackets, so an empty one shows as `[]`.
const PRINT_SESSION_ID: &str = "printf 'sid=[%s]|done\\n' \"$WOLF_SESSION_ID\"; exec sleep 1000";

/// The line typed into the drawer's shell, which prints [`DONE`] only in its output.
const TYPED_PRINT_SESSION_ID: &str = "printf 'sid=[%s]|%s\\n' \"$WOLF_SESSION_ID\" 'do''ne'";

/// How long after a restart before the fresh Neovim's windows are used.
const RESTART_SETTLE: Duration = Duration::from_secs(1);

/// Sets the decoy once per binary, before any core starts, so no `setenv` races a `getenv` on
/// a neighbouring test's thread.
fn set_decoy() {
    static DECOY: Once = Once::new();
    DECOY.call_once(|| std::env::set_var("WOLF_SESSION_ID", DECOY_SESSION_ID));
}

fn start_core() -> (WolfCore, FlushWaiter) {
    set_decoy();
    pin_default_shell();
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    start_core_at(cwd)
}

/// Waits for the terminal to print its line, and asserts it shows `expected` as the value.
fn assert_session_id<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    id: TerminalId,
    expected: &str,
    what: &str,
) {
    let frame = wait_for_text(core, waiter, id, DONE);
    let text = frame_text(&frame);
    assert!(
        text.contains(&format!("sid=[{expected}]{DONE}")),
        "{what} must see WOLF_SESSION_ID={expected:?}. sid=[{DECOY_SESSION_ID}] means the app's \
         inherited value reached it, sid=[] that the variable was removed or never set, another \
         id that another session's was used. The frame reads:\n{text}"
    );
}

/// SX1a. A pane terminal of a core given a session ID carries it.
#[test]
fn a_pane_session_gets_its_cores_session_id() {
    let (core, waiter) = start_core();
    let session = SessionId::random();
    core.set_session_id(session);
    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script(PRINT_SESSION_ID),
    );
    assert_session_id(
        &core,
        &waiter,
        id,
        &session.to_string(),
        "a pane terminal of a core given an id",
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SX1b. The drawer's shell of a core given a session ID carries it.
#[test]
fn the_drawer_session_gets_its_cores_session_id() {
    let (core, waiter) = start_core();
    let session = SessionId::random();
    core.set_session_id(session);
    core.toggle_terminal();
    let id = poll_until(
        &waiter,
        "the drawer's terminal to start",
        || core.drawer_terminal(),
        Option::is_some,
    )
    .expect("poll_until returned only once the drawer had a terminal");
    run_line(&core, id, TYPED_PRINT_SESSION_ID);
    assert_session_id(
        &core,
        &waiter,
        id,
        &session.to_string(),
        "the drawer of a core given an id",
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SX1c. A core given no session ID removes the one the app inherited.
#[test]
fn a_core_without_a_session_id_removes_an_inherited_one() {
    let (core, waiter) = start_core();
    assert_eq!(
        core.session_id(),
        None,
        "premise: a core nobody gave a session ID reports none"
    );
    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script(PRINT_SESSION_ID),
    );
    assert_session_id(&core, &waiter, id, "", "a terminal of a core given no id");
    core.shutdown().expect("shutdown should be Ok");
}

/// SX1d. A terminal started after a crash restart of the core's Neovim carries the ID the core
/// was given before it.
#[test]
fn the_session_id_survives_a_neovim_restart() {
    let (core, waiter) = start_core();
    let session = SessionId::random();
    core.set_session_id(session);

    ex_command(&core, "lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)");
    poll_until(
        &waiter,
        "the core to report Neovim dead after its SIGKILL",
        || core.liveness(),
        |liveness| *liveness == Liveness::Dead,
    );
    assert!(
        matches!(core.restart_nvim(), Ok(true)),
        "restart_nvim on a dead Neovim must respawn it and return Ok(true)."
    );
    poll_until(
        &waiter,
        "the fresh Neovim to report its windows",
        || core.read_snapshot().win_buffers.len(),
        |windows| *windows > 0,
    );
    settle_for(&waiter, RESTART_SETTLE);

    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script(PRINT_SESSION_ID),
    );
    assert_session_id(
        &core,
        &waiter,
        id,
        &session.to_string(),
        "a terminal started after a Neovim restart",
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SX2. The terminals of a client of a server it does not own carry the session's own ID: the
/// client reports it as its `session_id`, and its `set_session_id` changes nothing, since its
/// terminals are its server's.
#[test]
fn a_served_sessions_terminals_carry_its_session_id() {
    set_decoy();
    pin_default_shell();
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let served = serve(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let (client, waiter) = (&served.client, &served.waiter);
    let session = client.hello().session;
    assert_eq!(
        client.session_id(),
        Some(session),
        "a client's session_id must be its server's session {session}, the hello's; None means \
         the client reports no ID its terminals carry"
    );

    let other = SessionId::random();
    client.set_session_id(other);
    let id = open_session(
        client,
        TerminalTarget::Window(0),
        sh_script(PRINT_SESSION_ID),
    );
    assert_session_id(
        client,
        waiter,
        id,
        &session.to_string(),
        &format!(
            "a terminal of a session whose client, not the server's owner, was given {other}, \
             which must change nothing,"
        ),
    );
    served.end();
}

/// IP1a, IP1b. A client that owns its server, as an application's tab served inside it does, gives that
/// server's core the ID its `set_session_id` names: a terminal opened after the call carries it,
/// and the client reports it as its `session_id`.
#[test]
fn an_owned_servers_terminals_carry_the_id_its_client_gives() {
    set_decoy();
    pin_default_shell();
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (client, waiter) = start_served_at(cwd);
    let own = client.hello().session;
    let other = SessionId::random();
    client.set_session_id(other);
    let id = open_session(
        &client,
        TerminalTarget::Window(0),
        sh_script(PRINT_SESSION_ID),
    );
    assert_session_id(
        &client,
        &waiter,
        id,
        &other.to_string(),
        &format!(
            "a terminal of a server whose owning client was given {other} (the server's own \
             session is {own}, so sid=[{own}] means the ID never reached the server's core)"
        ),
    );
    assert_eq!(
        client.session_id(),
        Some(other),
        "the owning client's session_id must be {other}, the ID it gave its server's core; \
         Some({own}) is the server's own session, which its terminals no longer carry, and None \
         means it reports no ID at all"
    );
    client.shutdown().expect("shutdown should be Ok");
}

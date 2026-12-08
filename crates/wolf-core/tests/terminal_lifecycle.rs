//! Integration tests of a terminal session's lifetime in `wolf-core`: the shell exiting, its
//! pane closing from Neovim, which hides it, `close_terminal` on a shown and a hidden terminal,
//! `shutdown`, a session surviving a Neovim crash and restart, a queued rebind landing behind
//! input sent before it, and a show queued behind a prompt for a terminal that exits meanwhile.
//! A real `/bin/sh` runs in a real pty beside a real, hermetic Neovim that holds the placeholder
//! windows.
//!
//! Shells are checked for by pid with `kill -0`, which succeeds on a zombie, so a pid that is
//! gone was both killed and reaped.
//!
//! ## Premises about the components
//!
//! Each is measured by these tests against the real component, not assumed:
//!
//! - `lua (vim.uv or vim.loop).sleep(3000)` blocks Neovim's event loop for 3 s, so an RPC core
//!   sends Neovim in that time waits; anything that changes during it came from core alone.
//! - `trap '' HUP` makes a shell ignore `SIGHUP`, and the ignored disposition survives `exec`,
//!   so only `SIGKILL` ends the `sleep` that replaces it.
//! - `lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)` kills the captive Neovim, which the
//!   core reports as `Liveness::Dead`, as `nvim_restart.rs` does.
//! - `init.lua` routes a typed `:close` to `wolf_do_close()`, which refuses the tab's last
//!   pane and closes any other.
//! - `InputEvent::Save` on a file changed on disk since Neovim read it holds the pump's request
//!   open behind `:write`'s `(y/n)` question, as `prompt_input.rs` measures. `BindTerminal` and
//!   `ToggleTerminal` are not fast input, so the pump sends them only once the question is
//!   answered, while a shell's exit reaches Neovim from core's runtime, outside the pump.
//! - Nothing between the rewrite of the file and `InputEvent::Save` enters a buffer, so
//!   `WolfAutoRead`'s `BufEnter` `:checktime` cannot find the conflict before `:write` does.

mod common;

use std::time::{Duration, Instant};

use common::{
    active_window, ch, ex_command, frame_of, frame_text, interactive_sh, open_conflicted_note,
    open_session, pid_alive, poll_frame, poll_until, probe_values, run_line, settle_for, sh_script,
    start_core_at, temp_md, term_key, terminal_windows, wait_for_pid, wait_for_pid_gone,
    wait_for_text, win_terminal, FlushWaiter,
};
use wolf_core::{
    InputEvent, Key, Liveness, SplitOrientation, TerminalId, TerminalTarget, WolfCore,
};

/// How long the exit case keeps Neovim's event loop blocked.
const WEDGE: Duration = Duration::from_secs(3);

/// How long after the wedge command is typed before the shell is told to exit, so Neovim is
/// inside the sleep when it does.
const WEDGE_SETTLE: Duration = Duration::from_millis(300);

/// How long after a restart before the snapshot's bindings are read.
const RESTART_SETTLE: Duration = Duration::from_secs(1);

/// How long after a terminal is hidden, or a queued show lands, before its state is read again.
const HIDDEN_SETTLE: Duration = Duration::from_secs(1);

/// How long after a shell's exit is published before a prompt is answered, so core has sent
/// Neovim the exit's `wolf_terminal_exited` call by then.
const EXIT_CALL_SETTLE: Duration = Duration::from_millis(500);

/// Makes an interactive shell print `PID=<its pid>`; the quotes keep `PID=` out of the echo.
const PRINT_PID_LINE: &str = "echo PI''D=$$";

/// A vertical split of Neovim's current window.
const SPLIT_CURRENT: TerminalTarget = TerminalTarget::Split {
    win: 0,
    orientation: SplitOrientation::Vertical,
};

/// Starts a core in a fresh canonical cwd.
fn start_core() -> (WolfCore, FlushWaiter) {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    start_core_at(cwd)
}

/// Opens `command` in a vertical split of the current window and returns the session with
/// the split's window, once that window is bound and active.
fn open_in_split(
    core: &WolfCore,
    waiter: &FlushWaiter,
    command: wolf_core::TerminalCommand,
) -> (TerminalId, i64) {
    let id = open_session(core, SPLIT_CURRENT, command);
    let win = poll_until(
        waiter,
        "the split placeholder to be bound and active",
        || {
            let active = core.read_snapshot().active_win;
            active.filter(|win| win_terminal(core, *win) == Some(id))
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the placeholder was active");
    (id, win)
}

/// The shell's exit is published at once, Neovim or no Neovim, and then closes its pane: the
/// placeholder window goes, the other window stays, and the session leaves the registry.
#[test]
fn the_shell_exiting_is_reported_and_closes_its_pane() {
    let (core, waiter) = start_core();
    let other = active_window(&core, &waiter);
    let (id, win) = open_in_split(
        &core,
        &waiter,
        sh_script("stty -echo; printf ready; read x; exit 7"),
    );
    wait_for_text(&core, &waiter, id, "ready");

    ex_command(
        &core,
        &format!("lua (vim.uv or vim.loop).sleep({})", WEDGE.as_millis()),
    );
    let wedged = Instant::now();
    std::thread::sleep(WEDGE_SETTLE);
    core.terminal_key(id, term_key(Key::Enter));
    let frame = poll_frame(
        &core,
        &waiter,
        id,
        "the frame to report the exit",
        |frame| frame.exited.is_some(),
    );
    let seen = wedged.elapsed();
    assert_eq!(
        frame.exited,
        Some(7),
        "a shell that ran `exit 7` must be reported as exited with 7."
    );
    assert!(
        seen < WEDGE,
        "the exit must be published while Neovim is still blocked ({WEDGE:?}), but it took \
         {seen:?}: the exit is reported only after a Neovim round trip."
    );

    poll_until(
        &waiter,
        "the exited session's window to close and the session to leave the registry",
        || {
            let snap = core.read_snapshot();
            (
                snap.win_buffers.contains_key(&win),
                snap.win_buffers.contains_key(&other),
                core.live_terminals().contains(&id),
                core.terminal_frame(id).is_some(),
            )
        },
        |state| *state == (false, true, false, false),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A shell exiting in its tabpage's last window leaves that window open with an empty,
/// unnamed buffer, and the session leaves the registry.
#[test]
fn a_shell_exiting_in_the_last_window_leaves_an_empty_buffer() {
    let (core, waiter) = start_core();
    let win = active_window(&core, &waiter);
    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("stty -echo; printf ready; read x; exit 0"),
    );
    let placeholder = core
        .read_snapshot()
        .win_buffers
        .get(&win)
        .map(|buffer| buffer.bufnr)
        .unwrap_or_else(|| panic!("window {win} has no win_buffers entry after open_terminal"));
    wait_for_text(&core, &waiter, id, "ready");

    core.terminal_key(id, term_key(Key::Enter));
    let after = poll_until(
        &waiter,
        "the last window to show another buffer once the shell exits; the placeholder staying \
         means the exit leaves a tabpage's last window alone",
        || core.read_snapshot().win_buffers.get(&win).cloned(),
        |buffer| {
            buffer
                .as_ref()
                .is_some_and(|buffer| buffer.bufnr != placeholder && buffer.terminal.is_none())
        },
    )
    .expect("poll_until returned only once the window had another buffer");
    assert_eq!(
        after.path, None,
        "the buffer that replaces the placeholder must be empty and unnamed."
    );
    poll_until(
        &waiter,
        "the exited session to leave the registry",
        || core.terminal_frame(id).is_none(),
        |gone| *gone,
    );
    assert!(
        !core.live_terminals().contains(&id),
        "an exited session must not be listed as live."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Closing a terminal's pane from Neovim hides the terminal: its shell keeps running, the list
/// reports it in no window, and it runs what it is typed while hidden. Shown again in another
/// window, its screen holds what it printed before and while hidden.
#[test]
fn closing_its_pane_hides_a_terminal_that_keeps_running_and_its_output() {
    let (core, waiter) = start_core();
    let other = active_window(&core, &waiter);
    let marker_dir = tempfile::tempdir().expect("failed to create the marker's directory");
    let marker = marker_dir.path().join("ran-while-hidden");
    let (id, win) = open_in_split(&core, &waiter, interactive_sh());
    run_line(&core, id, "echo before-$((2+3))");
    wait_for_text(&core, &waiter, id, "before-5");
    run_line(&core, id, PRINT_PID_LINE);
    let pid = wait_for_pid(&core, &waiter, id);

    ex_command(&core, "close");
    poll_until(
        &waiter,
        "`:close` to close the terminal's window",
        || core.read_snapshot().win_buffers.contains_key(&win),
        |present| !*present,
    );
    settle_for(&waiter, HIDDEN_SETTLE);
    let listed_win = core
        .terminal_list()
        .into_iter()
        .find(|info| info.id == id)
        .map(|info| info.win);
    assert_eq!(
        (core.live_terminals(), pid_alive(pid), listed_win),
        (vec![id], true, Some(None)),
        "after :close, (live terminals, shell pid {pid} alive, the list's window for {id:?}) must \
         be ([{id:?}], true, Some(None)): live and pid alive after :close, listed in no window. \
         Without {id:?}, or the pid gone, means closing the pane ended the terminal; None means \
         the list leaves out a hidden terminal; Some(Some(_)) means it reports a window that \
         closed."
    );

    core.set_terminal_shown(id, false);
    run_line(
        &core,
        id,
        &format!("echo hidden-$((3+4)); touch '{}'", marker.display()),
    );
    poll_until(
        &waiter,
        "the hidden terminal's shell to run a typed line, which touches the marker file; no file \
         means it ended or stopped reading its pty while hidden",
        || marker.exists(),
        |exists| *exists,
    );

    assert!(
        core.show_terminal(id),
        "show_terminal of a live hidden terminal must return true."
    );
    poll_until(
        &waiter,
        "the window shows the terminal again: show_terminal must put it in the current window",
        || win_terminal(&core, other),
        |shown| *shown == Some(id),
    );
    core.set_terminal_shown(id, true);
    poll_frame(
        &core,
        &waiter,
        id,
        "the reshown frame to hold both before-5, printed while shown, and hidden-7, printed \
         while hidden; before-5 missing means the screen was lost while hidden, hidden-7 missing \
         means output while hidden never reached the screen",
        |frame| {
            let text = frame_text(frame);
            text.contains("before-5") && text.contains("hidden-7")
        },
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `close_terminal` hangs the session up: its shell is gone and its pane closes.
#[test]
fn close_terminal_hangs_up_and_closes_the_pane() {
    let (core, waiter) = start_core();
    let (id, win) = open_in_split(&core, &waiter, sh_script("echo PID=$$; exec sleep 1000"));
    let pid = wait_for_pid(&core, &waiter, id);

    core.close_terminal(id);
    wait_for_pid_gone(pid, "the shell of a session close_terminal was called on");
    poll_until(
        &waiter,
        "the closed session's window to go and the session to leave the registry",
        || {
            (
                core.read_snapshot().win_buffers.contains_key(&win),
                core.terminal_frame(id).is_some(),
            )
        },
        |state| *state == (false, false),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `close_terminal` hangs up a hidden terminal too: its shell is gone, it leaves the registry
/// and the list, and no buffer names it.
#[test]
fn close_terminal_hangs_up_a_hidden_terminal() {
    let (core, waiter) = start_core();
    let probe_dir = tempfile::tempdir().expect("failed to create the probe's directory");
    let (id, win) = open_in_split(&core, &waiter, sh_script("echo PID=$$; exec sleep 1000"));
    let pid = wait_for_pid(&core, &waiter, id);
    ex_command(&core, "close");
    poll_until(
        &waiter,
        "`:close` to close the terminal's window",
        || core.read_snapshot().win_buffers.contains_key(&win),
        |present| !*present,
    );

    core.close_terminal(id);
    wait_for_pid_gone(
        pid,
        "the shell of a hidden terminal close_terminal was called on",
    );
    poll_until(
        &waiter,
        "the killed terminal to leave (live terminals, the list, the registry) as (false, false, \
         false); a true last element means core kept the exited terminal",
        || {
            (
                core.live_terminals().contains(&id),
                core.terminal_list().iter().any(|info| info.id == id),
                core.terminal_frame(id).is_some(),
            )
        },
        |state| *state == (false, false, false),
    );
    let expr = format!(
        "len(filter(getbufinfo(), {{_, b -> get(b.variables, 'wolf_terminal_id', 0) == {}}}))",
        id.0
    );
    let placeholders = probe_values(
        &core,
        &[expr.as_str()],
        &probe_dir.path().join("placeholder-count.txt"),
    );
    assert_eq!(
        placeholders,
        vec!["0".to_owned()],
        "no buffer may still carry the killed terminal's id {}, read as the count of buffers \
         tagged with it; a nonzero count means its hidden placeholder outlived its exit.",
        id.0
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `shutdown` returns only once every shell is gone, one that ignores `SIGHUP` included.
#[test]
fn shutdown_reaps_every_shell() {
    let (core, waiter) = start_core();
    let stubborn = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("trap '' HUP; echo PID=$$; exec sleep 1000"),
    );
    let plain = open_session(
        &core,
        SPLIT_CURRENT,
        sh_script("echo PID=$$; exec sleep 1000"),
    );
    let stubborn_pid = wait_for_pid(&core, &waiter, stubborn);
    let plain_pid = wait_for_pid(&core, &waiter, plain);

    core.shutdown().expect("shutdown should be Ok");
    assert!(
        !pid_alive(plain_pid),
        "the plain shell (pid {plain_pid}) must be gone once shutdown returns: alive or a zombie \
         means shutdown returns before the shells are hung up and reaped."
    );
    assert!(
        !pid_alive(stubborn_pid),
        "the shell that ignores SIGHUP (pid {stubborn_pid}) must be gone once shutdown returns: \
         still there means no SIGKILL follows the grace, or shutdown does not wait to reap it."
    );
}

/// A session keeps running while Neovim is dead and across `restart_nvim`, loses only its
/// binding, and is shown again by `bind_terminal`; an unknown id binds nothing.
#[test]
fn a_session_survives_a_neovim_restart() {
    let (core, waiter) = start_core();
    let id = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    run_line(&core, id, "echo before-$((1+2))");
    wait_for_text(&core, &waiter, id, "before-3");

    ex_command(&core, "lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)");
    poll_until(
        &waiter,
        "the core to report Neovim dead after its SIGKILL",
        || core.liveness(),
        |liveness| *liveness == Liveness::Dead,
    );

    run_line(&core, id, "echo dead-$((2+3))");
    wait_for_text(&core, &waiter, id, "dead-5");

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
    common::settle_for(&waiter, RESTART_SETTLE);
    assert_eq!(
        core.live_terminals(),
        vec![id],
        "the session must survive the restart; gone means restart_nvim hangs sessions up."
    );
    assert_eq!(
        frame_of(&core, id).exited,
        None,
        "the shell must still be running after the restart."
    );
    assert_eq!(
        terminal_windows(&core),
        Vec::new(),
        "the fresh Neovim's windows must carry no session before one is bound."
    );

    assert!(
        core.bind_terminal(id, TerminalTarget::Window(0)),
        "bind_terminal of a live session into the current window must return true."
    );
    let win = active_window(&core, &waiter);
    assert_eq!(
        win_terminal(&core, win),
        Some(id),
        "after bind_terminal returns, the current window {win} must carry the session."
    );

    run_line(&core, id, "echo after-$((3+4))");
    wait_for_text(&core, &waiter, id, "after-7");

    assert!(
        !core.bind_terminal(TerminalId(999), TerminalTarget::Window(0)),
        "bind_terminal of an id no session has must return false."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// After a restart, `queue_bind_terminal` puts a live session into a new split through the
/// input queue, so it lands behind an `Open` sent just before it: one window shows the file,
/// another the session, which keeps running with its output. An unknown id queues nothing.
///
/// A bind that skipped the queue would reach Neovim before the `Open`, whose `:edit` would
/// then land in the new split and replace the placeholder, hiding the terminal again.
#[test]
fn queue_bind_terminal_lands_behind_earlier_input() {
    let (core, waiter) = start_core();
    let fixture = temp_md("# queued rebind fixture\n");
    let canon_fixture =
        std::fs::canonicalize(fixture.path()).expect("failed to canonicalize the fixture");
    let id = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    run_line(&core, id, "echo kept-$((5+6))");
    wait_for_text(&core, &waiter, id, "kept-11");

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

    core.send_input(InputEvent::Open {
        path: fixture.path().to_path_buf(),
    });
    assert!(
        core.queue_bind_terminal(id, SPLIT_CURRENT),
        "queue_bind_terminal of a live session must return true."
    );

    let shown = || {
        let snap = core.read_snapshot();
        let file = snap
            .win_buffers
            .values()
            .any(|buffer| buffer.path.as_deref() == Some(canon_fixture.as_path()));
        let session = snap
            .win_buffers
            .values()
            .filter(|buffer| buffer.terminal == Some(id))
            .count();
        (file, session, core.live_terminals().contains(&id))
    };
    poll_until(
        &waiter,
        "one window to show the fixture and another the session; (true, 0, true) means the \
         bind reached Neovim before the Open, whose :edit replaced the placeholder and hid the \
         terminal",
        shown,
        |state| *state == (true, 1, true),
    );
    settle_for(&waiter, RESTART_SETTLE);
    assert_eq!(
        shown(),
        (true, 1, true),
        "(fixture shown, windows showing the session, session live) must stay (true, 1, true) \
         once the queue drains; a change means a later event displaced the bound session."
    );
    let frame = frame_of(&core, id);
    assert!(
        frame_text(&frame).contains("kept-11"),
        "the rebound session must be the same shell, still showing its output; the frame \
         reads:\n{}",
        frame_text(&frame)
    );

    assert!(
        !core.queue_bind_terminal(TerminalId(999), SPLIT_CURRENT),
        "queue_bind_terminal of an id no session has must return false; true means it queues a \
         bind without checking the session is live."
    );

    core.shutdown().expect("shutdown should be Ok");
    drop(fixture);
}

/// How many windows show terminal `id`.
fn windows_showing(core: &WolfCore, id: TerminalId) -> usize {
    core.read_snapshot()
        .win_buffers
        .values()
        .filter(|buffer| buffer.terminal == Some(id))
        .count()
}

/// The window flagged `is_drawer` in `win_buffers`, with the terminal it shows.
fn drawer_window(core: &WolfCore) -> Option<(i64, Option<TerminalId>)> {
    core.read_snapshot()
        .win_buffers
        .iter()
        .find(|(_, buffer)| buffer.is_drawer)
        .map(|(win, buffer)| (*win, buffer.terminal))
}

/// Whether `:write`'s `(y/n)` question is up on the command line.
fn save_prompt_showing(core: &WolfCore) -> bool {
    let snap = core.read_snapshot();
    snap.cmdline.active && snap.cmdline.prompt.contains("(y/n)")
}

/// Sends `InputEvent::Save` on the conflicted current buffer and waits for `:write`'s question,
/// which holds the pump's request open until it is answered.
fn raise_save_prompt(core: &WolfCore, waiter: &FlushWaiter) {
    core.send_input(InputEvent::Save);
    poll_until(
        waiter,
        "`:write`'s (y/n) prompt for a file changed on disk (premise: the pump holds later \
         input behind it)",
        || save_prompt_showing(core),
        |showing| *showing,
    );
}

/// Waits for terminal `id`'s exit to be published, or for core to have removed it already.
fn wait_for_exit(core: &WolfCore, waiter: &FlushWaiter, id: TerminalId) {
    poll_until(
        waiter,
        &format!("terminal {id:?}'s shell exit to be published"),
        || core.terminal_frame(id).map(|frame| frame.exited),
        |seen| !matches!(seen, Some(None)),
    );
}

/// Answers `:write`'s question with `n`, which is fast input, and waits for it to go.
fn answer_no(core: &WolfCore, waiter: &FlushWaiter) {
    core.send_input(ch('n'));
    poll_until(
        waiter,
        "`:write`'s prompt to close after `n`",
        || save_prompt_showing(core),
        |showing| !*showing,
    );
}

/// A hidden terminal whose shell exits while its `show_terminal` waits behind a prompt is not
/// shown when the show lands: no window shows it, the current window keeps its file, and the
/// terminal leaves the registry.
#[test]
fn a_terminal_that_exits_before_its_queued_show_lands_leaves_no_dead_pane() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd.clone());
    let (id, win) = open_in_split(
        &core,
        &waiter,
        sh_script("stty -echo; printf ready; read x; exit 0"),
    );
    wait_for_text(&core, &waiter, id, "ready");
    ex_command(&core, "close");
    poll_until(
        &waiter,
        "`:close` to close the terminal's window (premise: the terminal is hidden)",
        || core.read_snapshot().win_buffers.contains_key(&win),
        |present| !*present,
    );
    let note = open_conflicted_note(&core, &waiter, &cwd);
    raise_save_prompt(&core, &waiter);

    assert!(
        core.show_terminal(id),
        "show_terminal of a live hidden terminal must return true."
    );
    core.terminal_key(id, term_key(Key::Enter));
    wait_for_exit(&core, &waiter, id);
    settle_for(&waiter, EXIT_CALL_SETTLE);
    answer_no(&core, &waiter);

    let state = || {
        let current = {
            let snap = core.read_snapshot();
            snap.active_win
                .and_then(|active| snap.win_buffers.get(&active))
                .and_then(|buffer| buffer.path.clone())
        };
        (
            windows_showing(&core, id),
            current,
            core.terminal_frame(id).is_some(),
        )
    };
    let want = (0, Some(note.clone()), false);
    poll_until(
        &waiter,
        "(windows showing the exited terminal, the current window's file, terminal in the \
         registry) to be (0, note.txt, false)",
        state,
        |seen| *seen == want,
    );
    settle_for(&waiter, HIDDEN_SETTLE);
    assert_eq!(
        state(),
        want,
        "once the queued show has landed, (windows showing {id:?}, the current window's file, \
         {id:?} in the registry) must stay (0, {}, false). 1 window and no file means the show \
         put the exited terminal's placeholder in the current window, a dead pane; true means \
         core kept the exited terminal.",
        note.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The drawer's hidden terminal exiting while a toggle that would show it waits behind a prompt
/// opens no drawer when the toggle lands.
#[test]
fn a_drawer_terminal_that_exits_before_its_queued_toggle_lands_leaves_no_dead_drawer() {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd.clone());
    let editor = active_window(&core, &waiter);
    assert!(
        core.toggle_terminal(),
        "toggle_terminal must start the drawer's terminal"
    );
    let (_win, drawer) = poll_until(
        &waiter,
        "the drawer to open on a terminal",
        || drawer_window(&core),
        |drawer| matches!(drawer, Some((_, Some(_)))),
    )
    .expect("poll_until returned only once a drawer window existed");
    let drawer = drawer.expect("poll_until returned only once the drawer showed a terminal");
    core.toggle_terminal();
    poll_until(
        &waiter,
        "the second toggle to hide the drawer (premise: its terminal is hidden)",
        || drawer_window(&core),
        Option::is_none,
    );
    core.focus_win(editor);
    poll_until(
        &waiter,
        "the editor window to be current",
        || core.read_snapshot().active_win,
        |active| *active == Some(editor),
    );
    open_conflicted_note(&core, &waiter, &cwd);
    raise_save_prompt(&core, &waiter);

    assert!(
        core.toggle_terminal(),
        "toggle_terminal with the drawer's terminal live and hidden must queue a toggle."
    );
    run_line(&core, drawer, "exit");
    wait_for_exit(&core, &waiter, drawer);
    settle_for(&waiter, EXIT_CALL_SETTLE);
    answer_no(&core, &waiter);

    let state = || (drawer_window(&core), windows_showing(&core, drawer));
    poll_until(
        &waiter,
        "(drawer window, windows showing the exited drawer terminal) to be (None, 0)",
        state,
        |seen| *seen == (None, 0),
    );
    settle_for(&waiter, HIDDEN_SETTLE);
    assert_eq!(
        state(),
        (None, 0),
        "once the queued toggle has landed, (drawer window, windows showing {drawer:?}) must stay \
         (None, 0). A drawer window means the toggle opened the drawer on the exited terminal's \
         placeholder, a dead drawer."
    );

    core.shutdown().expect("shutdown should be Ok");
}

//! Integration tests of `wolf-core`'s terminal sessions and the frame they publish: a real
//! `/bin/sh` in a real pty, driven through the `WolfCore` session API, beside a real, hermetic
//! Neovim that holds the placeholder windows.
//!
//! Covered: output reaching the frame's cells and keys reaching the shell, a resize reaching both
//! the frame and the shell, a resize straight after each of many opens reaching `stty size`, a
//! size a program writes back after a resize being set again, an unchanged resize publishing no
//! frame while a change of the cell size alone still signals the shell, a resize undoing a
//! program's DECCOLM grid and reaching the pty that grid left behind, the shell's environment and
//! cwd, the shell starting with `SIGPIPE` at its default, id allocation, a failed spawn, the
//! placeholder's binding in `Snapshot.win_buffers`, `pane_status` for a terminal pane, row
//! versions, a one-row change republishing that row and sharing the rest with the frame before,
//! output that changes nothing visible publishing no frame while a title-only change still
//! publishes, the scrollback holding `TERMINAL_SCROLLBACK_LINES` rows, publishing through the
//! wake without `seq`, the publish coalescing, the render hold of synchronized output, the
//! colours taken from the editor, typed `:terminal`, and every shorter form Neovim accepts for
//! it down to `:te`, opening a session in the current window, a session marked not shown feeding
//! its emulator and answering its program while it publishes nothing and fires no wake, and
//! showing it again publishing every row at once without moving `Snapshot.generation`.
//!
//! ## Premises about the components
//!
//! Each is measured by these tests against the real component, not assumed:
//!
//! - `/bin/sh` is bash 3.2 in POSIX mode on macOS and the dev shell's `sh` on Linux. With no
//!   argument on a tty it is interactive and echoes what it is typed, so a test looks for the
//!   output of an expression (`$((6*7))`) that the typed text does not contain.
//! - `stty -echo` stops the tty echoing input, and with `ICRNL` still on a CR ends a `read`.
//! - `sleep` accepts a fractional argument (`sleep 0.05`) on both platforms.
//! - The kernel sends `SIGWINCH` for a `TIOCSWINSZ` that changes only the pixel fields, and a
//!   `trap … WINCH` in `sh -c` runs once the foreground `sleep` returns. `winch-1` and
//!   `winch-2` measure both.
//! - libghostty-vt resizes its grid to 132 columns on `ESC[?3h` once mode 40 is set, and a
//!   resize leaves mode 40 set. The two 132-column polls of the DECCOLM test measure both.
//! - A plain `:hi` changes no `ColorScheme` state, so `:doautocmd ColorScheme` is what makes
//!   `wolf_theme` emit again, as `theme.rs` does. Changing `Normal` makes Neovim send
//!   `default_colors_set` in its next redraw batch.
//! - Paths are compared after `canonicalize` or with `pwd -P`, since macOS temp dirs sit
//!   behind the `/var` → `/private/var` link.
//! - Neovim's own `:terminal` makes a buffer whose `&buftype` is `terminal`, while a session's
//!   placeholder is `nofile`, so `&buftype` tells which of the two a typed word opened.
//! - Under `stty raw`, `dd bs=1 count=2` returns once it has read two bytes of the session's
//!   reply to `ESC [ c`, on both platforms. The hidden-session test's `terminal_cwd` poll
//!   measures it, with `terminal_reports.rs` measuring that a session answers `ESC [ c` and
//!   `terminal_input.rs` that an `OSC 7` with an empty host is decoded.
//! - libghostty-vt reports neither an SGR reset, a BEL nor a rewrite of a row's own text as a
//!   full redraw, which would publish however equal the rows read again. The no-change test's
//!   version count measures it.
//! - Printing at the cursor without leaving its row is no full redraw, which the row-sharing
//!   test's untouched rows measure.
//! - libghostty-vt's scrollback line limit counts rows, holds exactly the limit until it is
//!   first passed, and then drops a whole page, so a few lines past the limit leave fewer than
//!   the limit. The scrollback test's two bounds measure it.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{
    active_window, ex_command, frame_of, frame_text, grid_of_win, interactive_sh, open_session,
    poll_frame, poll_until, probe_values, run_line, settle_for, sh_script, start_core_at,
    start_core_recording, term_key, terminal_windows, wait_for_text, FlushWaiter, POLL_INTERVAL,
};
use wolf_core::{
    Key, Rgb, SplitOrientation, TerminalCommand, TerminalFrame, TerminalId, TerminalTarget,
    WolfCore, NO_NAME, TERMINAL_PUBLISH_INTERVAL, TERMINAL_RENDER_HOLD_MAX,
    TERMINAL_SCROLLBACK_LINES,
};

/// How long a session is left alone before a measurement that a stray publish would spoil.
const QUIET_SETTLE: Duration = Duration::from_millis(500);

/// How many sessions the resize-at-open test opens and resizes at once, one after another.
const RESIZE_AT_OPEN_ROUNDS: usize = 20;

/// A vertical split of Neovim's current window.
const SPLIT_CURRENT: TerminalTarget = TerminalTarget::Split {
    win: 0,
    orientation: SplitOrientation::Vertical,
};

/// Starts a core in a fresh cwd, returning it with its waiter and the canonical cwd.
fn start_core() -> (WolfCore, FlushWaiter, PathBuf) {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd.clone());
    (core, waiter, cwd)
}

/// Raises `updatetime` so no `CursorHold` autocmd redraws while a test measures wakes and `seq`.
fn quiet_neovim(core: &WolfCore, waiter: &FlushWaiter) {
    ex_command(core, "set updatetime=600000");
    settle_for(waiter, QUIET_SETTLE);
}

/// What an interactive shell prints for an expression reaches the frame's cells, and the
/// Enter that runs it reaches the shell through `terminal_key`.
#[test]
fn output_reaches_cells_and_keys_reach_the_shell() {
    let (core, waiter, _cwd) = start_core();
    let id = open_session(&core, TerminalTarget::Window(0), interactive_sh());

    run_line(&core, id, "echo wolf-$((6*7))");
    let frame = wait_for_text(&core, &waiter, id, "wolf-42");
    assert!(
        (0..frame.rows).any(|row| {
            let text = frame.row_text(row);
            text.contains("wolf-42") && !text.contains("echo")
        }),
        "`wolf-42` must be on an output row of its own, not only on the echoed command line; the \
         frame reads:\n{}",
        frame_text(&frame)
    );
    assert_eq!(
        frame.shell, "sh",
        "the frame's shell must be the program's basename, \"sh\", not {:?}.",
        frame.shell
    );
    assert_eq!(
        frame.exited, None,
        "the interactive shell is still running, so `exited` must be None."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `resize_terminal` resizes the frame and the pty: the frame is 100x30 and `stty size` in
/// the shell prints `30 100`.
#[test]
fn resize_reaches_the_frame_and_the_shell() {
    let (core, waiter, _cwd) = start_core();
    let id = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    let before = frame_of(&core, id);
    assert_eq!(
        (before.cols, before.rows),
        (80, 24),
        "a session that was never resized must start at the default 80x24, not {}x{}.",
        before.cols,
        before.rows
    );

    core.resize_terminal(id, 100, 30, 9, 18);
    poll_frame(
        &core,
        &waiter,
        id,
        "the frame to be 100x30 after resize_terminal(100, 30); 80x24 means the emulator was \
         never resized",
        |frame| (frame.cols, frame.rows) == (100, 30),
    );

    run_line(&core, id, "stty size");
    let frame = poll_frame(
        &core,
        &waiter,
        id,
        "`stty size` to print the pty's size",
        |frame| frame_text(frame).contains("30 100") || frame_text(frame).contains("24 80"),
    );
    assert!(
        frame_text(&frame).contains("30 100"),
        "`stty size` must print `30 100` once the session is 100x30; `24 80` means the pty was \
         never given the size (no TIOCSWINSZ), or a size the shell wrote back was never set \
         again. The frame reads:\n{}",
        frame_text(&frame)
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A resize made straight after each of many opens reaches the shell: `stty size` prints
/// `30 100` in every round. bash's readline reads the window size and writes it back as it
/// starts reading a line, so a resize made straight after an open can land between the two, and
/// core must set the size again once the shell has written the old one back.
#[test]
fn resize_at_open_reaches_the_shell_every_time() {
    let (core, waiter, _cwd) = start_core();

    for round in 0..RESIZE_AT_OPEN_ROUNDS {
        // Each open replaces the last placeholder, hiding the last terminal, which keeps running.
        let id = open_session(&core, TerminalTarget::Window(0), interactive_sh());
        core.resize_terminal(id, 100, 30, 9, 18);
        poll_frame(
            &core,
            &waiter,
            id,
            &format!(
                "round {round}: the frame to be 100x30 after resize_terminal(100, 30) and to show \
                 the shell's prompt; 80x24 means the emulator was never resized, and an empty \
                 100x30 frame means the shell never printed a prompt"
            ),
            |frame| (frame.cols, frame.rows) == (100, 30) && !frame_text(frame).trim().is_empty(),
        );

        run_line(&core, id, "stty size");
        let frame = poll_frame(
            &core,
            &waiter,
            id,
            &format!("round {round}: `stty size` to print the pty's size"),
            |frame| frame_text(frame).contains("30 100") || frame_text(frame).contains("24 80"),
        );
        assert!(
            frame_text(&frame).contains("30 100"),
            "round {round}: `stty size` must print `30 100` after resize_terminal(100, 30) made \
             straight after the open; `24 80` means the size the shell read before the resize and \
             wrote back after it stood, because the pty was never set to the session's size again. \
             The frame reads:\n{}",
            frame_text(&frame)
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// A size a program writes back after a resize is set again. The script stands in for
/// readline: it reads the size before the resize and writes it back after, and core must set
/// the resized size again before the frame that shows the script's next output, so the
/// `stty size` that follows prints `30 100`.
#[test]
fn a_size_written_back_after_a_resize_is_set_again() {
    let (core, waiter, _cwd) = start_core();
    let script = "s=$(stty size); printf 'size-read\\n'; read z; \
                  stty rows \"${s% *}\" cols \"${s#* }\"; printf 'written-back\\n'; read z; \
                  stty size; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "size-read");

    core.resize_terminal(id, 100, 30, 9, 18);
    core.terminal_key(id, term_key(Key::Enter));
    wait_for_text(&core, &waiter, id, "written-back");

    core.terminal_key(id, term_key(Key::Enter));
    let frame = poll_frame(
        &core,
        &waiter,
        id,
        "`stty size` to print the pty's size",
        |frame| frame_text(frame).contains("30 100") || frame_text(frame).contains("24 80"),
    );
    assert!(
        frame_text(&frame).contains("30 100"),
        "`stty size` must print `30 100` after resize_terminal(100, 30); `24 80` means the size \
         the program read before the resize and wrote back after it stood, because no reader tick \
         set the pty back to the session's size. The frame reads:\n{}",
        frame_text(&frame)
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A resize to the size and cell size the session already has publishes no frame, a zero cell
/// size at the same size counts as unchanged, and a change of the cell size alone still reaches
/// the shell as `SIGWINCH`. The equal case is watched through the frame's version, which gates a
/// front-end's repaint, because the kernel already drops a `TIOCSWINSZ` that changes nothing.
#[test]
fn equal_resizes_publish_nothing_and_a_cell_size_change_signals_the_shell() {
    let (core, waiter, _cwd) = start_core();
    let script = "n=0; trap 'n=$((n+1)); printf \"winch-%d \" \"$n\"' WINCH; printf ready; \
                  while :; do sleep 0.05; done";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "ready");

    // Standard signals coalesce, so each SIGWINCH is seen before the next resize is sent.
    core.resize_terminal(id, 100, 30, 9, 18);
    poll_frame(
        &core,
        &waiter,
        id,
        "the frame to be 100x30 and the shell's trap to print `winch-1` after resizing from \
         80x24 at 8x16; a 100x30 frame without it means the pty got no TIOCSWINSZ",
        |frame| (frame.cols, frame.rows) == (100, 30) && frame_text(frame).contains("winch-1"),
    );
    settle_for(&waiter, QUIET_SETTLE);
    let v1 = frame_of(&core, id).version;

    core.resize_terminal(id, 100, 30, 9, 18);
    settle_for(&waiter, QUIET_SETTLE);
    let after_equal = frame_of(&core, id);
    assert_eq!(
        after_equal.version, v1,
        "resize_terminal(100, 30, 9, 18) on a session already 100x30 at 9x18 must publish no \
         frame, but the version moved from {v1} to {}: an unchanged resize stamps every row and \
         makes a front-end repaint the whole pane.",
        after_equal.version
    );

    core.resize_terminal(id, 100, 30, 0, 0);
    settle_for(&waiter, QUIET_SETTLE);
    let after_zero = frame_of(&core, id);
    assert_eq!(
        after_zero.version, v1,
        "resize_terminal(100, 30, 0, 0) keeps the current 9x18 cell size, so at the same size it \
         is unchanged and must publish no frame, but the version moved from {v1} to {}: the \
         guard compares the cell size as passed rather than the one it resolves to.",
        after_zero.version
    );
    assert!(
        !frame_text(&after_zero).contains("winch-2"),
        "the shell saw a second SIGWINCH from resizes that changed nothing, so the `winch-2` \
         awaited below would not show that a cell-size change reaches the pty. The frame \
         reads:\n{}",
        frame_text(&after_zero)
    );

    core.resize_terminal(id, 100, 30, 10, 20);
    poll_frame(
        &core,
        &waiter,
        id,
        "the shell's trap to print `winch-2` after the cell size alone changed from 9x18 to \
         10x20; without it the pty got no TIOCSWINSZ, as when a guard compares only the size",
        |frame| frame_text(frame).contains("winch-2"),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A program's DECCOLM resizes the grid alone: a resize to the pane's size undoes it although
/// the pty already has that size, and a resize to the grid's size still reaches the pty.
#[test]
fn a_resize_undoes_a_deccolm_grid_and_reaches_the_pty_it_left_behind() {
    let (core, waiter, _cwd) = start_core();
    let script = "stty -echo; printf ready; read x; printf '\\033[?40h\\033[?3h'; read y; \
                  printf '\\033[?3h'; read z; stty size; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "ready");

    core.resize_terminal(id, 100, 30, 9, 18);
    poll_frame(
        &core,
        &waiter,
        id,
        "the frame to be 100x30 after resize_terminal(100, 30) from the default 80x24",
        |frame| (frame.cols, frame.rows) == (100, 30),
    );

    core.terminal_key(id, term_key(Key::Enter));
    poll_frame(
        &core,
        &waiter,
        id,
        "the frame to be 132x30 after the shell printed `ESC[?40h ESC[?3h`; a 100x30 frame means \
         libghostty-vt ignored DECCOLM under mode 40, so the test's premise failed and the \
         resize guard is not at fault",
        |frame| (frame.cols, frame.rows) == (132, 30),
    );

    core.resize_terminal(id, 100, 30, 9, 18);
    poll_frame(
        &core,
        &waiter,
        id,
        "the frame to return to 100x30 after resize_terminal(100, 30) undid the program's 132x30 \
         grid; a frame still at 132 columns means the resize was skipped because it matched the \
         size last sent to the pty rather than the grid's",
        |frame| (frame.cols, frame.rows) == (100, 30),
    );

    core.terminal_key(id, term_key(Key::Enter));
    poll_frame(
        &core,
        &waiter,
        id,
        "the frame to be 132x30 after a second `ESC[?3h`; a 100x30 frame means the resize to \
         100x30 cleared mode 40, so the test's premise failed and the guard is not at fault",
        |frame| (frame.cols, frame.rows) == (132, 30),
    );

    core.resize_terminal(id, 132, 30, 9, 18);
    core.terminal_key(id, term_key(Key::Enter));
    let frame = poll_frame(
        &core,
        &waiter,
        id,
        "`stty size` to print the pty's size",
        |frame| frame_text(frame).contains("30 132") || frame_text(frame).contains("30 100"),
    );
    assert!(
        frame_text(&frame).contains("30 132"),
        "`stty size` must print `30 132` after resize_terminal(132, 30); `30 100` means the pty \
         kept its old size because the resize was skipped for matching the grid, which DECCOLM \
         had already made 132x30. The frame reads:\n{}",
        frame_text(&frame)
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The shell runs with `TERM=xterm-256color`, `COLORTERM=truecolor` and `TERM_PROGRAM=Wolf`
/// over the app's own values, in the tabpage's cwd.
#[test]
fn the_shell_gets_the_terminal_environment_and_the_tabpage_cwd() {
    // Decoys, so a session that only inherits the test's environment shows them instead.
    std::env::set_var("TERM", "dumb");
    std::env::set_var("COLORTERM", "decoy-colorterm");
    std::env::set_var("TERM_PROGRAM", "decoy-term-program");
    let (core, waiter, cwd) = start_core();
    let script = format!(
        "printf '%s|%s|%s|' \"$TERM\" \"$COLORTERM\" \"$TERM_PROGRAM\"; \
         if [ \"$(pwd -P)\" = '{}' ]; then echo cwd-match; else echo cwd-mismatch; pwd -P; fi; \
         exec sleep 1000",
        cwd.display()
    );
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(&script));

    let frame = wait_for_text(&core, &waiter, id, "|cwd-m");
    let text = frame_text(&frame);
    assert!(
        text.contains("xterm-256color|truecolor|Wolf|"),
        "the shell must see TERM=xterm-256color, COLORTERM=truecolor and TERM_PROGRAM=Wolf; a \
         decoy (dumb, decoy-colorterm, decoy-term-program) means that variable was inherited \
         rather than set. The frame reads:\n{text}"
    );
    assert!(
        text.contains("|cwd-match"),
        "the shell must start in the tabpage's cwd, {}; cwd-mismatch means `current_dir` was not \
         set (the printed path follows it). The frame reads:\n{text}",
        cwd.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The shell starts with `SIGPIPE` at its default action, although the process running core
/// ignores it, through libtest here and through `WolfCore::start` in any host. Otherwise every
/// `yes | head` in a terminal pane would end with `Broken pipe` rather than quietly.
///
/// `yes` killed by `SIGPIPE` exits with 141 (128 + 13) in both platforms' `/bin/sh`; a `yes`
/// that inherited an ignored `SIGPIPE` gets `EPIPE` and exits 1 on both. The status is printed
/// with a closing `=end`, so a frame torn inside the number cannot be read as a status.
#[test]
fn the_shell_starts_with_sigpipe_at_its_default() {
    let (core, waiter, _cwd) = start_core();
    let script = "(yes; echo \"yes-exit=$?=end\" >&2) | head -n 1 >/dev/null; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));

    let frame = wait_for_text(&core, &waiter, id, "=end");
    let text = frame_text(&frame);
    assert!(
        text.contains("yes-exit=141=end"),
        "`yes` writing into a closed pipe must be killed by SIGPIPE, status 141; `yes-exit=1` \
         means the shell inherited an ignored SIGPIPE, so `yes` exited on EPIPE, and any other \
         status means the script did not run as written. The frame reads:\n{text}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Ids count up from 1 per core and are never reused, and `live_terminals` lists the running
/// sessions in ascending order.
#[test]
fn ids_count_up_and_are_never_reused() {
    let (core, waiter, _cwd) = start_core();
    let sleeper = || sh_script("exec sleep 1000");

    let first = open_session(&core, TerminalTarget::Window(0), sleeper());
    let second = open_session(&core, SPLIT_CURRENT, sleeper());
    assert_eq!(
        (first, second),
        (TerminalId(1), TerminalId(2)),
        "a core's first two sessions must be ids 1 and 2."
    );

    core.close_terminal(first);
    poll_until(
        &waiter,
        "session 1 to leave the registry after close_terminal",
        || (core.terminal_frame(first).is_none(), core.live_terminals()),
        |(gone, live)| *gone && *live == vec![second],
    );

    let third = open_session(&core, SPLIT_CURRENT, sleeper());
    assert_eq!(
        third,
        TerminalId(3),
        "the id after 1 and 2 must be 3 even though 1 is free again; {third:?} means a freed id \
         was reused, so a front-end could bind a stale pane to a new session."
    );
    assert_eq!(
        core.live_terminals(),
        vec![second, third],
        "live_terminals must list the running sessions in ascending order."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A program that cannot be started opens nothing: `None`, no placeholder bound to a session
/// and no session in the registry.
#[test]
fn a_missing_program_opens_nothing() {
    let (core, waiter, _cwd) = start_core();
    let missing = TerminalCommand {
        program: PathBuf::from("/nonexistent/wolf-shell"),
        args: Vec::new(),
    };

    let opened = core.open_terminal(TerminalTarget::Window(0), Some(missing));
    assert_eq!(
        opened, None,
        "open_terminal with a program that does not exist must return None, not {opened:?}."
    );
    settle_for(&waiter, QUIET_SETTLE);
    assert_eq!(
        terminal_windows(&core),
        Vec::new(),
        "no window may carry a session after a failed open; one does when the placeholder is \
         bound before the spawn and kept when the spawn fails."
    );
    assert_eq!(
        core.live_terminals(),
        Vec::new(),
        "no session may be registered after a failed spawn."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `open_terminal(Window(0))` binds the session to the current window: its `WinBuffer`
/// carries the id and no path, the path trackers do not see it, it is full width, and its
/// buffer is the unlisted, unnamed, unmodifiable `nofile` placeholder the spec describes.
#[test]
fn the_placeholder_is_bound_in_win_buffers() {
    let (core, waiter, cwd) = start_core();
    let win = active_window(&core, &waiter);
    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("exec sleep 1000"),
    );

    // D4: the bind ends with wolf_sync_windows, so the binding is in the snapshot on return.
    let bound = core.read_snapshot().win_buffers.get(&win).cloned();
    let bound = bound.unwrap_or_else(|| {
        panic!("window {win} has no win_buffers entry right after open_terminal returned")
    });
    assert_eq!(
        bound.terminal,
        Some(id),
        "right after open_terminal returns, window {win}'s WinBuffer must carry {id:?}, not {:?}. \
         None means init.lua sends no id, core ignores the terminal_id element of wolf_windows, or \
         open_terminal returns before the binding is applied.",
        bound.terminal
    );
    assert_eq!(
        bound.path, None,
        "the placeholder is unnamed, so its WinBuffer must have no path."
    );
    assert!(
        !core.read_snapshot().buffers.contains_key(&win),
        "the path tracker `buffers` must not list the placeholder's window {win}."
    );
    poll_until(
        &waiter,
        "the placeholder's window to be full width",
        || core.read_snapshot().full_width.get(&win).copied(),
        |full| *full == Some(true),
    );

    let probe = cwd.join("placeholder-probe.txt");
    let buf = format!("winbufnr({win})");
    let exprs = [
        format!("getbufvar({buf}, '&buftype')"),
        format!("getbufvar({buf}, '&modifiable')"),
        format!("getbufvar({buf}, '&buflisted')"),
        format!("getbufvar({buf}, '&bufhidden')"),
        format!("getbufvar({buf}, '&swapfile')"),
        format!("getbufvar({buf}, 'wolf_full_width') ? 1 : 0"),
        format!("getbufvar({buf}, 'wolf_terminal_id')"),
        format!("'name:' . bufname({buf})"),
    ];
    let exprs: Vec<&str> = exprs.iter().map(String::as_str).collect();
    let values = probe_values(&core, &exprs, &probe);
    assert_eq!(
        values,
        vec![
            "nofile".to_owned(),
            "0".to_owned(),
            "0".to_owned(),
            "hide".to_owned(),
            "0".to_owned(),
            "1".to_owned(),
            id.0.to_string(),
            "name:".to_owned(),
        ],
        "the placeholder buffer must read (buftype, modifiable, buflisted, bufhidden, swapfile, \
         b:wolf_full_width, b:wolf_terminal_id, name) as nofile, 0, 0, hide, 0, 1, {}, empty. A \
         bufhidden of wipe throws the placeholder away with its window, so showing the terminal \
         again makes another buffer.",
        id.0
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Typing `:terminal`, or any shorter form Neovim accepts for it down to `:te`, opens a core
/// session in the current window: the window's `WinBuffer` carries a new session, its buffer
/// is the `nofile` placeholder rather than Neovim's own terminal, and a line typed into the
/// session runs in a shell.
#[test]
fn typed_terminal_words_open_a_session_here() {
    common::pin_default_shell();
    for word in [
        "terminal", "term", "ter", "te", "termi", "termin", "termina",
    ] {
        let (core, waiter, cwd) = start_core();
        let win = active_window(&core, &waiter);
        let before = core
            .read_snapshot()
            .win_buffers
            .get(&win)
            .map(|buffer| buffer.bufnr);

        ex_command(&core, word);
        poll_until(
            &waiter,
            &format!("typed `:{word}` to change window {win}'s buffer"),
            || core.read_snapshot().win_buffers.get(&win).cloned(),
            |buffer| {
                buffer
                    .as_ref()
                    .is_some_and(|buffer| buffer.terminal.is_some() || Some(buffer.bufnr) != before)
            },
        );
        // A changed bufnr may be seen before the binding lands; let it settle, then read again.
        settle_for(&waiter, QUIET_SETTLE);
        let after = core
            .read_snapshot()
            .win_buffers
            .get(&win)
            .cloned()
            .unwrap_or_else(|| panic!("window {win} left win_buffers after typed `:{word}`"));

        let probe = cwd.join("typed-terminal-probe.txt");
        let buftype = format!("getbufvar(winbufnr({win}), '&buftype')");
        let values = probe_values(&core, &[buftype.as_str()], &probe);
        assert_eq!(
            (after.terminal.is_some(), values[0].as_str()),
            (true, "nofile"),
            "typed `:{word}` must open a core session in the current window {win}: its \
             WinBuffer must carry a session and its buffer be the nofile placeholder. (false, \
             \"terminal\") means init.lua has no `{word}` abbreviation, so Neovim's own \
             :terminal ran; (false, \"\") means the abbreviation ran but core opened no \
             session (no `wolf_terminal_open` handler)."
        );
        let id = after
            .terminal
            .expect("the assertion above checked the window carries a session");
        assert_eq!(
            core.live_terminals(),
            vec![id],
            "typed `:{word}` must start exactly one session, the one window {win} shows."
        );

        run_line(&core, id, "echo typed-$((4+5))");
        wait_for_text(&core, &waiter, id, "typed-9");

        core.shutdown().expect("shutdown should be Ok");
    }
}

/// `pane_status` of a terminal pane's grid reports the terminal's name, which for a core's first
/// terminal is its shell's, `sh`, and empty paths.
#[test]
fn pane_status_reports_the_shell_name() {
    let (core, waiter, _cwd) = start_core();
    let win = active_window(&core, &waiter);
    let _id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("exec sleep 1000"),
    );
    let grid = poll_until(
        &waiter,
        "a grid showing the placeholder's window",
        || grid_of_win(&core, win),
        Option::is_some,
    )
    .expect("poll_until returned only once the grid was found");

    let status = core.pane_status(grid);
    assert_eq!(
        (
            status.filename.as_str(),
            status.display_path.as_str(),
            status.abs_path.as_str()
        ),
        ("sh", "", ""),
        "a terminal pane's status must be its terminal's name, `sh` for a core's first, with empty \
         paths, not {status:?}. \
         {NO_NAME:?} means pane_status read the placeholder's buffer name instead of the \
         session."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Each row's version is the frame version at which the row last changed: a written row moves
/// past the previous frame's version, an untouched row keeps its version, and after a resize
/// every row carries the resize frame's version.
#[test]
fn row_versions_follow_the_rows_that_change() {
    let (core, waiter, _cwd) = start_core();
    // The cursor rests on row 11 between steps, so rows 2, 7 and 20 are written or untouched
    // but never crossed by it.
    let script = "stty -echo; printf ready; read x; printf '\\033[3;1HAAA\\033[12;1H'; read y; \
                  printf '\\033[8;1HCCC\\033[12;1H'; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "ready");
    settle_for(&waiter, QUIET_SETTLE);
    let f0 = frame_of(&core, id);
    assert_eq!(
        f0.row_versions.len(),
        usize::from(f0.rows),
        "row_versions must hold one version per row."
    );

    core.terminal_key(id, term_key(Key::Enter));
    let f1 = poll_frame(&core, &waiter, id, "AAA on row 2", |frame| {
        frame.row_text(2) == "AAA" && frame.cursor.as_ref().is_some_and(|cursor| cursor.row == 11)
    });
    assert!(
        f1.row_versions[2] > f0.version && f1.row_versions[2] <= f1.version,
        "row 2 was written after frame {}, so its version must be above it and at most the \
         current {}, not {}.",
        f0.version,
        f1.version,
        f1.row_versions[2]
    );
    assert!(
        f1.row_versions[7] <= f0.version && f1.row_versions[20] <= f0.version,
        "rows 7 and 20 were not touched after frame {}, so their versions must not pass it, not \
         {} and {}: every row is stamped on every publish.",
        f0.version,
        f1.row_versions[7],
        f1.row_versions[20]
    );

    core.terminal_key(id, term_key(Key::Enter));
    let f2 = poll_frame(&core, &waiter, id, "CCC on row 7", |frame| {
        frame.row_text(7) == "CCC" && frame.cursor.as_ref().is_some_and(|cursor| cursor.row == 11)
    });
    assert!(
        f2.row_versions[7] > f1.version && f2.row_versions[7] <= f2.version,
        "row 7 was written after frame {}, so its version must be above it and at most {}, not \
         {}.",
        f1.version,
        f2.version,
        f2.row_versions[7]
    );
    assert_eq!(
        (f2.row_versions[2], f2.row_versions[20]),
        (f1.row_versions[2], f1.row_versions[20]),
        "rows 2 and 20 did not change while row 7 was written, so they must keep their versions."
    );

    core.resize_terminal(id, 90, 30, 8, 16);
    let f3 = poll_frame(&core, &waiter, id, "the frame to be 90x30", |frame| {
        (frame.cols, frame.rows) == (90, 30)
    });
    assert_eq!(
        f3.row_versions.len(),
        30,
        "after growing to 30 rows, row_versions must hold 30 versions."
    );
    let stale: Vec<(usize, u64)> = f3
        .row_versions
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, version)| *version != f3.version)
        .collect();
    assert!(
        stale.is_empty(),
        "a resize redraws every row, so every row's version must be the frame's {}; these rows \
         (row, version) are not: {stale:?}. A full redraw is being treated as a partial one.",
        f3.version
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Output that changes one row republishes that row alone: every other row shares the earlier
/// frame's allocation and keeps its version, and the changed row gets a new one and a newer
/// version.
///
/// A frame that reads every row, as showing a session or a colour push makes, shares none, so
/// the settle before the first frame keeps one out of the pair compared.
#[test]
fn a_changed_row_is_republished_and_the_rest_shared() {
    let (core, waiter, _cwd) = start_core();
    let script = "stty -echo; printf ready; read x; printf AAA; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "ready");
    settle_for(&waiter, QUIET_SETTLE);
    let f0 = frame_of(&core, id);

    core.terminal_key(id, term_key(Key::Enter));
    let f1 = poll_frame(&core, &waiter, id, "`readyAAA` on row 0", |frame| {
        frame.row_text(0) == "readyAAA"
    });
    assert_eq!(
        (f1.row_cells.len(), f1.row_versions.len()),
        (f0.row_cells.len(), f0.row_versions.len()),
        "premise: the session was not resized, so both frames must hold as many rows, but \
         (row_cells, row_versions) went from ({}, {}) to ({}, {}).",
        f0.row_cells.len(),
        f0.row_versions.len(),
        f1.row_cells.len(),
        f1.row_versions.len()
    );
    let unshared: Vec<usize> = (1..f1.row_cells.len())
        .filter(|row| !Arc::ptr_eq(&f0.row_cells[*row], &f1.row_cells[*row]))
        .collect();
    assert!(
        unshared.is_empty(),
        "only row 0 changed between frames {} and {}, so every other row must share frame {}'s \
         allocation, but rows {unshared:?} of {} hold new ones.",
        f0.version,
        f1.version,
        f0.version,
        f1.row_cells.len()
    );
    let restamped: Vec<(usize, u64, u64)> = (1..f1.row_versions.len())
        .filter(|row| f1.row_versions[*row] != f0.row_versions[*row])
        .map(|row| (row, f0.row_versions[row], f1.row_versions[row]))
        .collect();
    assert!(
        restamped.is_empty(),
        "only row 0 changed between frames {} and {}, so every other row must keep its version; \
         these (row, version before, version after) moved: {restamped:?}.",
        f0.version,
        f1.version
    );
    assert!(
        !Arc::ptr_eq(&f0.row_cells[0], &f1.row_cells[0]) && f1.row_versions[0] > f0.version,
        "row 0 changed from {:?} to {:?}, so it must hold a new allocation (shared: {}) and a \
         version above frame {}'s (it has {}).",
        f0.row_text(0),
        f1.row_text(0),
        Arc::ptr_eq(&f0.row_cells[0], &f1.row_cells[0]),
        f0.version,
        f1.row_versions[0]
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Output that changes nothing a frame shows publishes no frame, and a change of the title
/// alone still publishes one.
///
/// The script's first output is an SGR reset, a BEL and a rewrite of row 0's own text from
/// column 0, which leaves every cell and the cursor where they were. Its second output is the
/// one frame expected next, so a version one past the first frame's shows that the first was
/// fed and published nothing, rather than not yet read when the version was looked at.
#[test]
fn output_that_changes_nothing_publishes_no_frame() {
    let (core, waiter, _cwd) = start_core();
    let script = "stty -echo; printf ready; read x; printf '\\033[0m\\007\\rready'; read y; \
                  printf done; read z; printf '\\033]0;wolf-title\\007'; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "ready");
    settle_for(&waiter, QUIET_SETTLE);
    let f0 = frame_of(&core, id);

    core.terminal_key(id, term_key(Key::Enter));
    settle_for(&waiter, QUIET_SETTLE);
    let unchanged = frame_of(&core, id);
    assert_eq!(
        unchanged.version,
        f0.version,
        "an SGR reset, a BEL and a rewrite of `ready` over itself change nothing a frame shows, so \
         no frame may be published, but the version moved from {} to {}. The frame reads:\n{}",
        f0.version,
        unchanged.version,
        frame_text(&unchanged)
    );

    core.terminal_key(id, term_key(Key::Enter));
    let done = poll_frame(&core, &waiter, id, "`readydone` on row 0", |frame| {
        frame.row_text(0) == "readydone"
    });
    assert_eq!(
        done.version,
        f0.version + 1,
        "the frame showing `done` must be the first published after frame {}, so its version must \
         be {}, not {}: a higher one means frames were published between them, after the version \
         was checked above.",
        f0.version,
        f0.version + 1,
        done.version
    );

    core.terminal_key(id, term_key(Key::Enter));
    poll_frame(
        &core,
        &waiter,
        id,
        "the title `wolf-title` after the script's OSC 0, which changes no row; none means a \
         change to the title alone is not published",
        |frame| frame.title == "wolf-title",
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A session's scrollback holds `TERMINAL_SCROLLBACK_LINES` rows once that many have scrolled
/// off, and never more after further output.
///
/// `line 0` follows `ready` on row 0 and every line ends with a newline, so `rows - 1 + N`
/// lines leave exactly N rows scrolled off.
#[test]
fn the_scrollback_holds_its_constant_of_lines() {
    let (core, waiter, _cwd) = start_core();
    let script = "stty -echo; printf ready; read n; \
                  i=0; while [ $i -lt \"$n\" ]; do echo line $i; i=$((i+1)); done; read x; \
                  i=0; while [ $i -lt 100 ]; do echo more $i; i=$((i+1)); done; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    let ready = wait_for_text(&core, &waiter, id, "ready");
    let rows = usize::from(ready.rows);
    let lines = TERMINAL_SCROLLBACK_LINES + rows - 1;
    let limit = TERMINAL_SCROLLBACK_LINES as u64;

    // The cursor on the row below the last line shows that line's newline was fed too.
    let ends_with = |frame: &TerminalFrame, last: &str| {
        (0..frame.rows).any(|row| {
            frame.row_text(row) == last
                && frame
                    .cursor
                    .as_ref()
                    .is_some_and(|cursor| (cursor.row, cursor.col) == (row + 1, 0))
        })
    };
    run_line(&core, id, &lines.to_string());
    let last = format!("line {}", lines - 1);
    let full = poll_frame(
        &core,
        &waiter,
        id,
        &format!("`{last}` on a row, with the cursor at the start of the row below"),
        |frame| ends_with(frame, &last),
    );
    let kept = full.scrollbar.total - full.scrollbar.len;
    assert!(
        kept >= limit,
        "{lines} lines on {rows} rows scroll {limit} rows off, which a scrollback of \
         TERMINAL_SCROLLBACK_LINES ({limit}) holds, but it holds {kept} (scrollbar total {}, len \
         {}).",
        full.scrollbar.total,
        full.scrollbar.len
    );

    core.terminal_key(id, term_key(Key::Enter));
    let more = poll_frame(
        &core,
        &waiter,
        id,
        "`more 99` on a row, with the cursor at the start of the row below",
        |frame| ends_with(frame, "more 99"),
    );
    let kept = more.scrollbar.total - more.scrollbar.len;
    assert!(
        kept <= limit,
        "after 100 more lines past a full scrollback, it must hold at most \
         TERMINAL_SCROLLBACK_LINES ({limit}) rows, but it holds {kept} (scrollbar total {}, len \
         {}).",
        more.scrollbar.total,
        more.scrollbar.len
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A publish advances the frame's version and fires the core's wake, and never bumps the
/// snapshot's `seq`.
#[test]
fn a_publish_wakes_without_bumping_seq() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter, wakes) = start_core_recording(cwd);
    quiet_neovim(&core, &waiter);
    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("stty -echo; printf ready; read x; echo out-$((3+4)); exec sleep 1000"),
    );
    wait_for_text(&core, &waiter, id, "ready");
    settle_for(&waiter, QUIET_SETTLE);

    let seq_before = core.read_snapshot().seq;
    let version_before = frame_of(&core, id).version;
    wakes.clear();
    core.terminal_key(id, term_key(Key::Enter));
    let frame = wait_for_text(&core, &waiter, id, "out-7");

    assert!(
        frame.version > version_before,
        "new output must advance the frame's version past {version_before}, not leave it at {}.",
        frame.version
    );
    assert!(
        !wakes.instants().is_empty(),
        "the publish of new output must fire the core's wake; none fired, so a front-end would \
         not repaint until something else woke it."
    );
    assert_eq!(
        core.read_snapshot().seq,
        seq_before,
        "a terminal publish must not bump Snapshot.seq, which only a redraw flush may; it moved \
         from {seq_before}."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A session marked not shown still feeds its emulator and answers its program, but publishes
/// no frame and fires no wake; marking it shown publishes a frame holding what it was fed, and
/// that publish leaves `Snapshot.generation` where it was.
///
/// The script prints `out-7`, asks `ESC [ c` and reads two bytes of the reply before it reports
/// `sub` with `OSC 7`, so `terminal_cwd` reading `sub` shows the hidden session's output was fed
/// and its query answered.
#[test]
fn a_hidden_session_publishes_nothing_until_shown() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let sub = cwd.join("sub");
    std::fs::create_dir(&sub).expect("failed to create sub");
    let (core, waiter, wakes) = start_core_recording(cwd);
    quiet_neovim(&core, &waiter);
    let script = format!(
        "stty -echo; printf ready; read x; echo out-$((3+4)); stty raw; printf '\\033[c'; \
         dd bs=1 count=2 >/dev/null 2>&1; printf '\\033]7;file://%s\\007' '{}'; exec sleep 1000",
        sub.display()
    );
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(&script));
    wait_for_text(&core, &waiter, id, "ready");
    settle_for(&waiter, QUIET_SETTLE);

    core.set_terminal_shown(id, false);
    let version_hidden = frame_of(&core, id).version;
    let generation_hidden = core.read_snapshot().generation;
    wakes.clear();
    core.terminal_key(id, term_key(Key::Enter));
    poll_until(
        &waiter,
        "terminal_cwd to read `sub`, which the script reports only after `out-7` and two bytes \
         of the reply to its `ESC [ c`; the core's cwd means the hidden session's output was not \
         fed or its query was not answered",
        || core.terminal_cwd(id),
        |dir| dir.as_deref() == Some(sub.as_path()),
    );
    settle_for(&waiter, QUIET_SETTLE);

    let generation_after = core.read_snapshot().generation;
    assert_eq!(
        generation_after, generation_hidden,
        "premise: nothing may change the snapshot while the hidden session runs, but generation \
         moved from {generation_hidden} to {generation_after}, so something changed it and the \
         wakes counted below need not be the session's."
    );
    let hidden = frame_of(&core, id);
    assert!(
        hidden.version == version_hidden && !frame_text(&hidden).contains("out-7"),
        "a session marked not shown must publish no frame: its version must stay \
         {version_hidden} and its text lack `out-7`, but the version is {} and the frame \
         reads:\n{}",
        hidden.version,
        frame_text(&hidden)
    );
    let fired = wakes.instants().len();
    assert_eq!(
        fired, 0,
        "a session marked not shown must fire no wake, with the snapshot's generation unmoved, \
         but {fired} fired after its output."
    );

    core.set_terminal_shown(id, true);
    wait_for_text(&core, &waiter, id, "out-7");
    let generation_shown = core.read_snapshot().generation;
    assert_eq!(
        generation_shown, generation_hidden,
        "the publish that showing the session makes must leave Snapshot.generation at \
         {generation_hidden}, which only a change to the snapshot advances, but it reads \
         {generation_shown}."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Showing a session that was not shown publishes a frame at once with every row stamped at
/// that frame's version, although the session printed nothing meanwhile.
#[test]
fn showing_a_session_publishes_every_row_at_once() {
    let (core, waiter, _cwd) = start_core();
    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("stty -echo; printf ready; exec sleep 1000"),
    );
    wait_for_text(&core, &waiter, id, "ready");
    settle_for(&waiter, QUIET_SETTLE);

    core.set_terminal_shown(id, false);
    settle_for(&waiter, QUIET_SETTLE);
    let before = frame_of(&core, id).version;
    core.set_terminal_shown(id, true);
    let shown = poll_frame(
        &core,
        &waiter,
        id,
        &format!(
            "a frame newer than version {before} after the session was shown again; none means \
             showing a session publishes nothing until it prints"
        ),
        |frame| frame.version > before,
    );
    let stale: Vec<(usize, u64)> = shown
        .row_versions
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, version)| *version != shown.version)
        .collect();
    assert!(
        stale.is_empty(),
        "showing a session must stamp every row with the shown frame's version {}, since a \
         front-end skipped every frame while it was hidden; these rows (row, version) are not: \
         {stale:?}.",
        shown.version
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A flood of output publishes many frames, never two within `TERMINAL_PUBLISH_INTERVAL`.
#[test]
fn publishes_are_coalesced() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter, wakes) = start_core_recording(cwd);
    quiet_neovim(&core, &waiter);
    let script = "stty -echo; printf ready; read x; i=0; \
                  while [ $i -lt 20000 ]; do echo line $i; i=$((i+1)); done; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "ready");
    settle_for(&waiter, QUIET_SETTLE);

    let seq_before = core.read_snapshot().seq;
    wakes.clear();
    core.terminal_key(id, term_key(Key::Enter));
    wait_for_text(&core, &waiter, id, "line 19999");
    let instants = wakes.instants();

    assert_eq!(
        core.read_snapshot().seq,
        seq_before,
        "Neovim redrew during the flood, so its wakes are mixed into the ones measured and the \
         gaps below prove nothing."
    );
    assert!(
        instants.len() >= 4,
        "a flood of 20000 lines must publish several frames, not {}: the reader publishes only \
         at the end, or publishing does not wake.",
        instants.len()
    );
    let floor = TERMINAL_PUBLISH_INTERVAL.saturating_sub(Duration::from_millis(1));
    let short: Vec<Duration> = instants
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .filter(|gap| *gap < floor)
        .collect();
    assert!(
        short.is_empty(),
        "consecutive publishes must be at least {TERMINAL_PUBLISH_INTERVAL:?} apart (less 1 ms \
         of timer slack); {} of {} gaps were shorter: {short:?}. Publishing is not coalesced.",
        short.len(),
        instants.len() - 1
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Output inside a synchronized update (mode 2026) is not published until the program ends
/// the update, and is published promptly once it does.
#[test]
fn a_render_hold_defers_publishing_until_released() {
    let (core, waiter, _cwd) = start_core();
    let script = "stty -echo; printf 'pre\\r\\n'; read x; printf '\\033[?2026hHELD'; read x; \
                  printf '\\033[?2026l'; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "pre");

    // The hold starts once the program reads this key, so it spans the whole watch below;
    // unheld, HELD would show soon after the key.
    let held = Instant::now();
    core.terminal_key(id, term_key(Key::Enter));
    let watch_until = held + TERMINAL_RENDER_HOLD_MAX / 2;
    while Instant::now() < watch_until {
        let frame = frame_of(&core, id);
        assert!(
            !frame_text(&frame).contains("HELD"),
            "HELD was published while the program held rendering with mode 2026; RenderHold is \
             ignored. The frame reads:\n{}",
            frame_text(&frame)
        );
        std::thread::sleep(POLL_INTERVAL);
    }

    // The hold's maximum cannot end it before `held` + TERMINAL_RENDER_HOLD_MAX, so HELD seen
    // sooner was published by this release.
    core.terminal_key(id, term_key(Key::Enter));
    wait_for_text(&core, &waiter, id, "HELD");
    let took = held.elapsed();
    assert!(
        took < TERMINAL_RENDER_HOLD_MAX,
        "HELD must be published once the program resets mode 2026, before the hold's maximum \
         could end it, but took {took:?} after the key that starts the hold, which lasts \
         {TERMINAL_RENDER_HOLD_MAX:?}: the release is ignored and only the maximum ended the hold."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A synchronized update the program never ends is published once
/// `TERMINAL_RENDER_HOLD_MAX` has passed, and not before.
#[test]
fn an_unreleased_render_hold_ends_at_the_maximum() {
    let (core, waiter, _cwd) = start_core();
    let script =
        "stty -echo; printf 'pre\\r\\n'; read x; printf '\\033[?2026hHELD'; exec sleep 1000";
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(script));
    wait_for_text(&core, &waiter, id, "pre");

    // The hold starts once the program reads this key, so `sent` bounds its start from below,
    // which the sight of `pre` cannot: the program runs before `open_session` returns.
    let sent = Instant::now();
    core.terminal_key(id, term_key(Key::Enter));
    let deadline = sent + TERMINAL_RENDER_HOLD_MAX + Duration::from_secs(2);
    let held_seen = loop {
        if frame_text(&frame_of(&core, id)).contains("HELD") {
            break Instant::now();
        }
        assert!(
            Instant::now() < deadline,
            "HELD was never published although the hold began more than \
             {TERMINAL_RENDER_HOLD_MAX:?} ago: the hold has no maximum."
        );
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    };
    let after = held_seen - sent;
    assert!(
        after >= TERMINAL_RENDER_HOLD_MAX.mul_f64(0.9),
        "HELD was published {after:?} after the key that starts the hold, which lasts \
         {TERMINAL_RENDER_HOLD_MAX:?}: the hold is ignored or ends early."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The default colours follow the editor's `Normal`, the ANSI colours follow
/// `g:terminal_color_N`, and the cursor colour follows `WolfCursor`, for a running session.
#[test]
fn colours_follow_the_editor_theme() {
    let (core, waiter, _cwd) = start_core();
    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("printf '\\033[31mR\\033[0m'; exec sleep 1000"),
    );
    wait_for_text(&core, &waiter, id, "R");

    let fg = Rgb {
        r: 0x01,
        g: 0x02,
        b: 0x03,
    };
    let bg = Rgb {
        r: 0x04,
        g: 0x05,
        b: 0x06,
    };
    ex_command(&core, "hi Normal guifg=#010203 guibg=#040506");
    poll_frame(
        &core,
        &waiter,
        id,
        "default_fg #010203 and default_bg #040506 after `:hi Normal`; the old colours mean core \
         does not push the editor's defaults after a batch that set them",
        |frame| frame.default_fg == fg && frame.default_bg == bg,
    );

    let ansi_red = Rgb {
        r: 0x12,
        g: 0x34,
        b: 0x56,
    };
    let red_cell = |core: &WolfCore| frame_of(core, id).cell(0, 0).and_then(|cell| cell.fg);
    assert_ne!(
        red_cell(&core),
        Some(ansi_red),
        "precondition: the SGR 31 cell must not already have the test colour."
    );
    ex_command(&core, "let g:terminal_color_1 = '#123456'");
    ex_command(&core, "doautocmd ColorScheme");
    poll_until(
        &waiter,
        "the SGR 31 cell's foreground to become g:terminal_color_1 (#123456); unchanged means \
         wolf_theme's ANSI colours are not read or not pushed to the session's palette",
        || red_cell(&core),
        |colour| *colour == Some(ansi_red),
    );

    let cursor = Rgb {
        r: 0x0a,
        g: 0x0b,
        b: 0x0c,
    };
    ex_command(&core, "hi WolfCursor guibg=#0a0b0c");
    ex_command(&core, "doautocmd ColorScheme");
    poll_frame(
        &core,
        &waiter,
        id,
        "cursor_color #0a0b0c after `:hi WolfCursor`; anything else means the cursor colour is \
         not pushed to the session",
        |frame| frame.cursor_color == Some(cursor),
    );

    core.shutdown().expect("shutdown should be Ok");
}

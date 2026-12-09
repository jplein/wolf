//! Real-Neovim tests of `WolfCore::window_cursor`, the read a saved view's capture makes: it
//! answers what Neovim reports for each window, its own and not the current window's, and it
//! answers at once while Neovim's main loop is held.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`).
//!
//! ## Premises about the components
//!
//! - `nvim_win_get_cursor` answers a 1-based line and a 0-based byte column, and `line('w0',
//!   win)` the 1-based top line: the units of `WindowCursor`. The expected values are read from
//!   Neovim through [`probe_values`], which runs behind every input queued before it.
//! - `$` on a line holding `é` and `ö` puts the cursor on a byte column that differs from its
//!   character column; W1 asserts `col('.')` and `charcol('.')` differ before it relies on it.
//! - `:150` in a 200-line file scrolls a window of [`common::DEFAULT_ROWS`] so its top line is
//!   neither the cursor line nor line 1; W1 asserts it from the probe.
//! - A `vim.uv.sleep` typed through the input pump holds Neovim's main loop, and a query queued
//!   behind it waits for it to end, as `pane_model_focus.rs`'s F1 relies on. W2 measures that
//!   the hold was in place when its read began.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{ch, ex_command, poll_until, probe_values, start_core_with_temp_md, FlushWaiter};
use wolf_core::app_state::Cursor;
use wolf_core::{WindowCursor, WolfCore};

/// The fixture's line count.
const LINES: usize = 200;

/// The line [`each_window_reads_its_own_cursor_and_top_line`]'s current window jumps to.
const JUMP_LINE: u32 = 150;

/// The view set on the window that is not current: a cursor below its top line, on an ASCII
/// byte column past 0.
const SET_VIEW: WindowCursor = WindowCursor {
    cursor: Cursor { line: 40, col: 2 },
    top_line: 30,
};

/// How long W2's wedge holds Neovim's main loop, in milliseconds.
const WEDGE_MS: u64 = 1500;

/// How long W2 waits for the wedge to start before it reads, as `pane_model_focus.rs`'s F1 does.
const WEDGE_SETTLE: Duration = Duration::from_millis(200);

/// The bound W2's read must answer within: well under what is left of the wedge after
/// [`WEDGE_SETTLE`], so an answer under it cannot have waited for Neovim.
const RETURN_BOUND: Duration = Duration::from_millis(500);

/// The least time from the start of W2's read until a query queued after it answers, so the
/// wedge was holding Neovim when the read began.
const WEDGE_LEFT_MIN: Duration = Duration::from_millis(500);

/// A fixture of [`LINES`] lines, each holding two-byte characters, its last one `ö`.
fn multibyte_doc() -> String {
    (1..=LINES).map(|n| format!("{n:03} é ö é ö\n")).collect()
}

/// The cursor and top line Neovim reports for window `win`, read behind every queued input.
fn neovim_view(core: &WolfCore, win: i64, probe: &Path) -> WindowCursor {
    let values = probe_values(
        core,
        &[
            &format!("luaeval(\"vim.api.nvim_win_get_cursor({win})[1]\")"),
            &format!("luaeval(\"vim.api.nvim_win_get_cursor({win})[2]\")"),
            &format!("line('w0', {win})"),
        ],
        probe,
    );
    let number = |i: usize| -> u32 {
        values[i]
            .parse()
            .unwrap_or_else(|e| panic!("probe value {i} of {values:?} is no number: {e}"))
    };
    WindowCursor {
        cursor: Cursor {
            line: number(0),
            col: number(1),
        },
        top_line: number(2),
    }
}

/// Polls `window_cursor(win)` until it answers `expected`, and returns what it last answered.
fn poll_window_cursor(
    core: &WolfCore,
    waiter: &FlushWaiter,
    win: i64,
    expected: WindowCursor,
    what: &str,
) -> Option<WindowCursor> {
    poll_until(
        waiter,
        &format!(
            "window_cursor({win}), {what}, to answer {expected:?}, what Neovim reports. None \
             means it holds no view for the window; another line, column or top line means it \
             answers a value other than Neovim's, such as the current window's"
        ),
        || core.window_cursor(win),
        |seen| *seen == Some(expected),
    )
}

/// The active window, once it is a window other than `skip`.
fn active_win_other_than(core: &WolfCore, waiter: &FlushWaiter, skip: i64) -> i64 {
    poll_until(
        waiter,
        &format!("the active window to be a window other than {skip}"),
        || core.read_snapshot().active_win,
        |win| win.is_some_and(|w| w != skip),
    )
    .expect("poll_until returned only once active_win was set")
}

/// W1: each window's `window_cursor` answers its own cursor line, byte column and top line, as
/// Neovim reports them, for the current window and for one that is not.
#[test]
fn each_window_reads_its_own_cursor_and_top_line() {
    let (core, waiter, _file) = start_core_with_temp_md(&multibyte_doc());
    let a_win = common::active_window(&core, &waiter);
    ex_command(&core, "vsplit");
    let b_win = active_win_other_than(&core, &waiter, a_win);

    core.set_window_cursor(a_win, SET_VIEW);
    ex_command(&core, &JUMP_LINE.to_string());
    core.send_input(ch('$'));

    let probe_dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = probe_dir.path().join("probe.out");
    let a_view = neovim_view(&core, a_win, &probe);
    let b_view = neovim_view(&core, b_win, &probe);
    let columns = probe_values(&core, &["col('.')", "charcol('.')"], &probe);
    assert_eq!(
        core.read_snapshot().active_win,
        Some(b_win),
        "premise: the split's window {b_win} must be current, so window {a_win} is read as a \
         window that is not"
    );
    assert!(
        a_view.top_line != a_view.cursor.line && a_view.cursor.col > 0,
        "premise: window {a_win} must have its cursor below its top line and past column 0, or a \
         read of the wrong field passes; Neovim reports {a_view:?}"
    );
    assert!(
        b_view.cursor.line == JUMP_LINE
            && b_view.top_line != JUMP_LINE
            && b_view.top_line != 1
            && columns[0] != columns[1],
        "premise: window {b_win} must be on line {JUMP_LINE} with another top line than it and \
         than 1, and a byte column (col, charcol) = {columns:?} that differs from its character \
         column; Neovim reports {b_view:?}"
    );

    poll_window_cursor(
        &core,
        &waiter,
        a_win,
        a_view,
        "the window that is not current",
    );
    poll_window_cursor(&core, &waiter, b_win, b_view, "the current window");

    core.shutdown().expect("shutdown should be Ok");
}

/// W2: `window_cursor` answers the flushed cursor at once while Neovim's main loop is held.
#[test]
fn window_cursor_answers_at_once_while_neovim_is_held() {
    let (core, waiter, _file) = start_core_with_temp_md(&multibyte_doc());
    let win = common::active_window(&core, &waiter);
    ex_command(&core, &JUMP_LINE.to_string());
    core.send_input(ch('$'));
    let probe_dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let view = neovim_view(&core, win, &probe_dir.path().join("probe.out"));
    poll_window_cursor(&core, &waiter, win, view, "before the wedge");

    ex_command(
        &core,
        &format!("lua (vim.uv or vim.loop).sleep({WEDGE_MS})"),
    );
    std::thread::sleep(WEDGE_SETTLE);
    let start = Instant::now();
    let read = core.window_cursor(win);
    let took = start.elapsed();
    let _ = core.list_buffers();
    let held = start.elapsed();
    assert!(
        held >= WEDGE_LEFT_MIN,
        "premise: list_buffers(), queued after the read, answered {held:?} after the read began, \
         not at least {WEDGE_LEFT_MIN:?}, so the {WEDGE_MS} ms wedge was not holding Neovim when \
         the read began"
    );
    assert_eq!(
        read,
        Some(view),
        "window_cursor({win}) while Neovim is held must answer the cursor flushed before the \
         wedge, {view:?}; None means it answered nothing for a live window"
    );
    assert!(
        took < RETURN_BOUND,
        "window_cursor({win}) took {took:?} while a {WEDGE_MS} ms wedge held Neovim, not under \
         {RETURN_BOUND:?}, so a saved view's capture would freeze its caller for the wedge"
    );

    core.shutdown().expect("shutdown should be Ok");
}

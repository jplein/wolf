//! Integration test of `WolfCore::switch_buffer` to the buffer its window already shows, as the
//! buffer picker sends it when Enter lands on the current buffer's row: the window keeps its
//! live cursor line, both when it has never left the buffer and when the view it saved on
//! leaving the buffer is older than the one it shows. A real, hermetic Neovim holds the window.
//!
//! ## Premises about the components
//!
//! - A probe typed through the input pump runs behind the input queued before it, so a cursor
//!   read through it after a switch or a typed line sees Neovim's state after it.
//! - `:e` of another file, then `:e` back, saves the window's view of the buffer it leaves,
//!   so the second switch runs with a saved view of `long.md` older than its live one.

mod common;

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use common::{active_window, ex_command, fresh_cwd, poll_until, probe_values, start_core_at};
use wolf_core::WolfCore;

/// The file the window shows when the switch runs: longer than the lines it is moved to.
const LONG: &str = "long.md";

/// The file the window visits in between, so it leaves [`LONG`] and saves a view of it.
const OTHER: &str = "other.md";

/// How many lines [`LONG`] holds: past both lines the test moves to, which Neovim would clamp.
const LONG_LINES: usize = 60;

/// The line the window shows before the first switch.
const FIRST_LINE: u32 = 40;

/// The line the window shows before the second switch, after it left [`LONG`] on
/// [`FIRST_LINE`].
const SECOND_LINE: u32 = 50;

/// Window `win`'s 1-based cursor line, read from Neovim through `probe` after every input
/// queued before it.
fn cursor_line(core: &WolfCore, win: i64, probe: &Path) -> u32 {
    let values = probe_values(
        core,
        &[&format!(
            "luaeval(\"vim.api.nvim_win_get_cursor({win})[1]\")"
        )],
        probe,
    );
    values[0].parse().unwrap_or_else(|e| {
        panic!("premise: Neovim reported no cursor line for window {win}, but {values:?}: {e}")
    })
}

#[test]
fn activating_the_current_buffer_keeps_its_cursor_line() {
    let cwd = fresh_cwd();
    let body: String = (1..=LONG_LINES).map(|n| format!("line {n}\n")).collect();
    fs::write(cwd.join(LONG), body).expect("premise: write long.md");
    fs::write(cwd.join(OTHER), "other\n").expect("premise: write other.md");
    let (core, waiter) = start_core_at(cwd);
    let win = active_window(&core, &waiter);
    let probe_dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = probe_dir.path().join("probe.out");

    ex_command(&core, &format!("e {LONG}"));
    ex_command(&core, &FIRST_LINE.to_string());
    let before = cursor_line(&core, win, &probe);
    assert_eq!(
        before, FIRST_LINE,
        "premise: `:{FIRST_LINE}` in {LONG} left window {win} on line {before}"
    );

    let bufnr = core
        .list_buffers()
        .into_iter()
        .find(|b| Path::new(&b.name).file_name() == Some(OsStr::new(LONG)))
        .unwrap_or_else(|| panic!("premise: Neovim lists no buffer named {LONG}"))
        .bufnr;
    poll_until(
        &waiter,
        &format!("window {win} to show {LONG}, buffer {bufnr}, in the snapshot"),
        || core.read_snapshot().win_buffers.get(&win).map(|b| b.bufnr),
        |shown| *shown == Some(bufnr),
    );

    core.switch_buffer(win, bufnr);
    let after_first = cursor_line(&core, win, &probe);
    assert_eq!(
        after_first, FIRST_LINE,
        "switching window {win} to {LONG}, the buffer it shows on line {FIRST_LINE}, left it on \
         line {after_first}: 1 means the switch moved a window that never left the buffer to \
         its top"
    );

    ex_command(&core, &format!("e {OTHER}"));
    ex_command(&core, &format!("e {LONG}"));
    ex_command(&core, &SECOND_LINE.to_string());
    let moved = cursor_line(&core, win, &probe);
    assert_eq!(
        moved, SECOND_LINE,
        "premise: `:{SECOND_LINE}` after returning to {LONG} left window {win} on line {moved}"
    );

    core.switch_buffer(win, bufnr);
    let after_second = cursor_line(&core, win, &probe);
    assert_eq!(
        after_second, SECOND_LINE,
        "switching window {win} to {LONG} again, shown on line {SECOND_LINE} after it left the \
         buffer on line {FIRST_LINE}, left it on line {after_second}: {FIRST_LINE} means the \
         switch restored the view saved when the window left the buffer over its live one"
    );
}

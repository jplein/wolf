//! Real-Neovim tests of a history move's place on core's ordered input channel: a key sent
//! right after a move lands in the buffer the move opened, and moves made in a row keep the
//! entries ahead of the history cursor.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`).
//!
//! ## Premises about the components
//!
//! - `init.lua` emits `wolf_windows` through `vim.schedule`, after the history helper answers,
//!   and `vim.schedule` runs its callbacks in the order they were scheduled.
//! - A `BufLeave` autocmd fires before the `BufWinLeave` and `BufEnter` that schedule that emit,
//!   so a callback it schedules runs first. H3 schedules a sleep of [`EMIT_DELAY_MS`] there, so
//!   each move's emit lands only after it. Measured on the pinned 0.12.6: with no barrier
//!   between moves, the first move's emit then lands after the next move has stepped, and H3
//!   fails.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{
    ch, ex_command, poll_until, probe_values, settle_for, start_core_at, window_file, FlushWaiter,
};
use wolf_core::{MenuRow, WolfCore};

/// How long H3's `BufLeave` callback holds Neovim's main loop ahead of each move's emit, in
/// milliseconds.
const EMIT_DELAY_MS: u64 = 200;

/// How long late `wolf_windows` emits are given to land before the rows are compared, as
/// `nav_history_live.rs` gives them.
const HISTORY_SETTLE: Duration = Duration::from_secs(2);

/// The `display` strings of `rows`, newest first.
fn displays(rows: &[MenuRow]) -> Vec<String> {
    rows.iter().map(|r| r.display.clone()).collect()
}

/// Writes `name` holding `text` in `cwd`.
fn write_fixture(cwd: &Path, name: &str, text: &str) {
    std::fs::write(cwd.join(name), format!("{text}\n"))
        .unwrap_or_else(|e| panic!("failed to write {name}: {e}"));
}

/// Types `:e {name}` and polls until `win`'s newest history row is `name`, so the next `:e`
/// cannot run before this one's emit is folded.
fn edit(core: &WolfCore, waiter: &FlushWaiter, win: i64, name: &str) {
    ex_command(core, &format!("e {name}"));
    poll_until(
        waiter,
        &format!("{name} to be window {win}'s newest history row after `:e {name}`"),
        || displays(&core.history_entries(win)),
        |rows| rows.first().is_some_and(|row| row == name),
    );
}

/// H1: a key sent right after Back edits the buffer Back opened.
#[test]
fn a_key_sent_after_back_edits_the_buffer_back_opened() {
    let cwd = common::fresh_cwd();
    write_fixture(&cwd, "a.md", "AAAA");
    write_fixture(&cwd, "b.md", "BBBB");
    let (core, waiter) = start_core_at(cwd);
    let win = common::active_window(&core, &waiter);
    edit(&core, &waiter, win, "a.md");
    edit(&core, &waiter, win, "b.md");
    poll_until(
        &waiter,
        &format!("premise: history_can_back({win}) once b.md is open over a.md"),
        || core.history_can_back(win),
        |&can| can,
    );

    core.history_back(win);
    core.send_input(ch('x'));

    let probe_dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let values = probe_values(
        &core,
        &[
            "expand('%:t')",
            "getbufline('a.md', 1)[0]",
            "getbufline('b.md', 1)[0]",
        ],
        &probe_dir.path().join("probe.out"),
    );
    assert_eq!(
        values,
        ["a.md", "AAA", "BBBB"],
        "Back then `x` must leave window {win} on a.md with `x` applied to it, and b.md \
         untouched; got (current file, a.md line 1, b.md line 1) = {values:?}. a.md current \
         with b.md edited means `x` was applied before the move; b.md current means Back did \
         not move"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// H3: three Backs sent in a row move the pane to the oldest of the files and leave every entry
/// in place, with the cursor's checkmark on it and the newer entries ahead.
#[test]
fn moves_in_a_row_keep_the_entries_ahead() {
    let cwd = common::fresh_cwd();
    for (name, text) in [("a.md", "A"), ("b.md", "B"), ("c.md", "C"), ("d.md", "D")] {
        write_fixture(&cwd, name, text);
    }
    let (core, waiter) = start_core_at(cwd);
    let win = common::active_window(&core, &waiter);
    for name in ["a.md", "b.md", "c.md", "d.md"] {
        edit(&core, &waiter, win, name);
    }
    settle_for(&waiter, HISTORY_SETTLE);
    let before = displays(&core.history_entries(win));

    ex_command(
        &core,
        &format!(
            "lua vim.api.nvim_create_autocmd('BufLeave', {{ callback = function() \
             vim.schedule(function() vim.uv.sleep({EMIT_DELAY_MS}) end) end }})"
        ),
    );
    core.history_back(win);
    core.history_back(win);
    core.history_back(win);

    poll_until(
        &waiter,
        &format!("window {win} to show a.md, three entries back from d.md"),
        || window_file(&core, win),
        |file| file.as_deref() == Some("a.md"),
    );
    // A query's turn comes after every queued move and its revert.
    let _ = core.list_buffers();
    settle_for(&waiter, HISTORY_SETTLE);

    let rows = core.history_entries(win);
    let current: Vec<&str> = rows
        .iter()
        .filter(|row| row.is_current)
        .map(|row| row.display.as_str())
        .collect();
    assert_eq!(
        (displays(&rows), current),
        (before.clone(), vec!["a.md"]),
        "three Backs in a row must keep window {win}'s rows {before:?} and move the checkmark \
         to a.md; got the rows and the checkmarked rows shown. Fewer or reordered rows mean an \
         emit was pushed as a new entry and cut the entries ahead"
    );
    assert!(
        core.history_can_forward(win),
        "after three Backs window {win} must have b.md, c.md and d.md ahead, so Forward is \
         available; rows {:?}",
        displays(&rows)
    );

    core.shutdown().expect("shutdown should be Ok");
}

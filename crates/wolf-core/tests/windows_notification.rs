//! Real-nvim coverage of the `wolf_windows` notification: a window closed while another is
//! current leaves the snapshot's `previews` and `full_width`, and one window change sends one
//! `wolf_windows` and none of the per-window notifications `wolf_buffers`, `wolf_full_width` and
//! `wolf_preview`.
//!
//! ## Premises about Neovim
//!
//! Measured on the pinned Neovim, through `tools/nvim-probe.sh`:
//!
//! - A window that is not current, closed with `nvim_win_close(win, true)`, is still listed by
//!   `nvim_list_wins()` inside its `WinClosed` and `BufWinLeave` autocmds, and is not inside a
//!   callback `vim.schedule`d from either. So only a report sent after the close leaves it out.
//! - `vim.cmd('vsplit')` fires `WinNew` and `WinEnter` within one main-loop tick, so an emitter
//!   that coalesces through `vim.schedule` sends once for the split.
//!
//! The count case reads what Neovim sends through `count_notifications`, which wraps
//! `vim.rpcnotify`, so it counts an emitter that looks `vim.rpcnotify` up when it sends.
//! `updatetime` is raised first, so `CursorHold` sends nothing during it.

mod common;

use std::time::Duration;

use common::{
    count_notifications, ex_command, fresh_cwd, notification_count, poll_until, settle_for,
    start_core_at, start_core_with_temp_md,
};

/// How long the count case lets Neovim's scheduled emits land before and after the split. Widen
/// it if the case flakes on a late emit.
const SETTLE: Duration = Duration::from_millis(500);

/// The per-window notifications `wolf_windows` stands for, none of which `init.lua` sends.
const PER_WINDOW: [&str; 3] = ["wolf_buffers", "wolf_full_width", "wolf_preview"];

/// A preview window closed from the source's window, which stays current, leaves `previews` and
/// `full_width`, while the source's window stays in `full_width`.
#[test]
fn closing_a_preview_window_that_is_not_current_drops_it() {
    let (core, waiter, _file) = start_core_with_temp_md("# Windows\n");
    let source = core.preview_in_other(0);
    assert!(
        source > 0,
        "premise: preview_in_other(0) must open a preview of the focused Markdown source; it \
         returned {source}, 0 meaning it refused"
    );

    let (previews, active, _) = poll_until(
        &waiter,
        "previews to hold one window, in full_width too, and another window to be active",
        || {
            let snap = core.read_snapshot();
            let previews: Vec<i64> = snap.previews.keys().copied().collect();
            let full_width: Vec<i64> = snap.full_width.keys().copied().collect();
            (previews, snap.active_win, full_width)
        },
        |(previews, active, full_width)| {
            previews.len() == 1
                && full_width.contains(&previews[0])
                && active.is_some_and(|active| active != previews[0])
        },
    );
    let preview = previews[0];
    let active = active.expect("the poll returned only once active_win was set");

    ex_command(
        &core,
        &format!("lua vim.api.nvim_win_close({preview}, true)"),
    );

    let (previews, full_width) = poll_until(
        &waiter,
        &format!("the closed preview window {preview} to leave previews and full_width"),
        || {
            let snap = core.read_snapshot();
            let previews: Vec<i64> = snap.previews.keys().copied().collect();
            let full_width: Vec<i64> = snap.full_width.keys().copied().collect();
            (previews, full_width)
        },
        |(previews, full_width)| !previews.contains(&preview) && !full_width.contains(&preview),
    );
    assert!(
        full_width.contains(&active),
        "full_width must still hold the source's window {active}, which stays open, after the \
         preview {preview} closed; it holds {full_width:?}, and previews hold {previews:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A `:vsplit` sends exactly one `wolf_windows` and no per-window notification.
#[test]
fn a_window_change_sends_one_wolf_windows_and_none_it_replaces() {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("the fresh cwd canonicalizes");
    let (core, waiter) = start_core_at(cwd);
    ex_command(&core, "set updatetime=600000");
    let probe_dir = tempfile::tempdir().expect("failed to create the count probe dir");
    let probe = probe_dir.path().join("count.txt");

    poll_until(
        &waiter,
        "win_buffers to hold the active startup window",
        || {
            let snap = core.read_snapshot();
            let wins: Vec<i64> = snap.win_buffers.keys().copied().collect();
            (snap.active_win, wins)
        },
        |(active, wins)| wins.len() == 1 && active.is_some_and(|active| wins.contains(&active)),
    );
    settle_for(&waiter, SETTLE);
    count_notifications(&core);

    ex_command(&core, "lua vim.cmd('vsplit')");
    poll_until(
        &waiter,
        "win_buffers to hold both windows of the split",
        || {
            core.read_snapshot()
                .win_buffers
                .keys()
                .copied()
                .collect::<Vec<i64>>()
        },
        |wins| wins.len() == 2,
    );
    settle_for(&waiter, SETTLE);

    let windows = notification_count(&core, "wolf_windows", &probe);
    assert_eq!(
        windows, 1,
        "one `:vsplit` must make init.lua send exactly one wolf_windows; left is how many it \
         sent from the split to {SETTLE:?} after core reported both windows"
    );
    let per_window: Vec<(&str, u64)> = PER_WINDOW
        .iter()
        .map(|&name| (name, notification_count(&core, name, &probe)))
        .collect();
    let sent: u64 = per_window.iter().map(|&(_, count)| count).sum();
    assert_eq!(
        sent, 0,
        "init.lua must send none of the per-window notifications wolf_windows stands for; left \
         is their sum over the same span, by name {per_window:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

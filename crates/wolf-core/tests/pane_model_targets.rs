//! Integration tests of the pane model's targets against a real, hermetic Neovim: the window
//! the other-pane commands bind into, and the pane a file placed from outside Wolf lands in by
//! `specs/cli-and-file-open.md` §5.2, the whole-tab split included, and a file placed while
//! Neovim is dead, which waits for the restart.
//!
//! Files are Markdown written into the core's canonical cwd and placed by that path, the form
//! the panes report. Sessions run `/bin/sh` ([`common::pin_default_shell`]).

mod common;

use std::path::Path;

use common::{
    ex_command, focus_pane_now, interactive_sh, open_session, pane_window, poll_layout, poll_until,
    self_sigkill, split_by_op, start_panes, win_terminal, window_file, FlushWaiter,
};
use wolf_core::{
    LayoutNode, Liveness, OtherSide, PaneOp, SplitOrientation, TerminalTarget, WolfCore,
};

/// Writes `name` into `cwd`.
fn write_md(cwd: &Path, name: &str) {
    std::fs::write(cwd.join(name), format!("# {name}\n"))
        .unwrap_or_else(|e| panic!("writing {name}: {e}"));
}

/// Edits `name` in Neovim's current window and waits until `win` shows it.
fn edit_in(core: &WolfCore, waiter: &FlushWaiter, win: i64, name: &str) {
    ex_command(core, &format!("e {name}"));
    poll_until(
        waiter,
        &format!("premise: window {win} to show {name}"),
        || window_file(core, win),
        |file| file.as_deref() == Some(name),
    );
}

/// O1: the other-pane window: a split from a lone pane, the neighbour on the preferred side,
/// the other pane by wrapping, nothing from the drawer, and a split while zoomed.
#[test]
fn the_other_pane_window() {
    common::pin_default_shell();
    let (core, waiter, _cwd, layout) = start_panes();
    let a = layout.active.expect("an active first pane");
    let lone = (
        core.other_pane_window(OtherSide::Right),
        core.other_pane_window(OtherSide::Left),
    );
    assert_eq!(
        lone,
        (Some(0), Some(0)),
        "a lone pane has no other pane, so both sides must ask for a split, Some(0); got {lone:?}"
    );

    let (b, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let b_win = pane_window(&layout, b);
    focus_pane_now(&core, &waiter, a);
    let sides = (
        core.other_pane_window(OtherSide::Right),
        core.other_pane_window(OtherSide::Left),
    );
    assert_eq!(
        sides,
        (Some(b_win), Some(b_win)),
        "from A in A | B, Right must name B's window {b_win} and Left wrap to it; got {sides:?}. \
         None for Left means the wrap is gone; Some(0) a needless split"
    );

    core.pane_op(PaneOp::ToggleDrawer);
    poll_layout(&core, &waiter, "the drawer to bind and be active", |l| {
        l.drawer.is_some() && l.active == l.drawer
    });
    let from_drawer = core.other_pane_window(OtherSide::Right);
    assert_eq!(
        from_drawer, None,
        "from the drawer the other-pane commands must do nothing, not {from_drawer:?}"
    );

    focus_pane_now(&core, &waiter, a);
    core.pane_op(PaneOp::ToggleZoom);
    poll_layout(&core, &waiter, "premise: A to be zoomed", |l| {
        l.zoomed == Some(a)
    });
    let zoomed = core.other_pane_window(OtherSide::Right);
    assert_eq!(
        zoomed,
        Some(0),
        "while A is zoomed it is the only pane shown, so the other-pane commands must split, \
         Some(0), not {zoomed:?}: Some({b_win}) binds into B, which the zoom hides"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// O2: a placed file already shown in a pane focuses that pane, with no new pane; one shown
/// nowhere opens in the active editor pane.
#[test]
fn a_placed_file_focuses_its_pane_or_opens_in_the_active_one() {
    let (core, waiter, cwd, layout) = start_panes();
    for name in ["a.md", "b.md", "c.md"] {
        write_md(&cwd, name);
    }
    let a = layout.active.expect("an active first pane");
    let a_win = pane_window(&layout, a);
    edit_in(&core, &waiter, a_win, "a.md");
    let (b, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let b_win = pane_window(&layout, b);
    edit_in(&core, &waiter, b_win, "b.md");
    focus_pane_now(&core, &waiter, a);

    core.place_file(cwd.join("b.md"), None, None);
    poll_until(
        &waiter,
        "placing b.md, which B shows, to make B active and move Neovim there; a timeout with A \
         active means the focus went to the active pane rather than the pane showing the file",
        || {
            core.sync_panes();
            (core.pane_layout().active, core.read_snapshot().active_win)
        },
        |seen| *seen == (Some(b), Some(b_win)),
    );
    let leaves = core.pane_layout().leaves();
    assert_eq!(
        leaves,
        vec![a, b],
        "placing a file a pane shows must add no pane"
    );

    core.place_file(cwd.join("c.md"), None, None);
    poll_until(
        &waiter,
        "placing c.md, shown nowhere, to open it in the active pane B; a timeout with A on c.md \
         means it opened in the first leaf",
        || (window_file(&core, a_win), window_file(&core, b_win)),
        |seen| *seen == (Some("a.md".to_owned()), Some("c.md".to_owned())),
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// O3: a file placed in a tab whose only pane is a terminal splits the whole tab, the file in a
/// new pane on the left, active.
#[test]
fn a_placed_file_beside_only_a_terminal_splits_the_whole_tab() {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start_panes();
    write_md(&cwd, "d.md");
    let first = layout.active.expect("an active first pane");
    let first_win = pane_window(&layout, first);
    let session = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    poll_until(
        &waiter,
        "premise: the only pane's window to show the session",
        || win_terminal(&core, first_win),
        |shown| *shown == Some(session),
    );

    core.place_file(cwd.join("d.md"), None, None);
    let layout = poll_layout(
        &core,
        &waiter,
        "d.md to open in a new pane left of the whole tab, active; a timeout with one leaf means \
         the whole-tab split's window was never bound",
        |l| {
            l.leaves().len() == 2
                && l.leaves()[1] == first
                && l.active == Some(l.leaves()[0])
                && window_file(&core, l.pane(l.leaves()[0]).map_or(0, |p| p.win)).as_deref()
                    == Some("d.md")
        },
    );
    assert!(
        matches!(
            &layout.root,
            Some(LayoutNode::Split {
                orientation: SplitOrientation::Vertical,
                ..
            })
        ),
        "the whole-tab split must put the new pane left of the terminal pane: {layout:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// O4: a file placed while Neovim is dead waits, through a sync, for the restarted Neovim, and
/// then lands in a pane. O3's fixture makes the placement the whole-tab split, a blocking call a
/// dead Neovim answers with no window.
///
/// Premise, measured on the pinned Neovim rather than assumed: the waiting file survives the
/// restart, which starts the model over, and lands once the fresh Neovim's first pane binds.
#[test]
fn a_file_placed_while_neovim_is_dead_lands_after_the_restart() {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start_panes();
    write_md(&cwd, "e.md");
    let first_win = pane_window(&layout, layout.active.expect("an active first pane"));
    let session = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    poll_until(
        &waiter,
        "premise: the only pane's window to show the session",
        || win_terminal(&core, first_win),
        |shown| *shown == Some(session),
    );

    self_sigkill(&core);
    poll_until(
        &waiter,
        "liveness() to become Dead after the SIGKILL",
        || core.liveness(),
        |l| *l == Liveness::Dead,
    );
    core.place_file(cwd.join("e.md"), None, None);
    core.sync_panes();
    assert!(
        matches!(core.restart_nvim(), Ok(true)),
        "premise: restart_nvim from Dead must respawn Neovim"
    );

    poll_layout(
        &core,
        &waiter,
        "e.md, placed while Neovim was dead, to show in a pane of the restarted Neovim; a timeout \
         means the file was placed against the dead Neovim and lost, or dropped by the restart",
        |l| {
            l.leaves().iter().any(|&p| {
                l.pane(p)
                    .is_some_and(|b| window_file(&core, b.win).as_deref() == Some("e.md"))
            })
        },
    );
    core.shutdown().expect("shutdown should be Ok");
}

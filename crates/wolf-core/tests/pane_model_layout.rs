//! Integration tests of core's pane model against a real, hermetic Neovim: the first pane,
//! splits from an operation and from typed commands, a focus chord, closes, the tab's last
//! pane beside the drawer, a window that closes before it has a grid, a resize, and a split
//! sent while Neovim's current window lags the active pane.
//!
//! Each case starts its own core in a fresh canonical cwd and reads the model only through
//! `common::poll_layout`, which advances it as a front-end's wake does. Windows are joined to
//! the snapshot (`full_width`, `win_buffers`, `grid_for_win`), never named by literal handle.
//!
//! ## Premises about the components
//!
//! - Neovim makes the window a split creates its current window, so the model's new pane and
//!   Neovim's `active_win` agree once the split lands.
//! - Every window Neovim has is a key of the snapshot's `full_width` once a `wolf_windows`
//!   report has listed it, and a closed one leaves it with the next report.
//! - A `:lua` line runs whole before Neovim flushes, so a window it makes and closes again never
//!   gets a grid. L6 reads the snapshot's windows throughout and asserts this.
//!
//! A case whose assertions hold for any client takes any `CoreApi` and runs twice: `<name>` on a
//! `WolfCore` in process, and `<name>_through_server` on a `SessionClient` through a session
//! server, whose own wake advances the model. L6 and L8 run in process alone, each doc saying why.

mod common;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::{
    ch, ctrl, ex_command, focus_pane_now, pane_window, poll_layout, poll_until, probe_values,
    split_by_op, start_panes, start_served_panes, sync_settle, FlushWaiter,
};
use wolf_core::{Command, CoreApi, Key, LayoutNode, PaneLayout, PaneOp, SplitOrientation};

/// A core, its waiter, its cwd and its first pane's layout, as `start_panes` returns them.
type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>);

/// How long a close that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// Tolerance for the weight comparisons.
const EPS: f64 = 1e-9;

/// The windows the snapshot's last `wolf_windows` report listed.
fn reported_windows<C: CoreApi>(core: &C) -> HashSet<i64> {
    core.read_snapshot().full_width.keys().copied().collect()
}

/// The windows the layout's panes are bound to.
fn bound_windows(layout: &PaneLayout) -> Vec<i64> {
    layout.panes.iter().map(|p| p.win).collect()
}

/// Types `<C-w>` then `c` into Neovim.
fn chord<C: CoreApi>(core: &C, c: char) {
    core.send_input(ctrl(Key::Char('w')));
    core.send_input(ch(c));
}

/// The root's weights, or `None` while the root is no split.
fn root_weights(layout: &PaneLayout) -> Option<Vec<f64>> {
    match &layout.root {
        Some(LayoutNode::Split { weights, .. }) => Some(weights.clone()),
        _ => None,
    }
}

/// L1: the first pane binds to Neovim's active window once its grid exists, and is active.
#[test]
fn the_first_pane_binds_to_the_active_window() {
    the_first_pane_binds_to_the_active_window_case(start_panes());
}

/// L1 through a session server.
#[test]
fn the_first_pane_binds_to_the_active_window_through_server() {
    the_first_pane_binds_to_the_active_window_case(start_served_panes());
}

/// L1's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn the_first_pane_binds_to_the_active_window_case<C: CoreApi>(
    (core, _waiter, _cwd, layout): Panes<C>,
) {
    let first = layout
        .active
        .expect("start_panes returned only with an active pane");
    let (active_win, grid) = {
        let snapshot = core.read_snapshot();
        let active_win = snapshot.active_win;
        (
            active_win,
            active_win.and_then(|w| snapshot.grid_for_win(w)),
        )
    };
    let binding = layout.pane(first).copied();
    assert!(
        layout.root == Some(LayoutNode::Leaf(first))
            && layout.panes.len() == 1
            && layout.drawer.is_none()
            && binding.is_some_and(|b| Some(b.win) == active_win && b.grid == grid)
            && layout.version > 0,
        "the first pane must be the root leaf alone, bound to Neovim's active window \
         {active_win:?} and its grid {grid:?}, with a version above 0; the layout is {layout:?}. \
         Another window means the first pane types where Neovim's focus is not; version 0 means \
         the binding was never published"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L2: a Split operation gives a Vertical root of two leaves, the new one active and bound to
/// the window Neovim made; a typed `:split` then nests a Horizontal pair in its place.
#[test]
fn splits_from_an_operation_and_a_typed_command() {
    splits_from_an_operation_and_a_typed_command_case(start_panes());
}

/// L2 through a session server.
#[test]
fn splits_from_an_operation_and_a_typed_command_through_server() {
    splits_from_an_operation_and_a_typed_command_case(start_served_panes());
}

/// L2's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn splits_from_an_operation_and_a_typed_command_case<C: CoreApi>(
    (core, waiter, _cwd, layout): Panes<C>,
) {
    let first = layout.active.expect("an active first pane");
    let first_win = pane_window(&layout, first);

    let (second, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let second_win = pane_window(&layout, second);
    let (active_win, reported) = (core.read_snapshot().active_win, reported_windows(&core));
    assert!(
        matches!(&layout.root, Some(LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. })
            if children == &vec![LayoutNode::Leaf(first), LayoutNode::Leaf(second)])
            && second_win != first_win
            && Some(second_win) == active_win
            && reported.contains(&second_win),
        "PaneOp::Split(Vertical) must give Vertical[{first}, {second}], {second} on the window \
         Neovim made and is on ({active_win:?}, reported {reported:?}); the layout is {layout:?}"
    );

    ex_command(&core, "split");
    let layout = poll_layout(
        &core,
        &waiter,
        "a typed :split to nest a Horizontal pair",
        |l| l.leaves().len() == 3,
    );
    let third = layout.active.expect("the split's pane is active");
    assert!(
        matches!(&layout.root, Some(LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. })
            if children.len() == 2
                && children[0] == LayoutNode::Leaf(first)
                && matches!(&children[1], LayoutNode::Split { orientation: SplitOrientation::Horizontal, children: column, .. }
                    if column == &vec![LayoutNode::Leaf(second), LayoutNode::Leaf(third)])),
        "a typed :split in {second} must nest Horizontal[{second}, {third}] in its slot, the new \
         pane active; the layout is {layout:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L3: a typed `<C-w>h` in the right pane makes the left pane active and moves Neovim there.
#[test]
fn a_typed_focus_chord_moves_to_the_neighbour() {
    a_typed_focus_chord_moves_to_the_neighbour_case(start_panes());
}

/// L3 through a session server.
#[test]
fn a_typed_focus_chord_moves_to_the_neighbour_through_server() {
    a_typed_focus_chord_moves_to_the_neighbour_case(start_served_panes());
}

/// L3's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn a_typed_focus_chord_moves_to_the_neighbour_case<C: CoreApi>(
    (core, waiter, _cwd, layout): Panes<C>,
) {
    let left = layout.active.expect("an active first pane");
    let (right, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let left_win = pane_window(&layout, left);
    assert_eq!(
        core.read_snapshot().active_win,
        Some(pane_window(&layout, right)),
        "premise: Neovim must be on the right pane's window after the split"
    );

    chord(&core, 'h');
    poll_until(
        &waiter,
        "<C-w>h from the right pane to make the left pane active and move Neovim to its window; a \
         timeout with the left pane active but Neovim elsewhere means the model never asked \
         Neovim to move",
        || {
            core.sync_panes();
            (core.pane_layout().active, core.read_snapshot().active_win)
        },
        |seen| *seen == (Some(left), Some(left_win)),
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L4: a typed `:close` in the middle of three panes leaves the other two, each bound to a
/// window Neovim still has.
#[test]
fn a_typed_close_removes_its_pane() {
    a_typed_close_removes_its_pane_case(start_panes());
}

/// L4 through a session server.
#[test]
fn a_typed_close_removes_its_pane_through_server() {
    a_typed_close_removes_its_pane_case(start_served_panes());
}

/// L4's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn a_typed_close_removes_its_pane_case<C: CoreApi>((core, waiter, _cwd, layout): Panes<C>) {
    let first = layout.active.expect("an active first pane");
    let (middle, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let (last, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    assert_eq!(
        layout.leaves(),
        vec![first, middle, last],
        "premise: two Vertical splits from the active pane must read three leaves in a row"
    );
    focus_pane_now(&core, &waiter, middle);

    ex_command(&core, "close");
    let layout = poll_layout(
        &core,
        &waiter,
        "the typed :close to remove the middle pane",
        |l| l.leaves() == vec![first, last],
    );
    let reported = reported_windows(&core);
    let bound = bound_windows(&layout);
    assert!(
        bound.iter().all(|w| reported.contains(w)),
        "after :close every pane must be bound to a window Neovim has; bound {bound:?}, \
         reported {reported:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L5: the tab's last pane beside the drawer: Close on it takes `:q`'s path, which asks to
/// close the tab, and the pane stays.
#[test]
fn closing_the_last_pane_beside_the_drawer_closes_the_tab_and_keeps_the_pane() {
    common::pin_default_shell();
    closing_the_last_pane_beside_the_drawer_case(start_panes());
}

/// L5 through a session server.
#[test]
fn closing_the_last_pane_beside_the_drawer_closes_the_tab_and_keeps_the_pane_through_server() {
    common::pin_default_shell();
    closing_the_last_pane_beside_the_drawer_case(start_served_panes());
}

/// L5's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn closing_the_last_pane_beside_the_drawer_case<C: CoreApi>(
    (core, waiter, _cwd, layout): Panes<C>,
) {
    let pane = layout.active.expect("an active first pane");
    let win = pane_window(&layout, pane);

    core.pane_op(PaneOp::ToggleDrawer);
    poll_layout(&core, &waiter, "the drawer to bind", |l| l.drawer.is_some());
    focus_pane_now(&core, &waiter, pane);
    let _ = core.drain_commands();

    core.pane_op(PaneOp::Close);
    let mut close_tab = false;
    let deadline = std::time::Instant::now() + NEGATIVE_SETTLE;
    while std::time::Instant::now() < deadline {
        close_tab |= core.drain_commands().contains(&Command::CloseTab);
        sync_settle(&core, &waiter, Duration::from_millis(100));
    }
    let layout = sync_settle(&core, &waiter, Duration::ZERO);
    let reported = reported_windows(&core);
    assert!(
        close_tab
            && layout.root == Some(LayoutNode::Leaf(pane))
            && layout.pane(pane).is_some_and(|p| p.win == win)
            && reported.contains(&win),
        "Close on the tab's last pane beside the drawer must drain Command::CloseTab and keep \
         pane {pane} on window {win}: (CloseTab, root, window reported) read ({close_tab}, \
         {:?}, {}). A root of None means the window was closed though only the drawer was left",
        layout.root,
        reported.contains(&win)
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L6: a window that closes before it has a grid leaves no pane behind (C11's dead pane).
///
/// In process alone: the model takes the closed window's intent when this thread calls
/// `sync_panes`, where a session server's own wake would take it at moments the case cannot see.
#[test]
fn a_window_closed_before_its_grid_leaves_no_pane() {
    let (core, waiter, cwd, layout) = start_panes();
    let first = layout.active.expect("an active first pane");

    ex_command(
        &core,
        "lua _G.wolf_do_split('v') vim.g.dead_win = vim.api.nvim_get_current_win() \
         vim.api.nvim_win_close(0, true)",
    );
    let dead: i64 = probe_values(&core, &["g:dead_win"], &cwd.join("probe.txt"))[0]
        .parse()
        .expect("g:dead_win is a window handle");

    // A later split, whose pane can only bind after the dead window's intent was taken.
    ex_command(&core, "vsplit");
    let mut dead_had_grid = false;
    let (layout, reported) = poll_until(
        &waiter,
        "the typed :vsplit's pane to bind beside the first with no pane left on the closed \
         window; a timeout with three leaves means the pane of a window that never had a grid \
         stayed",
        || {
            core.sync_panes();
            let layout = core.pane_layout();
            dead_had_grid |= core.read_snapshot().grid_for_win(dead).is_some();
            (layout, reported_windows(&core))
        },
        |(l, reported)| {
            l.leaves().len() == 2
                && l.leaves().contains(&first)
                && l.panes
                    .iter()
                    .all(|p| reported.contains(&p.win) && p.grid.is_some())
        },
    );
    assert!(
        !dead_had_grid,
        "premise: window {dead}, made and closed by one :lua line, must never have a grid, or \
         this case does not test a pane closed by a windows report alone"
    );
    assert!(
        layout.pane_for_win(dead).is_none() && !reported.contains(&dead),
        "no pane may be bound to the closed window {dead}: {layout:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L7: with the pane area reported, a resize sets the pair's weights, and a drag past the
/// smallest pane stops at it.
#[test]
fn a_resize_sets_the_weights_and_keeps_the_smallest_pane() {
    a_resize_sets_the_weights_case(start_panes());
}

/// L7 through a session server, where a resize is in the layout the client presents when the
/// call returns (`specs/sessions.md#the-layout-echo`).
#[test]
fn a_resize_sets_the_weights_and_keeps_the_smallest_pane_through_server() {
    a_resize_sets_the_weights_case(start_served_panes());
}

/// L7's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn a_resize_sets_the_weights_case<C: CoreApi>((core, waiter, _cwd, _layout): Panes<C>) {
    split_by_op(&core, &waiter, SplitOrientation::Vertical);

    core.pane_op(PaneOp::SetArea { cols: 80, rows: 24 });
    core.pane_op(PaneOp::Resize {
        path: vec![],
        boundary: 0,
        fraction: 0.25,
    });
    let quarter = root_weights(&core.pane_layout());
    core.pane_op(PaneOp::Resize {
        path: vec![],
        boundary: 0,
        fraction: 0.01,
    });
    let clamped = root_weights(&core.pane_layout());
    let near = |got: &Option<Vec<f64>>, want: [f64; 2]| {
        got.as_ref().is_some_and(|w| {
            w.len() == 2 && (w[0] - want[0]).abs() < EPS && (w[1] - want[1]).abs() < EPS
        })
    };
    assert!(
        near(&quarter, [0.25, 0.75]) && near(&clamped, [0.125, 0.875]),
        "in an 80x24 area, a resize to 0.25 must read [0.25, 0.75] and one to 0.01 [0.125, \
         0.875], 10 of 80 columns; read {quarter:?} then {clamped:?}. [0.01, 0.99] means the \
         area was not applied; [0.5, 0.5] that the resize did nothing"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L8: a split acts on the active pane while Neovim's current window lags it: a raw `focus_win`
/// of the right pane, still in flight, does not take the split from the active left pane.
///
/// In process alone: its premise needs the model untouched between the raw focus and the split,
/// where a session server's own wake may advance it in between.
#[test]
fn a_split_acts_on_the_active_pane_while_neovim_lags() {
    let (core, waiter, _cwd, layout) = start_panes();
    let left = layout.active.expect("an active first pane");
    let (right, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let (left_win, right_win) = (pane_window(&layout, left), pane_window(&layout, right));
    focus_pane_now(&core, &waiter, left);

    core.focus_win(right_win);
    let lagging = core.read_snapshot().active_win;
    core.pane_op(PaneOp::Split(SplitOrientation::Horizontal));
    assert_eq!(
        lagging,
        Some(left_win),
        "premise: Neovim's current window must still read the left pane's {left_win} when the \
         split is sent, the right pane's being {right_win}, or the raw focus was not in flight"
    );

    let layout = poll_layout(&core, &waiter, "the split's pane to bind", |l| {
        l.leaves().len() == 3
    });
    let new = layout.active.expect("the split's pane is active");
    assert!(
        matches!(&layout.root, Some(LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. })
            if children.len() == 2
                && children[1] == LayoutNode::Leaf(right)
                && matches!(&children[0], LayoutNode::Split { orientation: SplitOrientation::Horizontal, children: column, .. }
                    if column == &vec![LayoutNode::Leaf(left), LayoutNode::Leaf(new)])),
        "Split(Horizontal) sent with {left} active must stack Horizontal[{left}, {new}] in the \
         left slot and keep {right} a child of the root Vertical; the layout is {layout:?}. \
         Horizontal[{right}, {new}] means the split followed Neovim's window, not the active pane"
    );
    core.shutdown().expect("shutdown should be Ok");
}

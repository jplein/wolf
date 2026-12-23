//! Integration tests of the pane model's Move operation, `PaneOp::Move`, against a real,
//! hermetic Neovim: the request's examples, each moved tree read as soon as `pane_op` returns,
//! with no sync between; a move rebinding no pane and changing no Neovim window; and the moves
//! the operation refuses, while zoomed and for the drawer among them.
//!
//! Each case starts its own core in a fresh canonical cwd. Windows are joined to the snapshot's
//! `full_width`, never named by literal handle.
//!
//! ## Premises about the components
//!
//! - Neovim makes the window a split creates its current window, so the model's new pane and
//!   Neovim's `active_win` agree once the split lands, and the split's pane is active.
//!
//! Each case's assertions hold for any client: it runs as `<name>` on a `WolfCore` in process,
//! and as `<name>_through_server` on a `SessionClient` through a session server.

mod common;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::{poll_layout, split_by_op, start_panes, start_served_panes, sync_settle, FlushWaiter};
use wolf_core::{
    CoreApi, LayoutNode, PaneBinding, PaneEdge, PaneId, PaneLayout, PaneOp, SplitOrientation,
};

/// A core, its waiter, its cwd and its first pane's layout, as `start_panes` returns them.
type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>);

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// Tolerance for the weight comparisons.
const EPS: f64 = 1e-9;

const V: SplitOrientation = SplitOrientation::Vertical;
const HZ: SplitOrientation = SplitOrientation::Horizontal;

fn leaf(id: PaneId) -> LayoutNode {
    LayoutNode::Leaf(id)
}

/// A split of `children` along `orientation` at halves.
fn halves(orientation: SplitOrientation, children: [LayoutNode; 2]) -> LayoutNode {
    LayoutNode::Split {
        orientation,
        weights: vec![0.5, 0.5],
        children: Vec::from(children),
    }
}

/// Sends Move of `pane` to `edge` of `target` and returns the layout as soon as `pane_op`
/// returns, with no sync between.
fn move_now<C: CoreApi>(core: &C, pane: PaneId, target: PaneId, edge: PaneEdge) -> Arc<PaneLayout> {
    core.pane_op(PaneOp::Move { pane, target, edge });
    core.pane_layout()
}

/// The layout's pane bindings, by pane id.
fn bindings(layout: &PaneLayout) -> Vec<PaneBinding> {
    let mut panes = layout.panes.clone();
    panes.sort_by_key(|p| p.id);
    panes
}

/// The windows the snapshot's last `wolf_windows` report listed.
fn reported_windows<C: CoreApi>(core: &C) -> HashSet<i64> {
    core.read_snapshot().full_width.keys().copied().collect()
}

/// Whether `a` and `b` hold the same splits along the same orientations, the same leaves in the
/// same order, and weights within [`EPS`] of each other.
fn same_tree(a: &LayoutNode, b: &LayoutNode) -> bool {
    match (a, b) {
        (LayoutNode::Leaf(x), LayoutNode::Leaf(y)) => x == y,
        (
            LayoutNode::Split {
                orientation: oa,
                weights: wa,
                children: ca,
            },
            LayoutNode::Split {
                orientation: ob,
                weights: wb,
                children: cb,
            },
        ) => {
            oa == ob
                && wa.len() == wb.len()
                && wa.iter().zip(wb).all(|(x, y)| (x - y).abs() < EPS)
                && ca.len() == cb.len()
                && ca.iter().zip(cb).all(|(x, y)| same_tree(x, y))
        }
        _ => false,
    }
}

/// MV1: in `A | B`, `A` dropped on `B`'s right edge gives `B | A`, on its left edge `A | B`
/// again, and on its bottom edge `B` above `A`; no move rebinds a pane, and none changes a
/// Neovim window, even given a settle to.
#[test]
fn moves_follow_the_two_pane_examples() {
    moves_follow_the_two_pane_examples_case(start_panes());
}

/// MV1 through a session server.
#[test]
fn moves_follow_the_two_pane_examples_through_server() {
    moves_follow_the_two_pane_examples_case(start_served_panes());
}

/// MV1's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn moves_follow_the_two_pane_examples_case<C: CoreApi>((core, waiter, _cwd, layout): Panes<C>) {
    let a = layout.active.expect("an active first pane");
    let (b, layout) = split_by_op(&core, &waiter, V);
    assert_eq!(
        layout.root,
        Some(halves(V, [leaf(a), leaf(b)])),
        "premise: a Vertical split of the first pane {a} must give {a} | {b} at halves"
    );
    let bound = bindings(&layout);
    let windows = reported_windows(&core);

    let steps = [
        (
            "onto B's right edge",
            a,
            b,
            PaneEdge::Right,
            halves(V, [leaf(b), leaf(a)]),
        ),
        (
            "onto B's left edge",
            a,
            b,
            PaneEdge::Left,
            halves(V, [leaf(a), leaf(b)]),
        ),
        (
            "onto B's bottom edge",
            a,
            b,
            PaneEdge::Bottom,
            halves(HZ, [leaf(b), leaf(a)]),
        ),
    ];
    for (desc, pane, target, edge, want) in steps {
        let layout = move_now(&core, pane, target, edge);
        assert_eq!(
            layout.root,
            Some(want.clone()),
            "A={a} moved {desc}, B={b}, must give {want:?} as soon as pane_op returns; the root \
             reads {:?}. The root before the move means the move was not applied, or not \
             published before pane_op returned",
            layout.root
        );
        let panes = bindings(&layout);
        assert_eq!(
            panes, bound,
            "A={a} moved {desc} must leave every pane bound as before the moves, {bound:?}; they \
             read {panes:?}"
        );
    }

    let settled = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let (panes, reported) = (bindings(&settled), reported_windows(&core));
    let want = halves(HZ, [leaf(b), leaf(a)]);
    assert!(
        settled.root.as_ref() == Some(&want) && panes == bound && reported == windows,
        "after a settle of {NEGATIVE_SETTLE:?}, the moved tree must still be {want:?} with the \
         panes bound as before, {bound:?}, and Neovim's windows those before the moves, \
         {windows:?}; read root {:?}, panes {panes:?} and windows {reported:?}",
        settled.root
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// MV2: in `A | (B - C)`, `C` dropped on `A`'s top edge gives `(C - A) | B`: `C`'s column
/// collapses into `B`, and `A`'s slot nests `C` above it.
#[test]
fn a_move_out_of_a_column_follows_the_three_pane_example() {
    a_move_out_of_a_column_case(start_panes());
}

/// MV2 through a session server.
#[test]
fn a_move_out_of_a_column_follows_the_three_pane_example_through_server() {
    a_move_out_of_a_column_case(start_served_panes());
}

/// MV2's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn a_move_out_of_a_column_case<C: CoreApi>((core, waiter, _cwd, layout): Panes<C>) {
    let a = layout.active.expect("an active first pane");
    let (b, _) = split_by_op(&core, &waiter, V);
    let (c, layout) = split_by_op(&core, &waiter, HZ);
    let column = halves(V, [leaf(a), halves(HZ, [leaf(b), leaf(c)])]);
    assert_eq!(
        layout.root,
        Some(column),
        "premise: a Horizontal split of the active {b} in {a} | {b} must stack {c} below it"
    );

    let layout = move_now(&core, c, a, PaneEdge::Top);
    let want = halves(V, [halves(HZ, [leaf(c), leaf(a)]), leaf(b)]);
    assert_eq!(
        layout.root,
        Some(want.clone()),
        "C={c} moved onto A={a}'s top edge must give {want:?}, (C - A) | B, as soon as pane_op \
         returns; the root reads {:?}. B={b} still in a Horizontal split means C's column was not \
         collapsed; C beside A that the edge's orientation was lost",
        layout.root
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// MV3: a move is refused, the tree and its weights left as they were, where it would change
/// no split or leaf, onto its own pane, while a pane is zoomed, and for the drawer as the pane
/// moved or as its target; the same pair moved with nothing refusing it is the control.
#[test]
fn a_move_the_rules_exclude_is_refused() {
    common::pin_default_shell();
    a_move_the_rules_exclude_is_refused_case(start_panes());
}

/// MV3 through a session server.
#[test]
fn a_move_the_rules_exclude_is_refused_through_server() {
    common::pin_default_shell();
    a_move_the_rules_exclude_is_refused_case(start_served_panes());
}

/// MV3's body, on a core [`start_panes`] or [`start_served_panes`] started.
fn a_move_the_rules_exclude_is_refused_case<C: CoreApi>((core, waiter, _cwd, layout): Panes<C>) {
    let a = layout.active.expect("an active first pane");
    let (b, _) = split_by_op(&core, &waiter, V);
    core.pane_op(PaneOp::SetArea { cols: 80, rows: 24 });
    core.pane_op(PaneOp::Resize {
        path: vec![],
        boundary: 0,
        fraction: 0.3,
    });
    let uneven = LayoutNode::Split {
        orientation: V,
        weights: vec![0.3, 0.7],
        children: vec![leaf(a), leaf(b)],
    };
    poll_layout(
        &core,
        &waiter,
        "premise: the resize to put A | B at [0.3, 0.7], which a no-op move would even out",
        |l| l.root.as_ref().is_some_and(|r| same_tree(r, &uneven)),
    );

    let refused = |desc: &str, pane: PaneId, target: PaneId, edge: PaneEdge| {
        let before = core.pane_layout().root.clone();
        let after = move_now(&core, pane, target, edge);
        assert!(
            matches!((&before, &after.root), (Some(x), Some(y)) if same_tree(x, y)),
            "{desc}: Move({pane}, {target}, {edge:?}) must be refused, the root left at \
             {before:?}; it reads {:?}",
            after.root
        );
        after
    };

    refused(
        "A to the left of B, its right neighbour: no split or leaf would change",
        a,
        b,
        PaneEdge::Left,
    );
    refused("A onto itself", a, a, PaneEdge::Right);

    core.pane_op(PaneOp::ToggleZoom);
    poll_layout(
        &core,
        &waiter,
        "premise: Zoom Pane to zoom the active B",
        |l| l.zoomed == Some(b),
    );
    let zoomed = refused(
        "A to the right of B while B is zoomed",
        a,
        b,
        PaneEdge::Right,
    );
    assert_eq!(
        zoomed.zoomed,
        Some(b),
        "a refused move while B={b} is zoomed must leave the zoom on it"
    );
    core.pane_op(PaneOp::ToggleZoom);
    poll_layout(&core, &waiter, "premise: Zoom Pane again to unzoom", |l| {
        l.zoomed.is_none()
    });

    core.pane_op(PaneOp::ToggleDrawer);
    let drawer = poll_layout(&core, &waiter, "premise: the drawer to bind", |l| {
        l.drawer.is_some()
    })
    .drawer
    .expect("poll_layout returned only once the drawer was Some");
    let moved_drawer = refused("the drawer to the right of B", drawer, b, PaneEdge::Right);
    assert_eq!(
        moved_drawer.drawer,
        Some(drawer),
        "a refused move of the drawer {drawer} must leave it the drawer"
    );
    refused("A onto the drawer's top edge", a, drawer, PaneEdge::Top);

    let layout = move_now(&core, a, b, PaneEdge::Right);
    let want = halves(V, [leaf(b), leaf(a)]);
    assert_eq!(
        layout.root,
        Some(want.clone()),
        "control: A={a} moved onto B={b}'s right edge, unzoomed, must give {want:?}; the root \
         reads {:?}. [0.3, 0.7] unchanged means the move was refused with nothing to refuse it",
        layout.root
    );
    core.shutdown().expect("shutdown should be Ok");
}

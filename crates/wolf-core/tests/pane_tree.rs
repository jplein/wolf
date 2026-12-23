//! Headless tests of core's pane tree, `wolf_core::PaneTree`: splitting, removing with the
//! survivors' proportions kept, a move to another pane's edge and the moves it refuses, the
//! geometric neighbour, the verbatim restore from a `LayoutNode`, the pair fraction a divider
//! drag writes, and the smallest pane a resize keeps.
//!
//! A close keeps the survivors' proportions, and a divider drag moves one adjacent pair and no
//! other weight. The smallest-pane cases are those of
//! `crates/wolf-macos/Tests/WolfKeyMapTests/DividerDragSeamTests.swift`.
//!
//! Pure: no Neovim, no display. `Vertical` places children side by side and divides width;
//! `Horizontal` stacks them and divides height.

use wolf_core::{
    FocusDir, LayoutNode, PaneEdge, PaneId, PaneRect, PaneTree, SplitOrientation, MIN_PANE_COLS,
    MIN_PANE_ROWS,
};

const P1: PaneId = 1;
const P2: PaneId = 2;
const P3: PaneId = 3;
const P4: PaneId = 4;

/// A pane id no tree here holds.
const ABSENT: PaneId = 99;

/// Bounds width: non-square, so width and height arithmetic are told apart.
const W: f64 = 100.0;
/// Bounds height.
const H: f64 = 40.0;

/// Tolerance for the float comparisons: the arithmetic is a few multiplies and divides.
const EPS: f64 = 1e-9;

/// The arithmetic floor a pair fraction is clamped to, on either side.
const FLOOR: f64 = 1e-6;

/// The pane area, in cells, the resize cases report: the core test grid's default size.
const AREA: (u16, u16) = (80, 24);

const V: SplitOrientation = SplitOrientation::Vertical;
const HZ: SplitOrientation = SplitOrientation::Horizontal;

/// A `neighbor` row: what it is, the tree, the origin, the direction, and the neighbour.
type NeighborRow<'a> = (&'static str, &'a PaneTree, PaneId, FocusDir, Option<PaneId>);

/// A `resize` row: what it is, the tree, the split's path, the requested fraction, the area in
/// cells, and the pair fraction after it.
type ResizeRow = (
    &'static str,
    PaneTree,
    &'static [usize],
    f64,
    (u16, u16),
    f64,
);

/// A `moved` row: what it is, the fixture, the pane moved, its target, the edge, and the layout
/// after the move.
type MoveRow = (
    &'static str,
    LayoutNode,
    PaneId,
    PaneId,
    PaneEdge,
    LayoutNode,
);

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}

fn approx_all(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| approx(*g, *w))
}

fn leaf(id: PaneId) -> LayoutNode {
    LayoutNode::Leaf(id)
}

fn split_node(
    orientation: SplitOrientation,
    weights: &[f64],
    children: Vec<LayoutNode>,
) -> LayoutNode {
    LayoutNode::Split {
        orientation,
        weights: weights.to_vec(),
        children,
    }
}

/// The tree `layout` describes, which the case's premise needs accepted.
fn tree_from(layout: &LayoutNode) -> PaneTree {
    PaneTree::from_layout(layout)
        .unwrap_or_else(|| panic!("premise: from_layout must accept the fixture {layout:?}"))
}

/// The node at `path`, the child indices from the root.
fn node_at(layout: &LayoutNode, path: &[usize]) -> LayoutNode {
    let mut node = layout.clone();
    for &i in path {
        node = match node {
            LayoutNode::Split { children, .. } => children
                .get(i)
                .cloned()
                .unwrap_or_else(|| panic!("no child {i} on the path {path:?} of {layout:?}")),
            LayoutNode::Leaf(_) => panic!("the path {path:?} runs into a leaf of {layout:?}"),
        };
    }
    node
}

/// The weights of the split at `path`.
fn weights_at(tree: &PaneTree, path: &[usize]) -> Vec<f64> {
    let layout = tree.layout();
    match node_at(&layout, path) {
        LayoutNode::Split { weights, .. } => weights,
        LayoutNode::Leaf(id) => {
            panic!("the node at {path:?} is the leaf {id}, not a split: {layout:?}")
        }
    }
}

fn rect_of(rects: &[(PaneId, PaneRect)], id: PaneId) -> PaneRect {
    rects
        .iter()
        .find(|(pane, _)| *pane == id)
        .unwrap_or_else(|| panic!("pane {id} has no rect in {rects:?}"))
        .1
}

fn rect_is(r: PaneRect, x: f64, y: f64, w: f64, h: f64) -> bool {
    approx(r.x, x) && approx(r.y, y) && approx(r.w, w) && approx(r.h, h)
}

/// Whether `got` and `want` hold the same splits along the same orientations, the same leaves in
/// the same order, and weights within [`EPS`] of each other.
fn same_layout(got: &LayoutNode, want: &LayoutNode) -> bool {
    match (got, want) {
        (LayoutNode::Leaf(g), LayoutNode::Leaf(w)) => g == w,
        (
            LayoutNode::Split {
                orientation: go,
                weights: gw,
                children: gc,
            },
            LayoutNode::Split {
                orientation: wo,
                weights: ww,
                children: wc,
            },
        ) => {
            go == wo
                && approx_all(gw, ww)
                && gc.len() == wc.len()
                && gc.iter().zip(wc).all(|(g, w)| same_layout(g, w))
        }
        _ => false,
    }
}

/// T1: a same-orientation split inserts a flat sibling after its target and re-equalizes the
/// row; a perpendicular one nests the target and the new pane at a half each; a root leaf
/// becomes a two-child split; an unknown target changes nothing; and the whole-tab split puts
/// its pane first in a `Vertical` root, or wraps any other root.
#[test]
fn splits_insert_flat_siblings_and_nest_perpendicular_ones() {
    let mut tree = PaneTree::new(P1);
    assert_eq!(
        tree.layout(),
        leaf(P1),
        "a new tree must be its root leaf alone, not {:?}",
        tree.layout()
    );

    tree.split(P1, P2, V);
    let root = tree.layout();
    assert!(
        matches!(&root, LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. }
            if children == &vec![leaf(P1), leaf(P2)])
            && approx_all(&weights_at(&tree, &[]), &[0.5, 0.5]),
        "a Vertical split of the root leaf 1 by 2 must read Vertical[1, 2] at [0.5, 0.5], not \
         {root:?}"
    );

    tree.split(P1, P3, V);
    let row = weights_at(&tree, &[]);
    assert_eq!(
        tree.leaves(),
        vec![P1, P3, P2],
        "a same-orientation split of 1 must insert 3 right after 1 in the flat row; another order \
         means it nests or appends: {:?}",
        tree.layout()
    );
    assert!(
        approx_all(&row, &[1.0 / 3.0; 3]),
        "the row must re-equalize to thirds after the flat insert, not {row:?}: [0.5, 0.0, 0.5] \
         means the new pane took no share, [0.25, 0.25, 0.5] that it split its target's"
    );

    let mut nested = PaneTree::new(P1);
    nested.split(P1, P2, V);
    nested.split(P1, P3, HZ);
    let layout = nested.layout();
    let inner = node_at(&layout, &[0]);
    assert!(
        matches!(&inner, LayoutNode::Split { orientation: SplitOrientation::Horizontal, children, .. }
            if children == &vec![leaf(P1), leaf(P3)])
            && approx_all(&weights_at(&nested, &[0]), &[0.5, 0.5])
            && approx_all(&weights_at(&nested, &[]), &[0.5, 0.5]),
        "a Horizontal split of 1 in Vertical[1, 2] must nest Horizontal[1, 3] at [0.5, 0.5] in \
         1's slot and leave the root's halves, not {layout:?}"
    );

    let before = nested.layout();
    nested.split(ABSENT, P4, V);
    assert_eq!(
        nested.layout(),
        before,
        "a split of a pane the tree does not hold must change nothing"
    );

    let mut row_root = PaneTree::new(P1);
    row_root.split(P1, P2, V);
    row_root.split_root_left(P3);
    assert!(
        row_root.leaves() == vec![P3, P1, P2]
            && approx_all(&weights_at(&row_root, &[]), &[1.0 / 3.0; 3]),
        "the whole-tab split of a Vertical root must put 3 first in the row and re-equalize it, \
         not {:?}",
        row_root.layout()
    );

    let mut column_root = PaneTree::new(P1);
    column_root.split(P1, P2, HZ);
    column_root.split_root_left(P3);
    let layout = column_root.layout();
    assert!(
        matches!(&layout, LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. }
            if children.len() == 2
                && children[0] == leaf(P3)
                && matches!(&children[1], LayoutNode::Split {
                    orientation: SplitOrientation::Horizontal, .. }))
            && approx_all(&weights_at(&column_root, &[]), &[0.5, 0.5]),
        "the whole-tab split of a Horizontal root must wrap it as Vertical[3, the old root] at \
         [0.5, 0.5], not {layout:?}"
    );

    let mut leaf_root = PaneTree::new(P1);
    leaf_root.split_root_left(P2);
    assert_eq!(
        leaf_root.leaves(),
        vec![P2, P1],
        "the whole-tab split of a lone leaf must put 2 left of 1: {:?}",
        leaf_root.layout()
    );
}

/// T2: closing a pane keeps the survivors' proportions (C11's divider row), collapses a
/// one-child split into its slot, flattens a split into a same-orientation parent, and never
/// empties the tree.
#[test]
fn remove_keeps_the_survivors_proportions() {
    let mut tree = tree_from(&split_node(
        V,
        &[0.5, 0.25, 0.25],
        vec![leaf(P1), leaf(P2), leaf(P3)],
    ));
    tree.remove(P3);
    let weights = weights_at(&tree, &[]);
    assert!(
        tree.leaves() == vec![P1, P2] && approx_all(&weights, &[2.0 / 3.0, 1.0 / 3.0]),
        "removing 3 from Vertical[1, 2, 3] at [0.5, 0.25, 0.25] must leave [1, 2] at [2/3, 1/3], \
         the survivors' 2:1 kept; leaves {:?} at {weights:?}. [0.5, 0.5] means the close \
         re-equalized",
        tree.leaves()
    );

    let mut collapse = PaneTree::new(P1);
    collapse.split(P1, P2, V);
    collapse.split(P2, P3, HZ);
    collapse.remove(P2);
    let layout = collapse.layout();
    assert!(
        matches!(&layout, LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. }
            if children == &vec![leaf(P1), leaf(P3)])
            && approx_all(&weights_at(&collapse, &[]), &[0.5, 0.5]),
        "removing 2 from Vertical[1, Horizontal[2, 3]] must collapse the one-child column into \
         its slot: Vertical[1, 3] at [0.5, 0.5], not {layout:?}"
    );

    let mut merge = PaneTree::new(P1);
    merge.split(P1, P2, V);
    merge.split(P2, P3, HZ);
    merge.split(P2, P4, V);
    merge.remove(P3);
    let weights = weights_at(&merge, &[]);
    assert!(
        merge.leaves() == vec![P1, P2, P4] && approx_all(&weights, &[0.5, 0.25, 0.25]),
        "removing 3 from Vertical[1, Horizontal[Vertical[2, 4], 3]] must collapse the column and \
         flatten its row into the root, the row keeping its half: [1, 2, 4] at [0.5, 0.25, 0.25]; \
         got {:?} at {weights:?}. Thirds mean the close re-equalized",
        merge.leaves()
    );

    let mut pair = PaneTree::new(P1);
    pair.split(P1, P2, V);
    pair.remove(P2);
    assert_eq!(
        pair.layout(),
        leaf(P1),
        "removing 2 from Vertical[1, 2] must leave the lone leaf 1"
    );
    pair.remove(P1);
    assert_eq!(
        pair.leaves(),
        vec![P1],
        "removing the last pane must leave it: the tree is never empty"
    );
}

/// T3: the geometric neighbour: the nearest pane in the direction whose rect
/// overlaps the origin's on the cross axis with positive extent, never a diagonal one.
#[test]
fn neighbor_is_the_nearest_pane_overlapping_on_the_cross_axis() {
    let mut side = PaneTree::new(P1);
    side.split(P1, P2, V);
    let mut stacked = PaneTree::new(P1);
    stacked.split(P1, P2, HZ);
    let mut row = PaneTree::new(P1);
    row.split(P1, P2, V);
    row.split(P1, P3, V);
    // [P1][P2] over [P3][P4]: the leaves read 1, 3, 2, 4, so a diagonal comes first.
    let mut grid = PaneTree::new(P1);
    grid.split(P1, P2, V);
    grid.split(P1, P3, HZ);
    grid.split(P2, P4, HZ);

    let rects = grid.pane_rects(W, H);
    assert!(
        rect_is(rect_of(&rects, P1), 0.0, 0.0, 50.0, 20.0)
            && rect_is(rect_of(&rects, P2), 50.0, 0.0, 50.0, 20.0)
            && rect_is(rect_of(&rects, P3), 0.0, 20.0, 50.0, 20.0)
            && rect_is(rect_of(&rects, P4), 50.0, 20.0, 50.0, 20.0),
        "premise: the grid fixture must tile 100x40 as four 50x20 quarters, 1 and 2 on top: \
         {rects:?}"
    );

    let cases: [NeighborRow; 20] = [
        (
            "side by side: 1 right is 2",
            &side,
            P1,
            FocusDir::Right,
            Some(P2),
        ),
        (
            "side by side: 2 left is 1",
            &side,
            P2,
            FocusDir::Left,
            Some(P1),
        ),
        (
            "side by side: 1 is at the left edge",
            &side,
            P1,
            FocusDir::Left,
            None,
        ),
        (
            "side by side: 2 is at the right edge",
            &side,
            P2,
            FocusDir::Right,
            None,
        ),
        (
            "side by side: nothing above 1",
            &side,
            P1,
            FocusDir::Up,
            None,
        ),
        (
            "side by side: nothing below 1",
            &side,
            P1,
            FocusDir::Down,
            None,
        ),
        (
            "stacked: 1 down is 2",
            &stacked,
            P1,
            FocusDir::Down,
            Some(P2),
        ),
        ("stacked: 2 up is 1", &stacked, P2, FocusDir::Up, Some(P1)),
        (
            "stacked: nothing left of 1",
            &stacked,
            P1,
            FocusDir::Left,
            None,
        ),
        (
            "row [1, 3, 2]: 1 right is 3",
            &row,
            P1,
            FocusDir::Right,
            Some(P3),
        ),
        (
            "row [1, 3, 2]: 3 right is 2",
            &row,
            P3,
            FocusDir::Right,
            Some(P2),
        ),
        (
            "row [1, 3, 2]: 2 is at the right edge",
            &row,
            P2,
            FocusDir::Right,
            None,
        ),
        (
            "grid: top-left right is top-right",
            &grid,
            P1,
            FocusDir::Right,
            Some(P2),
        ),
        (
            "grid: top-left down is bottom-left",
            &grid,
            P1,
            FocusDir::Down,
            Some(P3),
        ),
        (
            "grid: bottom-left right is bottom-right, not the diagonal 2",
            &grid,
            P3,
            FocusDir::Right,
            Some(P4),
        ),
        (
            "grid: bottom-right up is top-right, not the diagonal 1",
            &grid,
            P4,
            FocusDir::Up,
            Some(P2),
        ),
        (
            "grid: bottom-right left is bottom-left, not the diagonal 1",
            &grid,
            P4,
            FocusDir::Left,
            Some(P3),
        ),
        (
            "grid: nothing above top-left",
            &grid,
            P1,
            FocusDir::Up,
            None,
        ),
        (
            "grid: nothing right of bottom-right",
            &grid,
            P4,
            FocusDir::Right,
            None,
        ),
        (
            "an unknown pane has no neighbour",
            &side,
            ABSENT,
            FocusDir::Right,
            None,
        ),
    ];
    for (desc, tree, from, dir, want) in cases {
        let got = tree.neighbor(from, dir, W, H);
        assert_eq!(
            got, want,
            "{desc}: neighbor({from}, {dir:?}) must be {want:?}, not {got:?}. A diagonal pane \
             means the cross-axis overlap is not required; None where a pane was wanted means \
             a bordering pane is missed"
        );
    }
}

/// T4: `from_layout` refuses a layout that breaks the tree's invariants, at any depth, and
/// copies an accepted one verbatim: no flatten, no collapse, no re-equalize, so the
/// depth-first leaf order a restore zips windows onto is the saved one.
#[test]
fn from_layout_validates_and_copies_verbatim() {
    let two = |weights: &[f64]| split_node(V, weights, vec![leaf(P1), leaf(P2)]);
    let rejected: [(&str, LayoutNode); 9] = [
        ("a zero-child split", split_node(V, &[], vec![])),
        ("a one-child split", split_node(V, &[1.0], vec![leaf(P1)])),
        ("more weights than children", two(&[0.3, 0.3, 0.4])),
        ("fewer weights than children", two(&[1.0])),
        ("a NaN weight", two(&[f64::NAN, 0.5])),
        (
            "an infinite weight",
            split_node(HZ, &[f64::INFINITY, 0.5], vec![leaf(P1), leaf(P2)]),
        ),
        ("a negative weight", two(&[-0.5, 1.5])),
        ("an all-zero weight vector", two(&[0.0, 0.0])),
        (
            "a zero-child split under a well-formed root",
            split_node(V, &[0.5, 0.5], vec![leaf(P1), split_node(HZ, &[], vec![])]),
        ),
    ];
    for (desc, layout) in &rejected {
        assert!(
            PaneTree::from_layout(layout).is_none(),
            "from_layout must refuse {desc}, {layout:?}: a tree built from it would index an \
             empty split or divide by a sum that is not positive"
        );
    }

    let accepted = [
        ("a lone leaf", leaf(P1)),
        ("unequal weights", two(&[0.25, 0.75])),
        (
            "a same-orientation nesting split never makes",
            split_node(
                V,
                &[0.5, 0.5],
                vec![
                    split_node(V, &[0.25, 0.75], vec![leaf(P1), leaf(P2)]),
                    leaf(P3),
                ],
            ),
        ),
        (
            "a perpendicular nesting",
            split_node(
                V,
                &[0.3, 0.7],
                vec![
                    leaf(P1),
                    split_node(HZ, &[0.5, 0.5], vec![leaf(P2), leaf(P3)]),
                ],
            ),
        ),
    ];
    for (desc, layout) in &accepted {
        let tree = PaneTree::from_layout(layout)
            .unwrap_or_else(|| panic!("from_layout must accept {desc}, {layout:?}"));
        assert_eq!(
            &tree.layout(),
            layout,
            "from_layout of {desc} must copy it verbatim: a reshaped or re-weighted tree moves \
             the leaf order a restore zips windows onto, or loses the saved weights"
        );
    }
}

/// T5: `set_pair_fraction` moves one adjacent pair: child `b` takes `fraction` of the pair's
/// combined weight and every other weight stays; the fraction is clamped off 0 and 1; and
/// `pair_fraction` reads it back.
#[test]
fn set_pair_fraction_moves_only_the_pair() {
    let mut tree = PaneTree::new(P1);
    tree.split(P1, P2, V);
    tree.split(P2, P3, V);
    assert!(
        approx_all(&weights_at(&tree, &[]), &[1.0 / 3.0; 3]),
        "premise: the fixture row must start at thirds: {:?}",
        tree.layout()
    );

    let applied = tree.set_pair_fraction(&[], 0, 0.25);
    let weights = weights_at(&tree, &[]);
    assert!(
        applied && approx_all(&weights, &[1.0 / 6.0, 0.5, 1.0 / 3.0]),
        "moving the first divider of a thirds row to 0.25 must read [1/6, 1/2, 1/3] and answer \
         true; got {applied} and {weights:?}. A third weight other than 1/3 means the drag \
         rescaled every child after the divider rather than the pair's partner"
    );
    let read = tree.pair_fraction(&[], 0);
    assert!(
        read.is_some_and(|f| approx(f, 0.25)),
        "pair_fraction must read back the 0.25 just set, not {read:?}"
    );

    tree.set_pair_fraction(&[], 1, 0.0);
    let low = tree.pair_fraction(&[], 1);
    assert!(
        low.is_some_and(|f| approx(f, FLOOR)),
        "a fraction of 0 must clamp to the floor {FLOOR}, so neither side collapses; read {low:?}"
    );
    tree.set_pair_fraction(&[], 1, 1.5);
    let high = tree.pair_fraction(&[], 1);
    assert!(
        high.is_some_and(|f| approx(f, 1.0 - FLOOR)),
        "a fraction of 1.5 must clamp to 1 - {FLOOR}; read {high:?}"
    );

    let before = tree.layout();
    assert!(
        !tree.set_pair_fraction(&[], 2, 0.5) && !tree.set_pair_fraction(&[0], 0, 0.5),
        "a boundary past the last child, and a path into a leaf, name no pair and must answer \
         false"
    );
    assert_eq!(tree.layout(), before, "a refused pair must change nothing");
    assert_eq!(
        (tree.pair_fraction(&[], 2), tree.pair_fraction(&[0], 0)),
        (None, None),
        "pair_fraction must name no fraction where there is no pair"
    );
}

/// T5b: a NaN or infinite fraction is refused, `false` and no weight moved, rather than
/// clamped into a weight that a saved tab would carry.
#[test]
fn set_pair_fraction_refuses_a_non_finite_fraction() {
    for fraction in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut tree = PaneTree::new(P1);
        tree.split(P1, P2, V);
        let before = tree.layout();
        let applied = tree.set_pair_fraction(&[], 0, fraction);
        assert!(
            !applied && tree.layout() == before,
            "a fraction of {fraction} must be refused: false and the weights unchanged; got \
             {applied} and {:?}",
            tree.layout()
        );
    }
}

/// T6: a resize keeps each side of the dragged pair at least `MIN_PANE_COLS` columns or
/// `MIN_PANE_ROWS` rows of the pane area (C11's smallest-pane row), gives a pair too small
/// for both the midpoint, and applies only the arithmetic floor when no area is known.
#[test]
fn resize_keeps_the_smallest_pane() {
    assert_eq!(
        (MIN_PANE_COLS, MIN_PANE_ROWS),
        (10, 3),
        "the smallest pane is 10 columns by 3 rows; the rows below compute their fractions from it"
    );
    let side_by_side = || {
        let mut tree = PaneTree::new(P1);
        tree.split(P1, P2, V);
        tree
    };
    let stacked = || {
        let mut tree = PaneTree::new(P1);
        tree.split(P1, P2, HZ);
        tree
    };
    let column_in_row = || {
        let mut tree = PaneTree::new(P1);
        tree.split(P1, P2, V);
        tree.split(P2, P3, HZ);
        tree
    };
    let cases: [ResizeRow; 6] = [
        (
            "side by side in 80x24, dragged to 0.05: 10 of 80 columns",
            side_by_side(),
            &[],
            0.05,
            AREA,
            0.125,
        ),
        (
            "side by side in 80x24, dragged to 0.99: 10 of 80 columns on the right",
            side_by_side(),
            &[],
            0.99,
            AREA,
            0.875,
        ),
        (
            "side by side in 15x24, too narrow for two 10-column panes: the midpoint",
            side_by_side(),
            &[],
            0.3,
            (15, 24),
            0.5,
        ),
        (
            "stacked in 80x24, dragged to 0.05: 3 of 24 rows",
            stacked(),
            &[],
            0.05,
            AREA,
            0.125,
        ),
        (
            "a column in the right half of 80x24, dragged to 0.01: 3 of its 24 rows",
            column_in_row(),
            &[1],
            0.01,
            AREA,
            0.125,
        ),
        (
            "side by side with no area, dragged to 0: the arithmetic floor alone",
            side_by_side(),
            &[],
            0.0,
            (0, 0),
            FLOOR,
        ),
    ];
    for (desc, mut tree, path, fraction, area, want) in cases {
        let applied = tree.resize(path, 0, fraction, area);
        let got = tree.pair_fraction(path, 0);
        assert!(
            applied && got.is_some_and(|f| approx(f, want)),
            "{desc}: resize must answer true and leave the pair at {want}; got {applied} and \
             {got:?}. The requested {fraction} means the smallest pane was not enforced; \
             another value means the span was taken from the wrong axis or extent"
        );
    }
}

/// T6x: the span a resize clamps in is the pair's: the split's extent along its axis times the
/// pair's share of the split, so a pair inside a wider row, or a split nested in half the
/// width, has fewer cells than the whole area.
#[test]
fn resize_spans_the_pair_not_the_whole_area() {
    let mut thirds = PaneTree::new(P1);
    thirds.split(P1, P2, V);
    thirds.split(P2, P3, V);
    let applied = thirds.resize(&[], 1, 0.01, AREA);
    let got = thirds.pair_fraction(&[], 1);
    assert!(
        applied && got.is_some_and(|f| approx(f, 10.0 / (80.0 * 2.0 / 3.0))),
        "the second pair of a thirds row spans 2/3 of 80 columns, so 0.01 must clamp to 10 of \
         its 53.3 columns, 0.1875; got {applied} and {got:?}. 0.125 means the pair was given the \
         whole area's 80 columns"
    );

    let mut half = tree_from(&split_node(
        V,
        &[0.5, 0.5],
        vec![
            leaf(P1),
            split_node(V, &[0.5, 0.5], vec![leaf(P2), leaf(P3)]),
        ],
    ));
    let applied = half.resize(&[1], 0, 0.01, AREA);
    let got = half.pair_fraction(&[1], 0);
    assert!(
        applied && got.is_some_and(|f| approx(f, 0.25)),
        "a Vertical split nested in the right half of 80 columns spans 40, so 0.01 must clamp \
         to 10 of 40, 0.25; got {applied} and {got:?}. 0.125 means the split's extent in the \
         area was ignored"
    );
}

/// T7: a move takes its pane out as a close does, the survivors keeping their proportions and a
/// one-child split collapsing into its slot, then splits its target on the edge with it: beside
/// it in a split of the edge's orientation, at half the target's weight each, which leaves every
/// other weight as it was, or else nested with it as a pair at half each.
#[test]
fn a_move_closes_up_its_source_and_splits_its_target_at_half() {
    let three = || split_node(V, &[0.2, 0.3, 0.5], vec![leaf(P1), leaf(P2), leaf(P3)]);
    let pair = || split_node(V, &[0.3, 0.7], vec![leaf(P1), leaf(P2)]);
    let rows: [MoveRow; 8] = [
        (
            "a: 1 to the left of 3 in a row at [0.2, 0.3, 0.5]",
            three(),
            P1,
            P3,
            PaneEdge::Left,
            split_node(
                V,
                &[0.375, 0.3125, 0.3125],
                vec![leaf(P2), leaf(P1), leaf(P3)],
            ),
        ),
        (
            "b: 1 to the right of 2 in the same row",
            three(),
            P1,
            P2,
            PaneEdge::Right,
            split_node(
                V,
                &[0.1875, 0.1875, 0.625],
                vec![leaf(P2), leaf(P1), leaf(P3)],
            ),
        ),
        (
            "c: 1 below 3 in the same row",
            three(),
            P1,
            P3,
            PaneEdge::Bottom,
            split_node(
                V,
                &[0.375, 0.625],
                vec![
                    leaf(P2),
                    split_node(HZ, &[0.5, 0.5], vec![leaf(P3), leaf(P1)]),
                ],
            ),
        ),
        (
            "d: 1 above 3 in the same row",
            three(),
            P1,
            P3,
            PaneEdge::Top,
            split_node(
                V,
                &[0.375, 0.625],
                vec![
                    leaf(P2),
                    split_node(HZ, &[0.5, 0.5], vec![leaf(P1), leaf(P3)]),
                ],
            ),
        ),
        (
            "e: 3 out of the right column onto the top of 1",
            split_node(
                V,
                &[0.4, 0.6],
                vec![
                    leaf(P1),
                    split_node(HZ, &[0.25, 0.75], vec![leaf(P2), leaf(P3)]),
                ],
            ),
            P3,
            P1,
            PaneEdge::Top,
            split_node(
                V,
                &[0.4, 0.6],
                vec![
                    split_node(HZ, &[0.5, 0.5], vec![leaf(P3), leaf(P1)]),
                    leaf(P2),
                ],
            ),
        ),
        (
            "f: 3 out of a column root onto the right of 2 in its top row",
            split_node(
                HZ,
                &[0.5, 0.5],
                vec![
                    split_node(V, &[0.5, 0.5], vec![leaf(P1), leaf(P2)]),
                    leaf(P3),
                ],
            ),
            P3,
            P2,
            PaneEdge::Right,
            split_node(V, &[0.5, 0.25, 0.25], vec![leaf(P1), leaf(P2), leaf(P3)]),
        ),
        (
            "g: 1 to the right of 2 in a pair at [0.3, 0.7]",
            pair(),
            P1,
            P2,
            PaneEdge::Right,
            split_node(V, &[0.5, 0.5], vec![leaf(P2), leaf(P1)]),
        ),
        (
            "g: 1 below 2 in the same pair",
            pair(),
            P1,
            P2,
            PaneEdge::Bottom,
            split_node(HZ, &[0.5, 0.5], vec![leaf(P2), leaf(P1)]),
        ),
    ];
    for (desc, fixture, pane, target, edge, want) in rows {
        let got = tree_from(&fixture)
            .moved(pane, target, edge)
            .map(|t| t.layout());
        assert!(
            got.as_ref().is_some_and(|g| same_layout(g, &want)),
            "{desc}: moved({pane}, {target}, {edge:?}) of {fixture:?} must give {want:?}, not \
             {got:?}. None means the move was refused; the same panes at other weights mean the \
             target's weight was not halved or the source's neighbours not rescaled; other \
             nesting means the edge's split was put in the wrong place"
        );
    }
}

/// T8: a move is refused, `None`, for a pane or target the tree does not hold, a pane moved
/// onto itself, and a move that leaves every split's orientation and children as they were,
/// whatever it would do to the weights; a move across a column is the control.
#[test]
fn a_move_is_refused_off_the_tree_onto_itself_or_where_nothing_changes() {
    let pair = tree_from(&split_node(V, &[0.3, 0.7], vec![leaf(P1), leaf(P2)]));
    let lone = PaneTree::new(P1);
    let row = tree_from(&split_node(
        V,
        &[0.2, 0.3, 0.5],
        vec![leaf(P1), leaf(P2), leaf(P3)],
    ));
    let column = tree_from(&split_node(
        V,
        &[0.5, 0.5],
        vec![
            leaf(P1),
            split_node(HZ, &[0.5, 0.5], vec![leaf(P2), leaf(P3)]),
        ],
    ));
    let refused: [(&str, &PaneTree, PaneId, PaneId, PaneEdge); 12] = [
        ("1: onto itself", &pair, P1, P1, PaneEdge::Right),
        ("2: a pane off the tree", &pair, ABSENT, P2, PaneEdge::Left),
        (
            "3: a target off the tree",
            &pair,
            P1,
            ABSENT,
            PaneEdge::Left,
        ),
        ("4: a lone pane onto itself", &lone, P1, P1, PaneEdge::Left),
        (
            "4: a lone pane onto a target off the tree",
            &lone,
            P1,
            ABSENT,
            PaneEdge::Right,
        ),
        (
            "5: 1 to the left of 2, its right neighbour, at [0.3, 0.7]; applied it would even \
             the weights to [0.5, 0.5]",
            &pair,
            P1,
            P2,
            PaneEdge::Left,
        ),
        (
            "6: 1 to the left of 2 in the row",
            &row,
            P1,
            P2,
            PaneEdge::Left,
        ),
        (
            "6: 2 to the right of 1 in the row",
            &row,
            P2,
            P1,
            PaneEdge::Right,
        ),
        (
            "6: 2 to the left of 3 in the row",
            &row,
            P2,
            P3,
            PaneEdge::Left,
        ),
        (
            "6: 3 to the right of 2 in the row",
            &row,
            P3,
            P2,
            PaneEdge::Right,
        ),
        (
            "7: 2 above 3, already above it",
            &column,
            P2,
            P3,
            PaneEdge::Top,
        ),
        (
            "7: 3 below 2, already below it",
            &column,
            P3,
            P2,
            PaneEdge::Bottom,
        ),
    ];
    for (desc, tree, pane, target, edge) in refused {
        let got = tree.moved(pane, target, edge).map(|t| t.layout());
        assert!(
            got.is_none(),
            "{desc}: moved({pane}, {target}, {edge:?}) of {:?} must be refused, None, not \
             {got:?}",
            tree.layout()
        );
    }
    let want = split_node(
        V,
        &[0.5, 0.5],
        vec![
            leaf(P1),
            split_node(HZ, &[0.5, 0.5], vec![leaf(P3), leaf(P2)]),
        ],
    );
    let got = column.moved(P2, P3, PaneEdge::Bottom).map(|t| t.layout());
    assert!(
        got.as_ref().is_some_and(|g| same_layout(g, &want)),
        "8: control: moved(2, 3, Bottom) of {:?} must swap the column to {want:?}, not {got:?}. \
         None means a move that changes the column was refused as one that changes nothing",
        column.layout()
    );
}

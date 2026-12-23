//! Headless tests of a pane drag's rules in `wolf-core`, `drop_target` and `may_drag_pane`: each
//! edge's zone and the half it draws, the middle of a pane, the nearest edge, the moves that
//! change nothing and the dragged pane itself, the drawer, a zoom, a lone tree pane, and the edge
//! two tiling panes share.
//!
//! The pane rectangles sit off the origin and are wider than tall, so a zone measured along the
//! wrong axis, or from the origin, misses its probe points. Each probe point is computed from
//! `DROP_ZONE_SHARE`, so the rows hold for any share in `zone_share`'s range.
//!
//! Pure: no Neovim, no display.

use wolf_core::{
    drop_target, may_drag_pane, DropTarget, LayoutNode, PaneEdge, PaneId, PaneLayout, PaneRect,
    SplitOrientation, DROP_ZONE_SHARE,
};

const P1: PaneId = 1;
const P2: PaneId = 2;
const P3: PaneId = 3;

/// The drawer's pane id, apart from every tree pane's.
const DRAWER: PaneId = 9;

/// A pane id no layout here holds.
const ABSENT: PaneId = 5;

/// The row's left pane.
const R1: PaneRect = rect(10.0, 20.0, 100.0, 40.0);
/// The row's middle pane, sharing `R1`'s right edge.
const R2: PaneRect = rect(110.0, 20.0, 100.0, 40.0);
/// The row's right pane.
const R3: PaneRect = rect(210.0, 20.0, 100.0, 40.0);
/// The drawer, below the row and across all of it.
const RD: PaneRect = rect(10.0, 60.0, 300.0, 20.0);

/// The column fixture's top pane, in the right half beside `R1`.
const C2: PaneRect = rect(110.0, 20.0, 100.0, 20.0);
/// The column fixture's bottom pane.
const C3: PaneRect = rect(110.0, 40.0, 100.0, 20.0);

/// How far past a zone's reach the probes just inside and just outside it sit.
const STEP: f64 = 0.5;

const fn rect(x: f64, y: f64, w: f64, h: f64) -> PaneRect {
    PaneRect { x, y, w, h }
}

fn target(pane: PaneId, edge: PaneEdge, rect: PaneRect) -> Option<DropTarget> {
    Some(DropTarget { pane, edge, rect })
}

/// `DROP_ZONE_SHARE`, checked against the range every probe point here is derived for.
fn zone_share() -> f64 {
    let z = DROP_ZONE_SHARE;
    assert!(
        (0.05..=0.45).contains(&z),
        "premise: the probe points are derived for a DROP_ZONE_SHARE in [0.05, 0.45], not {z}: \
         outside it a probe meant for one zone lands in another, or outside its pane"
    );
    z
}

fn leaf(id: PaneId) -> LayoutNode {
    LayoutNode::Leaf(id)
}

fn layout(root: LayoutNode, drawer: Option<PaneId>, zoomed: Option<PaneId>) -> PaneLayout {
    PaneLayout {
        root: Some(root),
        drawer,
        zoomed,
        ..PaneLayout::default()
    }
}

/// `P1`, `P2` and `P3` side by side at thirds.
fn row_root() -> LayoutNode {
    LayoutNode::Split {
        orientation: SplitOrientation::Vertical,
        weights: vec![1.0 / 3.0; 3],
        children: vec![leaf(P1), leaf(P2), leaf(P3)],
    }
}

/// The row, with no drawer and no zoom, and its rectangles.
fn row() -> (PaneLayout, Vec<(PaneId, PaneRect)>) {
    (
        layout(row_root(), None, None),
        vec![(P1, R1), (P2, R2), (P3, R3)],
    )
}

/// The row with the drawer open below it, zoomed on `zoomed`, and its rectangles.
fn row_with_drawer(zoomed: Option<PaneId>) -> (PaneLayout, Vec<(PaneId, PaneRect)>) {
    (
        layout(row_root(), Some(DRAWER), zoomed),
        vec![(P1, R1), (P2, R2), (P3, R3), (DRAWER, RD)],
    )
}

/// `P1` beside `P2` stacked over `P3`, at halves, and its rectangles.
fn column() -> (PaneLayout, Vec<(PaneId, PaneRect)>) {
    let root = LayoutNode::Split {
        orientation: SplitOrientation::Vertical,
        weights: vec![0.5, 0.5],
        children: vec![
            leaf(P1),
            LayoutNode::Split {
                orientation: SplitOrientation::Horizontal,
                weights: vec![0.5, 0.5],
                children: vec![leaf(P2), leaf(P3)],
            },
        ],
    };
    (layout(root, None, None), vec![(P1, R1), (P2, C2), (P3, C3)])
}

/// The midpoints of `r`'s four zones, left, right, top and bottom, each halfway across its zone
/// and halfway along its edge.
fn zone_midpoints(r: PaneRect, z: f64) -> [(f64, f64); 4] {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (across, down) = (r.w * z / 2.0, r.h * z / 2.0);
    [
        (r.x + across, cy),
        (r.x + r.w - across, cy),
        (cx, r.y + down),
        (cx, r.y + r.h - down),
    ]
}

/// DT1: each edge's zone holds the pointer over the edge's full length and reaches the share of
/// the pane's width, for the left and right edges, or height, for the top and bottom, inwards;
/// the target draws the half of the pane on its edge.
#[test]
fn each_edge_zone_targets_its_edge_and_draws_its_half() {
    let z = zone_share();
    let (layout, rects) = row();
    let [left, right, top, bottom] = zone_midpoints(R1, z);
    let rows = [
        (
            "the left zone's midpoint",
            left,
            target(P1, PaneEdge::Left, rect(10.0, 20.0, 50.0, 40.0)),
        ),
        (
            "the right zone's midpoint",
            right,
            target(P1, PaneEdge::Right, rect(60.0, 20.0, 50.0, 40.0)),
        ),
        (
            "the top zone's midpoint",
            top,
            target(P1, PaneEdge::Top, rect(10.0, 20.0, 100.0, 20.0)),
        ),
        (
            "the bottom zone's midpoint",
            bottom,
            target(P1, PaneEdge::Bottom, rect(10.0, 40.0, 100.0, 20.0)),
        ),
        (
            "just inside the left zone's reach",
            (R1.x + R1.w * z - STEP, left.1),
            target(P1, PaneEdge::Left, rect(10.0, 20.0, 50.0, 40.0)),
        ),
        (
            "just outside the left zone's reach",
            (R1.x + R1.w * z + STEP, left.1),
            None,
        ),
        (
            "just inside the top zone's reach",
            (top.0, R1.y + R1.h * z - STEP),
            target(P1, PaneEdge::Top, rect(10.0, 20.0, 100.0, 20.0)),
        ),
        (
            "just outside the top zone's reach",
            (top.0, R1.y + R1.h * z + STEP),
            None,
        ),
    ];
    for (desc, pointer, want) in rows {
        let got = drop_target(&layout, &rects, P3, pointer);
        assert_eq!(
            got, want,
            "dragging 3 over pane 1 at {R1:?}, the pointer at {pointer:?}, {desc} with a share of \
             {z}, must give {want:?}, not {got:?}"
        );
    }
}

/// DT2: the middle of a pane, in no edge's zone, is no target.
#[test]
fn the_middle_of_a_pane_is_no_target() {
    zone_share();
    let (layout, rects) = row();
    let centre = (R1.x + R1.w / 2.0, R1.y + R1.h / 2.0);
    let got = drop_target(&layout, &rects, P3, centre);
    assert_eq!(
        got, None,
        "dragging 3 with the pointer at pane 1's centre {centre:?}, in no zone of {R1:?}, must \
         give no target, not {got:?}"
    );
}

/// DT3: of the edges whose zone holds the pointer, the nearest in the pointer's own units wins,
/// the first of left, right, top and bottom on a tie; an edge whose zone does not hold the
/// pointer never wins, however near it is.
#[test]
fn the_nearest_edge_whose_zone_holds_the_pointer_wins() {
    let z = zone_share();
    let (layout, rects) = row();
    let (across, down) = (R1.w * z, R1.h * z);
    // Rounded to a 64th, so that both offsets below are exact and tie for any share.
    let tie = (0.3 * down * 64.0).round() / 64.0;
    let rows = [
        (
            "inside the left zone and outside the top zone, the top edge nearer",
            (R1.x + 0.8 * across, R1.y + 1.5 * down),
            target(P1, PaneEdge::Left, rect(10.0, 20.0, 50.0, 40.0)),
        ),
        (
            "in the corner of both zones, the top edge nearer in units though not as a share of \
             the pane",
            (R1.x + 0.24 * across, R1.y + 0.5 * down),
            target(P1, PaneEdge::Top, rect(10.0, 20.0, 100.0, 20.0)),
        ),
        (
            "in the corner of both zones, as near the left edge as the top",
            (R1.x + tie, R1.y + tie),
            target(P1, PaneEdge::Left, rect(10.0, 20.0, 50.0, 40.0)),
        ),
    ];
    for (desc, pointer, want) in rows {
        let got = drop_target(&layout, &rects, P3, pointer);
        assert_eq!(
            got, want,
            "dragging 3 over pane 1 at {R1:?}, the pointer at {pointer:?}, {desc}, must give \
             {want:?}, not {got:?}"
        );
    }
}

/// DT4: an edge whose move would leave the tree's splits and leaves as they are is no target,
/// and neither is any edge of the dragged pane; the nearest edge being such an edge leaves no
/// target, and the moves beside each of them that do change the tree are the controls.
#[test]
fn no_target_where_the_move_changes_nothing_or_on_the_dragged_pane() {
    let z = zone_share();
    let (row_layout, row_rects) = row();
    let (column_layout, column_rects) = column();
    let [r1_left, r1_right, ..] = zone_midpoints(R1, z);
    let [r2_left, r2_right, ..] = zone_midpoints(R2, z);
    let [r3_left, _, r3_top, _] = zone_midpoints(R3, z);
    let [_, _, c3_top, c3_bottom] = zone_midpoints(C3, z);
    let rows = [
        (
            "1 over the left edge of 2, its right neighbour",
            (&row_layout, &row_rects),
            P1,
            r2_left,
            None,
        ),
        (
            "1 over the right edge of 2",
            (&row_layout, &row_rects),
            P1,
            r2_right,
            target(P2, PaneEdge::Right, rect(160.0, 20.0, 50.0, 40.0)),
        ),
        (
            "2 over the right edge of 1, its left neighbour",
            (&row_layout, &row_rects),
            P2,
            r1_right,
            None,
        ),
        (
            "2 over the left edge of 3, its right neighbour",
            (&row_layout, &row_rects),
            P2,
            r3_left,
            None,
        ),
        (
            "2 over the top edge of 3",
            (&row_layout, &row_rects),
            P2,
            r3_top,
            target(P3, PaneEdge::Top, rect(210.0, 20.0, 100.0, 20.0)),
        ),
        (
            "2 over the top edge of 3, which it is stacked above",
            (&column_layout, &column_rects),
            P2,
            c3_top,
            None,
        ),
        (
            "2 over the bottom edge of 3, which it is stacked above",
            (&column_layout, &column_rects),
            P2,
            c3_bottom,
            target(P3, PaneEdge::Bottom, rect(110.0, 50.0, 100.0, 10.0)),
        ),
        (
            "1 over its own left edge",
            (&row_layout, &row_rects),
            P1,
            r1_left,
            None,
        ),
    ];
    for (desc, (layout, rects), dragged, pointer, want) in rows {
        let got = drop_target(layout, rects, dragged, pointer);
        assert_eq!(
            got, want,
            "{desc}, the pointer at {pointer:?} over {rects:?} in {:?}, must give {want:?}, not \
             {got:?}",
            layout.root
        );
    }
}

/// DT5: the drawer may not be dragged, and none of its edges is a target.
#[test]
fn the_drawer_is_neither_dragged_nor_a_target() {
    let z = zone_share();
    let (layout, rects) = row_with_drawer(None);
    let [r1_left, ..] = zone_midpoints(R1, z);
    let [_, _, rd_top, _] = zone_midpoints(RD, z);
    let [_, r3_right, ..] = zone_midpoints(R3, z);

    assert!(
        !may_drag_pane(&layout, DRAWER),
        "may_drag_pane must refuse the drawer {DRAWER} of {layout:?}"
    );
    let got = drop_target(&layout, &rects, DRAWER, r1_left);
    assert_eq!(
        got, None,
        "a drag of the drawer {DRAWER} over pane 1's left zone at {r1_left:?} must give no \
         target, not {got:?}"
    );
    let got = drop_target(&layout, &rects, P1, rd_top);
    assert_eq!(
        got, None,
        "a drag of 1 over the drawer's top zone at {rd_top:?}, in {RD:?}, must give no target, \
         not {got:?}"
    );
    let want = target(P3, PaneEdge::Right, rect(260.0, 20.0, 50.0, 40.0));
    let got = drop_target(&layout, &rects, P1, r3_right);
    assert_eq!(
        got, want,
        "control: a drag of 1 over pane 3's right zone at {r3_right:?}, with the drawer open, \
         must give {want:?}, not {got:?}"
    );
}

/// DT6: no drag starts while a pane is zoomed, a tree pane or the drawer, and a drag gives no
/// target then; the same drag unzoomed is the control.
#[test]
fn no_drag_while_a_pane_is_zoomed() {
    let z = zone_share();
    let [_, r3_right, ..] = zone_midpoints(R3, z);
    let (layout, rects) = row_with_drawer(None);
    let got = drop_target(&layout, &rects, P1, r3_right);
    assert!(
        may_drag_pane(&layout, P1) && got.is_some(),
        "premise: unzoomed, 1 must be draggable and give a target over pane 3's right zone at \
         {r3_right:?}; read {} and {got:?}",
        may_drag_pane(&layout, P1)
    );
    for zoomed in [P2, DRAWER] {
        let (layout, rects) = row_with_drawer(Some(zoomed));
        let may = may_drag_pane(&layout, P1);
        let got = drop_target(&layout, &rects, P1, r3_right);
        assert!(
            !may && got.is_none(),
            "with pane {zoomed} zoomed, may_drag_pane(1) must be false and a drag of 1 over pane \
             3's right zone at {r3_right:?} give no target; read {may} and {got:?}"
        );
    }
}

/// DT7: no drag starts while the tree holds one pane, even with the drawer open.
#[test]
fn no_drag_with_one_tree_pane() {
    let z = zone_share();
    let lone = rect(10.0, 20.0, 300.0, 40.0);
    let layout = layout(leaf(P1), Some(DRAWER), None);
    let rects = [(P1, lone), (DRAWER, RD)];
    let [lone_left, ..] = zone_midpoints(lone, z);
    let [_, _, rd_top, _] = zone_midpoints(RD, z);

    assert!(
        !may_drag_pane(&layout, P1),
        "may_drag_pane must refuse 1, the tree's only pane, in {layout:?}"
    );
    for (desc, pointer) in [
        ("its own left zone", lone_left),
        ("the drawer's top zone", rd_top),
    ] {
        let got = drop_target(&layout, &rects, P1, pointer);
        assert_eq!(
            got, None,
            "a drag of 1, the tree's only pane, over {desc} at {pointer:?} must give no target, \
             not {got:?}"
        );
    }
}

/// DT8: every tree pane may be dragged when nothing is zoomed, and a pane not in the layout may
/// not; a point on the edge two tiling panes share is the right-hand pane's, and a point in no
/// rectangle is no target.
#[test]
fn a_tree_pane_may_be_dragged_and_tiles_hold_each_point_once() {
    zone_share();
    let (layout, rects) = row();
    let may: Vec<(PaneId, bool)> = [P1, P2, P3, ABSENT]
        .into_iter()
        .map(|p| (p, may_drag_pane(&layout, p)))
        .collect();
    assert_eq!(
        may,
        vec![(P1, true), (P2, true), (P3, true), (ABSENT, false)],
        "may_drag_pane must allow each tree pane of the unzoomed row and refuse {ABSENT}, which \
         it does not hold"
    );

    let shared = (R2.x, R2.y + R2.h / 2.0);
    let want = target(P2, PaneEdge::Left, rect(110.0, 20.0, 50.0, 40.0));
    let got = drop_target(&layout, &rects, P3, shared);
    assert_eq!(
        got, want,
        "dragging 3 with the pointer at {shared:?}, on the edge {R1:?} and {R2:?} share, must \
         give 2's left edge {want:?}, not {got:?}. 1's right edge means a rectangle holds its \
         own right edge"
    );
    let outside = (R3.x + R3.w + 90.0, R3.y + R3.h / 2.0);
    let got = drop_target(&layout, &rects, P3, outside);
    assert_eq!(
        got, None,
        "dragging 3 with the pointer at {outside:?}, in no rectangle of {rects:?}, must give no \
         target, not {got:?}"
    );
}

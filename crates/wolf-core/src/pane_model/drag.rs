//! A pane drag: whether a pane may be dragged, and the drop target under the pointer, which a
//! front-end draws and drops on, as `specs/pane-model.md#moving-a-pane` says.

use crate::pane_model::tree::HALF;
use crate::pane_model::{PaneEdge, PaneId, PaneLayout, PaneRect, PaneTree};

/// How far each edge's drop zone reaches into its pane, as a share of the pane's width for the
/// left and right edges and of its height for the top and bottom.
pub const DROP_ZONE_SHARE: f64 = 0.25;

/// Where a drag would drop its pane, from [`drop_target`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropTarget {
    /// The pane the drop splits.
    pub pane: PaneId,
    /// The edge of `pane` the dragged pane goes to.
    pub edge: PaneEdge,
    /// The half of `pane`'s rectangle on `edge`, which the dropped pane takes: what a front-end
    /// draws.
    pub rect: PaneRect,
}

/// Whether a drag of `pane` may start in `layout`: `pane` is a leaf of a tree of two or more,
/// never the drawer, and no pane is zoomed.
#[must_use]
pub fn may_drag_pane(layout: &PaneLayout, pane: PaneId) -> bool {
    let leaves = layout.leaves();
    layout.zoomed.is_none() && leaves.len() > 1 && leaves.contains(&pane)
}

/// The drop target of a drag of `dragged` with the pointer at `pointer`, `(x, y)`, over `rects`,
/// each pane's rectangle in the pointer's coordinate space; `None` for no target.
///
/// The target is an edge of the pane whose rectangle holds the pointer, the first in `rects`
/// that does. Each edge's zone spans the edge and reaches [`DROP_ZONE_SHARE`] of the pane's width
/// or height inwards; of the edges whose zone holds the pointer the nearest wins, the first of
/// left, right, top and bottom on a tie. There is none while [`may_drag_pane`] refuses
/// `dragged`, nor where [`PaneTree::moved`] refuses the move, as onto `dragged` itself, onto the
/// drawer or where the tree would stay as it is.
#[must_use]
pub fn drop_target(
    layout: &PaneLayout,
    rects: &[(PaneId, PaneRect)],
    dragged: PaneId,
    pointer: (f64, f64),
) -> Option<DropTarget> {
    if !may_drag_pane(layout, dragged) {
        return None;
    }
    let tree = PaneTree::from_layout(layout.root.as_ref()?)?;
    let (x, y) = pointer;
    let (pane, rect) = rects.iter().copied().find(|(_, r)| holds(*r, x, y))?;
    let edge = nearest_edge(rect, x, y)?;
    tree.moved(dragged, pane, edge)?;
    Some(DropTarget {
        pane,
        edge,
        rect: half_on(rect, edge),
    })
}

/// Whether `rect` holds `(x, y)`: its left and top edges do and its right and bottom do not, so
/// panes that tile hold each point once.
fn holds(rect: PaneRect, x: f64, y: f64) -> bool {
    x >= rect.x && x < rect.x + rect.w && y >= rect.y && y < rect.y + rect.h
}

/// The nearest edge of `rect` whose drop zone holds `(x, y)`, the first of left, right, top and
/// bottom on a tie; `None` in the middle.
fn nearest_edge(rect: PaneRect, x: f64, y: f64) -> Option<PaneEdge> {
    let across = rect.w * DROP_ZONE_SHARE;
    let down = rect.h * DROP_ZONE_SHARE;
    [
        (PaneEdge::Left, x - rect.x, across),
        (PaneEdge::Right, rect.x + rect.w - x, across),
        (PaneEdge::Top, y - rect.y, down),
        (PaneEdge::Bottom, rect.y + rect.h - y, down),
    ]
    .into_iter()
    .filter(|(_, distance, reach)| distance <= reach)
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .map(|(edge, _, _)| edge)
}

/// The half of `rect` on `edge`.
fn half_on(rect: PaneRect, edge: PaneEdge) -> PaneRect {
    let (w, h) = (rect.w * HALF, rect.h * HALF);
    match edge {
        PaneEdge::Left => PaneRect { w, ..rect },
        PaneEdge::Right => PaneRect {
            x: rect.x + w,
            w,
            ..rect
        },
        PaneEdge::Top => PaneRect { h, ..rect },
        PaneEdge::Bottom => PaneRect {
            y: rect.y + h,
            h,
            ..rect
        },
    }
}

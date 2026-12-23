//! The pane tree: an n-ary tree of editor panes in Neovim's frame model, its weights, and the
//! geometry the focus and other-pane rules resolve over.
//!
//! A [`Frame`] is a leaf or a split of two or more children along a [`SplitOrientation`], with a
//! parallel `weights` vector. [`PaneTree::split`], [`PaneTree::remove`] and [`PaneTree::moved`]
//! keep the invariants: a split has at least two children, one weight each, summing to 1, and no
//! split sits directly under a split of the same orientation. [`PaneTree::from_layout`] validates
//! the first two and copies the rest as given, so a restore's depth-first leaf order is the saved
//! one.

use crate::layout::{FocusDir, SplitOrientation};
use crate::pane_model::{LayoutNode, PaneId, MIN_PANE_COLS, MIN_PANE_ROWS};

/// The weight each child of a fresh two-child split starts at, the share of its target's slot
/// each side of a move takes, and the fraction a pair too small for two smallest panes gets.
pub(super) const HALF: f64 = 0.5;

/// The arithmetic floor on a pair fraction, on either side, so no weight reaches zero.
const MIN_PAIR_FRACTION: f64 = 1e-6;

/// Tolerance for the edge and overlap comparisons in [`PaneTree::neighbor`]; it makes the
/// cross-axis overlap strictly positive, so a shared edge does not count.
const NEIGHBOR_EPS: f64 = 1e-9;

/// The fewest children a split may have.
const MIN_SPLIT_CHILDREN: usize = 2;

/// An axis-aligned rectangle within the bounds a tree is laid out in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneRect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

/// An edge of a pane, which a move puts another pane beside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PaneEdge {
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
}

impl PaneEdge {
    /// The orientation of the split that puts a pane beside this edge, and whether that pane
    /// comes first in it.
    fn split_beside(self) -> (SplitOrientation, bool) {
        match self {
            Self::Left => (SplitOrientation::Vertical, true),
            Self::Right => (SplitOrientation::Vertical, false),
            Self::Top => (SplitOrientation::Horizontal, true),
            Self::Bottom => (SplitOrientation::Horizontal, false),
        }
    }
}

/// One node of the tree.
#[derive(Clone, Debug, PartialEq)]
enum Frame {
    Leaf(PaneId),
    Split {
        orientation: SplitOrientation,
        children: Vec<Frame>,
        weights: Vec<f64>,
    },
}

/// An n-ary tree of editor panes, never empty.
///
/// A `Vertical` split places its children side by side and divides width; a `Horizontal` one
/// stacks them and divides height. Leaves enumerate depth-first, child 0 first.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneTree {
    root: Frame,
}

impl PaneTree {
    /// A tree of the one leaf `root`.
    #[must_use]
    pub fn new(root: PaneId) -> Self {
        Self {
            root: Frame::Leaf(root),
        }
    }

    /// Splits the leaf `target` with `new_pane` along `orientation`.
    ///
    /// When the frame holding `target` has the same orientation, `new_pane` joins it as a sibling
    /// right after `target` and the row or column re-equalizes. Otherwise `target` is replaced by
    /// a two-child split `[target, new_pane]` at half each. Nothing happens for an unknown target.
    pub fn split(&mut self, target: PaneId, new_pane: PaneId, orientation: SplitOrientation) {
        if let Frame::Leaf(id) = self.root {
            if id == target {
                self.root = Frame::Split {
                    orientation,
                    children: vec![Frame::Leaf(target), Frame::Leaf(new_pane)],
                    weights: vec![HALF, HALF],
                };
            }
            return;
        }
        split_in(&mut self.root, target, new_pane, orientation);
    }

    /// Splits the whole tree vertically with `new_pane` on the left, the whole-tab split of
    /// `specs/cli-and-file-open.md` §5.2: a `Vertical` root gains `new_pane` as its first child
    /// and re-equalizes, and any other root becomes `Vertical[new_pane, root]` at half each.
    pub fn split_root_left(&mut self, new_pane: PaneId) {
        if let Frame::Split {
            orientation: SplitOrientation::Vertical,
            children,
            weights,
        } = &mut self.root
        {
            children.insert(0, Frame::Leaf(new_pane));
            weights.insert(0, 0.0);
            equalize(weights);
            return;
        }
        let root = std::mem::replace(&mut self.root, Frame::Leaf(new_pane));
        self.root = Frame::Split {
            orientation: SplitOrientation::Vertical,
            children: vec![Frame::Leaf(new_pane), root],
            weights: vec![HALF, HALF],
        };
    }

    /// Removes the leaf `pane`, then flattens a split into a same-orientation parent, collapses a
    /// one-child split into its slot, and scales every split's surviving weights back to a sum of
    /// 1, so the survivors keep their proportions. Removing the last pane does nothing.
    pub fn remove(&mut self, pane: PaneId) {
        if self.leaves().len() <= 1 {
            return;
        }
        if remove_in(&mut self.root, pane) {
            normalize(&mut self.root);
        }
    }

    /// The tree with the leaf `pane` moved to `edge` of the leaf `target`: `pane` leaves as
    /// [`remove`](Self::remove) takes it, then the two share `target`'s slot at half each. In a
    /// split holding `target` that is `Vertical` for a left or right edge, or `Horizontal` for a
    /// top or bottom one, `pane` becomes its sibling; otherwise the two nest as a new pair.
    ///
    /// `None` when either is no leaf, they are one pane, or the move leaves every split's
    /// orientation and children as they were, whatever it does to the weights.
    #[must_use]
    pub fn moved(&self, pane: PaneId, target: PaneId, edge: PaneEdge) -> Option<Self> {
        if pane == target || !self.contains(pane) || !self.contains(target) {
            return None;
        }
        let mut tree = self.clone();
        tree.remove(pane);
        split_on_edge(&mut tree.root, target, pane, edge);
        (!same_arrangement(&tree.root, &self.root)).then_some(tree)
    }

    /// Every leaf, depth-first.
    #[must_use]
    pub fn leaves(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        collect_leaves(&self.root, &mut out);
        out
    }

    /// Whether `pane` is a leaf of the tree.
    #[must_use]
    pub fn contains(&self, pane: PaneId) -> bool {
        self.leaves().contains(&pane)
    }

    /// Each leaf's rectangle within `(0, 0, width, height)`, depth-first. The rectangles tile
    /// the bounds.
    #[must_use]
    pub fn pane_rects(&self, width: f64, height: f64) -> Vec<(PaneId, PaneRect)> {
        let mut out = Vec::new();
        let bounds = PaneRect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        };
        collect_rects(&self.root, bounds, &mut out);
        out
    }

    /// The nearest pane in `dir` from `from` whose rectangle overlaps `from`'s on the cross axis
    /// with positive extent, or `None` at an edge or for an unknown pane.
    #[must_use]
    pub fn neighbor(&self, from: PaneId, dir: FocusDir, width: f64, height: f64) -> Option<PaneId> {
        let rects = self.pane_rects(width, height);
        let from_rect = rects.iter().find(|(id, _)| *id == from).map(|(_, r)| *r)?;
        let mut best: Option<(PaneId, f64)> = None;
        for (id, r) in &rects {
            if *id == from {
                continue;
            }
            let Some(distance) = directional_distance(from_rect, *r, dir) else {
                continue;
            };
            if best.is_none_or(|(_, d)| distance < d) {
                best = Some((*id, distance));
            }
        }
        best.map(|(id, _)| id)
    }

    /// The tree as a [`LayoutNode`].
    #[must_use]
    pub fn layout(&self) -> LayoutNode {
        frame_layout(&self.root)
    }

    /// The tree `layout` describes, copied verbatim: no flatten, no collapse and no re-equalize.
    ///
    /// `None` when a split has fewer than two children, a weight count other than its child
    /// count, a weight that is not finite or is negative, or weights summing to zero or less.
    #[must_use]
    pub fn from_layout(layout: &LayoutNode) -> Option<Self> {
        Some(Self {
            root: frame_from_layout(layout)?,
        })
    }

    /// The fraction child `boundary` holds of the pair it forms with child `boundary + 1` of the
    /// split at `path`, the child indices from the root. `None` when there is no such pair.
    #[must_use]
    pub fn pair_fraction(&self, path: &[usize], boundary: usize) -> Option<f64> {
        let Frame::Split { weights, .. } = frame_at(&self.root, path)? else {
            return None;
        };
        if boundary + 1 >= weights.len() {
            return None;
        }
        let pair = weights[boundary] + weights[boundary + 1];
        Some(if pair > 0.0 {
            weights[boundary] / pair
        } else {
            HALF
        })
    }

    /// Moves the divider between children `boundary` and `boundary + 1` of the split at `path`:
    /// child `boundary` takes `fraction` of the pair's combined weight, clamped off 0 and 1 by an
    /// arithmetic floor, and every other weight stays. Answers whether it applied: `false`, with
    /// nothing changed, for a fraction that is not finite or a pair that does not exist.
    pub fn set_pair_fraction(&mut self, path: &[usize], boundary: usize, fraction: f64) -> bool {
        if !fraction.is_finite() {
            return false;
        }
        let Some(Frame::Split { weights, .. }) = frame_at_mut(&mut self.root, path) else {
            return false;
        };
        if boundary + 1 >= weights.len() {
            return false;
        }
        let clamped = fraction.clamp(MIN_PAIR_FRACTION, 1.0 - MIN_PAIR_FRACTION);
        let pair = weights[boundary] + weights[boundary + 1];
        weights[boundary] = clamped * pair;
        weights[boundary + 1] = (1.0 - clamped) * pair;
        true
    }

    /// [`set_pair_fraction`](Self::set_pair_fraction) with each side of the pair kept at least
    /// [`MIN_PANE_COLS`] columns, or [`MIN_PANE_ROWS`] rows, of the pane area `area`, `(cols,
    /// rows)`.
    ///
    /// The pair's span in cells is the split's extent along its axis in the unit square, times
    /// the pair's share of the split, times the area on that axis. A pair too small for both
    /// sides gets the midpoint, and an area of `0` on that axis applies the floor alone.
    pub fn resize(
        &mut self,
        path: &[usize],
        boundary: usize,
        fraction: f64,
        area: (u16, u16),
    ) -> bool {
        if !fraction.is_finite() {
            return false;
        }
        let Some((orientation, extent)) = split_extent(&self.root, path) else {
            return false;
        };
        let Some(Frame::Split { weights, .. }) = frame_at(&self.root, path) else {
            return false;
        };
        if boundary + 1 >= weights.len() {
            return false;
        }
        let total: f64 = weights.iter().sum();
        let share = if total > 0.0 {
            (weights[boundary] + weights[boundary + 1]) / total
        } else {
            0.0
        };
        let (cells, min) = match orientation {
            SplitOrientation::Vertical => (area.0, MIN_PANE_COLS),
            SplitOrientation::Horizontal => (area.1, MIN_PANE_ROWS),
        };
        let span = extent * share * f64::from(cells);
        let clamped = clamp_to_smallest(fraction, span, min);
        self.set_pair_fraction(path, boundary, clamped)
    }
}

/// `fraction` of a pair `span` cells long, with each side kept at least `min` cells: the
/// midpoint when the pair cannot hold both, and `fraction` itself when `span` is not positive.
pub(crate) fn clamp_to_smallest(fraction: f64, span: f64, min: u16) -> f64 {
    if span <= 0.0 {
        return fraction;
    }
    let lower = f64::from(min) / span;
    let upper = 1.0 - lower;
    if lower > upper {
        return HALF;
    }
    fraction.clamp(lower, upper)
}

/// The orientation of the split at `path` and its extent along that axis in the unit square.
fn split_extent(root: &Frame, path: &[usize]) -> Option<(SplitOrientation, f64)> {
    let mut node = root;
    let mut rect = PaneRect {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };
    for &index in path {
        let Frame::Split {
            orientation,
            children,
            weights,
        } = node
        else {
            return None;
        };
        rect = child_rect(*orientation, weights, index, rect);
        node = children.get(index)?;
    }
    let Frame::Split { orientation, .. } = node else {
        return None;
    };
    let extent = match orientation {
        SplitOrientation::Vertical => rect.w,
        SplitOrientation::Horizontal => rect.h,
    };
    Some((*orientation, extent))
}

/// The rectangle of child `index` of a split along `orientation` with `weights`, inside `rect`.
fn child_rect(
    orientation: SplitOrientation,
    weights: &[f64],
    index: usize,
    rect: PaneRect,
) -> PaneRect {
    let total: f64 = weights.iter().sum();
    let frac = |w: f64| if total > 0.0 { w / total } else { 0.0 };
    let before: f64 = weights.iter().take(index).map(|w| frac(*w)).sum();
    let own = weights.get(index).map_or(0.0, |w| frac(*w));
    match orientation {
        SplitOrientation::Vertical => PaneRect {
            x: rect.x + rect.w * before,
            w: rect.w * own,
            ..rect
        },
        SplitOrientation::Horizontal => PaneRect {
            y: rect.y + rect.h * before,
            h: rect.h * own,
            ..rect
        },
    }
}

/// The node `path` reaches from `frame`, or `None` past a leaf or a missing child.
fn frame_at<'a>(frame: &'a Frame, path: &[usize]) -> Option<&'a Frame> {
    let mut node = frame;
    for index in path {
        let Frame::Split { children, .. } = node else {
            return None;
        };
        node = children.get(*index)?;
    }
    Some(node)
}

/// The mutable twin of [`frame_at`].
fn frame_at_mut<'a>(frame: &'a mut Frame, path: &[usize]) -> Option<&'a mut Frame> {
    let mut node = frame;
    for index in path {
        let Frame::Split { children, .. } = node else {
            return None;
        };
        node = children.get_mut(*index)?;
    }
    Some(node)
}

/// Validates and mirrors `layout`, as [`PaneTree::from_layout`] says.
fn frame_from_layout(layout: &LayoutNode) -> Option<Frame> {
    match layout {
        LayoutNode::Leaf(id) => Some(Frame::Leaf(*id)),
        LayoutNode::Split {
            orientation,
            weights,
            children,
        } => {
            if children.len() < MIN_SPLIT_CHILDREN || weights.len() != children.len() {
                return None;
            }
            if weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
                return None;
            }
            let total: f64 = weights.iter().sum();
            if total <= 0.0 {
                return None;
            }
            let children: Option<Vec<Frame>> = children.iter().map(frame_from_layout).collect();
            Some(Frame::Split {
                orientation: *orientation,
                children: children?,
                weights: weights.clone(),
            })
        }
    }
}

/// Mirrors `frame` into a [`LayoutNode`].
fn frame_layout(frame: &Frame) -> LayoutNode {
    match frame {
        Frame::Leaf(id) => LayoutNode::Leaf(*id),
        Frame::Split {
            orientation,
            children,
            weights,
        } => LayoutNode::Split {
            orientation: *orientation,
            weights: weights.clone(),
            children: children.iter().map(frame_layout).collect(),
        },
    }
}

/// Sets each of `weights` to `1 / n`.
fn equalize(weights: &mut [f64]) {
    let n = weights.len();
    if n == 0 {
        return;
    }
    let each = 1.0 / n as f64;
    for w in weights.iter_mut() {
        *w = each;
    }
}

/// Splits the leaf `target` somewhere under the split `frame`, as [`PaneTree::split`] says.
/// Answers whether it found `target`.
fn split_in(
    frame: &mut Frame,
    target: PaneId,
    new_pane: PaneId,
    orientation: SplitOrientation,
) -> bool {
    let Frame::Split {
        orientation: own,
        children,
        weights,
    } = frame
    else {
        return false;
    };
    if let Some(i) = children
        .iter()
        .position(|c| matches!(c, Frame::Leaf(id) if *id == target))
    {
        if *own == orientation {
            children.insert(i + 1, Frame::Leaf(new_pane));
            weights.insert(i + 1, 0.0);
            equalize(weights);
        } else {
            children[i] = Frame::Split {
                orientation,
                children: vec![Frame::Leaf(target), Frame::Leaf(new_pane)],
                weights: vec![HALF, HALF],
            };
        }
        return true;
    }
    children
        .iter_mut()
        .any(|child| split_in(child, target, new_pane, orientation))
}

/// Removes the leaf `pane` and its weight from the split that holds it. Answers whether it found
/// `pane`; the caller normalizes.
fn remove_in(frame: &mut Frame, pane: PaneId) -> bool {
    let Frame::Split {
        children, weights, ..
    } = frame
    else {
        return false;
    };
    if let Some(i) = children
        .iter()
        .position(|c| matches!(c, Frame::Leaf(id) if *id == pane))
    {
        children.remove(i);
        weights.remove(i);
        return true;
    }
    children.iter_mut().any(|child| remove_in(child, pane))
}

/// Bottom-up after a remove: flattens a same-orientation child into its parent with its weights
/// scaled by its slot's, collapses a one-child split into its child, and scales the rest to a
/// sum of 1.
fn normalize(frame: &mut Frame) {
    let Frame::Split {
        orientation,
        children,
        weights,
    } = frame
    else {
        return;
    };
    for child in children.iter_mut() {
        normalize(child);
    }
    let mut new_children = Vec::with_capacity(children.len());
    let mut new_weights = Vec::with_capacity(weights.len());
    for (child, w) in children.drain(..).zip(weights.drain(..)) {
        match child {
            Frame::Split {
                orientation: child_orientation,
                children: grandchildren,
                weights: grand_weights,
            } if child_orientation == *orientation => {
                let grand_total: f64 = grand_weights.iter().sum();
                for (gc, gw) in grandchildren.into_iter().zip(grand_weights) {
                    new_children.push(gc);
                    let share = if grand_total > 0.0 {
                        gw / grand_total
                    } else {
                        0.0
                    };
                    new_weights.push(share * w);
                }
            }
            other => {
                new_children.push(other);
                new_weights.push(w);
            }
        }
    }
    *children = new_children;
    *weights = new_weights;
    if children.len() == 1 {
        if let Some(only) = children.pop() {
            *frame = only;
        }
        return;
    }
    let total: f64 = weights.iter().sum();
    if total > 0.0 {
        for w in weights.iter_mut() {
            *w /= total;
        }
    } else {
        equalize(weights);
    }
}

/// Splits the leaf `target` under `frame` with `new_pane` on `edge`, the two at half of
/// `target`'s slot, as [`PaneTree::moved`] says. Answers whether it found `target`.
fn split_on_edge(frame: &mut Frame, target: PaneId, new_pane: PaneId, edge: PaneEdge) -> bool {
    let (orientation, first) = edge.split_beside();
    let pair = || Frame::Split {
        orientation,
        children: if first {
            vec![Frame::Leaf(new_pane), Frame::Leaf(target)]
        } else {
            vec![Frame::Leaf(target), Frame::Leaf(new_pane)]
        },
        weights: vec![HALF, HALF],
    };
    let Frame::Split {
        orientation: own,
        children,
        weights,
    } = frame
    else {
        let found = matches!(frame, Frame::Leaf(id) if *id == target);
        if found {
            *frame = pair();
        }
        return found;
    };
    let Some(i) = children
        .iter()
        .position(|c| matches!(c, Frame::Leaf(id) if *id == target))
    else {
        return children
            .iter_mut()
            .any(|child| split_on_edge(child, target, new_pane, edge));
    };
    if *own == orientation {
        let half = weights[i] * HALF;
        weights[i] = half;
        let at = if first { i } else { i + 1 };
        children.insert(at, Frame::Leaf(new_pane));
        weights.insert(at, half);
    } else {
        children[i] = pair();
    }
    true
}

/// Whether `a` and `b` hold the same splits along the same orientations and the same leaves in
/// the same order, whatever their weights.
fn same_arrangement(a: &Frame, b: &Frame) -> bool {
    match (a, b) {
        (Frame::Leaf(x), Frame::Leaf(y)) => x == y,
        (
            Frame::Split {
                orientation: oa,
                children: ca,
                ..
            },
            Frame::Split {
                orientation: ob,
                children: cb,
                ..
            },
        ) => {
            oa == ob
                && ca.len() == cb.len()
                && ca.iter().zip(cb).all(|(x, y)| same_arrangement(x, y))
        }
        _ => false,
    }
}

/// Appends every leaf under `frame`, depth-first.
fn collect_leaves(frame: &Frame, out: &mut Vec<PaneId>) {
    match frame {
        Frame::Leaf(id) => out.push(*id),
        Frame::Split { children, .. } => {
            for child in children {
                collect_leaves(child, out);
            }
        }
    }
}

/// Appends each leaf under `frame`, which occupies `rect`, with its rectangle, depth-first.
fn collect_rects(frame: &Frame, rect: PaneRect, out: &mut Vec<(PaneId, PaneRect)>) {
    match frame {
        Frame::Leaf(id) => out.push((*id, rect)),
        Frame::Split {
            orientation,
            children,
            weights,
        } => {
            for (index, child) in children.iter().enumerate() {
                collect_rects(child, child_rect(*orientation, weights, index, rect), out);
            }
        }
    }
}

/// The gap from `from` to `cand` in `dir` when `cand` lies that way and overlaps `from` on the
/// cross axis, else `None`.
fn directional_distance(from: PaneRect, cand: PaneRect, dir: FocusDir) -> Option<f64> {
    match dir {
        FocusDir::Left => (cand.x + cand.w <= from.x + NEIGHBOR_EPS && y_overlap(from, cand))
            .then_some(from.x - (cand.x + cand.w)),
        FocusDir::Right => (cand.x + NEIGHBOR_EPS >= from.x + from.w && y_overlap(from, cand))
            .then_some(cand.x - (from.x + from.w)),
        FocusDir::Up => (cand.y + cand.h <= from.y + NEIGHBOR_EPS && x_overlap(from, cand))
            .then_some(from.y - (cand.y + cand.h)),
        FocusDir::Down => (cand.y + NEIGHBOR_EPS >= from.y + from.h && x_overlap(from, cand))
            .then_some(cand.y - (from.y + from.h)),
    }
}

/// Whether `a` and `b` overlap with positive extent on the Y axis.
fn y_overlap(a: PaneRect, b: PaneRect) -> bool {
    a.y.max(b.y) < (a.y + a.h).min(b.y + b.h) - NEIGHBOR_EPS
}

/// Whether `a` and `b` overlap with positive extent on the X axis.
fn x_overlap(a: PaneRect, b: PaneRect) -> bool {
    a.x.max(b.x) < (a.x + a.w).min(b.x + b.w) - NEIGHBOR_EPS
}

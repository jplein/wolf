//! How `pane_view/divider.rs` renders core's published pane tree as GTK widgets: where each
//! `gtk::Paned` of a split sits, the pair fraction a drag of one asks core for, whether a new
//! layout needs the widgets rebuilt, and which pane a zoom shows alone.
//!
//! The tree is core's, by `specs/pane-model.md`: [`wolf_core::PaneLayout`] publishes it and
//! `WolfCore::pane_op` changes it. A split of `n` children renders as a right-leaning chain of
//! `n - 1` binary paneds, the paned after child `b` holding child `b` against every later child
//! together, so its position is child `b`'s share of the suffix `[b..]`, while core's resize
//! moves the adjacent pair `(b, b + 1)` alone (`notes/wolf-gnome/pane-weights-and-dividers.md`).
//!
//! GTK-free, so every rule here is tested with no display.

use wolf_core::LayoutNode;

/// Names a pane: core's id, which a pane keeps until it closes.
pub use wolf_core::PaneId;

/// The share [`split_head_fraction`] answers for a slice with no usable total: half, an even
/// split.
const DEFAULT_RATIO: f64 = 0.5;

/// Where the paned `(path, boundary)` sits, as a fraction of its span: child `boundary`'s share
/// of `children[boundary..]` in the split at `path`, the child indices from the root.
///
/// `None` when there is no such paned: `path` reaches a leaf or runs off the end of a split's
/// children, or `boundary` names the last child.
#[must_use]
pub fn divider_fraction(root: &LayoutNode, path: &[usize], boundary: usize) -> Option<f64> {
    let weights = split_weights(root, path)?;
    if boundary + 1 >= weights.len() {
        return None;
    }
    Some(split_head_fraction(&weights[boundary..]))
}

/// The pair fraction `PaneOp::Resize` takes for a drag that left the paned `(path, boundary)` at
/// `head`, its child's share of the suffix: the share child `boundary` then holds of the pair it
/// forms with child `boundary + 1`, every other weight kept.
///
/// `None` when there is no such paned, when `head` is not finite, or when the pair weighs
/// nothing. The answer is not clamped: core keeps each side of the pair at its smallest pane.
#[must_use]
pub fn pair_fraction(root: &LayoutNode, path: &[usize], boundary: usize, head: f64) -> Option<f64> {
    let weights = split_weights(root, path)?;
    if boundary + 1 >= weights.len() || !head.is_finite() {
        return None;
    }
    let suffix: f64 = weights[boundary..].iter().sum();
    let pair = weights[boundary] + weights[boundary + 1];
    (pair > 0.0).then_some(head * suffix / pair)
}

/// `weights[0]`'s share of the slice's total: the fraction a paned sits at within the run of
/// children it spans. [`DEFAULT_RATIO`] for a slice with no usable total: empty, not finite, or
/// summing to `<= 0`.
#[must_use]
pub fn split_head_fraction(weights: &[f64]) -> f64 {
    let Some(head) = weights.first() else {
        return DEFAULT_RATIO;
    };
    let total: f64 = weights.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return DEFAULT_RATIO;
    }
    head / total
}

/// Whether `a` and `b` have the same splits, orientations and leaves, whatever their weights.
///
/// A layout that differs from the last one in its weights alone keeps its widgets: a rebuild
/// destroys every paned, the one a drag is moving included.
#[must_use]
pub fn same_shape(a: &LayoutNode, b: &LayoutNode) -> bool {
    match (a, b) {
        (LayoutNode::Leaf(x), LayoutNode::Leaf(y)) => x == y,
        (
            LayoutNode::Split {
                orientation: a_orientation,
                children: a_children,
                ..
            },
            LayoutNode::Split {
                orientation: b_orientation,
                children: b_children,
                ..
            },
        ) => {
            a_orientation == b_orientation
                && a_children.len() == b_children.len()
                && a_children
                    .iter()
                    .zip(b_children)
                    .all(|(x, y)| same_shape(x, y))
        }
        _ => false,
    }
}

/// The pane the pane area shows alone, or `None` to show the whole layout.
///
/// `bound` is every pane with widgets. A zoomed id not among them shows the whole layout, so a
/// zoom the widgets have not caught up with never blanks the pane area.
#[must_use]
pub fn shown_alone(zoomed: Option<PaneId>, bound: &[PaneId]) -> Option<PaneId> {
    zoomed.filter(|z| bound.contains(z))
}

/// The weights of the split at `path`, the child indices from `root`; `None` when a step lands
/// on a leaf or indexes past a split's children, or `path` ends on a leaf.
fn split_weights<'a>(root: &'a LayoutNode, path: &[usize]) -> Option<&'a [f64]> {
    let mut node = root;
    for &index in path {
        let LayoutNode::Split { children, .. } = node else {
            return None;
        };
        node = children.get(index)?;
    }
    match node {
        LayoutNode::Split { weights, .. } => Some(weights),
        LayoutNode::Leaf(_) => None,
    }
}

//! Table-driven tests for `wolf_gnome::layout`, the arithmetic that renders core's published
//! pane tree as chains of `gtk::Paned`: where each paned sits, the pair fraction a drag of one
//! asks core for, whether a new layout keeps the widgets, and which pane a zoom shows alone.
//!
//! A split of `n` children renders as a right-leaning chain of `n - 1` paneds, the paned after
//! child `b` holding child `b` against every later child together, while core's resize moves the
//! adjacent pair `(b, b + 1)` alone (`notes/wolf-gnome/pane-weights-and-dividers.md`). So the
//! fixtures are splits of three, where a paned's suffix and its pair differ.
//!
//! Pure: no display, no Neovim and no compositor. Pane ids equal no index or boundary asserted
//! on, and every expected value is written out by hand. Whether the paneds take these positions
//! and send these fractions is `smoke_headless/pointer.rs`'s question.

use wolf_core::{LayoutNode, SplitOrientation};
use wolf_gnome::layout::{divider_fraction, pair_fraction, same_shape, shown_alone};
use wolf_gnome::layout::{split_head_fraction, PaneId};

/// How far two fractions may differ and still be the same position.
const EPS: f64 = 1e-9;

/// A leaf.
fn leaf(id: PaneId) -> LayoutNode {
    LayoutNode::Leaf(id)
}

/// A split along `orientation` with `weights`, one per child.
fn split(orientation: SplitOrientation, weights: &[f64], children: Vec<LayoutNode>) -> LayoutNode {
    LayoutNode::Split {
        orientation,
        weights: weights.to_vec(),
        children,
    }
}

/// `THIRDS`: `vertical[11, 12, 13]` at a third each.
fn thirds() -> LayoutNode {
    split(
        SplitOrientation::Vertical,
        &[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
        vec![leaf(11), leaf(12), leaf(13)],
    )
}

/// `NESTED`: `horizontal[11, vertical[12, 13, 14]]`, the outer split at halves and the inner at
/// a quarter, a quarter and a half, with the inner weights given.
fn nested_with(outer: &[f64], inner: &[f64]) -> LayoutNode {
    split(
        SplitOrientation::Horizontal,
        outer,
        vec![
            leaf(11),
            split(
                SplitOrientation::Vertical,
                inner,
                vec![leaf(12), leaf(13), leaf(14)],
            ),
        ],
    )
}

/// `NESTED` at its own weights.
fn nested() -> LayoutNode {
    nested_with(&[0.5, 0.5], &[0.25, 0.25, 0.5])
}

/// Whether two answers are the same position: both `None`, or both finite within [`EPS`].
fn near(got: Option<f64>, want: Option<f64>) -> bool {
    match (got, want) {
        (Some(g), Some(w)) => (g - w).abs() < EPS,
        (None, None) => true,
        _ => false,
    }
}

/// A paned of a fixture: the split at `path`, the child indices from the root, and the paned
/// after child `boundary`.
struct Paned {
    what: &'static str,
    root: LayoutNode,
    path: &'static [usize],
    boundary: usize,
}

fn paned(what: &'static str, root: LayoutNode, path: &'static [usize], boundary: usize) -> Paned {
    Paned {
        what,
        root,
        path,
        boundary,
    }
}

/// P1: a paned sits at its head child's share of the suffix it spans, and a paned that does not
/// exist has no position.
#[test]
fn a_paned_sits_at_its_head_child_s_share_of_the_suffix() {
    let rows = [
        (
            paned("THIRDS [] boundary 0", thirds(), &[], 0),
            Some(1.0 / 3.0),
        ),
        (paned("THIRDS [] boundary 1", thirds(), &[], 1), Some(0.5)),
        (paned("THIRDS [] boundary 2", thirds(), &[], 2), None),
        (
            paned("NESTED [1] boundary 0", nested(), &[1], 0),
            Some(0.25),
        ),
        (
            paned("NESTED [1] boundary 1", nested(), &[1], 1),
            Some(1.0 / 3.0),
        ),
        (paned("NESTED [0], a leaf", nested(), &[0], 0), None),
        (
            paned("NESTED [2], past the children", nested(), &[2], 0),
            None,
        ),
        (paned("a leaf root", leaf(11), &[], 0), None),
    ];
    for (p, want) in rows {
        let got = divider_fraction(&p.root, p.path, p.boundary);
        assert!(
            near(got, want),
            "{}: divider_fraction is {got:?}, want {want:?}. The paned after child b holds \
             child b against children b.. together, so it sits at weights[b] / sum(weights[b..]). \
             1/3 at THIRDS boundary 1 means it answers the child's own weight; Some at boundary \
             2, on a leaf or past the children means a paned that does not exist is placed",
            p.what
        );
    }
}

/// P2: a drag's head share of the suffix becomes the share child `boundary` takes of its pair
/// with the next child, every other weight kept; a head or a pair that names no position asks
/// for nothing.
#[test]
fn a_drag_asks_core_for_the_pair_s_fraction() {
    let two = split(
        SplitOrientation::Vertical,
        &[0.5, 0.5],
        vec![leaf(11), leaf(12)],
    );
    let weightless = split(
        SplitOrientation::Vertical,
        &[0.0, 0.0, 1.0],
        vec![leaf(11), leaf(12), leaf(13)],
    );
    let rows = [
        (
            paned("NESTED [1] boundary 0", nested(), &[1], 0),
            0.4,
            Some(0.8),
        ),
        (
            paned("NESTED [1] boundary 1", nested(), &[1], 1),
            0.5,
            Some(0.5),
        ),
        (
            paned("THIRDS boundary 0", thirds(), &[], 0),
            0.5,
            Some(0.75),
        ),
        (paned("a two-child split", two, &[], 0), 0.3, Some(0.3)),
        (paned("THIRDS boundary 0", thirds(), &[], 0), f64::NAN, None),
        (
            paned("THIRDS boundary 0", thirds(), &[], 0),
            f64::INFINITY,
            None,
        ),
        (
            paned("THIRDS boundary 1", thirds(), &[], 1),
            f64::NEG_INFINITY,
            None,
        ),
        (
            paned("THIRDS the last boundary", thirds(), &[], 2),
            0.5,
            None,
        ),
        (paned("[0, 0, 1] boundary 0", weightless, &[], 0), 0.5, None),
    ];
    for (p, head, want) in rows {
        let got = pair_fraction(&p.root, p.path, p.boundary, head);
        assert!(
            near(got, want),
            "{} head {head}: pair_fraction is {got:?}, want {want:?}, which is head * \
             sum(weights[b..]) / (weights[b] + weights[b + 1]). The head itself at NESTED \
             boundary 0 (0.4) means the suffix share was sent as the pair's, so core moves the \
             divider to the wrong place on a split of three; Some(NaN) or Some(inf) means a head \
             that names no position is sent; Some at the last boundary or over a weightless pair \
             means a paned that does not exist, or a pair with nothing to share, is resized",
            p.what
        );
    }
}

/// P3: two layouts have the same shape when their splits, orientations and leaves agree,
/// whatever their weights, so a drag's resize keeps the widgets and any other change rebuilds.
#[test]
fn only_a_change_of_shape_rebuilds_the_widgets() {
    let base = nested();
    let reweighted = nested_with(&[0.3, 0.7], &[0.2, 0.3, 0.5]);
    assert!(
        same_shape(&base, &reweighted),
        "NESTED and NESTED at other weights must have the same shape: false means a divider drag, \
         which changes weights alone, rebuilds the widgets and destroys the paned being dragged"
    );
    assert!(
        same_shape(&base, &base),
        "NESTED must have its own shape; false means every layout rebuilds"
    );

    let flipped = split(
        SplitOrientation::Vertical,
        &[0.5, 0.5],
        vec![
            leaf(11),
            split(
                SplitOrientation::Vertical,
                &[0.25, 0.25, 0.5],
                vec![leaf(12), leaf(13), leaf(14)],
            ),
        ],
    );
    let renamed = split(
        SplitOrientation::Horizontal,
        &[0.5, 0.5],
        vec![
            leaf(11),
            split(
                SplitOrientation::Vertical,
                &[0.25, 0.25, 0.5],
                vec![leaf(12), leaf(13), leaf(15)],
            ),
        ],
    );
    let widened = split(
        SplitOrientation::Horizontal,
        &[0.5, 0.5],
        vec![
            leaf(11),
            split(
                SplitOrientation::Vertical,
                &[0.25, 0.25, 0.25, 0.25],
                vec![leaf(12), leaf(13), leaf(14), leaf(15)],
            ),
        ],
    );
    let rows = [
        (
            "the root's orientation flipped",
            flipped,
            "the paneds keep their old axis",
        ),
        (
            "leaf 14 replaced by 15",
            renamed,
            "a pane that closed keeps its widgets and the new one has no host",
        ),
        (
            "leaf 15 added as the inner split's fourth child",
            widened,
            "a split pane is never parented",
        ),
        (
            "a leaf against the split",
            leaf(11),
            "a split of the lone pane keeps showing it alone",
        ),
    ];
    for (what, other, consequence) in rows {
        assert!(
            !same_shape(&base, &other),
            "NESTED against itself with {what} must differ in shape, or the view keeps its \
             widgets: {consequence}"
        );
    }
}

const P1: PaneId = 1;
const P2: PaneId = 2;

/// The drawer's pane id, kept apart from the tree's ids as core's are.
const DRAWER: PaneId = 9;

/// A pane id no bound list holds: a zoomed pane whose widgets are gone or not yet made.
const ABSENT: PaneId = 5;

/// P4, which is K10 of `crates/wolf-macos/Tests/WolfKeyMapTests/PaneZoomTests.swift`: a zoomed
/// view shows its pane alone; an unzoomed one, and one zoomed on a pane that is not bound, show
/// the whole layout. It tests `shown_alone` over bound ids where the Swift tests `visibleRects`
/// over rects, since GTK allocates the one host shown and needs no rect.
#[test]
fn a_zoomed_view_shows_its_pane_alone() {
    assert_eq!(
        shown_alone(Some(P2), &[P1, P2, DRAWER]),
        Some(P2),
        "zoomed on 2, the pane area must show pane 2 alone; None means the whole layout shows \
         and the zoom is invisible"
    );
    assert_eq!(
        shown_alone(Some(DRAWER), &[P1, DRAWER]),
        Some(DRAWER),
        "zoomed on the drawer, the pane area must show the drawer alone; None means the drawer \
         cannot be shown zoomed"
    );
    assert_eq!(
        shown_alone(None, &[P1, P2, DRAWER]),
        None,
        "unzoomed, the pane area must show the whole layout; Some(_) hides panes nobody zoomed"
    );
    assert_eq!(
        shown_alone(Some(ABSENT), &[P1, P2, DRAWER]),
        None,
        "zoomed on pane 5, which is not bound, the whole layout must show rather than nothing; \
         Some(5) blanks the pane area after a missed unzoom"
    );
}

/// P5: a paned's share is its head weight over the slice's total, and an even split when the
/// slice has no usable total.
#[test]
fn a_slice_with_no_usable_total_splits_even() {
    let rows: [(&str, &[f64], f64); 4] = [
        ("empty", &[], 0.5),
        ("[1, 3]", &[1.0, 3.0], 0.25),
        ("[0, 0]", &[0.0, 0.0], 0.5),
        ("[NaN, 1]", &[f64::NAN, 1.0], 0.5),
    ];
    for (what, weights, want) in rows {
        let got = split_head_fraction(weights);
        assert!(
            (got - want).abs() < EPS,
            "split_head_fraction({what}) is {got}, want {want}. NaN for [0, 0] or [NaN, 1] means \
             a slice with no usable total is divided by, so its paned is placed nowhere; 0.75 for \
             [1, 3] means the share is the tail's"
        );
    }
}

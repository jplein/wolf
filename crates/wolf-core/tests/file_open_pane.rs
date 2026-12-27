//! Headless table tests of `wolf_core::choose_pane`, the pane rule of
//! `specs/cli-and-file-open.md` §5.2, over hand-built `app_state::TabContent`. Every expected
//! `PaneChoice` is written out by hand.
//!
//! Layouts are written in the rows' comments as `[a | b]`, a `Vertical` split (side by side)
//! with equal weights unless given, and `H[a .3, b .7]`, a `Horizontal` one (stacked). `E(p)` is
//! an edit pane on `p`, `Ei(p)` one that edits in place, `V(p)` a preview and `T` a terminal; `f`
//! is the focused pane, `f drawer` the drawer and `f None` no pane. Indices count panes
//! depth-first, as `PaneRef` does.
//!
//! The rows of [`check_waiting`] are a `wolf --wait`'s open, which is never previewed; every
//! other row is a plain open.
//!
//! The file asked about is [`F`]. No other pane is named after it, so a pane counts as showing it
//! only by an exact path match.

use std::path::Path;

use wolf_core::app_state::{Layout, Node, Pane, PaneOrientation, PaneRef, TabContent};
use wolf_core::{choose_pane, PaneChoice, PanePlacement};

/// The file every case opens.
const F: &str = "/work/proj/opened.md";
/// Other files, which a pane may show instead.
const A: &str = "/work/proj/alpha.md";
const B: &str = "/work/proj/bravo.md";
const X: &str = "/work/proj/xray.md";
/// A Markdown source a preview pane shows.
const P: &str = "/work/proj/preview-source.md";
/// A terminal pane's directory.
const TERM_DIR: &str = "/work/proj";

fn e(path: &str) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_owned(),
        cursor: None,
        top_line: None,
        in_place: false,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

fn ei(path: &str) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_owned(),
        cursor: None,
        top_line: None,
        in_place: true,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

fn v(path: &str) -> Node {
    Node::Pane(Pane::Preview {
        path: path.to_owned(),
        scroll: None,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

fn t() -> Node {
    Node::Pane(Pane::Terminal {
        path: TERM_DIR.to_owned(),
        number: None,
        name: None,
    })
}

fn split(orientation: PaneOrientation, weights: Vec<f64>, children: Vec<Node>) -> Node {
    Node::Layout(Layout {
        orientation,
        weights,
        children,
    })
}

/// `[a | b | …]` with equal weights.
fn vs(children: Vec<Node>) -> Node {
    let n = children.len();
    split(PaneOrientation::Vertical, vec![1.0 / n as f64; n], children)
}

/// `H[…]` with the given weights.
fn hs(weights: Vec<f64>, children: Vec<Node>) -> Node {
    split(PaneOrientation::Horizontal, weights, children)
}

fn tab(root: Option<Node>, focused: Option<PaneRef>, zoomed: Option<PaneRef>) -> TabContent {
    TabContent {
        root,
        focused,
        zoomed,
        ..TabContent::default()
    }
}

fn pane(i: usize) -> Option<PaneRef> {
    Some(PaneRef::Pane(i))
}

fn keep(placement: PanePlacement) -> PaneChoice {
    PaneChoice {
        unzoom: false,
        placement,
    }
}

/// Runs each `(row, tab, expected)` as a plain open and fails on the first mismatch, naming the
/// row and what the rule it exercises means.
fn check(rows: Vec<(&str, TabContent, PaneChoice)>, meaning: &str) {
    check_as(false, rows, meaning);
}

/// [`check`] for a `wolf --wait`'s open.
fn check_waiting(rows: Vec<(&str, TabContent, PaneChoice)>, meaning: &str) {
    check_as(true, rows, meaning);
}

fn check_as(waits: bool, rows: Vec<(&str, TabContent, PaneChoice)>, meaning: &str) {
    for (row, content, expected) in rows {
        let got = choose_pane(&content, Path::new(F), waits);
        assert_eq!(
            got, expected,
            "row {row} (waits: {waits}): choose_pane gave {got:?} where {expected:?} is right. \
             {meaning}\nThe tab was {content:?}"
        );
    }
}

#[test]
fn a_pane_already_showing_the_file_is_focused() {
    check(
        vec![
            (
                "lone E(F)",
                tab(Some(e(F)), None, None),
                keep(PanePlacement::Focus(0)),
            ),
            (
                "[E(A) | E(F)] f0",
                tab(Some(vs(vec![e(A), e(F)])), pane(0), None),
                keep(PanePlacement::Focus(1)),
            ),
            (
                "[E(F) | E(F)] f1",
                tab(Some(vs(vec![e(F), e(F)])), pane(1), None),
                keep(PanePlacement::Focus(1)),
            ),
            (
                "[E(F) | E(X) | E(F)] f1",
                tab(Some(vs(vec![e(F), e(X), e(F)])), pane(1), None),
                keep(PanePlacement::Focus(0)),
            ),
            (
                "[V(F) | E(F)] f0",
                tab(Some(vs(vec![v(F), e(F)])), pane(0), None),
                keep(PanePlacement::Focus(1)),
            ),
            (
                "[V(F) | E(A)] f1",
                tab(Some(vs(vec![v(F), e(A)])), pane(1), None),
                keep(PanePlacement::Open(1)),
            ),
            (
                "[Ei(F) | V(P)] f1",
                tab(Some(vs(vec![ei(F), v(P)])), pane(1), None),
                keep(PanePlacement::Focus(0)),
            ),
            (
                "[E(F) | V(P)] f1",
                tab(Some(vs(vec![e(F), v(P)])), pane(1), None),
                keep(PanePlacement::Focus(0)),
            ),
            (
                "[V(F) | Ei(F)] f0",
                tab(Some(vs(vec![v(F), ei(F)])), pane(0), None),
                keep(PanePlacement::Focus(1)),
            ),
        ],
        "An editor pane already on F, in place or plain, is focused ahead of an active preview: \
         the active one when it is among them, else the first depth-first. Focus(0) where \
         Focus(1) is right in [E(F) | E(F)] f1 means the active pane is ignored; Focus(0) on a \
         V(F) row means a preview counts as showing F; Preview(1) on a V(P) row means the active \
         preview was chosen ahead of the pane on F, and a wrong answer on an Ei(F) row alone \
         means an in-place pane does not count as showing F.",
    );
}

#[test]
fn the_active_editor_pane_takes_the_file() {
    check(
        vec![
            (
                "[E(A) | E(B)] f1",
                tab(Some(vs(vec![e(A), e(B)])), pane(1), None),
                keep(PanePlacement::Open(1)),
            ),
            (
                "[E(A) | E(B)] f out of range",
                tab(Some(vs(vec![e(A), e(B)])), pane(5), None),
                keep(PanePlacement::Open(0)),
            ),
            (
                "[E(A) | E(B)] f drawer",
                tab(Some(vs(vec![e(A), e(B)])), Some(PaneRef::Drawer), None),
                keep(PanePlacement::Open(0)),
            ),
            (
                "[Ei(A) | V(P)] f0",
                tab(Some(vs(vec![ei(A), v(P)])), pane(0), None),
                keep(PanePlacement::Open(0)),
            ),
            (
                "[V(P) | Ei(A)] f1",
                tab(Some(vs(vec![v(P), ei(A)])), pane(1), None),
                keep(PanePlacement::Open(1)),
            ),
        ],
        "An active editor pane, in place or plain, takes F. Open(0) for [E(A) | E(B)] f1 means the \
         active pane is skipped for the leftmost editor; Convert(0) on an Ei row means an \
         in-place pane is not taken as an editor. An out-of-range or drawer focus is neither \
         kind of pane, so the leftmost editor, pane 0, takes F.",
    );
}

#[test]
fn the_leftmost_editor_pane_takes_the_file() {
    check(
        vec![
            (
                "[E(A) | T] f1",
                tab(Some(vs(vec![e(A), t()])), pane(1), None),
                keep(PanePlacement::Open(0)),
            ),
            (
                "[H[E(A) .3, E(B) .7] | T] f2",
                tab(
                    Some(vs(vec![hs(vec![0.3, 0.7], vec![e(A), e(B)]), t()])),
                    pane(2),
                    None,
                ),
                keep(PanePlacement::Open(1)),
            ),
            (
                "[H[E(A) .5, E(B) .5] | T] f2",
                tab(
                    Some(vs(vec![hs(vec![0.5, 0.5], vec![e(A), e(B)]), t()])),
                    pane(2),
                    None,
                ),
                keep(PanePlacement::Open(0)),
            ),
            (
                "H[[T | E(A)] .5, E(B) .5] f0",
                tab(
                    Some(hs(vec![0.5, 0.5], vec![vs(vec![t(), e(A)]), e(B)])),
                    pane(0),
                    None,
                ),
                keep(PanePlacement::Open(2)),
            ),
            (
                "[T | E(A)] f0",
                tab(Some(vs(vec![t(), e(A)])), pane(0), None),
                keep(PanePlacement::SplitLeft),
            ),
            (
                "[E(A) | V(P)] f drawer",
                tab(Some(vs(vec![e(A), v(P)])), Some(PaneRef::Drawer), None),
                keep(PanePlacement::Open(0)),
            ),
            (
                "[E(A) | V(P)] f None",
                tab(Some(vs(vec![e(A), v(P)])), None, None),
                keep(PanePlacement::Open(0)),
            ),
        ],
        "With neither kind of pane active, as with a terminal, the drawer or no pane, the editor \
         touching the area's left edge takes F, the largest, then the topmost. Preview(1) on an \
         f drawer or f None row means the drawer or no focus was read as the preview pane. \
         Open(0) where Open(1) is right in the .3/.7 row means the smallest wins; Open(1) in the \
         .5/.5 row means a tie goes to the lower pane; Open(1) in [T | E(A)] means leftmost is \
         read as the smallest x rather than the left edge; a wrong pane in the H[[T | E(A)], \
         E(B)] row means a Horizontal split is read as dividing width.",
    );
}

#[test]
fn a_leftmost_preview_becomes_the_editor() {
    check(
        vec![
            (
                "[V(P) | E(A)] f drawer",
                tab(Some(vs(vec![v(P), e(A)])), Some(PaneRef::Drawer), None),
                keep(PanePlacement::Convert(0)),
            ),
            (
                "[V(P) | T] f1",
                tab(Some(vs(vec![v(P), t()])), pane(1), None),
                keep(PanePlacement::Convert(0)),
            ),
            (
                "[V(P) | T] f drawer",
                tab(Some(vs(vec![v(P), t()])), Some(PaneRef::Drawer), None),
                keep(PanePlacement::Convert(0)),
            ),
            (
                "lone V(P) f None",
                tab(Some(v(P)), None, None),
                keep(PanePlacement::Convert(0)),
            ),
        ],
        "With neither kind of pane active and no editor touching the left edge, the leftmost \
         editor or preview pane becomes the editor. SplitLeft means a preview is not a \
         candidate; Open(1) in [V(P) | E(A)] means an editor off the left edge counts as \
         leftmost; Preview(0) means the drawer or no focus was read as the preview pane.",
    );
}

#[test]
fn with_no_candidate_the_tab_splits_left() {
    check(
        vec![
            (
                "[T | T] f0",
                tab(Some(vs(vec![t(), t()])), pane(0), None),
                keep(PanePlacement::SplitLeft),
            ),
            (
                "lone T f0",
                tab(Some(t()), pane(0), None),
                keep(PanePlacement::SplitLeft),
            ),
            (
                "root None",
                tab(None, None, None),
                keep(PanePlacement::SplitLeft),
            ),
            (
                "lone T f drawer",
                tab(Some(t()), Some(PaneRef::Drawer), None),
                keep(PanePlacement::SplitLeft),
            ),
            (
                "[T | T] f None",
                tab(Some(vs(vec![t(), t()])), None, None),
                keep(PanePlacement::SplitLeft),
            ),
        ],
        "With no editor or preview pane, the whole tab splits with F on the left. Open or Convert \
         of a terminal pane means terminals count as candidates, which would replace the \
         terminal that ran `wolf`.",
    );
}

#[test]
fn the_active_preview_pane_previews_the_file() {
    check(
        vec![
            (
                "[E(A) | V(P)] f1",
                tab(Some(vs(vec![e(A), v(P)])), pane(1), None),
                keep(PanePlacement::Preview(1)),
            ),
            (
                "[V(P) | E(A)] f0",
                tab(Some(vs(vec![v(P), e(A)])), pane(0), None),
                keep(PanePlacement::Preview(0)),
            ),
            (
                "[V(F) | E(A)] f0",
                tab(Some(vs(vec![v(F), e(A)])), pane(0), None),
                keep(PanePlacement::Preview(0)),
            ),
            (
                "H[V(P) .3, V(B) .7] f0",
                tab(Some(hs(vec![0.3, 0.7], vec![v(P), v(B)])), pane(0), None),
                keep(PanePlacement::Preview(0)),
            ),
            (
                "[E(A) | V(P)] zoomed 1 f1",
                tab(Some(vs(vec![e(A), v(P)])), pane(1), pane(1)),
                PaneChoice {
                    unzoom: true,
                    placement: PanePlacement::Preview(1),
                },
            ),
        ],
        "With no editor pane on F, an active preview pane previews F, whatever lies left of it. \
         Open(0) on [E(A) | V(P)] f1 means the leftmost editor was preferred to the active \
         preview; Convert(0) on a row whose preview is pane 0 means the active preview was made \
         an editor; Preview(1) on the H row means the largest preview was taken rather than the \
         active one; unzoom false on the zoomed row means the zoom is left on.",
    );
}

#[test]
fn a_waiting_open_is_never_previewed() {
    check_waiting(
        vec![
            (
                "[E(A) | V(P)] f1",
                tab(Some(vs(vec![e(A), v(P)])), pane(1), None),
                keep(PanePlacement::Open(0)),
            ),
            (
                "[V(P) | E(A)] f0",
                tab(Some(vs(vec![v(P), e(A)])), pane(0), None),
                keep(PanePlacement::Convert(0)),
            ),
            (
                "lone V(P) f0",
                tab(Some(v(P)), pane(0), None),
                keep(PanePlacement::Convert(0)),
            ),
            (
                "[T | V(P)] f1",
                tab(Some(vs(vec![t(), v(P)])), pane(1), None),
                keep(PanePlacement::SplitLeft),
            ),
            (
                "[V(F) | E(F)] f0",
                tab(Some(vs(vec![v(F), e(F)])), pane(0), None),
                keep(PanePlacement::Focus(1)),
            ),
        ],
        "A wolf --wait's open with a preview pane active is placed as with neither kind active: \
         the leftmost editor, else the leftmost editor or preview made an editor, else the \
         whole-tab split. Preview on any row means the wait was previewed, leaving no window on \
         its buffer to close; Focus(1) on [V(F) | E(F)] means an editor already on F still wins.",
    );
}

#[test]
fn a_zoomed_tab_is_unzoomed_first() {
    let unzoom = |placement| PaneChoice {
        unzoom: true,
        placement,
    };
    check(
        vec![
            (
                "[E(A) | E(B)] zoomed 1 f1",
                tab(Some(vs(vec![e(A), e(B)])), pane(1), pane(1)),
                unzoom(PanePlacement::Open(1)),
            ),
            (
                "[E(A) | E(B)] zoomed drawer f1",
                tab(Some(vs(vec![e(A), e(B)])), pane(1), Some(PaneRef::Drawer)),
                unzoom(PanePlacement::Open(1)),
            ),
            (
                "[E(A) | E(B)] zoomed None f1",
                tab(Some(vs(vec![e(A), e(B)])), pane(1), None),
                keep(PanePlacement::Open(1)),
            ),
            (
                "[E(A) | E(F)] zoomed 0 f0",
                tab(Some(vs(vec![e(A), e(F)])), pane(0), pane(0)),
                unzoom(PanePlacement::Focus(1)),
            ),
        ],
        "A zoomed tab, a pane or the drawer, is unzoomed whatever the placement; unzoom false on \
         a zoomed row means the zoom is left on, true on the unzoomed row means it is reported \
         when there is none.",
    );
}

#[test]
fn bad_weights_count_as_equal_shares() {
    let row = |weights: Vec<f64>| {
        tab(
            Some(vs(vec![hs(weights, vec![e(A), e(B)]), t()])),
            pane(2),
            None,
        )
    };
    check(
        vec![
            ("H weights []", row(vec![]), keep(PanePlacement::Open(0))),
            (
                "H weights [NaN, 1]",
                row(vec![f64::NAN, 1.0]),
                keep(PanePlacement::Open(0)),
            ),
            (
                "H weights [inf, 1]",
                row(vec![f64::INFINITY, 1.0]),
                keep(PanePlacement::Open(0)),
            ),
            (
                "H weights [-1, 2]",
                row(vec![-1.0, 2.0]),
                keep(PanePlacement::Open(0)),
            ),
            (
                "H weights [.2, .8, 5]",
                row(vec![0.2, 0.8, 5.0]),
                keep(PanePlacement::Open(0)),
            ),
            (
                "H weights [0, 0]",
                row(vec![0.0, 0.0]),
                keep(PanePlacement::Open(0)),
            ),
        ],
        "Weights of the wrong length, with a non-finite or negative value, or summing to 0 give \
         equal shares, so E(A) and E(B) tie and the topmost, pane 0, wins. Open(1) on the \
         [-1, 2] or [.2, .8, 5] row means the weights were used as given, which makes E(B) the \
         larger; a panic means an index past the weights.",
    );
}

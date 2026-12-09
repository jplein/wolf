//! Table-driven tests for the per-pane extras' pure seams: how a restored tab's saved views seed
//! the views of its rebuilt leaves through `wolf_core::saved_tab::restored_views`, which the
//! GNOME pane view uses, and the preview scroll report `wolf_gnome::preview_ui` reads and the
//! script it applies a saved scroll with (`specs/application-state.md` §2, §4 and §5).
//!
//! Pure: no display, no Neovim and no WebKit. Every expected value is written out by hand, and
//! pane ids are chosen apart from every index asserted on. Whether the page posts and applies a
//! scroll, and whether core saves it, is the question of `smoke_headless/extras.rs`.

use std::collections::HashMap;

use wolf_core::app_state::{Cursor, Layout, Node, Pane, PaneOrientation};
use wolf_core::saved_tab::{restored_views, PaneView};
use wolf_core::PaneId;
use wolf_gnome::preview_ui::{
    reported_scroll, scroll_to_fraction_js, SCROLL_REPORT_HANDLER, SCROLL_REPORT_JS,
};

/// E12a and E12b: only a leaf whose saved fields make a whole view seeds one, keyed by the
/// restored leaf at its depth-first position.
#[test]
fn restored_views_seed_each_restored_leaf() {
    let node = Node::Layout(Layout {
        orientation: PaneOrientation::Vertical,
        weights: vec![0.25; 4],
        children: vec![
            Node::Pane(Pane::Edit {
                path: "/p/a.md".to_owned(),
                cursor: Some(Cursor { line: 5, col: 1 }),
                top_line: Some(2),
            }),
            Node::Pane(Pane::Preview {
                path: "/p/a.md".to_owned(),
                scroll: Some(0.5),
            }),
            Node::Pane(Pane::Edit {
                path: "/p/b.md".to_owned(),
                cursor: Some(Cursor { line: 7, col: 0 }),
                top_line: None,
            }),
            Node::Pane(Pane::Terminal {
                path: "/p".to_owned(),
            }),
        ],
    });
    let leaf_ids: [PaneId; 4] = [7, 8, 9, 10];
    assert_eq!(
        restored_views(&node, &leaf_ids),
        HashMap::from([
            (
                7,
                PaneView::Edit {
                    cursor: Cursor { line: 5, col: 1 },
                    top_line: 2,
                },
            ),
            (8, PaneView::Preview { scroll: 0.5 }),
        ]),
        "leaf 7 must seed its saved cursor and top line and leaf 8 its saved scroll. 8 missing \
         means a preview's saved scroll is not seeded, so a capture before its page loads writes \
         it as lost. Ids shifted by one mean the zip is off by a leaf. An entry for 9 means an \
         edit pane with no top line seeds a made-up one; an entry for 10, that a terminal seeds \
         a view"
    );
}

/// E14a and E14b: a reported scroll is a fraction of the scrollable height, and a report that
/// names none is dropped.
#[test]
fn a_reported_scroll_is_a_fraction_from_zero_to_one() {
    let cases = [
        (0.25, Some(0.25)),
        (0.0, Some(0.0)),
        (1.0, Some(1.0)),
        (-0.5, Some(0.0)),
        (1.7, Some(1.0)),
        (f64::NAN, None),
        (f64::INFINITY, None),
        (f64::NEG_INFINITY, None),
    ];
    for (value, want) in cases {
        let got = reported_scroll(value);
        assert_eq!(
            got, want,
            "the page reported {value} and `reported_scroll` kept {got:?}, want {want:?}. 1.7 \
             kept means an overscrolled page is saved past its end, which §2 does not allow; \
             Some(NaN) means a report that names no position is saved and restores at the top"
        );
    }
}

/// E15a and E15b: the report script posts to the handler the pane view registers, and the
/// restore script applies only a finite fraction from 0 to 1.
#[test]
fn the_scroll_scripts_name_one_handler_and_a_finite_fraction() {
    let post = format!("messageHandlers.{SCROLL_REPORT_HANDLER}.postMessage");
    assert!(
        SCROLL_REPORT_JS.contains(&post),
        "SCROLL_REPORT_JS does not contain {post:?}, so the page posts to a handler other than \
         the one registered as SCROLL_REPORT_HANDLER, and no scroll is ever reported. The \
         script was:\n{SCROLL_REPORT_JS}"
    );

    let half = scroll_to_fraction_js(0.5);
    assert!(
        half.contains("0.5"),
        "scroll_to_fraction_js(0.5) does not contain 0.5, so the fraction never reaches the \
         page. The script was:\n{half}"
    );
    let top = scroll_to_fraction_js(0.0);
    let end = scroll_to_fraction_js(1.0);
    assert!(
        half != top && half != end,
        "scroll_to_fraction_js(0.5) is the script of 0 or of 1, so it ignores its fraction"
    );
    for (fraction, clamped, script) in [
        (2.0, 1.0, &end),
        (-1.0, 0.0, &top),
        (f64::NAN, 0.0, &top),
        (f64::INFINITY, 0.0, &top),
    ] {
        let got = scroll_to_fraction_js(fraction);
        assert_eq!(
            &got, script,
            "scroll_to_fraction_js({fraction}) must be the script of {clamped}: a fraction \
             outside 0 to 1 is clamped and a non-finite one is 0. A script holding `NaN`, `inf` \
             or the raw fraction means it is formatted unchecked into JavaScript"
        );
    }
}

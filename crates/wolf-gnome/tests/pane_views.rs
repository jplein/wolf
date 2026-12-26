//! Table-driven tests for the per-pane extras' pure seams: how a restored tab's saved views seed
//! the views of its rebuilt leaves through `wolf_core::saved_tab::restored_views`, which the
//! GNOME pane view uses, the preview scroll report `wolf_gnome::preview_ui` reads and the
//! script it applies a saved scroll with (`specs/application-state.md` §2, §4 and §5), which load
//! restores a recorded scroll, which load's finish ends a full load in flight, and that a
//! web-process end ends it, and that only a page that holds a load with no full load in flight is
//! settled; and that a pane's theme change reloads its page in full, carrying the page's last
//! reported scroll across (`specs/pane-model.md#preview-themes`).
//!
//! Pure: no display, no Neovim and no WebKit. Every expected value is written out by hand, and
//! pane ids are chosen apart from every index asserted on. Whether the page posts and applies a
//! scroll, and whether core saves it, is the question of `smoke_headless/extras.rs`.

use std::collections::HashMap;

use wolf_core::app_state::{Cursor, Layout, Node, Pane, PaneOrientation};
use wolf_core::saved_tab::{restored_views, PaneView};
use wolf_core::{PaneId, PreviewTheme};
use wolf_gnome::preview_ui::{
    arrives, changes_theme, document_update, needs_reload, page_settled, reported_scroll,
    scroll_to_fraction_js, DocumentUpdate, FullLoad, PreviewLoad, SCROLL_REPORT_HANDLER,
    SCROLL_REPORT_JS,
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
                in_place: false,
                theme: PreviewTheme::Traditional,
            }),
            Node::Pane(Pane::Preview {
                path: "/p/a.md".to_owned(),
                scroll: Some(0.5),
                theme: PreviewTheme::Traditional,
            }),
            Node::Pane(Pane::Edit {
                path: "/p/b.md".to_owned(),
                cursor: Some(Cursor { line: 7, col: 0 }),
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            }),
            Node::Pane(Pane::Terminal {
                path: "/p".to_owned(),
                number: None,
                name: None,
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

/// T15: a load arrives, and restores the scroll the pane's history recorded, on a first load or a
/// source switch, unless a cross-file fragment waits, which wins, and a theme change of one source
/// is none (G1d). The same table is
/// `PreviewScrollSeamTests.testArrivesOnAFirstLoadOrASourceSwitch` on macOS.
#[test]
fn a_load_arrives_on_a_first_load_or_a_source_switch() {
    let a = PreviewLoad {
        source_bufnr: 7,
        body_version: 3,
        theme: PreviewTheme::Traditional,
    };
    let a_later = PreviewLoad {
        source_bufnr: 7,
        body_version: 4,
        theme: PreviewTheme::Traditional,
    };
    let b = PreviewLoad {
        source_bufnr: 9,
        body_version: 3,
        theme: PreviewTheme::Traditional,
    };
    let rows = [
        (1, None, false, true, "a first load is an arrival"),
        (
            2,
            Some(a_later),
            false,
            false,
            "another body of the same source is no arrival, so an edit's reload keeps the page",
        ),
        (
            3,
            Some(b),
            false,
            true,
            "a switch from another source is an arrival",
        ),
        (
            4,
            None,
            true,
            false,
            "a first load with a fragment waiting is no arrival: the fragment wins",
        ),
        (
            5,
            Some(b),
            true,
            false,
            "a source switch with a fragment waiting is no arrival: the fragment wins",
        ),
        (
            6,
            Some(PreviewLoad {
                theme: PreviewTheme::Modern,
                ..a
            }),
            false,
            false,
            "the same source in another theme is no arrival, so a theme change keeps the page's \
             place",
        ),
    ];
    for (row, loaded, fragment_pending, want, why) in rows {
        let got = arrives(a, loaded, fragment_pending);
        assert_eq!(
            got, want,
            "row {row}: arrives(current {a:?}, loaded {loaded:?}, fragment_pending \
             {fragment_pending}) is {got}, want {want}: {why}"
        );
    }
}

/// Source 7's body 3, loaded in `theme`.
fn seven_in(theme: PreviewTheme) -> PreviewLoad {
    PreviewLoad {
        source_bufnr: 7,
        body_version: 3,
        theme,
    }
}

/// G1a: a pane whose theme changed reloads, though its source and body are the same.
#[test]
fn a_theme_change_needs_a_reload() {
    let (modern, traditional) = (
        seven_in(PreviewTheme::Modern),
        seven_in(PreviewTheme::Traditional),
    );
    assert!(
        needs_reload(Some(modern), Some(traditional)),
        "a load of {modern:?} over a page loaded as {traditional:?} must reload; false means a \
         theme chosen for the pane leaves its page in the old one"
    );
    assert!(
        !needs_reload(Some(traditional), Some(traditional)),
        "a load equal to the loaded page, {traditional:?}, must not reload"
    );
}

/// G1b: a theme change takes the full load, since the page's head is its theme's, and a body of
/// the same source in the same theme may be swapped in place.
#[test]
fn a_theme_change_takes_the_full_load() {
    let (modern, traditional) = (
        seven_in(PreviewTheme::Modern),
        seven_in(PreviewTheme::Traditional),
    );
    let got = document_update(modern, Some(traditional), false);
    assert_eq!(
        got,
        DocumentUpdate::FullLoad,
        "{modern:?} over a page loaded as {traditional:?}, with no fragment waiting, must take \
         the full load; InPlaceEligible swaps the body under Traditional's head"
    );
    let got = document_update(traditional, Some(traditional), false);
    assert_eq!(
        got,
        DocumentUpdate::InPlaceEligible,
        "{traditional:?} over a page loaded the same must be eligible for the in-place swap"
    );
}

/// G1c: only a theme change of the document the view holds, with no fragment waiting, carries
/// the page's last reported scroll across its full load.
#[test]
fn only_a_theme_change_of_one_source_carries_the_scroll() {
    let modern = seven_in(PreviewTheme::Modern);
    let traditional = seven_in(PreviewTheme::Traditional);
    let other_source = PreviewLoad {
        source_bufnr: 9,
        ..traditional
    };
    let rows = [
        (
            1,
            Some(traditional),
            false,
            true,
            "a theme change of one source",
        ),
        (
            2,
            Some(other_source),
            false,
            false,
            "a source switch with a theme change, whose scroll is another document's",
        ),
        (
            3,
            Some(traditional),
            true,
            false,
            "a theme change with a fragment waiting, which the fragment's scroll wins",
        ),
        (
            4,
            None,
            false,
            false,
            "a first load, with no page to carry from",
        ),
        (
            5,
            Some(modern),
            false,
            false,
            "the same theme, which needs no carry",
        ),
    ];
    for (row, loaded, fragment_pending, want, why) in rows {
        let got = changes_theme(modern, loaded, fragment_pending);
        assert_eq!(
            got, want,
            "row {row}: changes_theme(current {modern:?}, loaded {loaded:?}, fragment_pending \
             {fragment_pending}) is {got}, want {want}: {why}"
        );
    }
}

/// FL3: a full load stays in flight until the `Finished` that follows the last load's `Started`,
/// over the events WebKitGTK reports for a load another supersedes before it starts and after,
/// as FL1 and FL2 in `smoke_headless/preview_loads.rs` measure them. A `cancelled` changes
/// nothing, since the pane connects no `load-failed` handler.
#[test]
fn only_the_last_loads_finish_ends_a_full_load() {
    for (case, events, finishes) in [
        (
            "superseded before it starts",
            &["hand", "hand", "started", "finished"][..],
            &[true][..],
        ),
        (
            "superseded after it starts",
            &[
                "hand",
                "started",
                "hand",
                "cancelled",
                "finished",
                "started",
                "finished",
            ][..],
            &[false, true][..],
        ),
    ] {
        let mut load = FullLoad::default();
        let mut answered = Vec::new();
        let mut in_flight = Vec::new();
        for event in events {
            match *event {
                "hand" => load.hand(),
                "started" => load.started(),
                "cancelled" => {}
                _ => answered.push(load.finished()),
            }
            in_flight.push(load.in_flight());
        }
        let mut want_in_flight = vec![true; events.len()];
        if let Some(last) = want_in_flight.last_mut() {
            *last = false;
        }
        assert_eq!(
            (answered.as_slice(), in_flight),
            (finishes, want_in_flight),
            "a load {case}: over the events {events:?}, each Finished must answer whether it is \
             the last load's, and a full load must be in flight after every event but the last \
             load's Finished; left is (the finishes' answers, in flight after each event). A true \
             for an earlier Finished ends the full load while the last load is in flight; a false \
             for the last leaves it in flight for good"
        );
    }
}

/// PV1: a page is settled, so that it may be presented, swapped into or asked, only while it
/// holds a load and no full load is in flight to it: a page whose full load is handed or started
/// is handed nothing, which would land in the page that load replaces
/// (`specs/edit-in-place.md#presenting-frames`).
#[test]
fn a_page_is_settled_only_with_a_load_and_no_full_load_in_flight() {
    let load = PreviewLoad {
        source_bufnr: 7,
        body_version: 3,
        theme: PreviewTheme::Traditional,
    };
    for (case, loaded, full_load, settled) in [
        ("no load and none in flight", None, FullLoad::Idle, false),
        (
            "a load and none in flight",
            Some(load),
            FullLoad::Idle,
            true,
        ),
        (
            "a load and a full load handed",
            Some(load),
            FullLoad::Handed,
            false,
        ),
        (
            "a load and a full load started",
            Some(load),
            FullLoad::Started,
            false,
        ),
        (
            "no load and a full load started",
            None,
            FullLoad::Started,
            false,
        ),
    ] {
        assert_eq!(
            page_settled(loaded, full_load),
            settled,
            "page_settled for {case}, loaded {loaded:?} and {full_load:?}: left is its answer, \
             right the page's due one. A true with a full load in flight lets a present land in \
             the page that load replaces; a false for a load and none in flight presents the page \
             nothing"
        );
    }
}

/// FL4: the end of a page view's web process ends the full load in flight, whether its `Started`
/// had come or not, since the ended process reports no `Finished` for it. The page is then settled
/// with the load it holds, and the next full load handed ends at its own `Finished`.
#[test]
fn a_web_process_end_ends_the_full_load_in_flight() {
    let load = PreviewLoad {
        source_bufnr: 7,
        body_version: 3,
        theme: PreviewTheme::Modern,
    };
    for (case, events) in [
        ("handed", &["hand"][..]),
        ("handed and started", &["hand", "started"][..]),
    ] {
        let mut full_load = FullLoad::default();
        for event in events {
            match *event {
                "hand" => full_load.hand(),
                _ => full_load.started(),
            }
        }
        full_load.web_process_ended();
        assert_eq!(
            (full_load.in_flight(), page_settled(Some(load), full_load)),
            (false, true),
            "a full load {case}, then a web-process end: left is (in flight, page_settled with a \
             load). In flight with the page unsettled means the end left the full load waiting for \
             a Finished the ended process never sends, so nothing reaches the page again"
        );
        full_load.hand();
        full_load.started();
        assert!(
            full_load.finished(),
            "a full load {case}, a web-process end, then the next load handed and started: its \
             Finished must answer true, ending the full load; false means the end left a state \
             that takes the next load's Finished for a superseded one's"
        );
    }
}

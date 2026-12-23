//! Tests for `wolf_gnome::scrollbar`, a pane's scrollbar as pure rules: its track, thumb and
//! strip projected from a window's rows, what a primary press on it asks for under either
//! `gtk-primary-button-warps-slider`, the pace of a thumb drag's requests, the bars' opacity as
//! they show and fade, and the thumb's colour.
//!
//! The hover rule is `ScrollbarGeometry::is_on_strip` together with `scrollbar_alpha`'s `held`.
//! Every expected value is written out by hand, never computed by the code under test, and
//! geometry and opacity are compared within [`EPS`], rows, options and presses exactly.
//!
//! Pure: no display, no Neovim and no compositor. Whether the pane view feeds these rules
//! GTK's presses, motion and frame clock is checked by hand on a GNOME display.

use wolf_core::{Rgb, ScrollRows};
use wolf_gnome::editor_inset::{GridRect, EDITOR_PADDING_PX};
use wolf_gnome::scrollbar::{
    scrollbar_alpha, scrollbar_thumb_color, ScrollbarDrag, ScrollbarGeometry, ScrollbarPress,
    SCROLLBAR_MARGIN_PX, SCROLLBAR_MIN_THUMB_PX, SCROLLBAR_THICKNESS_PX,
};

/// The width of the pane every bar below is projected into, unless a case carries its own.
const PANE_W: f64 = 840.0;

/// The grid rectangle every bar below is projected onto, unless a case carries its own.
///
/// A literal rather than an `editor_inset::grid_rect` call, so that a bug there cannot move
/// these inputs underneath the expectations. It is the rectangle an 840x680 pane with a 32 px
/// strip and 20 px padding produces. With it the track is `(826, 52, 8, 608)` and the strip
/// `(826, 52, 14, 608)`, as `(x, y, w, h)`.
const GRID: GridRect = GridRect {
    x: 20.0,
    y: 52.0,
    w: 800.0,
    h: 608.0,
};

/// How far a computed field may sit from its literal expectation.
///
/// Not slack: a literal such as `112.8` and the arithmetic that produces it are two roundings
/// of one real number, which may differ in the last bit. The smallest gap a clamp or floor here
/// guards is a pixel's tenth, far above this bound.
const EPS: f64 = 1e-9;

/// The rows `(total, above, height)`.
fn rows(total: u64, above: u64, height: u64) -> ScrollRows {
    ScrollRows {
        total,
        above,
        height,
    }
}

/// A rectangle as `(x, y, w, h)`, so a failure prints all four fields.
fn fields(r: GridRect) -> (f64, f64, f64, f64) {
    (r.x, r.y, r.w, r.h)
}

/// Whether every field of `got` is within [`EPS`] of `want`'s.
fn close(got: GridRect, want: (f64, f64, f64, f64)) -> bool {
    let g = fields(got);
    [(g.0, want.0), (g.1, want.1), (g.2, want.2), (g.3, want.3)]
        .iter()
        .all(|(a, b)| (a - b).abs() <= EPS)
}

/// The bar of a [`PANE_W`] pane over `grid` projected from `rows`, which the case needs drawn.
fn bar_over(case: &str, grid: GridRect, rows: ScrollRows) -> ScrollbarGeometry {
    let Some(bar) = ScrollbarGeometry::new(PANE_W, grid, rows) else {
        panic!(
            "premise of {case}: ScrollbarGeometry::new({PANE_W}, {grid:?}, {rows:?}) is None, \
             so a window that scrolls in a pane that holds the bar draws no bar, and the case's \
             assertions have nothing to read"
        )
    };
    bar
}

/// The bar of a [`PANE_W`] pane over [`GRID`] projected from `rows`.
fn bar(case: &str, rows: ScrollRows) -> ScrollbarGeometry {
    bar_over(case, GRID, rows)
}

/// Asserts that `bar`'s thumb is `want`, as `(x, y, w, h)`.
fn assert_thumb(case: &str, bar: &ScrollbarGeometry, want: (f64, f64, f64, f64)) {
    assert!(
        close(bar.thumb, want),
        "{case}: thumb {:?} as (x, y, w, h) for {:?} over track {:?}, want {want:?}. The thumb's \
         height is height / total of the track, floored at {SCROLLBAR_MIN_THUMB_PX} and capped \
         at the track; its top travels above / (total - height) of the track less the thumb, \
         at most all of it",
        fields(bar.thumb),
        bar.rows,
        fields(bar.track)
    );
}

/// Asserts that `bar`'s thumb spans `top` to `top + h`, which a press case relies on.
fn premise_thumb(case: &str, bar: &ScrollbarGeometry, top: f64, h: f64) {
    assert!(
        close(bar.thumb, (826.0, top, 8.0, h)),
        "premise of {case}: the thumb for {:?} is {:?} as (x, y, w, h), and the case's presses \
         are placed against a thumb from {top} to {}, so they land elsewhere on the track than \
         the case means",
        bar.rows,
        fields(bar.thumb),
        top + h
    );
}

/// SB1: a window's thumb is its share of the track, and its top travels the track less itself.
///
/// 50 of 200 rows is a quarter of the 608 px track, 152 px; 75 rows above, half of the 150 that
/// can be above, puts its top half of the 456 px it can travel down. At 150 above the thumb's
/// bottom is the grid's, 660.
#[test]
fn a_window_projects_its_thumb_from_rows() {
    let first = bar("(200, 0, 50)", rows(200, 0, 50));
    assert!(
        close(first.track, (826.0, 52.0, 8.0, 608.0)),
        "(200, 0, 50): track {:?} as (x, y, w, h), want (826, 52, 8, 608): {SCROLLBAR_MARGIN_PX} \
         px in from the {PANE_W} px pane's right edge, {SCROLLBAR_THICKNESS_PX} px wide, and as \
         tall as the grid rectangle {GRID:?}. An x of 806 is measured from the grid's right edge",
        fields(first.track)
    );
    assert_thumb("(200, 0, 50)", &first, (826.0, 52.0, 8.0, 152.0));
    assert_thumb(
        "(200, 75, 50)",
        &bar("(200, 75, 50)", rows(200, 75, 50)),
        (826.0, 280.0, 8.0, 152.0),
    );
    assert_thumb(
        "(200, 150, 50)",
        &bar("(200, 150, 50)", rows(200, 150, 50)),
        (826.0, 508.0, 8.0, 152.0),
    );
}

/// SB2: a thumb the floor lifts still meets the track's ends at the document's ends.
///
/// 10 of 100,000 rows would be 0.06 px, which the floor lifts to 24; its top then travels the
/// 584 px left, so half-way is 344 and the last screen 636, whose bottom is the grid's.
#[test]
fn a_floored_thumb_travels_the_track_less_itself() {
    for (above, want_y) in [(0, 52.0), (49_995, 344.0), (99_990, 636.0)] {
        let case = format!("(100_000, {above}, 10)");
        assert_thumb(
            &case,
            &bar(&case, rows(100_000, above, 10)),
            (826.0, want_y, 8.0, 24.0),
        );
    }
}

/// SB3: rows above past the last screen, as a pane grown taller reports until its rows are
/// counted again, leave the thumb at the track's end rather than past it.
#[test]
fn a_window_past_its_last_screen_keeps_the_thumb_at_the_end() {
    assert_thumb(
        "(200, 180, 50)",
        &bar("(200, 180, 50)", rows(200, 180, 50)),
        (826.0, 508.0, 8.0, 152.0),
    );
}

/// SB4: a grid shorter than the floor gets a thumb exactly its track, not one that spills over
/// the pane below.
#[test]
fn a_short_grid_caps_the_thumb_at_its_track() {
    let grid = GridRect { h: 10.0, ..GRID };
    let short = bar_over("a 10 px grid", grid, rows(200, 0, 50));
    assert!(
        close(short.track, (826.0, 52.0, 8.0, 10.0)),
        "a 10 px grid: track {:?} as (x, y, w, h), want (826, 52, 8, 10), the grid's height",
        fields(short.track)
    );
    assert_thumb("a 10 px grid", &short, (826.0, 52.0, 8.0, 10.0));
}

/// SB5: no bar is drawn where there is nothing to scroll, no room for it, or no finite input,
/// and one is at the narrowest pane that holds it.
///
/// A pane 10 px wide puts the track at `-4`; 14 px, at `0`.
#[test]
fn degenerate_inputs_draw_no_bar() {
    let ordinary = rows(200, 0, 50);
    let cases: [(&str, f64, GridRect, ScrollRows); 9] = [
        (
            "a document that fits its window",
            PANE_W,
            GRID,
            rows(200, 0, 200),
        ),
        (
            "a window taller than its document",
            PANE_W,
            GRID,
            rows(50, 0, 60),
        ),
        ("an empty document", PANE_W, GRID, rows(0, 0, 0)),
        ("a window of no rows", PANE_W, GRID, rows(200, 0, 0)),
        ("a pane narrower than its gutter", 10.0, GRID, ordinary),
        (
            "a grid of no height",
            PANE_W,
            GridRect { h: 0.0, ..GRID },
            ordinary,
        ),
        ("a NaN pane width", f64::NAN, GRID, ordinary),
        (
            "a NaN grid height",
            PANE_W,
            GridRect {
                h: f64::NAN,
                ..GRID
            },
            ordinary,
        ),
        (
            "an infinite grid top",
            PANE_W,
            GridRect {
                y: f64::INFINITY,
                ..GRID
            },
            ordinary,
        ),
    ];
    for (case, pane_w, grid, rows) in cases {
        let got = ScrollbarGeometry::new(pane_w, grid, rows);
        assert!(
            got.is_none(),
            "{case}: ScrollbarGeometry::new({pane_w}, {grid:?}, {rows:?}) = {got:?}, want None; \
             a Some is a mark with nothing to scroll, outside the pane or at a non-finite place"
        );
    }

    let narrowest = ScrollbarGeometry::new(14.0, GRID, ordinary);
    assert!(
        narrowest.is_some_and(|bar| close(bar.track, (0.0, 52.0, 8.0, 608.0))),
        "a 14 px pane, which holds the {SCROLLBAR_THICKNESS_PX} px bar {SCROLLBAR_MARGIN_PX} px \
         from its right edge exactly: got {:?}, want a track of (0, 52, 8, 608). None means the \
         narrowness guard rejects a pane the bar fits",
        narrowest.map(|bar| fields(bar.track))
    );
}

/// SB6: the track and its strip lie wholly inside the pane's right padding gutter at every
/// width, so the bar never covers a glyph and costs the grid no column.
///
/// The constant relation comes first: widen the bar past the padding and the loop's bounds
/// could still hold while the track sat over text. The grid rectangle is held fixed, since the
/// bar's x depends on the pane's width alone.
#[test]
#[allow(
    clippy::assertions_on_constants,
    reason = "the test opens with a relation between production constants, the bar's thickness \
              plus its margin fitting inside the editor padding, which clippy const-folds and \
              reports as vacuous. Being true at compile time is the point: its value is the \
              message it carries the day the bar is widened past the gutter it hides in. Scoped \
              to this function, so a vacuous constant assertion elsewhere is still reported."
)]
fn the_bar_lies_wholly_inside_the_right_gutter() {
    assert!(
        SCROLLBAR_THICKNESS_PX + SCROLLBAR_MARGIN_PX <= EDITOR_PADDING_PX,
        "the bar is {SCROLLBAR_THICKNESS_PX} px wide {SCROLLBAR_MARGIN_PX} px in from the pane's \
         right edge, so it needs {} px of gutter, more than the {EDITOR_PADDING_PX} px of editor \
         padding: it would cover the last column of glyphs, or take a column from Neovim",
        SCROLLBAR_THICKNESS_PX + SCROLLBAR_MARGIN_PX
    );

    for pane_w in [100.0, 320.0, 840.0, 2500.0] {
        let Some(bar) = ScrollbarGeometry::new(pane_w, GRID, rows(200, 0, 50)) else {
            panic!(
                "a {pane_w} px pane showing 50 of 200 rows drew no bar, though every width here \
                 is wider than the gutter"
            )
        };
        let (track, strip) = (bar.track, bar.strip);
        assert!(
            track.x >= pane_w - EDITOR_PADDING_PX,
            "a {pane_w} px pane put the track's left edge at {}, left of the gutter's at {}: \
             over the grid rectangle, so over glyphs",
            track.x,
            pane_w - EDITOR_PADDING_PX
        );
        assert!(
            track.x + track.w <= pane_w,
            "a {pane_w} px pane put the track's right edge at {}, outside the pane",
            track.x + track.w
        );
        assert!(
            (strip.x + strip.w - pane_w).abs() <= EPS,
            "a {pane_w} px pane's strip ends at {}, want the pane's right edge: short of it, the \
             pointer at the pane's edge misses the bar; past it, the bar takes the next pane's \
             pointer",
            strip.x + strip.w
        );
    }
}

/// SB7: a row is the scroll that puts the thumb's top at a height, the projection's inverse,
/// clamped to the track and rounded to the nearest row.
///
/// On `(200, 75, 50)` the thumb travels 456 px from 52 for 150 rows: 280 is 75, 55 is 0.987
/// of a row. On `(100_000, 49_995, 10)` the floored thumb travels 584 px for 99,990 rows.
#[test]
fn a_row_inverts_the_thumbs_projection() {
    let mid = bar("(200, 75, 50)", rows(200, 75, 50));
    for (y, want) in [
        (52.0, 0),
        (280.0, 75),
        (508.0, 150),
        (0.0, 0),
        (1000.0, 150),
        (55.0, 1),
    ] {
        assert_eq!(
            mid.row(y),
            Some(want),
            "(200, 75, 50): row({y}) with the thumb travelling 52 to 508; want Some({want}), the \
             row in 0 to 150 whose scroll puts the thumb's top at {y}, clamped to the track and \
             rounded to the nearest"
        );
    }
    let floored = bar("(100_000, 49_995, 10)", rows(100_000, 49_995, 10));
    assert_eq!(
        floored.row(344.0),
        Some(49_995),
        "(100_000, 49_995, 10): row(344) with a 24 px thumb travelling 52 to 636; want \
         Some(49995), the half-way row the projection put the thumb's top at 344 for"
    );
}

/// SB8: no row is asked for from a thumb that fills its track, nor for a non-finite height.
#[test]
fn a_row_needs_a_movable_thumb_and_a_finite_top() {
    let short = bar_over(
        "a 10 px grid",
        GridRect { h: 10.0, ..GRID },
        rows(200, 0, 50),
    );
    assert_eq!(
        short.row(52.0),
        None,
        "a 10 px grid, whose thumb {:?} fills its track {:?}: row(52) must be None, since a \
         thumb with no travel cannot be dragged to any row",
        fields(short.thumb),
        fields(short.track)
    );
    let mid = bar("(200, 75, 50)", rows(200, 75, 50));
    for y in [f64::NAN, f64::INFINITY] {
        assert_eq!(
            mid.row(y),
            None,
            "(200, 75, 50): row({y}) must be None; a Some asks Neovim to scroll for a pointer at \
             no height"
        );
    }
}

/// SB9: a press on the thumb drags it, holding the pointer where it grabbed, whatever
/// `warps` says; the thumb's bottom edge is not on it.
#[test]
fn a_press_on_the_thumb_holds_it_where_it_was_grabbed() {
    let mid = bar("(200, 75, 50)", rows(200, 75, 50));
    premise_thumb("(200, 75, 50)", &mid, 280.0, 152.0);
    for (y, warps, want) in [
        (300.0, false, ScrollbarPress::Drag { grab: 20.0 }),
        (300.0, true, ScrollbarPress::Drag { grab: 20.0 }),
        (280.0, false, ScrollbarPress::Drag { grab: 0.0 }),
        (432.0, false, ScrollbarPress::Page { row: 125 }),
    ] {
        assert_eq!(
            mid.press(y, warps),
            Some(want),
            "(200, 75, 50), thumb from 280 to 432: press({y}, warps {warps}); want {want:?}. A \
             press on the thumb is a drag holding it y - 280 below its top; 432 is the thumb's \
             bottom edge, which is the track below it"
        );
    }
}

/// SB10: with `warps` unset, a track press pages one window height toward the press, stopping
/// at the first row and at the last screen, `total - height`.
#[test]
fn a_track_press_pages_with_warps_unset() {
    let mid = bar("(200, 75, 50)", rows(200, 75, 50));
    premise_thumb("(200, 75, 50)", &mid, 280.0, 152.0);
    let near_top = bar("(200, 20, 50)", rows(200, 20, 50));
    premise_thumb("(200, 20, 50)", &near_top, 112.8, 152.0);
    let near_end = bar("(200, 130, 50)", rows(200, 130, 50));
    premise_thumb("(200, 130, 50)", &near_end, 447.2, 152.0);
    let past_end = bar("(200, 180, 50)", rows(200, 180, 50));
    premise_thumb("(200, 180, 50)", &past_end, 508.0, 152.0);

    for (case, geometry, y, want) in [
        ("(200, 75, 50) above the thumb", &mid, 100.0, 25),
        ("(200, 75, 50) below the thumb", &mid, 500.0, 125),
        ("(200, 20, 50) above the thumb", &near_top, 60.0, 0),
        ("(200, 130, 50) below the thumb", &near_end, 640.0, 150),
        ("(200, 180, 50) above the thumb", &past_end, 100.0, 130),
    ] {
        assert_eq!(
            geometry.press(y, false),
            Some(ScrollbarPress::Page { row: want }),
            "{case}: press({y}, warps false) with the thumb at {}; want Page to row {want}, one \
             window of 50 rows toward the press from the rows above, kept within 0 to 150",
            geometry.thumb.y
        );
    }
}

/// SB11: with `warps` set, a track press jumps the thumb's middle to the press and holds it
/// there, its row clamped to the document's ends.
///
/// The 152 px thumb's middle is 76 below its top: a press at 500 puts its top at 424, row
/// 122.4 of 150.
#[test]
fn a_track_press_jumps_with_warps_set() {
    let mid = bar("(200, 75, 50)", rows(200, 75, 50));
    premise_thumb("(200, 75, 50)", &mid, 280.0, 152.0);
    for (y, want) in [(500.0, 122), (60.0, 0), (659.0, 150)] {
        assert_eq!(
            mid.press(y, true),
            Some(ScrollbarPress::Jump {
                row: want,
                grab: 76.0
            }),
            "(200, 75, 50), thumb from 280 to 432: press({y}, warps true); want a Jump to row \
             {want} grabbing 76 px, the thumb's middle. A Page means warps is not read; another \
             grab or row means the thumb's top is not put 76 above the press"
        );
    }
}

/// SB12: a press above the track, at or below its bottom edge, or at no height asks for
/// nothing, under either `warps`.
#[test]
fn a_press_off_the_track_does_nothing() {
    let mid = bar("(200, 75, 50)", rows(200, 75, 50));
    for warps in [false, true] {
        for y in [51.9, 660.0, f64::NAN, f64::NEG_INFINITY] {
            assert_eq!(
                mid.press(y, warps),
                None,
                "(200, 75, 50), track from 52 to 660: press({y}, warps {warps}) must be None; a \
                 Some scrolls for a press on the statusbar strip, the next pane or no height"
            );
        }
    }
}

/// SB13: the strip runs from the track's left edge to the pane's, over the track's height,
/// its right and bottom edges excluded; with SB15's `held` it is the hover rule.
#[test]
fn the_strip_runs_from_the_track_to_the_panes_edge() {
    let mid = bar("(200, 75, 50)", rows(200, 75, 50));
    assert!(
        close(mid.strip, (826.0, 52.0, 14.0, 608.0)),
        "(200, 75, 50): strip {:?} as (x, y, w, h), want (826, 52, 14, 608): from the track's \
         left edge to the {PANE_W} px pane's right edge, as tall as the track",
        fields(mid.strip)
    );
    for (x, y, want) in [
        (826.0, 52.0, true),
        (833.0, 300.0, true),
        (839.9, 659.9, true),
        (825.9, 300.0, false),
        (840.0, 300.0, false),
        (830.0, 51.9, false),
        (830.0, 660.0, false),
    ] {
        assert_eq!(
            mid.is_on_strip(x, y),
            want,
            "is_on_strip({x}, {y}) against the strip from x 826 to 840 and y 52 to 660, right \
             and bottom edges excluded; want {want}. A false inside misses the bar's hover and \
             press; a true outside takes the grid's or the next pane's pointer"
        );
    }
}

/// SB14: a drag asks for the latest row the pointer moved to once a frame, never twice for one
/// row and never for the row it last asked for, a jump's row included.
#[test]
fn a_drag_asks_for_the_latest_row_once_a_frame() {
    let mut drag = ScrollbarDrag::new(20.0, None);
    assert!(
        (drag.grab() - 20.0).abs() <= EPS && drag.sent().is_none(),
        "ScrollbarDrag::new(20, None): grab {} and sent {:?}, want 20 and None",
        drag.grab(),
        drag.sent()
    );
    assert_eq!(
        drag.frame(),
        None,
        "a fresh drag's first frame must ask for nothing; a Some asks for a row the pointer has \
         not moved to"
    );
    drag.move_to(5);
    drag.move_to(9);
    assert_eq!(
        drag.frame(),
        Some(9),
        "after moves to 5 then 9, the frame must ask for 9, the latest; 5 asks for a row the \
         pointer has left, None for none"
    );
    assert_eq!(
        drag.sent(),
        Some(9),
        "the row the frame asked for, 9, must be sent"
    );
    assert_eq!(
        drag.frame(),
        None,
        "a second frame with no move since must ask for nothing; Some(9) repeats the request"
    );
    drag.move_to(9);
    assert_eq!(
        drag.frame(),
        None,
        "a move to 9, the row sent, must leave nothing for the frame to ask for"
    );
    drag.move_to(12);
    assert_eq!(
        drag.frame(),
        Some(12),
        "after a move to 12 with 9 sent, the frame must ask for 12"
    );

    let mut jumped = ScrollbarDrag::new(76.0, Some(122));
    assert_eq!(
        jumped.sent(),
        Some(122),
        "ScrollbarDrag::new(76, Some(122)), a jump's drag: sent must be the jump's row, 122"
    );
    jumped.move_to(122);
    assert_eq!(
        jumped.frame(),
        None,
        "a jump's drag moved to 122, the row the jump asked for: the frame must ask for nothing"
    );
    jumped.move_to(123);
    assert_eq!(
        jumped.frame(),
        Some(123),
        "a jump's drag moved to 123: the frame must ask for 123"
    );
}

/// SB15: the bars' opacity follows GTK 4's overlay indicators: always shown with overlay
/// scrolling unset, shown while held and for two seconds after the last activity, then fading
/// over one second as `(1 - t)^3`, or vanishing at once with animations unset.
///
/// Half-way through the fade `(1 - 0.5)^3` is 0.125, three-quarters 0.015625.
#[test]
fn an_overlay_bar_shows_then_fades_as_gtks_indicators_do() {
    for animate in [false, true] {
        for elapsed in [0, 2_500_000, i64::MAX] {
            let got = scrollbar_alpha(false, false, elapsed, animate);
            assert!(
                (got - 1.0).abs() <= EPS,
                "overlay unset, not held, {elapsed} us after the last activity, animate \
                 {animate}: alpha {got}, want 1. A bar that is no overlay always shows"
            );
        }
        let got = scrollbar_alpha(true, true, i64::MAX, animate);
        assert!(
            (got - 1.0).abs() <= EPS,
            "overlay, held, {} us after the last activity, animate {animate}: alpha {got}, want \
             1. A bar under the pointer or a held thumb shows however long ago its last activity",
            i64::MAX
        );
    }

    for (animate, elapsed, want) in [
        (true, -5, 1.0),
        (true, 0, 1.0),
        (true, 1_999_999, 1.0),
        (true, 2_000_000, 1.0),
        (true, 2_500_000, 0.125),
        (true, 2_750_000, 0.015_625),
        (true, 3_000_000, 0.0),
        (true, 3_000_001, 0.0),
        (true, i64::MAX, 0.0),
        (false, 1_999_999, 1.0),
        (false, 2_000_000, 0.0),
        (false, 2_500_000, 0.0),
    ] {
        let got = scrollbar_alpha(true, false, elapsed, animate);
        assert!(
            (got - want).abs() <= EPS,
            "overlay, not held, {elapsed} us after the last activity, animate {animate}: alpha \
             {got}, want {want}. The bar shows fully for 2,000,000 us, then fades to 0 over \
             1,000,000 us as (1 - t)^3, or drops to 0 at once with animate unset"
        );
    }
}

/// SB16: the thumb is a neutral grey blended over the editor's own background at the bars'
/// opacity, so it reads on a light colorscheme and a dark one alike, and is the background
/// once faded out.
///
/// The light row comes first: a blend toward black rather than toward the background moves it
/// from `#c3c3c3` to `#3a3a3a`, while the dark row barely moves.
#[test]
fn the_thumb_is_the_grey_over_the_background_at_the_bars_opacity() {
    let grey = |v: u8| Rgb { r: v, g: v, b: v };
    for (bg, alpha, want) in [
        (0xfa, 1.0, 0xc3),
        (0x1e, 1.0, 0x4a),
        (0xfa, 0.5, 0xdf),
        (0x1e, 0.5, 0x34),
        (0xfa, 0.0, 0xfa),
    ] {
        let got = scrollbar_thumb_color(grey(bg), alpha);
        assert_eq!(
            got,
            grey(want),
            "scrollbar_thumb_color(#{bg:02x}{bg:02x}{bg:02x}, {alpha}) = {got:?}, want \
             #{want:02x}{want:02x}{want:02x}: grey 128 blended over the background at 0.45 \
             times the bars' opacity. At opacity 0 the thumb must be the background itself"
        );
    }
}

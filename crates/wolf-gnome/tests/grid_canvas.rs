//! Paint tests for `wolf_gnome::grid_canvas::GridCanvas`, an editor pane's backing surface.
//!
//! Each case builds `wolf_core::GridFrame`s by hand, brings a canvas up to each with `update`
//! (scale 1.0) and blits it with `paint` onto an offscreen ARGB32 `ImageSurface` pre-filled
//! with the editor background. No display and no Neovim.
//!
//! Every colour is a constant of this file. Two frames differ in row 1 alone, with row versions
//! that say so, so a canvas that repaints only the moved row can be told from one that repaints
//! none or all of them, both by the rows `update` returns and by the pixels.
//!
//! Premises, each asserted where it is used: the two frames' row 1 paints differently, and
//! highlight 1's background is further from the editor's than [`BLIT_TOLERANCE`].

use cairo::{Context, Format, ImageSurface};

use wolf_core::{Cell, DefaultColors, Grid, GridFrame, HighlightTable, HlAttr, Rgb};
use wolf_gnome::grid_canvas::GridCanvas;
use wolf_gnome::CellMetrics;

/// Pinned family, the one the devShell's `FONTCONFIG_FILE` exposes.
const FONT_FAMILY: &str = "DejaVu Sans Mono";
/// Font size, in points.
const FONT_SIZE_PT: f64 = 16.0;
/// The shipped default line height.
const LINE_HEIGHT_PERCENT: f64 = 180.0;

/// The grid every case paints, and another with the same cells and versions.
const GRID: u64 = 2;
const OTHER_GRID: u64 = 3;

/// The grid's size in cells.
const COLS: usize = 6;
const ROWS: usize = 3;

/// Each row's letters, ending in a space so no glyph's ink reaches the grid's right edge.
const FRAME1_ROWS: [&str; ROWS] = ["abcde ", "fghij ", "klmno "];
/// [`FRAME1_ROWS`] with row 1's letters replaced.
const FRAME2_ROW1: &str = "vwxyz ";
/// The row that changes between the frames, and the column of it on [`HL_ID`].
const MOVED_ROW: usize = 1;
const HL_COL: usize = 2;

/// The highlight id of one cell of row 1.
const HL_ID: u64 = 1;

/// Where every blit lands on its surface: whole pixels, so canvas pixels map 1:1.
const ORIGIN: f64 = 8.0;
/// Surface margin right of and below the grid, in pixels.
const MARGIN: f64 = 8.0;

/// The editor's default colours.
const EDITOR_FG: Rgb = Rgb {
    r: 220,
    g: 220,
    b: 200,
};
const EDITOR_BG: Rgb = Rgb {
    r: 30,
    g: 40,
    b: 60,
};
/// A second default background, for the case that changes it.
const OTHER_EDITOR_BG: Rgb = Rgb {
    r: 90,
    g: 20,
    b: 20,
};
/// Highlight [`HL_ID`]'s vivid background and its foreground.
const HL_BG: Rgb = Rgb { r: 0, g: 200, b: 0 };
const HL_FG: Rgb = Rgb { r: 0, g: 0, b: 0 };

/// How far, per channel, a blitted pixel may sit from the same pixel painted by
/// `wolf_gnome::paint`: the canvas composites onto an `RGB24` surface and `paint` onto an
/// `ARGB32` one, which pixman may round apart. Unmeasured when written.
const BLIT_TOLERANCE: u8 = 2;

/// A pixel's `(r, g, b)`.
type Rgb8 = (u8, u8, u8);

/// A pixel that differs between two surfaces: its `(x, y)`, then each surface's value.
type Mismatch = ((usize, usize), Rgb8, Rgb8);

/// A painted surface's pixels, copied out.
struct Painted {
    data: Vec<u8>,
    stride: usize,
    width: usize,
    height: usize,
}

impl Painted {
    /// The `(r, g, b)` at `(x, y)`; ARGB32 is `B, G, R, A` in memory on little-endian hosts.
    fn pixel(&self, x: usize, y: usize) -> Rgb8 {
        let i = y * self.stride + x * 4;
        (self.data[i + 2], self.data[i + 1], self.data[i])
    }

    /// Each pixel of `span` whose channels differ from `other`'s by more than `tolerance`,
    /// with both values, at most eight of them, and the largest channel difference in `span`.
    fn differences(&self, other: &Painted, span: Span, tolerance: u8) -> (Vec<Mismatch>, u8) {
        let mut worst = 0;
        let mut found = Vec::new();
        for (x, y) in span.points() {
            let (a, b) = (self.pixel(x, y), other.pixel(x, y));
            let diff =
                a.0.abs_diff(b.0)
                    .max(a.1.abs_diff(b.1))
                    .max(a.2.abs_diff(b.2));
            worst = worst.max(diff);
            if diff > tolerance && found.len() < 8 {
                found.push(((x, y), a, b));
            }
        }
        (found, worst)
    }
}

/// A half-open rectangle of surface pixels: `x0 <= x < x1`, `y0 <= y < y1`.
#[derive(Clone, Copy, Debug)]
struct Span {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

impl Span {
    fn points(self) -> impl Iterator<Item = (usize, usize)> {
        (self.y0..self.y1).flat_map(move |y| (self.x0..self.x1).map(move |x| (x, y)))
    }
}

/// Measures the cell on a throwaway surface, as `paint_golden.rs` does.
fn metrics() -> CellMetrics {
    let probe = ImageSurface::create(Format::ARgb32, 1, 1).expect("probe surface");
    let cr = Context::new(&probe).expect("probe context");
    CellMetrics::for_font(&cr, FONT_FAMILY, FONT_SIZE_PT, LINE_HEIGHT_PERCENT)
}

/// The editor defaults over `background`, with [`HL_ID`] defined.
fn highlights_over(background: Rgb) -> HighlightTable {
    let mut table = HighlightTable::new();
    table.set_defaults(DefaultColors {
        fg: Some(EDITOR_FG),
        bg: Some(background),
        special: None,
    });
    table.define(
        HL_ID,
        HlAttr {
            fg: Some(HL_FG),
            bg: Some(HL_BG),
            ..HlAttr::default()
        },
    );
    table
}

fn highlights() -> HighlightTable {
    highlights_over(EDITOR_BG)
}

/// Writes `text` into row `row` of `frame`, one char per cell, the cell at [`HL_COL`] of row
/// [`MOVED_ROW`] on [`HL_ID`].
fn write_row(frame: &mut GridFrame, row: usize, text: &str) {
    for (col, ch) in text.chars().enumerate() {
        let hl_id = if row == MOVED_ROW && col == HL_COL {
            HL_ID
        } else {
            0
        };
        frame.grid.set_cell(
            row,
            col,
            Cell {
                text: ch.to_string(),
                hl_id,
            },
        );
    }
}

/// [`FRAME1_ROWS`] at version 1.
fn frame1() -> GridFrame {
    let mut frame = GridFrame::new(Grid::new(COLS, ROWS), 1);
    for (row, text) in FRAME1_ROWS.iter().enumerate() {
        write_row(&mut frame, row, text);
    }
    frame
}

/// [`frame1`] with row [`MOVED_ROW`] replaced, and its version and the stamp at 2.
fn frame2() -> GridFrame {
    let mut frame = frame1();
    write_row(&mut frame, MOVED_ROW, FRAME2_ROW1);
    frame.row_versions = vec![1, 2, 1];
    frame.stamp = 2;
    frame
}

/// The grid's extent on a surface, at [`ORIGIN`].
fn grid_span(metrics: &CellMetrics) -> Span {
    Span {
        x0: ORIGIN as usize,
        x1: (ORIGIN + COLS as f64 * metrics.cell_w).ceil() as usize,
        y0: ORIGIN as usize,
        y1: (ORIGIN + ROWS as f64 * metrics.cell_h).ceil() as usize,
    }
}

/// Row `row`'s extent on a surface, at [`ORIGIN`].
fn row_span(metrics: &CellMetrics, row: usize) -> Span {
    Span {
        y0: (ORIGIN + row as f64 * metrics.cell_h).floor() as usize,
        y1: (ORIGIN + (row + 1) as f64 * metrics.cell_h).ceil() as usize,
        ..grid_span(metrics)
    }
}

/// A surface holding the grid at [`ORIGIN`] with [`MARGIN`], filled with `highlights`'
/// default background, and a context on it.
fn target(metrics: &CellMetrics, highlights: &HighlightTable) -> (ImageSurface, Context) {
    let width = (ORIGIN + COLS as f64 * metrics.cell_w + MARGIN).ceil() as i32;
    let height = (ORIGIN + ROWS as f64 * metrics.cell_h + MARGIN).ceil() as i32;
    let surface = ImageSurface::create(Format::ARgb32, width, height).expect("render surface");
    let cr = Context::new(&surface).expect("render context");
    let bg = highlights
        .resolve(0)
        .bg
        .expect("the test's highlights set a background");
    cr.set_source_rgb(
        f64::from(bg.r) / 255.0,
        f64::from(bg.g) / 255.0,
        f64::from(bg.b) / 255.0,
    );
    cr.paint().expect("background fill");
    (surface, cr)
}

/// The pixels of `surface`, once `cr` is dropped.
fn pixels(mut surface: ImageSurface, cr: Context) -> Painted {
    drop(cr);
    surface.flush();
    let stride = surface.stride() as usize;
    let width = surface.width() as usize;
    let height = surface.height() as usize;
    let data = surface.data().expect("surface data").to_vec();
    Painted {
        data,
        stride,
        width,
        height,
    }
}

/// Brings `canvas` up to grid `grid`'s `frame` and blits it at [`ORIGIN`] onto a fresh
/// [`target`], returning the rows `update` repainted and the pixels.
fn paint(
    canvas: &mut GridCanvas,
    grid: u64,
    frame: &GridFrame,
    highlights: &HighlightTable,
    metrics: &CellMetrics,
) -> (Vec<usize>, Painted) {
    let (surface, cr) = target(metrics, highlights);
    let rows = canvas.update(&cr, grid, frame, highlights, metrics, 1.0);
    canvas.paint(&cr, ORIGIN, ORIGIN);
    (rows, pixels(surface, cr))
}

#[test]
fn update_paints_every_row_then_none_then_the_moved_row() {
    let metrics = metrics();
    let highlights = highlights();
    let (frame1, frame2) = (frame1(), frame2());
    let mut canvas = GridCanvas::new();

    let (first, _) = paint(&mut canvas, GRID, &frame1, &highlights, &metrics);
    assert_eq!(
        first,
        vec![0, 1, 2],
        "a new canvas's first update should repaint every row of the {ROWS}-row frame; got \
         {first:?}"
    );
    let (repeat, _) = paint(&mut canvas, GRID, &frame1, &highlights, &metrics);
    assert_eq!(
        repeat,
        Vec::<usize>::new(),
        "the same frame again, versions {:?}, should repaint no row; got {repeat:?}. [0, 1, 2] \
         means the canvas ignores what it painted and repaints every update",
        frame1.row_versions
    );
    let (moved, _) = paint(&mut canvas, GRID, &frame2, &highlights, &metrics);
    assert_eq!(
        moved,
        vec![MOVED_ROW],
        "versions {:?} after {:?} should repaint row {MOVED_ROW} alone; got {moved:?}",
        frame2.row_versions,
        frame1.row_versions
    );
}

#[test]
fn an_incremental_repaint_blits_what_a_fresh_canvas_blits() {
    let metrics = metrics();
    let highlights = highlights();
    let (frame1, frame2) = (frame1(), frame2());

    let mut incremental = GridCanvas::new();
    let (_, before) = paint(&mut incremental, GRID, &frame1, &highlights, &metrics);
    let (_, after) = paint(&mut incremental, GRID, &frame2, &highlights, &metrics);
    let (_, fresh) = paint(&mut GridCanvas::new(), GRID, &frame2, &highlights, &metrics);
    assert_eq!(
        (after.width, after.height),
        (fresh.width, fresh.height),
        "both targets are sized from the same metrics"
    );

    let row = row_span(&metrics, MOVED_ROW);
    let (premise, _) = before.differences(&fresh, row, 0);
    assert!(
        !premise.is_empty(),
        "premise: row {MOVED_ROW} of the first frame ({:?}) and of the second ({FRAME2_ROW1:?}) \
         blit the same pixels in {row:?}, so this test cannot tell a repainted row from a stale \
         one",
        FRAME1_ROWS[MOVED_ROW]
    );

    let all = Span {
        x0: 0,
        x1: fresh.width,
        y0: 0,
        y1: fresh.height,
    };
    let (mismatches, worst) = after.differences(&fresh, all, 0);
    assert!(
        mismatches.is_empty(),
        "a canvas brought from the first frame to the second blits pixels a fresh canvas of the \
         second does not: largest channel difference {worst}, first mismatches as ((x, y), \
         incremental, fresh) {mismatches:?}. Mismatches inside {row:?} mean row {MOVED_ROW} kept \
         the first frame's paint; mismatches elsewhere mean a row it did not repaint changed"
    );
}

#[test]
fn the_blit_matches_paint_of_the_same_grid() {
    let metrics = metrics();
    let highlights = highlights();
    let frame1 = frame1();

    let gap = EDITOR_BG.g.abs_diff(HL_BG.g);
    assert!(
        gap > BLIT_TOLERANCE,
        "premise: highlight {HL_ID}'s background {HL_BG:?} sits {gap} from the editor's \
         {EDITOR_BG:?} in green, within the tolerance {BLIT_TOLERANCE}, so a misplaced blit of its \
         cell could pass"
    );

    let (_, blitted) = paint(&mut GridCanvas::new(), GRID, &frame1, &highlights, &metrics);
    let (surface, cr) = target(&metrics, &highlights);
    cr.translate(ORIGIN, ORIGIN);
    wolf_gnome::paint(&cr, &frame1.grid, &highlights, &metrics);
    let painted = pixels(surface, cr);

    let span = grid_span(&metrics);
    let (mismatches, worst) = blitted.differences(&painted, span, BLIT_TOLERANCE);
    assert!(
        mismatches.is_empty(),
        "the canvas's blit of the frame differs from `paint` of the same grid by up to {worst} per \
         channel in {span:?}, over the tolerance {BLIT_TOLERANCE}; first mismatches as ((x, y), \
         blit, paint) {mismatches:?}. Differences along highlight {HL_ID}'s cell edges mean the \
         blit is offset from the grid's origin"
    );
}

#[test]
fn a_new_default_background_repaints_every_row() {
    let metrics = metrics();
    let frame1 = frame1();
    let mut canvas = GridCanvas::new();

    let (first, _) = paint(&mut canvas, GRID, &frame1, &highlights(), &metrics);
    assert_eq!(
        first,
        vec![0, 1, 2],
        "a new canvas's first update should repaint every row; got {first:?}"
    );
    let other = highlights_over(OTHER_EDITOR_BG);
    let (second, _) = paint(&mut canvas, GRID, &frame1, &other, &metrics);
    assert_eq!(
        second,
        vec![0, 1, 2],
        "the same frame under a default background of {OTHER_EDITOR_BG:?} rather than \
         {EDITOR_BG:?} should repaint every row, since each row paints over it; got {second:?}. \
         [] means the canvas keeps rows painted over the old background"
    );
}

#[test]
fn another_grid_with_equal_versions_repaints_every_row() {
    let metrics = metrics();
    let highlights = highlights();
    let frame1 = frame1();
    let mut canvas = GridCanvas::new();

    let (first, _) = paint(&mut canvas, GRID, &frame1, &highlights, &metrics);
    assert_eq!(
        first,
        vec![0, 1, 2],
        "a new canvas's first update should repaint every row; got {first:?}"
    );
    let (second, _) = paint(&mut canvas, OTHER_GRID, &frame1, &highlights, &metrics);
    assert_eq!(
        second,
        vec![0, 1, 2],
        "a frame of grid {OTHER_GRID} after one of grid {GRID}, with equal row versions {:?}, \
         should repaint every row; got {second:?}. [] means the canvas takes equal versions of \
         another grid for its own rows",
        frame1.row_versions
    );
}

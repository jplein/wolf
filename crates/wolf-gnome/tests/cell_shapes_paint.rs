//! Offscreen pixel tests of the characters `wolf_gnome::paint` draws from code rather than from
//! the font ([Cells drawn from code](specs/architecture.md#cells-drawn-from-code)): at the
//! shipped 180 % line height each fills its whole cell, so lines and blocks join across cell and
//! row boundaries, and underline and strikethrough still draw over them.
//!
//! One hand-built snapshot, white on black, is painted onto an ARGB32 `ImageSurface` at scale 1
//! with its origin at (0, 0), in the pinned `DejaVu Sans Mono` at 16 pt:
//!
//! - row 0: `│` at 0, `█` at 2, `╭─╮` at 4–6, `▀` at 8, `⡙` at 10, U+E0B0 at 12, `░▒▓` at 14–16,
//!   `⠉` underlined in green at 18 and `⠉` struck through at 20, spaces between;
//! - row 1: `│` at 0, 4 and 6, `▄` at 8;
//! - row 2: `│` at 0.
//!
//! A cell's pixel edges are `X(c)` and `Y(r)`, its device-space edge `v` moved to
//! `floor(v + 0.5)`, the rule the painter snaps by. "fg" and "bg" are those colours within
//! [`TOLERANCE`] per channel.
//!
//! Premises, asserted before the assertions that rest on them: the cell is taller than the
//! font's glyph box, so a glyph drawn from the font cannot reach the cell's edges; and the arrow's
//! cell starts off a whole pixel, so an unsnapped left edge would blend.

use cairo::{Context, Format, ImageSurface};

use wolf_core::{Cell, DefaultColors, HlAttr, Rgb, Snapshot};
use wolf_gnome::{paint, CellMetrics};

/// Pinned family, the one the devShell's `FONTCONFIG_FILE` exposes.
const FONT_FAMILY: &str = "DejaVu Sans Mono";
/// Font size, in points.
const FONT_SIZE_PT: f64 = 16.0;
/// The shipped default line height, which makes the cell taller than the glyph box.
const LINE_HEIGHT_PERCENT: f64 = 180.0;

/// The fixture's grid size.
const COLS: usize = 22;
const ROWS: usize = 3;

const FG: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};
const BG: Rgb = Rgb { r: 0, g: 0, b: 0 };
/// The underlined cell's `special`, which its underline is drawn in.
const GREEN: Rgb = Rgb { r: 0, g: 255, b: 0 };

/// The highlights of the decorated cells; neither is an index asserted on.
const UNDERLINED_HL: u64 = 5;
const STRUCK_HL: u64 = 9;

/// How far a pixel may sit from an exact colour, per channel.
const TOLERANCE: u8 = 2;

/// A pixel's `(r, g, b)`.
type Rgb8 = (u8, u8, u8);

const FG8: Rgb8 = (FG.r, FG.g, FG.b);
const BG8: Rgb8 = (BG.r, BG.g, BG.b);
const GREEN8: Rgb8 = (GREEN.r, GREEN.g, GREEN.b);

/// The fixture's cells other than spaces, as `(col, row, text, hl_id)`.
const FIXTURE: [(usize, usize, &str, u64); 18] = [
    (0, 0, "│", 0),
    (2, 0, "█", 0),
    (4, 0, "╭", 0),
    (5, 0, "─", 0),
    (6, 0, "╮", 0),
    (8, 0, "▀", 0),
    (10, 0, "\u{2859}", 0),
    (12, 0, "\u{E0B0}", 0),
    (14, 0, "░", 0),
    (15, 0, "▒", 0),
    (16, 0, "▓", 0),
    (18, 0, "\u{2809}", UNDERLINED_HL),
    (20, 0, "\u{2809}", STRUCK_HL),
    (0, 1, "│", 0),
    (4, 1, "│", 0),
    (6, 1, "│", 0),
    (8, 1, "▄", 0),
    (0, 2, "│", 0),
];

fn fixture_snapshot() -> Snapshot {
    let mut snap = Snapshot::new(COLS, ROWS);
    snap.highlights.set_defaults(DefaultColors {
        fg: Some(FG),
        bg: Some(BG),
        special: None,
    });
    snap.highlights.define(
        UNDERLINED_HL,
        HlAttr {
            underline: true,
            special: Some(GREEN),
            ..HlAttr::default()
        },
    );
    snap.highlights.define(
        STRUCK_HL,
        HlAttr {
            strikethrough: true,
            ..HlAttr::default()
        },
    );
    let grid = snap.grid_mut(1);
    for row in 0..ROWS {
        for col in 0..COLS {
            grid.set_cell(
                row,
                col,
                Cell {
                    text: " ".to_owned(),
                    hl_id: 0,
                },
            );
        }
    }
    for (col, row, text, hl_id) in FIXTURE {
        grid.set_cell(
            row,
            col,
            Cell {
                text: text.to_owned(),
                hl_id,
            },
        );
    }
    snap
}

/// The fixture painted, with the metrics it was painted at.
struct Painted {
    data: Vec<u8>,
    stride: usize,
    cell_w: f64,
    cell_h: f64,
}

impl Painted {
    /// The `(r, g, b)` at `(x, y)`; ARGB32 is `B, G, R, A` in memory on little-endian hosts.
    fn pixel(&self, x: usize, y: usize) -> Rgb8 {
        let i = y * self.stride + x * 4;
        (self.data[i + 2], self.data[i + 1], self.data[i])
    }

    /// Cell column `col`'s left pixel edge.
    fn x(&self, col: usize) -> usize {
        snap(col as f64 * self.cell_w)
    }

    /// Cell row `row`'s top pixel edge.
    fn y(&self, row: usize) -> usize {
        snap(row as f64 * self.cell_h)
    }

    fn is(&self, x: usize, y: usize, colour: Rgb8) -> bool {
        within(self.pixel(x, y), colour)
    }

    /// The rows of column `x`, between `y0` and `y1`, that are fg.
    fn fg_rows(&self, x: usize, y0: usize, y1: usize) -> Vec<usize> {
        (y0..y1).filter(|&y| self.is(x, y, FG8)).collect()
    }

    /// The columns of row `y`, between `x0` and `x1`, that are fg.
    fn fg_columns(&self, y: usize, x0: usize, x1: usize) -> Vec<usize> {
        (x0..x1).filter(|&x| self.is(x, y, FG8)).collect()
    }
}

/// `v`, a device coordinate, moved to the nearest pixel edge, a half rounding up.
fn snap(v: f64) -> usize {
    (v + 0.5).floor() as usize
}

fn within(a: Rgb8, b: Rgb8) -> bool {
    a.0.abs_diff(b.0) <= TOLERANCE
        && a.1.abs_diff(b.1) <= TOLERANCE
        && a.2.abs_diff(b.2) <= TOLERANCE
}

/// Measures the cell on a throwaway surface, as `paint_golden.rs` does, asserting the premise
/// every case rests on.
fn metrics() -> CellMetrics {
    let probe = ImageSurface::create(Format::ARgb32, 1, 1).expect("probe surface");
    let cr = Context::new(&probe).expect("probe context");
    let metrics = CellMetrics::for_font(&cr, FONT_FAMILY, FONT_SIZE_PT, LINE_HEIGHT_PERCENT);
    assert!(
        metrics.cell_h > metrics.ascent + metrics.descent,
        "premise: at {LINE_HEIGHT_PERCENT} % the cell height {} must exceed the glyph box, \
         ascent {} plus descent {}, or a font's glyph could reach the cell's edges and these \
         cases could not tell it from a shape drawn from code",
        metrics.cell_h,
        metrics.ascent,
        metrics.descent
    );
    metrics
}

/// Paints the fixture onto a surface exactly `COLS × ROWS` cells, rounded up.
fn painted() -> Painted {
    let metrics = metrics();
    let width = (metrics.cell_w * COLS as f64).ceil() as i32;
    let height = (metrics.cell_h * ROWS as f64).ceil() as i32;
    let mut surface = ImageSurface::create(Format::ARgb32, width, height).expect("render surface");
    let cr = Context::new(&surface).expect("render context");
    let snap = fixture_snapshot();
    paint(&cr, snap.active_grid(), &snap.highlights, &metrics);
    drop(cr);
    surface.flush();
    let stride = surface.stride() as usize;
    let data = surface.data().expect("surface data").to_vec();
    Painted {
        data,
        stride,
        cell_w: metrics.cell_w,
        cell_h: metrics.cell_h,
    }
}

/// B1.
#[test]
fn a_vertical_line_runs_unbroken_through_three_rows() {
    let p = painted();
    let (x0, x1) = (p.x(0), p.x(1));
    let middle = (p.y(0) + p.y(1)) / 2;
    let columns = p.fg_columns(middle, x0, x1);
    assert!(
        !columns.is_empty() && 2 * columns.len() < x1 - x0,
        "│ in cell (0, 0) must be a stroke at least a pixel and under half the cell wide: at its \
         middle row {middle}, {} of the cell's columns {x0}..{x1} are fg ({columns:?}). None \
         means no solid stroke, as an antialiased font glyph draws; half or more means a wider \
         shape",
        columns.len()
    );
    let (top, bottom) = (p.y(0), p.y(3));
    for &x in &columns {
        let gaps: Vec<(usize, Rgb8)> = (top..bottom)
            .filter(|&y| !p.is(x, y, FG8))
            .map(|y| (y, p.pixel(x, y)))
            .take(8)
            .collect();
        assert!(
            gaps.is_empty(),
            "column {x} of the stacked │ must be fg in every row {top}..{bottom}, across the row \
             boundaries at {} and {}; these rows are not (row, colour, first 8): {gaps:?}. A \
             run of bg at the top and bottom of each cell means the line keeps to the glyph box; \
             a lone row at a boundary means a cell's edge was not snapped or its clip is short",
            p.y(1),
            p.y(2)
        );
    }
}

/// B2.
#[test]
fn a_full_block_fills_its_cell_to_every_edge() {
    let p = painted();
    let (x0, x1, y0, y1) = (p.x(2), p.x(3), p.y(0), p.y(1));
    let unfilled: Vec<((usize, usize), Rgb8)> = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| !p.is(x, y, FG8))
        .map(|(x, y)| ((x, y), p.pixel(x, y)))
        .take(8)
        .collect();
    assert!(
        unfilled.is_empty(),
        "█ must make every pixel of cell (2, 0), {x0}..{x1} × {y0}..{y1}, fg; these are not \
         ((x, y), colour, first 8): {unfilled:?}. Bg rows at the top and bottom mean the block \
         keeps to the glyph box; one bg column or row at an edge means the edge was not snapped \
         or the clip is short"
    );
    let middle = (y0 + y1) / 2;
    for x in [x0 - 1, x1] {
        assert!(
            p.is(x, middle, BG8),
            "the pixel ({x}, {middle}) beside █'s cell, in a space's cell, must be bg, not {:?}: \
             fg there means the block spills past its cell",
            p.pixel(x, middle)
        );
    }
}

/// B3.
#[test]
fn a_rounded_box_meets_its_lines() {
    let p = painted();
    let (y0, y1) = (p.y(0), p.y(1));
    for (col, joint) in [(5, "╭ meets ─"), (6, "─ meets ╮")] {
        let edge = p.x(col);
        let left = p.fg_rows(edge - 1, y0, y1);
        let right = p.fg_rows(edge, y0, y1);
        assert!(
            !left.is_empty() && left == right,
            "{joint}: the fg rows of column {} (left of the cell edge) and of column {edge} \
             (right of it) must be the same, non-empty: they are {left:?} and {right:?}. A \
             difference means the stroke changes height or stops short at the boundary",
            edge - 1
        );
    }
    let boundary = p.y(1);
    for (col, joint) in [(4, "╭ meets │"), (6, "╮ meets │")] {
        let (x0, x1) = (p.x(col), p.x(col + 1));
        let above = p.fg_columns(boundary - 1, x0, x1);
        let below = p.fg_columns(boundary, x0, x1);
        assert!(
            !above.is_empty() && above == below,
            "{joint}: in columns {x0}..{x1}, the fg pixels of row {} (bottom of row 0) and of \
             row {boundary} (top of row 1) must be the same, non-empty: they are {above:?} and \
             {below:?}. Empty above means the corner stops short of its cell's bottom edge; a \
             difference means the corner's stroke and the line's are not aligned",
            boundary - 1
        );
    }
}

/// B4.
#[test]
fn upper_and_lower_halves_meet_with_no_seam() {
    let p = painted();
    let (x0, x1) = (p.x(8), p.x(9));
    let (top, boundary, bottom) = (p.y(0), p.y(1), p.y(2));
    let blended: Vec<((usize, usize), Rgb8)> = (top..bottom)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| !p.is(x, y, FG8) && !p.is(x, y, BG8))
        .map(|(x, y)| ((x, y), p.pixel(x, y)))
        .take(8)
        .collect();
    assert!(
        blended.is_empty(),
        "every pixel of ▀ over ▄, {x0}..{x1} × {top}..{bottom}, must be fg or bg; these blend \
         ((x, y), colour, first 8): {blended:?}, an antialiased edge"
    );
    let half = p.cell_h / 2.0;
    for x in x0..x1 {
        let upper = p.fg_rows(x, top, boundary);
        let lower = p.fg_rows(x, boundary, bottom);
        let upper_end = upper.last().map_or(top, |&y| y + 1);
        assert!(
            upper.first() == Some(&top)
                && upper.len() == upper_end - top
                && (upper_end as f64 - (top as f64 + half)).abs() <= 1.0,
            "column {x} of ▀ must be fg from the cell's top row {top} without a break to within \
             1 px of {}, half the cell; its fg rows are {upper:?}",
            top as f64 + half
        );
        let lower_start = lower.first().copied().unwrap_or(bottom);
        assert!(
            lower.last() == Some(&(bottom - 1))
                && lower.len() == bottom - lower_start
                && (lower_start as f64 - (boundary as f64 + half)).abs() <= 1.0,
            "column {x} of ▄ must be fg without a break from within 1 px of {}, half the cell, to \
             the cell's bottom row {}; its fg rows are {lower:?}",
            boundary as f64 + half,
            bottom - 1
        );
    }
}

/// B5.
#[test]
fn braille_dots_sit_where_their_bits_say() {
    let p = painted();
    let (x0, x1, y0, y1) = (p.x(10), p.x(11), p.y(0), p.y(1));
    let sub_w = (x1 - x0) as f64 / 2.0;
    let sub_h = (y1 - y0) as f64 / 4.0;
    // U+2859 sets dots 1, 4, 5 and 7, as (column, row) of the 2 × 4 grid.
    let on = [(1, (0, 0)), (4, (1, 0)), (5, (1, 1)), (7, (0, 3))];
    let off = [(2, (0, 1)), (3, (0, 2)), (6, (1, 2)), (8, (1, 3))];
    let sub_cell = |(col, row): (usize, usize)| {
        let left = x0 as f64 + col as f64 * sub_w;
        let top = y0 as f64 + row as f64 * sub_h;
        // The pixels whose centres lie 1 px inside the sub-cell.
        let pixels: Vec<(usize, usize)> = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                cx >= left + 1.0
                    && cx < left + sub_w - 1.0
                    && cy >= top + 1.0
                    && cy < top + sub_h - 1.0
            })
            .collect();
        (pixels, (left + sub_w / 2.0, top + sub_h / 2.0))
    };
    for (dot, at) in on {
        let (pixels, centre) = sub_cell(at);
        let ink: Vec<&(usize, usize)> = pixels.iter().filter(|&&(x, y)| p.is(x, y, FG8)).collect();
        assert!(
            !ink.is_empty(),
            "dot {dot} of ⡙ is set, so its sub-cell (column, row) {at:?}, centred at {centre:?}, \
             must hold fg pixels, but holds none: the dot is missing or drawn elsewhere"
        );
        let n = ink.len() as f64;
        let cx = ink.iter().map(|&&(x, _)| x as f64 + 0.5).sum::<f64>() / n;
        let cy = ink.iter().map(|&&(_, y)| y as f64 + 0.5).sum::<f64>() / n;
        let off_by = ((cx - centre.0).powi(2) + (cy - centre.1).powi(2)).sqrt();
        assert!(
            off_by <= 1.5,
            "dot {dot} of ⡙ must be centred in its sub-cell {at:?}: its ink's centroid ({cx}, \
             {cy}) is {off_by} px from the sub-cell's centre {centre:?}, over 1.5"
        );
    }
    for (dot, at) in off {
        let (pixels, _) = sub_cell(at);
        let ink: Vec<((usize, usize), Rgb8)> = pixels
            .iter()
            .filter(|&&(x, y)| !p.is(x, y, BG8))
            .map(|&(x, y)| ((x, y), p.pixel(x, y)))
            .take(8)
            .collect();
        assert!(
            ink.is_empty(),
            "dot {dot} of ⡙ is clear, so its sub-cell {at:?} must be bg, but holds ink ((x, y), \
             colour, first 8): {ink:?}: a dot is drawn in another dot's place"
        );
    }
}

/// The rows below `⠉`'s dots, which lie in the cell's top quarter, and above its bottom edge.
fn below_the_dots(p: &Painted) -> std::ops::Range<usize> {
    let from = (p.y(0) as f64 + p.cell_h / 4.0 + 1.0).floor() as usize;
    from..p.y(1) - 1
}

/// B6, the underline.
#[test]
fn an_underline_draws_under_a_drawn_cell() {
    let p = painted();
    let (x0, x1, y0, y1) = (p.x(18), p.x(19), p.y(0), p.y(1));
    let green = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| p.is(x, y, GREEN8))
        .count();
    assert!(
        green > 0,
        "⠉ in cell (18, 0) is underlined in green, its special colour, so some pixel of \
         {x0}..{x1} × {y0}..{y1} must be green {GREEN8:?}, but none is: the underline is not \
         drawn for a cell drawn from code"
    );
}

/// B6, the strikethrough.
#[test]
fn a_strikethrough_draws_over_a_drawn_cell() {
    let p = painted();
    let (x0, x1) = (p.x(20), p.x(21));
    let rows = below_the_dots(&p);
    let struck = rows
        .clone()
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| p.is(x, y, FG8))
        .count();
    assert!(
        struck > 0,
        "⠉ in cell (20, 0) is struck through, and its own dots lie in the cell's top quarter, so \
         some pixel of columns {x0}..{x1} in rows {rows:?} must be fg, but none is: the \
         strikethrough is not drawn for a cell drawn from code"
    );
}

/// B7.
#[test]
fn a_powerline_arrow_fills_the_cell_height() {
    let p = painted();
    let left = 12.0 * p.cell_w;
    let off_pixel = (left - left.round()).abs();
    assert!(
        off_pixel >= 0.05,
        "premise: the arrow's cell must start off a whole pixel, at least 0.05 from one, so an \
         unsnapped left edge would blend; it starts at {left}. Pick another column"
    );
    let x = p.x(12);
    let (y0, y1) = (p.y(0), p.y(1));
    let from = (y0 as f64 + p.cell_h / 8.0).ceil() as usize;
    let to = (y0 as f64 + 7.0 * p.cell_h / 8.0).floor() as usize;
    let unfilled: Vec<(usize, Rgb8)> = (from..to)
        .filter(|&y| !p.is(x, y, FG8))
        .map(|y| (y, p.pixel(x, y)))
        .take(8)
        .collect();
    assert!(
        unfilled.is_empty(),
        "U+E0B0's left pixel column {x} must be fg in rows {from}..{to}, the middle three \
         quarters of the cell; these are not (row, colour, first 8): {unfilled:?}. A blend in \
         every row means the left edge is not on a pixel edge; bg means the arrow is missing"
    );
    // The fg–bg distance is 255 in every channel; a tenth of it is ink a font's arrow cannot reach.
    for y in [y0, y1 - 1] {
        let px = p.pixel(x, y);
        assert!(
            px.0.max(px.1).max(px.2) >= 26,
            "U+E0B0 must reach the cell's top and bottom rows: pixel ({x}, {y}) is {px:?}, under \
             a tenth of the way from bg {BG8:?} to fg {FG8:?}. Bg there means the arrow keeps to \
             the glyph box or stops short of the cell's edge"
        );
    }
}

/// B8.
#[test]
fn shades_fill_at_their_coverage() {
    let p = painted();
    for (col, ch, want) in [
        (14, '░', (64, 64, 64)),
        (15, '▒', (128, 128, 128)),
        (16, '▓', (191, 191, 191)),
    ] {
        let (x0, x1, y0, y1) = (p.x(col) + 1, p.x(col + 1) - 1, p.y(0) + 1, p.y(1) - 1);
        let wrong: Vec<((usize, usize), Rgb8)> = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| !p.is(x, y, want))
            .map(|(x, y)| ((x, y), p.pixel(x, y)))
            .take(8)
            .collect();
        assert!(
            wrong.is_empty(),
            "{ch} in cell ({col}, 0) must make every pixel 1 px inside the cell, {x0}..{x1} × \
             {y0}..{y1}, {want:?}, fg blended over bg at its coverage; these are not ((x, y), \
             colour, first 8): {wrong:?}. Bg and fg pixels mean a pattern or the font's glyph; \
             one uniform other grey means another coverage"
        );
    }
}

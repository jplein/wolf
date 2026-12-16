//! Where the strikethrough lies through lowercase letters, at the shipped font and 180 % line
//! height, which leaves the cell far taller than the face: in the editor grid `wolf_gnome::paint`
//! draws and in a terminal pane's `TerminalCanvas` over a real session. The cases share their ids
//! with `StrikethroughPaintTests.swift`.
//!
//! Each case paints two rows of eight `x` in the same colours, one struck through and one plain,
//! onto an ARGB32 `ImageSurface` at scale 1, and compares them pixel row by pixel row, counted
//! from each row's top. An ink row is one where some pixel of the plain row is not the
//! background, so the ink rows run from the `x`'s top to its baseline. A stroke row is one where
//! some pixel of the struck row is not the plain row's pixel at the same place, so the stroke rows
//! are the strike alone. The strike lies through the letters when its rows lie strictly inside
//! the ink rows.
//!
//! Premises, asserted before the assertions that rest on them: the default config's family and
//! line height, Pango loading that family rather than a substitute, the cell taller than the
//! face's ascent plus descent and a whole number of pixels, so both rows' glyphs lie at one
//! sub-pixel offset, the struck row's cells striking through and the plain row's not, and at
//! least three ink rows.

mod common;

use cairo::{Context, Format, ImageSurface};
use pango::prelude::FontExt;

use wolf_core::{Cell, DefaultColors, HlAttr, Rgb, Snapshot, TerminalFrame, TerminalTarget};
use wolf_gnome::editor_inset::GridRect;
use wolf_gnome::glyph_style::glyph_decoration;
use wolf_gnome::terminal::canvas::TerminalCanvas;
use wolf_gnome::{paint, CellMetrics};

use common::{
    frame_of, open_session, sh_script, start_served_sized, wait_for_text, DEFAULT_COLS,
    DEFAULT_ROWS,
};

/// The family `wolf_core::default_config()` ships, whose strike the cases place.
const DEFAULT_FAMILY: &str = "iA Writer Mono S";
/// The shipped line height, which leaves the cell taller than the face.
const DEFAULT_LINE_HEIGHT: f64 = 180.0;

/// The cells each row's `x` fill.
const COLUMNS: u16 = 8;

/// Both rows' colours: white on a blue no default colour is near.
const FG: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};
const BG: Rgb = Rgb {
    r: 10,
    g: 60,
    b: 120,
};

/// The grid case's highlights; neither is an index asserted on.
const STRUCK_HL: u64 = 9;
const PLAIN_HL: u64 = 5;

/// Where the terminal's frame rect starts on its surface: whole pixels, so cell rows lie on
/// whole pixels.
const ORIGIN: f64 = 8.0;

/// How far two pixels may lie apart, per channel, and still count as the same.
const TOLERANCE: u8 = 2;

/// A pixel's `(r, g, b)`.
type Rgb8 = (u8, u8, u8);

const BG8: Rgb8 = (BG.r, BG.g, BG.b);

/// A painted surface's pixels, copied out.
struct Painted {
    data: Vec<u8>,
    stride: usize,
}

impl Painted {
    /// The `(r, g, b)` at `(x, y)`; ARGB32 is `B, G, R, A` in memory on little-endian hosts.
    fn pixel(&self, x: usize, y: usize) -> Rgb8 {
        let i = y * self.stride + x * 4;
        (self.data[i + 2], self.data[i + 1], self.data[i])
    }
}

fn within(a: Rgb8, b: Rgb8) -> bool {
    a.0.abs_diff(b.0) <= TOLERANCE
        && a.1.abs_diff(b.1) <= TOLERANCE
        && a.2.abs_diff(b.2) <= TOLERANCE
}

/// Paints with `draw` onto a `width` × `height` surface and copies its pixels out.
fn painted_with(width: i32, height: i32, draw: impl FnOnce(&Context)) -> Painted {
    let mut surface = ImageSurface::create(Format::ARgb32, width, height).expect("render surface");
    let cr = Context::new(&surface).expect("render context");
    draw(&cr);
    drop(cr);
    surface.flush();
    let stride = surface.stride() as usize;
    let data = surface.data().expect("surface data").to_vec();
    Painted { data, stride }
}

/// Measures the cell at the default config's family, size and line height, asserting the
/// premises about the face every case rests on.
fn default_metrics() -> CellMetrics {
    let config = wolf_core::default_config();
    assert!(
        config.font_family == DEFAULT_FAMILY && config.line_height == DEFAULT_LINE_HEIGHT,
        "premise: the cases rest on the shipped {DEFAULT_LINE_HEIGHT} % line height and \
         {DEFAULT_FAMILY:?}, but the default config gives {} % and {:?}",
        config.line_height,
        config.font_family
    );
    let probe = ImageSurface::create(Format::ARgb32, 1, 1).expect("probe surface");
    let cr = Context::new(&probe).expect("probe context");
    let context = pangocairo::functions::create_context(&cr);
    let mut desc = pango::FontDescription::new();
    desc.set_family(DEFAULT_FAMILY);
    desc.set_size((config.font_size * f64::from(pango::SCALE)) as i32);
    let loaded = context
        .load_font(&desc)
        .map(|font| font.describe().family());
    assert_eq!(
        loaded
            .clone()
            .flatten()
            .map(|family| family.eq_ignore_ascii_case(DEFAULT_FAMILY)),
        Some(true),
        "premise: Pango must load {DEFAULT_FAMILY:?} itself, but loads {loaded:?}, a substitute \
         whose strike is not the one placed here: run under `nix develop`"
    );
    let metrics = CellMetrics::for_font(&cr, DEFAULT_FAMILY, config.font_size, config.line_height);
    assert!(
        metrics.cell_h > metrics.ascent + metrics.descent,
        "premise: the cell, {} px, must be taller than the face's ascent {} plus descent {}, or a \
         fraction of the cell and of the face could agree",
        metrics.cell_h,
        metrics.ascent,
        metrics.descent
    );
    assert!(
        metrics.cell_h == metrics.cell_h.round(),
        "premise: the cell is {} px tall, not whole, so the two rows lie at different sub-pixel \
         offsets and their glyphs differ with no strike",
        metrics.cell_h
    );
    metrics
}

/// The ink rows and the stroke rows over pixel columns `x0..x1`, each counted from its row's
/// top, of the struck row whose top is `struck_top` and the plain row whose top is `plain_top`.
fn measure(
    p: &Painted,
    (x0, x1): (usize, usize),
    struck_top: usize,
    plain_top: usize,
    height: usize,
) -> (Vec<usize>, Vec<usize>) {
    let ink = (0..height)
        .filter(|&row| (x0..x1).any(|x| !within(p.pixel(x, plain_top + row), BG8)))
        .collect();
    let stroke = (0..height)
        .filter(|&row| {
            (x0..x1).any(|x| !within(p.pixel(x, struck_top + row), p.pixel(x, plain_top + row)))
        })
        .collect();
    (ink, stroke)
}

/// Asserts the stroke rows lie strictly inside the ink rows: below the `x`'s top and above its
/// baseline row. `baseline` is where the metrics put the baseline, in pixels from a row's top.
fn assert_strikes_through_the_x_height(ink: &[usize], stroke: &[usize], baseline: f64, pane: &str) {
    assert!(
        ink.len() >= 3,
        "premise: in {pane} the plain x must ink at least three pixel rows, but inks {ink:?}"
    );
    let (Some(&stroke_top), Some(&stroke_bottom)) = (stroke.first(), stroke.last()) else {
        panic!(
            "in {pane} no pixel of the struck row differs from the plain row's at the same \
             place, so no strike is drawn; the x inks rows {ink:?}"
        );
    };
    assert!(
        stroke_top > ink[0],
        "in {pane} the strike's first pixel row must lie below the x's first ink row: the stroke \
         covers rows {stroke:?} and the x inks rows {ink:?}, with the baseline {baseline} px \
         below the row's top"
    );
    assert!(
        stroke_bottom < ink[ink.len() - 1],
        "in {pane} the strike's last pixel row must lie above the x's last ink row, at its \
         baseline: the stroke covers rows {stroke:?} and the x inks rows {ink:?}, with the \
         baseline {baseline} px below the row's top"
    );
}

/// ST1.
#[test]
fn the_editor_grid_strikes_through_the_x_height() {
    let metrics = default_metrics();
    let mut snap = Snapshot::new(usize::from(COLUMNS), 3);
    snap.highlights.set_defaults(DefaultColors {
        fg: Some(FG),
        bg: Some(BG),
        special: None,
    });
    snap.highlights.define(
        STRUCK_HL,
        HlAttr {
            strikethrough: true,
            ..HlAttr::default()
        },
    );
    snap.highlights.define(PLAIN_HL, HlAttr::default());
    let grid = snap.grid_mut(1);
    for (row, text, hl_id) in [(0, "x", STRUCK_HL), (1, " ", 0), (2, "x", PLAIN_HL)] {
        for col in 0..usize::from(COLUMNS) {
            grid.set_cell(
                row,
                col,
                Cell {
                    text: text.to_owned(),
                    hl_id,
                },
            );
        }
    }
    let strikes = |hl_id| glyph_decoration(&snap.highlights.resolve(hl_id)).strikethrough;
    assert!(
        strikes(STRUCK_HL) && !strikes(PLAIN_HL),
        "premise: the struck row's highlight must strike through and the plain row's not, but \
         they give {} and {}",
        strikes(STRUCK_HL),
        strikes(PLAIN_HL)
    );

    let height = metrics.cell_h as usize;
    let width = (metrics.cell_w * f64::from(COLUMNS)).ceil();
    let p = painted_with(width as i32, 3 * height as i32, |cr| {
        paint(cr, snap.active_grid(), &snap.highlights, &metrics);
    });
    let (ink, stroke) = measure(&p, (0, width as usize), 0, 2 * height, height);
    assert_strikes_through_the_x_height(&ink, &stroke, metrics.baseline, "the editor grid");
}

/// The row whose first [`COLUMNS`] cells are `x` in the fixture's colours, struck through or
/// not as `struck` says.
fn row_of_x(frame: &TerminalFrame, struck: bool) -> Option<u16> {
    (0..frame.rows).find(|&row| {
        (0..COLUMNS).all(|col| {
            frame.cell(col, row).is_some_and(|c| {
                c.text == "x" && c.fg == Some(FG) && c.bg == Some(BG) && c.strikethrough == struck
            })
        })
    })
}

/// ST2.
#[test]
fn a_terminal_pane_strikes_through_the_x_height() {
    let metrics = default_metrics();
    let (core, waiter) = start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    let sgr = format!(
        "\\033[38;2;{};{};{};48;2;{};{};{}m",
        FG.r, FG.g, FG.b, BG.r, BG.g, BG.b
    );
    let script = format!(
        "printf '{sgr}\\033[9mxxxxxxxx\\033[29m\\r\\n\\r\\nxxxxxxxx\\033[0m\\r\\nzz'; exec cat"
    );
    let id = open_session(&core, TerminalTarget::Window(0), sh_script(&script));
    wait_for_text(&core, &waiter, id, "zz");
    let frame = frame_of(&core, id);
    let (Some(struck), Some(plain)) = (row_of_x(&frame, true), row_of_x(&frame, false)) else {
        panic!(
            "premise: the frame must hold a row of {COLUMNS} struck x and a row of {COLUMNS} \
             plain x in {FG:?} on {BG:?}, but the struck row is {:?} and the plain row {:?}; its \
             text:\n{}",
            row_of_x(&frame, true),
            row_of_x(&frame, false),
            common::frame_text(&frame)
        );
    };

    let rect = GridRect {
        x: ORIGIN,
        y: ORIGIN,
        w: (f64::from(frame.cols) * metrics.cell_w).ceil(),
        h: (f64::from(frame.rows) * metrics.cell_h).ceil(),
    };
    let mut canvas = TerminalCanvas::new();
    let p = painted_with(
        (2.0 * ORIGIN + rect.w) as i32,
        (2.0 * ORIGIN + rect.h) as i32,
        |cr| {
            canvas.update(cr, &frame, &metrics, 1.0);
            canvas.paint(cr, rect, &frame, &metrics, false);
        },
    );
    let height = metrics.cell_h as usize;
    let top = |row: u16| ORIGIN as usize + usize::from(row) * height;
    // A cell's left edge `v` moves to `floor(v + 0.5)`, the rule the painter snaps by.
    let x1 = (ORIGIN + f64::from(COLUMNS) * metrics.cell_w + 0.5).floor() as usize;
    let (ink, stroke) = measure(&p, (ORIGIN as usize, x1), top(struck), top(plain), height);
    assert_strikes_through_the_x_height(&ink, &stroke, metrics.baseline, "the terminal pane");
}

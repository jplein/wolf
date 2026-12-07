//! An editor pane's backing surface: its grid frame's painted rows, repainted only where the
//! row versions moved, and blitted on every draw. Display-free Cairo and Pango, like
//! [`crate::render`].
//!
//! Each row repaints clipped to its own strip over the editor background, so a repainted row
//! equals a fresh paint of it whatever the surface held, and a glyph's ink outside its row is
//! cut.

use wolf_core::{GridFrame, HighlightTable, Rgb};

use crate::pane_damage::rows_to_rebuild;
use crate::render::{device_pixels, paint_row, set_source, CellMetrics, GlyphPainter, FALLBACK_BG};

/// Everything a painted row depends on besides its cells and their highlights. When it changes,
/// every row of the surface is stale.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PaintKey {
    /// The grid painted, since two grids can carry equal row versions.
    grid: u64,
    cols: usize,
    rows: usize,
    /// The editor's default background, under every row.
    background: Rgb,
    cell_w: f64,
    cell_h: f64,
    /// The target's device scale, which the surface is created at.
    scale: f64,
}

/// One editor pane's painted rows. [`update`](Self::update) brings the surface up to a frame and
/// [`paint`](Self::paint) blits it; the cursor is never part of the surface.
#[derive(Default)]
pub struct GridCanvas {
    /// The painted rows, created at the target's device scale; `None` before the first update.
    surface: Option<cairo::ImageSurface>,
    /// The key the surface was painted under.
    key: Option<PaintKey>,
    /// Per row, the version the surface holds; `None` while it holds no row.
    painted: Option<Vec<u64>>,
}

impl GridCanvas {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Repaints the rows of grid `grid`'s `frame` the surface lacks, recreating the surface when
    /// the paint key changed, and returns them ascending: every row after a key change, none for a
    /// frame already painted. `target` is the context the surface will be blitted into, whose font
    /// options the glyphs take; `scale` is its device scale.
    pub fn update(
        &mut self,
        target: &cairo::Context,
        grid: u64,
        frame: &GridFrame,
        highlights: &HighlightTable,
        metrics: &CellMetrics,
        scale: f64,
    ) -> Vec<usize> {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let key = PaintKey {
            grid,
            cols: frame.cols,
            rows: frame.rows,
            background: highlights.resolve(0).bg.unwrap_or(FALLBACK_BG),
            cell_w: metrics.cell_w,
            cell_h: metrics.cell_h,
            scale,
        };
        if self.key != Some(key) || self.surface.is_none() {
            self.surface = backing_surface(frame, metrics, scale);
            self.key = Some(key);
            self.painted = None;
        }
        let Some(surface) = &self.surface else {
            self.key = None;
            return Vec::new();
        };
        let rows = rows_to_rebuild(self.painted.as_deref(), &frame.row_versions);
        if !rows.is_empty() {
            let cr = cairo::Context::new(surface).expect("cairo grid canvas context failed");
            if let Ok(options) = target.font_options() {
                cr.set_font_options(&options);
            }
            paint_rows(&cr, frame, highlights, metrics, key.background, &rows);
        }
        self.painted = Some(frame.row_versions.clone());
        rows
    }

    /// Blits the surface with its top-left at `x`, `y` rounded to whole pixels, so its pixels map
    /// 1:1. Paints nothing before the first update.
    pub fn paint(&self, cr: &cairo::Context, x: f64, y: f64) {
        if let Some(surface) = &self.surface {
            cr.set_source_surface(surface, x.round(), y.round())
                .expect("cairo grid canvas source failed");
            cr.paint().expect("cairo grid canvas blit failed");
        }
    }
}

/// A surface for `frame`'s cells at device scale `scale`, or `None` when Cairo refuses one.
fn backing_surface(
    frame: &GridFrame,
    metrics: &CellMetrics,
    scale: f64,
) -> Option<cairo::ImageSurface> {
    let width = device_pixels(frame.cols as f64 * metrics.cell_w * scale);
    let height = device_pixels(frame.rows as f64 * metrics.cell_h * scale);
    match cairo::ImageSurface::create(cairo::Format::Rgb24, width, height) {
        Ok(surface) => {
            surface.set_device_scale(scale, scale);
            Some(surface)
        }
        Err(err) => {
            stderr_line!("wolf-gnome: no {width}x{height} grid surface: {err}");
            None
        }
    }
}

/// Paints each of `rows` clipped to its own strip: `background` under it, then the row through
/// [`paint_row`], so nothing the strip held shows through.
fn paint_rows(
    cr: &cairo::Context,
    frame: &GridFrame,
    highlights: &HighlightTable,
    metrics: &CellMetrics,
    background: Rgb,
    rows: &[usize],
) {
    let width = (frame.cols as f64 * metrics.cell_w).ceil();
    let mut painter = GlyphPainter::new(cr);
    for &row in rows {
        cr.save().expect("cairo save failed before a grid row");
        cr.rectangle(0.0, row as f64 * metrics.cell_h, width, metrics.cell_h);
        cr.clip();
        set_source(cr, background);
        cr.paint().expect("cairo grid row fill failed");
        paint_row(cr, &mut painter, frame, row, highlights, metrics);
        cr.restore().expect("cairo restore failed after a grid row");
    }
}

//! The cells [`crate::render::GlyphPainter`] draws from [`wolf_core::cell_shapes()`] instead of
//! through Pango, for the characters drawn from code
//! (`specs/architecture.md#cells-drawn-from-code`).
//!
//! Rect edges, polygon vertices on the cell's border and the cell's own clip are moved to device
//! pixel edges through the context's own transform, and rects fill without antialiasing, so that
//! one row's bottom edge is exactly the next row's top edge. Lines, arcs and the other polygon
//! vertices stay where core puts them, antialiased.

use wolf_core::{CellShape, Rgb, ShapeMetrics, ShapeRect};

use crate::render::{set_source, CellMetrics, RGB_MAX};

/// `text`'s shapes in a cell of `metrics`, or `None` when Pango draws it: when it is not exactly
/// one character, or one [`wolf_core::cell_shapes()`] leaves to the font.
pub(crate) fn shapes_for(text: &str, metrics: &CellMetrics) -> Option<Vec<CellShape>> {
    let mut chars = text.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    wolf_core::cell_shapes(
        ch,
        ShapeMetrics {
            width: metrics.cell_w,
            height: metrics.cell_h,
            underline_thickness: metrics.underline_thickness,
        },
    )
}

/// Draws `shapes` in `fg` into the cell whose top-left corner is `(x, y)`, clipped to the cell.
pub(crate) fn draw_cell_shapes(
    cr: &cairo::Context,
    shapes: &[CellShape],
    x: f64,
    y: f64,
    metrics: &CellMetrics,
    fg: Rgb,
) {
    cr.save().expect("cairo save failed");
    let cell = snap_rect(cr, x, y, x + metrics.cell_w, y + metrics.cell_h);
    cr.rectangle(cell.x0, cell.y0, cell.x1 - cell.x0, cell.y1 - cell.y0);
    cr.clip();

    cr.set_antialias(cairo::Antialias::None);
    for shape in shapes {
        if let CellShape::Shade { rect, coverage } = shape {
            cr.set_source_rgba(
                f64::from(fg.r) / RGB_MAX,
                f64::from(fg.g) / RGB_MAX,
                f64::from(fg.b) / RGB_MAX,
                *coverage,
            );
            fill_rect(
                cr,
                snap_rect(cr, x + rect.x0, y + rect.y0, x + rect.x1, y + rect.y1),
            );
        }
    }

    set_source(cr, fg);
    for shape in shapes {
        if let CellShape::Rect(rect) = shape {
            let r = snap_rect(cr, x + rect.x0, y + rect.y0, x + rect.x1, y + rect.y1);
            cr.rectangle(r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0);
        }
    }
    cr.fill().expect("cairo cell-shape rect fill failed");
    cr.set_antialias(cairo::Antialias::Default);

    for shape in shapes {
        if let CellShape::Polygon(points) = shape {
            for point in points {
                let on_x_edge = point.x <= 0.0 || point.x >= metrics.cell_w;
                let on_y_edge = point.y <= 0.0 || point.y >= metrics.cell_h;
                let (px, py) = snap_axes(cr, x + point.x, y + point.y, on_x_edge, on_y_edge);
                cr.line_to(px, py);
            }
            cr.close_path();
            cr.fill().expect("cairo cell-shape polygon fill failed");
        }
    }

    cr.set_line_cap(cairo::LineCap::Butt);
    for shape in shapes {
        match shape {
            CellShape::Line { from, to, width } => {
                cr.set_line_width(*width);
                cr.move_to(x + from.x, y + from.y);
                cr.line_to(x + to.x, y + to.y);
            }
            CellShape::Arc {
                from,
                control1,
                control2,
                to,
                width,
            } => {
                cr.set_line_width(*width);
                cr.move_to(x + from.x, y + from.y);
                cr.curve_to(
                    x + control1.x,
                    y + control1.y,
                    x + control2.x,
                    y + control2.y,
                    x + to.x,
                    y + to.y,
                );
            }
            _ => continue,
        }
        cr.stroke().expect("cairo cell-shape stroke failed");
    }
    cr.restore().expect("cairo restore failed");
}

/// Fills a cell's strikethrough in `fg`: the face's own strikethrough band, snapped.
///
/// Pango strikes nothing over a character without ink, such as a space or a blank braille
/// pattern, so a cell drawn from code cannot take its strikethrough from a layout.
pub(crate) fn fill_strikethrough(
    cr: &cairo::Context,
    metrics: &CellMetrics,
    x: f64,
    y: f64,
    fg: Rgb,
) {
    let top = y + metrics.baseline - metrics.strikethrough_position;
    let band = snap_rect(
        cr,
        x,
        top,
        x + metrics.cell_w,
        top + metrics.strikethrough_thickness,
    );
    cr.save().expect("cairo save failed");
    cr.set_antialias(cairo::Antialias::None);
    set_source(cr, fg);
    fill_rect(cr, band);
    cr.restore().expect("cairo restore failed");
}

fn fill_rect(cr: &cairo::Context, r: ShapeRect) {
    cr.rectangle(r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0);
    cr.fill().expect("cairo cell-shape fill failed");
}

/// The user-space rect from `(x0, y0)` to `(x1, y1)` with each edge on a device pixel edge.
fn snap_rect(cr: &cairo::Context, x0: f64, y0: f64, x1: f64, y1: f64) -> ShapeRect {
    let (x0, y0) = snap_axes(cr, x0, y0, true, true);
    let (x1, y1) = snap_axes(cr, x1, y1, true, true);
    ShapeRect { x0, y0, x1, y1 }
}

/// The user-space point `(x, y)` with its x, its y or both moved to a device pixel edge.
fn snap_axes(cr: &cairo::Context, x: f64, y: f64, snap_x: bool, snap_y: bool) -> (f64, f64) {
    let (dx, dy) = cr.user_to_device(x, y);
    let dx = if snap_x { snap(dx) } else { dx };
    let dy = if snap_y { snap(dy) } else { dy };
    cr.device_to_user(dx, dy).unwrap_or((x, y))
}

/// `value`, a device coordinate, moved to the nearest pixel edge, a half rounding up.
fn snap(value: f64) -> f64 {
    (value + 0.5).floor()
}

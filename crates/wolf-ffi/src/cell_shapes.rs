//! The methods of [`FfiCellShapes`], one character's [`wolf_core::cell_shapes()`] primitives laid
//! out as one column per kind.

use crate::{guarded, FfiCellShapes};
use wolf_core::CellShape;

impl FfiCellShapes {
    /// Packs `shapes`, `None` when the font draws the character, into the columns the accessors
    /// hand over, keeping core's order within each kind.
    pub(crate) fn from_shapes(shapes: Option<Vec<CellShape>>) -> Self {
        let Some(shapes) = shapes else {
            return Self::default();
        };
        let mut columns = Self {
            drawn: true,
            ..Self::default()
        };
        for shape in shapes {
            match shape {
                CellShape::Rect(r) => columns.rects.extend([r.x0, r.y0, r.x1, r.y1]),
                CellShape::Line { from, to, width } => {
                    columns.lines.extend([from.x, from.y, to.x, to.y, width]);
                }
                CellShape::Arc {
                    from,
                    control1,
                    control2,
                    to,
                    width,
                } => columns.arcs.extend([
                    from.x, from.y, control1.x, control1.y, control2.x, control2.y, to.x, to.y,
                    width,
                ]),
                CellShape::Polygon(points) => {
                    for p in points {
                        columns.polygon_points.extend([p.x, p.y]);
                    }
                    let vertices = columns.polygon_points.len() / 2;
                    columns
                        .polygon_ends
                        .push(u32::try_from(vertices).unwrap_or(u32::MAX));
                }
                CellShape::Shade { rect, coverage } => {
                    columns
                        .shades
                        .extend([rect.x0, rect.y0, rect.x1, rect.y1, coverage]);
                }
            }
        }
        columns
    }

    /// Whether core draws the character; when false every column is empty and the font draws it.
    #[must_use]
    pub fn drawn(&self) -> bool {
        guarded(None, false, || self.drawn)
    }

    /// The filled rects, `x0, y0, x1, y1` each.
    #[must_use]
    pub fn rects(&self) -> Vec<f64> {
        guarded(None, Vec::new(), || self.rects.clone())
    }

    /// The stroked lines, `x0, y0, x1, y1, width` each.
    #[must_use]
    pub fn lines(&self) -> Vec<f64> {
        guarded(None, Vec::new(), || self.lines.clone())
    }

    /// The stroked arcs, each its Bézier's `from, control1, control2, to` as x and y, then `width`.
    #[must_use]
    pub fn arcs(&self) -> Vec<f64> {
        guarded(None, Vec::new(), || self.arcs.clone())
    }

    /// Every filled polygon's vertices, `x, y` each, one polygon after another.
    #[must_use]
    pub fn polygon_points(&self) -> Vec<f64> {
        guarded(None, Vec::new(), || self.polygon_points.clone())
    }

    /// The index, in vertices, past each polygon's last vertex in
    /// [`polygon_points`](Self::polygon_points).
    #[must_use]
    pub fn polygon_ends(&self) -> Vec<u32> {
        guarded(None, Vec::new(), || self.polygon_ends.clone())
    }

    /// The partial fills, `x0, y0, x1, y1, coverage` each.
    #[must_use]
    pub fn shades(&self) -> Vec<f64> {
        guarded(None, Vec::new(), || self.shades.clone())
    }
}

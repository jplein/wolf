//! Headless coverage of the cell-shapes bridge: `wolf_ffi_cell_shapes` hands Swift each kind of
//! `wolf_core::cell_shapes` primitive in its own column, in core's order and in the layout
//! `src/lib.rs` documents per column, and `wolf_ffi_cell_shapes_first` and an undrawn code point
//! cross as core gives them.
//!
//! The expected columns are core's own primitives for the same character and cell, flattened
//! here, so a case checks the bridge's packing and not the shapes, which `wolf-core`'s
//! `cell_shapes.rs` covers.
//!
//! Needs no Neovim.

use wolf_core::{cell_shapes, CellShape, ShapeMetrics, FIRST_SHAPED_CHAR};
use wolf_ffi::{wolf_ffi_cell_shapes, wolf_ffi_cell_shapes_first, FfiCellShapes};

/// The cell every case asks for, in pixels.
const WIDTH: f64 = 10.0;
const HEIGHT: f64 = 24.0;
const UNDERLINE: f64 = 1.0;

/// Core's primitives laid out as the bridge's columns.
#[derive(Debug, Default, PartialEq)]
struct Columns {
    rects: Vec<f64>,
    lines: Vec<f64>,
    arcs: Vec<f64>,
    polygon_points: Vec<f64>,
    polygon_ends: Vec<u32>,
    shades: Vec<f64>,
}

/// Flattens `shapes` into columns: rects `x0, y0, x1, y1`; lines `x0, y0, x1, y1, width`; arcs
/// `from, control1, control2, to` as x and y each, then `width`; polygon points as `x, y`
/// pairs, each polygon's end the index past its last vertex; shades `x0, y0, x1, y1, coverage`.
fn flatten(shapes: &[CellShape]) -> Columns {
    let mut columns = Columns::default();
    let mut vertices: u32 = 0;
    for shape in shapes {
        match shape {
            CellShape::Rect(r) => columns.rects.extend([r.x0, r.y0, r.x1, r.y1]),
            CellShape::Line { from, to, width } => {
                columns.lines.extend([from.x, from.y, to.x, to.y, *width]);
            }
            CellShape::Arc {
                from,
                control1,
                control2,
                to,
                width,
            } => columns.arcs.extend([
                from.x, from.y, control1.x, control1.y, control2.x, control2.y, to.x, to.y, *width,
            ]),
            CellShape::Polygon(points) => {
                for p in points {
                    columns.polygon_points.extend([p.x, p.y]);
                }
                vertices += u32::try_from(points.len()).expect("a polygon's vertices fit a u32");
                columns.polygon_ends.push(vertices);
            }
            CellShape::Shade { rect, coverage } => {
                columns
                    .shades
                    .extend([rect.x0, rect.y0, rect.x1, rect.y1, *coverage]);
            }
        }
    }
    columns
}

/// Whether a character's columns hold the kind its case checks.
type HasKind = fn(&Columns) -> bool;

/// The columns the bridge handed over.
fn crossed(shapes: &FfiCellShapes) -> Columns {
    Columns {
        rects: shapes.rects(),
        lines: shapes.lines(),
        arcs: shapes.arcs(),
        polygon_points: shapes.polygon_points(),
        polygon_ends: shapes.polygon_ends(),
        shades: shapes.shades(),
    }
}

/// F1a.
#[test]
fn each_kind_crosses_in_its_column_in_order() {
    let metrics = ShapeMetrics {
        width: WIDTH,
        height: HEIGHT,
        underline_thickness: UNDERLINE,
    };
    // Each character and the column core must fill for it, so no comparison is of empty columns.
    let cases: [(char, &str, HasKind); 5] = [
        ('│', "rects", |c| !c.rects.is_empty()),
        ('╱', "lines", |c| !c.lines.is_empty()),
        ('╭', "arcs", |c| !c.arcs.is_empty()),
        ('\u{E0B4}', "polygons", |c| !c.polygon_ends.is_empty()),
        ('░', "shades", |c| !c.shades.is_empty()),
    ];
    for (ch, kind, has_kind) in cases {
        let core = cell_shapes(ch, metrics).unwrap_or_else(|| {
            panic!(
                "premise: wolf_core::cell_shapes draws no shapes for U+{:04X}",
                u32::from(ch)
            )
        });
        let want = flatten(&core);
        assert!(
            has_kind(&want),
            "premise: core's shapes for U+{:04X} must hold {kind}, or this case checks no {kind} \
             column; they flatten to {want:?}",
            u32::from(ch)
        );
        let shapes = wolf_ffi_cell_shapes(u32::from(ch), WIDTH, HEIGHT, UNDERLINE);
        assert!(
            shapes.drawn(),
            "U+{:04X} is drawn by core, so drawn() must be true, or Swift draws it from the font",
            u32::from(ch)
        );
        let got = crossed(&shapes);
        assert_eq!(
            got,
            want,
            "U+{:04X}: the bridge's columns (left) must be core's primitives flattened in the \
             documented layout and order (right)",
            u32::from(ch)
        );
    }
}

/// F1b.
#[test]
fn the_first_shaped_char_and_undrawn_code_points_cross_as_core_gives_them() {
    assert_eq!(
        wolf_ffi_cell_shapes_first(),
        u32::from(FIRST_SHAPED_CHAR),
        "wolf_ffi_cell_shapes_first (left) must be core's FIRST_SHAPED_CHAR (right): a lower \
         value costs Swift a crossing per cell, a higher one skips characters core draws"
    );
    // 'a' is a char core leaves to the font, and 0xD800 a surrogate, which is no char at all.
    for code_point in [u32::from('a'), 0xD800] {
        let shapes = wolf_ffi_cell_shapes(code_point, WIDTH, HEIGHT, UNDERLINE);
        assert!(
            !shapes.drawn(),
            "U+{code_point:04X} is not drawn by core, so drawn() must be false, or Swift skips \
             the font for it"
        );
        assert_eq!(
            crossed(&shapes),
            Columns::default(),
            "U+{code_point:04X} is not drawn, so every column must be empty"
        );
    }
}

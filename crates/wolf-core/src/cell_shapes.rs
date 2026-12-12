//! The shapes both front-ends draw in place of the font for the characters drawn from code
//! (`specs/architecture.md#cells-drawn-from-code`), so that they fill a cell taller than the
//! font's glyph box.
//!
//! [`cell_shapes`] maps a character and its cell's size in pixels to [`CellShape`] primitives,
//! relative to the cell's top-left corner with y pointing down. It does not snap: a front-end
//! rounds each rect's edges to device pixels at the cell's absolute position, which only it knows.
//!
//! The box-line junctions, the dashes and the diagonals follow Ghostty's `linesChar`,
//! `dashHorizontal`, `dashVertical` and diagonal sprites (`src/font/sprite/draw/box.zig`,
//! MIT-licensed, Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors, the notice
//! [`crate::LIBRARY_LICENSES`] ships for libghostty-vt).

use std::f64::consts::{FRAC_PI_2, SQRT_2};

/// The lowest code point [`cell_shapes`] draws: every character below it is the font's, so a
/// front-end may skip the call for it.
pub const FIRST_SHAPED_CHAR: char = '\u{2500}';

/// The distance of a quarter circle's Bézier control points from its ends, as a fraction of its
/// radius.
const QUARTER_ARC_CONTROL: f64 = 4.0 * (SQRT_2 - 1.0) / 3.0;

/// The straight segments of a Powerline half circle's polygon per quarter turn.
const HALF_CIRCLE_SEGMENTS: u32 = 16;

/// The smallest gap between dashes, in pixels, unless the cell is too small for it.
const MIN_DASH_GAP: f64 = 4.0;

/// The `(column, row)` of each braille dot, indexed by its bit in the code point.
const BRAILLE_DOTS: [(u8, u8); 8] = [
    (0, 0),
    (0, 1),
    (0, 2),
    (1, 0),
    (1, 1),
    (1, 2),
    (0, 3),
    (1, 3),
];

/// The size of the cell a character is drawn into, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeMetrics {
    /// The cell's width.
    pub width: f64,
    /// The cell's height, line spacing included.
    pub height: f64,
    /// The font's underline thickness, which sets the stroke weight.
    pub underline_thickness: f64,
}

impl ShapeMetrics {
    /// The width of a light stroke: the underline thickness in whole pixels, at least 1.
    #[must_use]
    pub fn light(self) -> f64 {
        self.underline_thickness.round().max(1.0)
    }

    /// The width of a heavy stroke, twice a light one.
    #[must_use]
    pub fn heavy(self) -> f64 {
        2.0 * self.light()
    }
}

/// A point in the cell, in pixels from its top-left corner, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapePoint {
    /// Pixels right of the cell's left edge.
    pub x: f64,
    /// Pixels below the cell's top edge.
    pub y: f64,
}

/// An axis-aligned rectangle in the cell, in pixels from its top-left corner, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeRect {
    /// The left edge.
    pub x0: f64,
    /// The top edge.
    pub y0: f64,
    /// The right edge.
    pub x1: f64,
    /// The bottom edge.
    pub y1: f64,
}

/// One drawing primitive of a cell, in its foreground colour.
#[derive(Clone, Debug, PartialEq)]
pub enum CellShape {
    /// A filled rectangle, whose edges the front-end snaps to device pixels and fills without
    /// antialiasing.
    Rect(ShapeRect),
    /// A straight stroke `width` wide, with butt ends.
    Line {
        /// Where the stroke starts.
        from: ShapePoint,
        /// Where the stroke ends.
        to: ShapePoint,
        /// The stroke's width.
        width: f64,
    },
    /// A circular arc of at most a quarter turn, as the cubic Bézier from `from` to `to`, stroked
    /// `width` wide with butt ends.
    Arc {
        /// Where the arc starts.
        from: ShapePoint,
        /// The Bézier's first control point.
        control1: ShapePoint,
        /// The Bézier's second control point.
        control2: ShapePoint,
        /// Where the arc ends.
        to: ShapePoint,
        /// The stroke's width.
        width: f64,
    },
    /// A filled polygon, closed from its last vertex back to its first. The front-end snaps the
    /// vertices that lie on the cell's border.
    Polygon(Vec<ShapePoint>),
    /// A rectangle filled at `coverage`, between 0 and 1, of the foreground's opacity.
    Shade {
        /// The rectangle filled.
        rect: ShapeRect,
        /// The share of the foreground's opacity it is filled at.
        coverage: f64,
    },
}

/// The primitives that draw `ch` to fill a cell of `metrics`, or `None` when the font draws it.
///
/// U+2800, the blank braille pattern, gives an empty list: the cell shows only its background.
#[must_use]
pub fn cell_shapes(ch: char, metrics: ShapeMetrics) -> Option<Vec<CellShape>> {
    let shapes = match ch {
        '\u{2500}'..='\u{257F}' => box_drawing(ch, metrics),
        '\u{2580}'..='\u{259F}' => block_element(ch, metrics),
        '\u{2800}'..='\u{28FF}' => braille(ch, metrics),
        '\u{E0B0}'..='\u{E0B7}' => powerline(ch, metrics),
        '\u{1CD00}'..='\u{1CDE5}' => octant(ch, metrics),
        '\u{1FB00}'..='\u{1FB3B}' => sextant(ch, metrics),
        _ => return None,
    };
    Some(shapes)
}

fn point(x: f64, y: f64) -> ShapePoint {
    ShapePoint { x, y }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> CellShape {
    CellShape::Rect(ShapeRect { x0, y0, x1, y1 })
}

fn line(from: (f64, f64), to: (f64, f64), width: f64) -> CellShape {
    CellShape::Line {
        from: point(from.0, from.1),
        to: point(to.0, to.1),
        width,
    }
}

fn polygon(points: &[(f64, f64)]) -> CellShape {
    CellShape::Polygon(points.iter().map(|&(x, y)| point(x, y)).collect())
}

/// The whole cell, `width` × `height`, filled at `coverage`.
fn shade(width: f64, height: f64, coverage: f64) -> CellShape {
    CellShape::Shade {
        rect: ShapeRect {
            x0: 0.0,
            y0: 0.0,
            x1: width,
            y1: height,
        },
        coverage,
    }
}

/// The quarter circle about `centre` from `from` to `to`, each given as its offset from
/// `centre`, stroked `width` wide.
fn quarter_arc(centre: (f64, f64), from: (f64, f64), to: (f64, f64), width: f64) -> CellShape {
    // Each control point lies along its end's tangent, which runs parallel to the other end's
    // offset.
    let at = |(dx, dy): (f64, f64)| point(centre.0 + dx, centre.1 + dy);
    CellShape::Arc {
        from: at(from),
        control1: at((
            from.0 + QUARTER_ARC_CONTROL * to.0,
            from.1 + QUARTER_ARC_CONTROL * to.1,
        )),
        control2: at((
            to.0 + QUARTER_ARC_CONTROL * from.0,
            to.1 + QUARTER_ARC_CONTROL * from.1,
        )),
        to: at(to),
        width,
    }
}

/// The weight of one of a box character's lines.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Weight {
    None,
    Light,
    Heavy,
    Double,
}

/// A box character's line from the cell's centre to each edge.
#[derive(Clone, Copy)]
struct Lines {
    up: Weight,
    right: Weight,
    down: Weight,
    left: Weight,
}

impl Lines {
    const fn new(up: Weight, right: Weight, down: Weight, left: Weight) -> Self {
        Self {
            up,
            right,
            down,
            left,
        }
    }
}

/// The edges of the strokes that cross one axis of a cell, `size` long.
struct Axis {
    light_start: f64,
    light_end: f64,
    heavy_start: f64,
    heavy_end: f64,
    double_start: f64,
    double_end: f64,
}

impl Axis {
    fn new(size: f64, light: f64) -> Self {
        let light_start = ((size - light) / 2.0).floor();
        let heavy_start = ((size - 2.0 * light) / 2.0).floor();
        Self {
            light_start,
            light_end: light_start + light,
            heavy_start,
            heavy_end: heavy_start + 2.0 * light,
            double_start: light_start - light,
            double_end: light_start + 2.0 * light,
        }
    }

    /// The start and end of a light or heavy stroke.
    fn band(&self, weight: Weight) -> (f64, f64) {
        if weight == Weight::Heavy {
            (self.heavy_start, self.heavy_end)
        } else {
            (self.light_start, self.light_end)
        }
    }
}

/// Where the strokes along `axis` stop at the centre: `(near, far)`, the end of the stroke from
/// the near edge and the start of the stroke from the far edge.
///
/// `sides` are the weights of the two lines across `axis`, and `straight` whether the near and
/// far lines' weights are equal.
fn stroke_ends(axis: &Axis, sides: [Weight; 2], straight: bool) -> (f64, f64) {
    let either = |weight| sides.contains(&weight);
    if either(Weight::Heavy) {
        (axis.heavy_end, axis.heavy_start)
    } else if sides[0] != sides[1] || straight {
        if either(Weight::Double) {
            (axis.double_end, axis.double_start)
        } else {
            (axis.light_end, axis.light_start)
        }
    } else if sides == [Weight::None, Weight::None] {
        (axis.light_end, axis.light_start)
    } else {
        (axis.light_start, axis.light_end)
    }
}

fn box_drawing(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    match ch {
        '\u{2504}'..='\u{250B}' | '\u{254C}'..='\u{254F}' => dashed(ch, metrics),
        '\u{256D}'..='\u{2570}' => rounded_corner(ch, metrics),
        '\u{2571}'..='\u{2573}' => diagonal(ch, metrics),
        _ => box_lines(box_line_weights(ch), metrics),
    }
}

/// The lines of a box character, as its Unicode name gives them; no line for any other.
fn box_line_weights(ch: char) -> Lines {
    use Weight::{Double as D, Heavy as H, Light as L, None as N};
    match ch {
        '─' => Lines::new(N, L, N, L),
        '━' => Lines::new(N, H, N, H),
        '│' => Lines::new(L, N, L, N),
        '┃' => Lines::new(H, N, H, N),
        '┌' => Lines::new(N, L, L, N),
        '┍' => Lines::new(N, H, L, N),
        '┎' => Lines::new(N, L, H, N),
        '┏' => Lines::new(N, H, H, N),
        '┐' => Lines::new(N, N, L, L),
        '┑' => Lines::new(N, N, L, H),
        '┒' => Lines::new(N, N, H, L),
        '┓' => Lines::new(N, N, H, H),
        '└' => Lines::new(L, L, N, N),
        '┕' => Lines::new(L, H, N, N),
        '┖' => Lines::new(H, L, N, N),
        '┗' => Lines::new(H, H, N, N),
        '┘' => Lines::new(L, N, N, L),
        '┙' => Lines::new(L, N, N, H),
        '┚' => Lines::new(H, N, N, L),
        '┛' => Lines::new(H, N, N, H),
        '├' => Lines::new(L, L, L, N),
        '┝' => Lines::new(L, H, L, N),
        '┞' => Lines::new(H, L, L, N),
        '┟' => Lines::new(L, L, H, N),
        '┠' => Lines::new(H, L, H, N),
        '┡' => Lines::new(H, H, L, N),
        '┢' => Lines::new(L, H, H, N),
        '┣' => Lines::new(H, H, H, N),
        '┤' => Lines::new(L, N, L, L),
        '┥' => Lines::new(L, N, L, H),
        '┦' => Lines::new(H, N, L, L),
        '┧' => Lines::new(L, N, H, L),
        '┨' => Lines::new(H, N, H, L),
        '┩' => Lines::new(H, N, L, H),
        '┪' => Lines::new(L, N, H, H),
        '┫' => Lines::new(H, N, H, H),
        '┬' => Lines::new(N, L, L, L),
        '┭' => Lines::new(N, L, L, H),
        '┮' => Lines::new(N, H, L, L),
        '┯' => Lines::new(N, H, L, H),
        '┰' => Lines::new(N, L, H, L),
        '┱' => Lines::new(N, L, H, H),
        '┲' => Lines::new(N, H, H, L),
        '┳' => Lines::new(N, H, H, H),
        '┴' => Lines::new(L, L, N, L),
        '┵' => Lines::new(L, L, N, H),
        '┶' => Lines::new(L, H, N, L),
        '┷' => Lines::new(L, H, N, H),
        '┸' => Lines::new(H, L, N, L),
        '┹' => Lines::new(H, L, N, H),
        '┺' => Lines::new(H, H, N, L),
        '┻' => Lines::new(H, H, N, H),
        '┼' => Lines::new(L, L, L, L),
        '┽' => Lines::new(L, L, L, H),
        '┾' => Lines::new(L, H, L, L),
        '┿' => Lines::new(L, H, L, H),
        '╀' => Lines::new(H, L, L, L),
        '╁' => Lines::new(L, L, H, L),
        '╂' => Lines::new(H, L, H, L),
        '╃' => Lines::new(H, L, L, H),
        '╄' => Lines::new(H, H, L, L),
        '╅' => Lines::new(L, L, H, H),
        '╆' => Lines::new(L, H, H, L),
        '╇' => Lines::new(H, H, L, H),
        '╈' => Lines::new(L, H, H, H),
        '╉' => Lines::new(H, L, H, H),
        '╊' => Lines::new(H, H, H, L),
        '╋' => Lines::new(H, H, H, H),
        '═' => Lines::new(N, D, N, D),
        '║' => Lines::new(D, N, D, N),
        '╒' => Lines::new(N, D, L, N),
        '╓' => Lines::new(N, L, D, N),
        '╔' => Lines::new(N, D, D, N),
        '╕' => Lines::new(N, N, L, D),
        '╖' => Lines::new(N, N, D, L),
        '╗' => Lines::new(N, N, D, D),
        '╘' => Lines::new(L, D, N, N),
        '╙' => Lines::new(D, L, N, N),
        '╚' => Lines::new(D, D, N, N),
        '╛' => Lines::new(L, N, N, D),
        '╜' => Lines::new(D, N, N, L),
        '╝' => Lines::new(D, N, N, D),
        '╞' => Lines::new(L, D, L, N),
        '╟' => Lines::new(D, L, D, N),
        '╠' => Lines::new(D, D, D, N),
        '╡' => Lines::new(L, N, L, D),
        '╢' => Lines::new(D, N, D, L),
        '╣' => Lines::new(D, N, D, D),
        '╤' => Lines::new(N, D, L, D),
        '╥' => Lines::new(N, L, D, L),
        '╦' => Lines::new(N, D, D, D),
        '╧' => Lines::new(L, D, N, D),
        '╨' => Lines::new(D, L, N, L),
        '╩' => Lines::new(D, D, N, D),
        '╪' => Lines::new(L, D, L, D),
        '╫' => Lines::new(D, L, D, L),
        '╬' => Lines::new(D, D, D, D),
        '╴' => Lines::new(N, N, N, L),
        '╵' => Lines::new(L, N, N, N),
        '╶' => Lines::new(N, L, N, N),
        '╷' => Lines::new(N, N, L, N),
        '╸' => Lines::new(N, N, N, H),
        '╹' => Lines::new(H, N, N, N),
        '╺' => Lines::new(N, H, N, N),
        '╻' => Lines::new(N, N, H, N),
        '╼' => Lines::new(N, H, N, L),
        '╽' => Lines::new(L, N, H, N),
        '╾' => Lines::new(N, L, N, H),
        '╿' => Lines::new(H, N, L, N),
        _ => Lines::new(N, N, N, N),
    }
}

/// The rects of `lines`, each running from its edge to the centre, where it meets the others.
fn box_lines(lines: Lines, metrics: ShapeMetrics) -> Vec<CellShape> {
    let (width, height) = (metrics.width, metrics.height);
    let x = Axis::new(width, metrics.light());
    let y = Axis::new(height, metrics.light());
    let Lines {
        up,
        right,
        down,
        left,
    } = lines;
    let (up_bottom, down_top) = stroke_ends(&y, [left, right], up == down);
    let (left_right, right_left) = stroke_ends(&x, [up, down], left == right);
    let mut shapes = Vec::new();

    match up {
        Weight::None => {}
        Weight::Double => {
            let left_bottom = if left == Weight::Double {
                y.light_start
            } else {
                up_bottom
            };
            let right_bottom = if right == Weight::Double {
                y.light_start
            } else {
                up_bottom
            };
            shapes.push(rect(x.double_start, 0.0, x.light_start, left_bottom));
            shapes.push(rect(x.light_end, 0.0, x.double_end, right_bottom));
        }
        weight => {
            let (x0, x1) = x.band(weight);
            shapes.push(rect(x0, 0.0, x1, up_bottom));
        }
    }
    match right {
        Weight::None => {}
        Weight::Double => {
            let top_left = if up == Weight::Double {
                x.light_end
            } else {
                right_left
            };
            let bottom_left = if down == Weight::Double {
                x.light_end
            } else {
                right_left
            };
            shapes.push(rect(top_left, y.double_start, width, y.light_start));
            shapes.push(rect(bottom_left, y.light_end, width, y.double_end));
        }
        weight => {
            let (y0, y1) = y.band(weight);
            shapes.push(rect(right_left, y0, width, y1));
        }
    }
    match down {
        Weight::None => {}
        Weight::Double => {
            let left_top = if left == Weight::Double {
                y.light_end
            } else {
                down_top
            };
            let right_top = if right == Weight::Double {
                y.light_end
            } else {
                down_top
            };
            shapes.push(rect(x.double_start, left_top, x.light_start, height));
            shapes.push(rect(x.light_end, right_top, x.double_end, height));
        }
        weight => {
            let (x0, x1) = x.band(weight);
            shapes.push(rect(x0, down_top, x1, height));
        }
    }
    match left {
        Weight::None => {}
        Weight::Double => {
            let top_right = if up == Weight::Double {
                x.light_start
            } else {
                left_right
            };
            let bottom_right = if down == Weight::Double {
                x.light_start
            } else {
                left_right
            };
            shapes.push(rect(0.0, y.double_start, top_right, y.light_start));
            shapes.push(rect(0.0, y.light_end, bottom_right, y.double_end));
        }
        weight => {
            let (y0, y1) = y.band(weight);
            shapes.push(rect(0.0, y0, left_right, y1));
        }
    }
    shapes
}

/// The dashed lines: evenly spaced dashes, so that a run of cells tiles into one even line.
fn dashed(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let code_point = u32::from(ch);
    let (count, first) = match ch {
        '\u{2504}'..='\u{2507}' => (3, 0x2504),
        '\u{2508}'..='\u{250B}' => (4, 0x2508),
        _ => (2, 0x254C),
    };
    // Each family runs light horizontal, heavy horizontal, light vertical, heavy vertical.
    let vertical = code_point - first >= 2;
    let heavy = code_point % 2 == 1;
    let light = metrics.light();
    let (along, across) = if vertical {
        (metrics.height, metrics.width)
    } else {
        (metrics.width, metrics.height)
    };
    let size = along.floor();
    let count_f = f64::from(count);
    if size < 2.0 * count_f {
        let solid = if vertical {
            Lines::new(Weight::Light, Weight::None, Weight::Light, Weight::None)
        } else {
            Lines::new(Weight::None, Weight::Light, Weight::None, Weight::Light)
        };
        return box_lines(solid, metrics);
    }
    let gap = MIN_DASH_GAP
        .max(light)
        .min((size / (2.0 * count_f)).floor());
    let dashes = size - count_f * gap;
    let dash = (dashes / count_f).floor();
    let mut extra = dashes - dash * count_f;
    let weight = if heavy { Weight::Heavy } else { Weight::Light };
    let (band_start, band_end) = Axis::new(across, light).band(weight);
    // Horizontal dashes start half a gap in and vertical ones end a whole gap short, so that
    // either tiles evenly.
    let mut start = if vertical { 0.0 } else { (gap / 2.0).floor() };
    let mut shapes = Vec::new();
    for _ in 0..count {
        let mut end = start + dash;
        if extra > 0.0 {
            extra -= 1.0;
            end += 1.0;
        }
        shapes.push(if vertical {
            rect(band_start, start, band_end, end)
        } else {
            rect(start, band_start, end, band_end)
        });
        start = end + gap;
    }
    shapes
}

/// `╭`, `╮`, `╯` and `╰`: a quarter circle between stubs of the vertical and horizontal lines.
fn rounded_corner(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let (width, height) = (metrics.width, metrics.height);
    let light = metrics.light();
    let x = Axis::new(width, light);
    let y = Axis::new(height, light);
    // `down` is whether the vertical line runs down from the centre, `right` the horizontal one.
    let (down, right) = match ch {
        '╭' => (true, true),
        '╮' => (true, false),
        '╯' => (false, false),
        _ => (false, true),
    };
    let cx = x.light_start + light / 2.0;
    let cy = y.light_start + light / 2.0;
    let r = (cx.min(width - cx).min(cy).min(height - cy) - light).max(0.0);
    if r <= 0.0 {
        // Too small a cell for an arc: the square corner of the same lines.
        let light_if = |on: bool| if on { Weight::Light } else { Weight::None };
        let square = Lines::new(
            light_if(!down),
            light_if(right),
            light_if(down),
            light_if(!right),
        );
        return box_lines(square, metrics);
    }
    let dy = if down { r } else { -r };
    let dx = if right { r } else { -r };
    // The arc's centre is diagonally off the cell's centre, towards the corner the lines enclose.
    let arc = quarter_arc((cx + dx, cy + dy), (-dx, 0.0), (0.0, -dy), light);
    // Each stub overlaps the arc by half a stroke, so a snapped stub leaves no faint row between.
    let overlap = light / 2.0;
    let vertical = if down {
        rect(x.light_start, cy + r - overlap, x.light_end, height)
    } else {
        rect(x.light_start, 0.0, x.light_end, cy - r + overlap)
    };
    let horizontal = if right {
        rect(cx + r - overlap, y.light_start, width, y.light_end)
    } else {
        rect(0.0, y.light_start, cx - r + overlap, y.light_end)
    };
    vec![vertical, horizontal, arc]
}

/// `╱`, `╲` and `╳`, overshooting the corners so the front-end's clip squares their ends.
fn diagonal(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let (width, height) = (metrics.width, metrics.height);
    let sx = (width / height).min(1.0) / 2.0;
    let sy = (height / width).min(1.0) / 2.0;
    let rising = line((width + sx, -sy), (-sx, height + sy), metrics.light());
    let falling = line((-sx, -sy), (width + sx, height + sy), metrics.light());
    match ch {
        '╱' => vec![rising],
        '╲' => vec![falling],
        _ => vec![rising, falling],
    }
}

fn block_element(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let (width, height) = (metrics.width, metrics.height);
    // The lower blocks grow an eighth per code point from U+2580, the left ones shrink one
    // towards U+2590.
    let code_point = f64::from(u32::from(ch));
    match ch {
        '\u{2580}' => vec![rect(0.0, 0.0, width, height / 2.0)],
        '\u{2584}' => vec![rect(0.0, height / 2.0, width, height)],
        '\u{2581}'..='\u{2588}' => {
            let top = height - (code_point - f64::from(0x2580)) * height / 8.0;
            vec![rect(0.0, top, width, height)]
        }
        '\u{2589}'..='\u{258F}' => {
            let right = (f64::from(0x2590) - code_point) * width / 8.0;
            vec![rect(0.0, 0.0, right, height)]
        }
        '\u{2590}' => vec![rect(width / 2.0, 0.0, width, height)],
        '\u{2591}' => vec![shade(width, height, 0.25)],
        '\u{2592}' => vec![shade(width, height, 0.5)],
        '\u{2593}' => vec![shade(width, height, 0.75)],
        '\u{2594}' => vec![rect(0.0, 0.0, width, height / 8.0)],
        '\u{2595}' => vec![rect(width * 7.0 / 8.0, 0.0, width, height)],
        _ => grid_blocks(quadrant_digits(ch), height / 2.0, metrics),
    }
}

/// A quadrant's blocks, numbered as a sextant's are: 1 2 above, 3 4 below.
fn quadrant_digits(ch: char) -> &'static str {
    match ch {
        '\u{2596}' => "3",
        '\u{2597}' => "4",
        '\u{2598}' => "1",
        '\u{2599}' => "134",
        '\u{259A}' => "14",
        '\u{259B}' => "123",
        '\u{259C}' => "124",
        '\u{259D}' => "2",
        '\u{259E}' => "23",
        _ => "234",
    }
}

/// The blocks a grid character's digits name, two to a row of `row_height`, numbered row by row
/// from 1 at the top left.
fn grid_blocks(digits: &str, row_height: f64, metrics: ShapeMetrics) -> Vec<CellShape> {
    let half = metrics.width / 2.0;
    digits
        .chars()
        .filter_map(|digit| digit.to_digit(10))
        .map(|digit| {
            let col = f64::from((digit - 1) % 2);
            let row = f64::from((digit - 1) / 2);
            rect(
                col * half,
                row * row_height,
                (col + 1.0) * half,
                (row + 1.0) * row_height,
            )
        })
        .collect()
}

fn braille(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let (width, height) = (metrics.width, metrics.height);
    let bits = u32::from(ch) - 0x2800;
    let side = (width / 4.0).min(height / 8.0).floor().max(1.0);
    BRAILLE_DOTS
        .iter()
        .enumerate()
        .filter(|&(bit, _)| bits & (1 << bit) != 0)
        .map(|(_, &(col, row))| {
            let cx = f64::from(2 * col + 1) * width / 4.0;
            let cy = f64::from(2 * row + 1) * height / 8.0;
            rect(
                cx - side / 2.0,
                cy - side / 2.0,
                cx + side / 2.0,
                cy + side / 2.0,
            )
        })
        .collect()
}

fn powerline(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let (width, height) = (metrics.width, metrics.height);
    let light = metrics.light();
    let mirrored = |of: char| -> Vec<CellShape> {
        powerline(of, metrics)
            .into_iter()
            .map(|shape| mirror_x(shape, width))
            .collect()
    };
    match ch {
        '\u{E0B0}' => vec![polygon(&[(0.0, 0.0), (width, height / 2.0), (0.0, height)])],
        '\u{E0B1}' => vec![
            line((0.0, 0.0), (width, height / 2.0), light),
            line((width, height / 2.0), (0.0, height), light),
        ],
        '\u{E0B2}' => mirrored('\u{E0B0}'),
        '\u{E0B3}' => mirrored('\u{E0B1}'),
        '\u{E0B4}' => vec![half_circle(metrics)],
        '\u{E0B5}' => half_circle_outline(metrics),
        '\u{E0B6}' => mirrored('\u{E0B4}'),
        _ => mirrored('\u{E0B5}'),
    }
}

/// The radius of a Powerline half circle's ends.
fn half_circle_radius(metrics: ShapeMetrics) -> f64 {
    metrics.width.min(metrics.height / 2.0)
}

/// U+E0B4: the right half circle, filled, as a polygon.
fn half_circle(metrics: ShapeMetrics) -> CellShape {
    let height = metrics.height;
    let r = half_circle_radius(metrics);
    let step = FRAC_PI_2 / f64::from(HALF_CIRCLE_SEGMENTS);
    let top = (0..=HALF_CIRCLE_SEGMENTS).map(|i| {
        let angle = f64::from(i) * step;
        point(r * angle.sin(), r - r * angle.cos())
    });
    let bottom = (0..=HALF_CIRCLE_SEGMENTS).map(|i| {
        let angle = f64::from(i) * step;
        point(r * angle.cos(), height - r + r * angle.sin())
    });
    CellShape::Polygon(top.chain(bottom).collect())
}

/// U+E0B5: the right half circle's outline, inset half a stroke so it stays in the cell.
fn half_circle_outline(metrics: ShapeMetrics) -> Vec<CellShape> {
    let height = metrics.height;
    let light = metrics.light();
    let r = half_circle_radius(metrics);
    let inner = r - light / 2.0;
    vec![
        quarter_arc((0.0, r), (0.0, -inner), (inner, 0.0), light),
        line((inner, r), (inner, height - r), light),
        quarter_arc((0.0, height - r), (inner, 0.0), (0.0, inner), light),
    ]
}

/// `shape` reflected across the cell's vertical centre line.
fn mirror_x(shape: CellShape, width: f64) -> CellShape {
    let flip = |p: ShapePoint| point(width - p.x, p.y);
    match shape {
        CellShape::Rect(r) => rect(width - r.x1, r.y0, width - r.x0, r.y1),
        CellShape::Line {
            from,
            to,
            width: stroke,
        } => CellShape::Line {
            from: flip(from),
            to: flip(to),
            width: stroke,
        },
        CellShape::Arc {
            from,
            control1,
            control2,
            to,
            width: stroke,
        } => CellShape::Arc {
            from: flip(from),
            control1: flip(control1),
            control2: flip(control2),
            to: flip(to),
            width: stroke,
        },
        CellShape::Polygon(points) => CellShape::Polygon(points.into_iter().map(flip).collect()),
        CellShape::Shade { rect: r, coverage } => CellShape::Shade {
            rect: ShapeRect {
                x0: width - r.x1,
                y0: r.y0,
                x1: width - r.x0,
                y1: r.y1,
            },
            coverage,
        },
    }
}

fn sextant(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let row_height = metrics.height / 3.0;
    let index = (u32::from(ch) - 0x1FB00) as usize;
    grid_blocks(SEXTANTS[index], row_height, metrics)
}

fn octant(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    let row_height = metrics.height / 4.0;
    let index = (u32::from(ch) - 0x1CD00) as usize;
    grid_blocks(OCTANTS[index], row_height, metrics)
}

/// The blocks of U+1FB00 onwards, as each name `BLOCK SEXTANT-<digits>` spells them. The range
/// omits the combinations Unicode encodes elsewhere, so the digits follow no formula.
const SEXTANTS: [&str; 60] = [
    "1", "2", "12", "3", "13", "23", "123", "4", "14", "24", "124", "34", "134", "234", "1234",
    "5", "15", "25", "125", "35", "235", "1235", "45", "145", "245", "1245", "345", "1345", "2345",
    "12345", "6", "16", "26", "126", "36", "136", "236", "1236", "46", "146", "1246", "346",
    "1346", "2346", "12346", "56", "156", "256", "1256", "356", "1356", "2356", "12356", "456",
    "1456", "2456", "12456", "3456", "13456", "23456",
];

/// The blocks of U+1CD00 onwards, as each name `BLOCK OCTANT-<digits>` spells them. The range
/// omits the combinations Unicode encodes elsewhere, so the digits follow no formula.
const OCTANTS: [&str; 230] = [
    "3", "23", "123", "4", "14", "124", "34", "134", "234", "5", "15", "25", "125", "135", "235",
    "1235", "45", "145", "245", "1245", "345", "1345", "2345", "12345", "6", "16", "26", "126",
    "36", "136", "236", "1236", "146", "246", "1246", "346", "1346", "2346", "12346", "56", "156",
    "256", "1256", "356", "1356", "2356", "12356", "456", "1456", "2456", "12456", "3456", "13456",
    "23456", "17", "27", "127", "37", "137", "237", "1237", "47", "147", "247", "1247", "347",
    "1347", "2347", "12347", "157", "257", "1257", "357", "2357", "12357", "457", "1457", "12457",
    "3457", "13457", "23457", "67", "167", "267", "1267", "367", "1367", "2367", "12367", "467",
    "1467", "2467", "12467", "3467", "13467", "23467", "123467", "567", "1567", "2567", "12567",
    "3567", "13567", "23567", "123567", "4567", "14567", "24567", "124567", "34567", "134567",
    "234567", "1234567", "18", "28", "128", "38", "138", "238", "1238", "48", "148", "248", "1248",
    "348", "1348", "2348", "12348", "58", "158", "258", "1258", "358", "1358", "2358", "12358",
    "458", "1458", "2458", "12458", "3458", "13458", "23458", "123458", "168", "268", "1268",
    "368", "2368", "12368", "468", "1468", "12468", "3468", "13468", "23468", "568", "1568",
    "2568", "12568", "3568", "13568", "23568", "123568", "4568", "14568", "24568", "124568",
    "34568", "134568", "234568", "1234568", "178", "278", "1278", "378", "1378", "2378", "12378",
    "478", "1478", "2478", "12478", "3478", "13478", "23478", "123478", "578", "1578", "2578",
    "12578", "3578", "13578", "23578", "123578", "4578", "14578", "24578", "124578", "34578",
    "134578", "234578", "1234578", "678", "1678", "2678", "12678", "3678", "13678", "23678",
    "123678", "4678", "14678", "24678", "124678", "34678", "134678", "234678", "1234678", "15678",
    "25678", "125678", "35678", "235678", "1235678", "45678", "145678", "1245678", "1345678",
    "2345678",
];

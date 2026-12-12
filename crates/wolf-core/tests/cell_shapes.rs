//! Headless table tests of `wolf_core::cell_shapes`, the shapes both front-ends draw in place of
//! the font for [the characters drawn from code](specs/architecture.md#cells-drawn-from-code):
//! which code points it draws, the primitives chosen characters of each family give, the stroke
//! weight, and every sextant and octant against its Unicode name.
//!
//! Unless a case says otherwise the cell is [`CELL`], 10 × 24 pixels with an underline of 1, so
//! a light stroke is 1 pixel and a heavy one 2. A character drawn only with rects is compared by
//! the pixels its rects cover: pixel `(px, py)` is covered when some rect holds its centre,
//! `x0 <= px + 0.5 < x1` and `y0 <= py + 0.5 < y1`. Every expected cover is written out by hand.
//!
//! The names are UCD 16.0.0's sextant and octant lines, in `testdata/legacy_computing_names.txt`.
//!
//! Needs no Neovim and no files at run time.

use std::collections::BTreeSet;

use wolf_core::{cell_shapes, CellShape, ShapeMetrics, ShapePoint, ShapeRect, FIRST_SHAPED_CHAR};

/// The cell every case draws into unless it says otherwise.
const CELL: ShapeMetrics = ShapeMetrics {
    width: 10.0,
    height: 24.0,
    underline_thickness: 1.0,
};

/// How far a computed coordinate may sit from its expected value.
const EPSILON: f64 = 1e-9;

/// The UCD lines of the sextants and octants.
const NAMES: &str = include_str!("testdata/legacy_computing_names.txt");

/// The code-point ranges drawn from code, inclusive, with a name for messages.
const RANGES: [(u32, u32, &str); 6] = [
    (0x2500, 0x257F, "Box Drawing"),
    (0x2580, 0x259F, "Block Elements"),
    (0x2800, 0x28FF, "Braille Patterns"),
    (0xE0B0, 0xE0B7, "the Powerline separators"),
    (0x1CD00, 0x1CDE5, "the octants"),
    (0x1FB00, 0x1FB3B, "the sextants"),
];

/// A set of covered pixels, as `(px, py)`.
type Cover = BTreeSet<(u32, u32)>;

fn ch(code_point: u32) -> char {
    char::from_u32(code_point).expect("a test code point is a valid char")
}

/// `ch`'s shapes in `metrics`, failing the case when the font would draw it.
fn shapes_in(ch: char, metrics: ShapeMetrics) -> Vec<CellShape> {
    cell_shapes(ch, metrics).unwrap_or_else(|| {
        panic!(
            "U+{:04X} gives None, so the font draws it, but it lies in a range drawn from code",
            u32::from(ch)
        )
    })
}

fn shapes(ch: char) -> Vec<CellShape> {
    shapes_in(ch, CELL)
}

/// A one-line description of `shape`, for failure messages.
fn describe(shape: &CellShape) -> String {
    let p = |p: &ShapePoint| format!("({}, {})", p.x, p.y);
    let r = |r: &ShapeRect| format!("[{}, {}, {}, {}]", r.x0, r.y0, r.x1, r.y1);
    match shape {
        CellShape::Rect(rect) => format!("Rect {}", r(rect)),
        CellShape::Line { from, to, width } => format!("Line {} {} width {width}", p(from), p(to)),
        CellShape::Arc {
            from,
            control1,
            control2,
            to,
            width,
        } => format!(
            "Arc {} {} {} {} width {width}",
            p(from),
            p(control1),
            p(control2),
            p(to)
        ),
        CellShape::Polygon(points) => {
            let points: Vec<String> = points.iter().map(p).collect();
            format!("Polygon [{}]", points.join(", "))
        }
        CellShape::Shade { rect, coverage } => format!("Shade {} at {coverage}", r(rect)),
    }
}

fn describe_all(shapes: &[CellShape]) -> String {
    let all: Vec<String> = shapes.iter().map(describe).collect();
    format!("[{}]", all.join("; "))
}

fn rects(shapes: &[CellShape]) -> Vec<&ShapeRect> {
    shapes
        .iter()
        .filter_map(|shape| match shape {
            CellShape::Rect(rect) => Some(rect),
            _ => None,
        })
        .collect()
}

/// Whether some rect of `shapes` holds the point `(x, y)`, its right and bottom edges excluded.
fn covers_point(shapes: &[CellShape], x: f64, y: f64) -> bool {
    rects(shapes)
        .iter()
        .any(|r| r.x0 <= x && x < r.x1 && r.y0 <= y && y < r.y1)
}

/// The pixels of a `width` × `height` grid whose centres the rects of `shapes` hold; any other
/// primitive is left out.
fn rect_cover(shapes: &[CellShape], width: u32, height: u32) -> Cover {
    (0..height)
        .flat_map(|py| (0..width).map(move |px| (px, py)))
        .filter(|&(px, py)| covers_point(shapes, f64::from(px) + 0.5, f64::from(py) + 0.5))
        .collect()
}

/// The cover of `ch` in [`CELL`], failing the case when it draws anything but rects.
fn rect_only_cover(ch: char) -> Cover {
    let shapes = shapes(ch);
    assert!(
        shapes.iter().all(|s| matches!(s, CellShape::Rect(_))),
        "U+{:04X} should be drawn with rects alone, but gives {}",
        u32::from(ch),
        describe_all(&shapes)
    );
    rect_cover(&shapes, 10, 24)
}

/// Every pixel of columns `xs` × rows `ys`.
fn block(xs: impl IntoIterator<Item = u32>, ys: impl IntoIterator<Item = u32> + Clone) -> Cover {
    xs.into_iter()
        .flat_map(|x| ys.clone().into_iter().map(move |y| (x, y)))
        .collect()
}

/// Asserts `got` is exactly `want`, naming the pixels each lacks.
fn assert_cover(what: &str, got: &Cover, want: &Cover) {
    let missing: Vec<_> = want.difference(got).take(12).collect();
    let extra: Vec<_> = got.difference(want).take(12).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{what}: the rects cover {} pixels and {} are expected. Expected but not covered (first \
         12, as (x, y)): {missing:?}. Covered but not expected: {extra:?}",
        got.len(),
        want.len()
    );
}

fn assert_near(what: &str, got: f64, want: f64) {
    assert!(
        (got - want).abs() <= EPSILON,
        "{what} is {got}, expected {want}"
    );
}

fn assert_point(what: &str, got: &ShapePoint, want: (f64, f64)) {
    assert!(
        (got.x - want.0).abs() <= EPSILON && (got.y - want.1).abs() <= EPSILON,
        "{what} is ({}, {}), expected ({}, {})",
        got.x,
        got.y,
        want.0,
        want.1
    );
}

/// C1a.
#[test]
fn every_code_point_in_each_range_is_drawn() {
    for (first, last, name) in RANGES {
        for code_point in first..=last {
            let shapes = shapes(ch(code_point));
            if code_point == 0x2800 {
                assert!(
                    shapes.is_empty(),
                    "U+2800, the blank braille pattern, must draw nothing, but gives {}",
                    describe_all(&shapes)
                );
            } else {
                assert!(
                    !shapes.is_empty(),
                    "U+{code_point:04X} in {name} gives Some with no primitive, so the cell would \
                     show only its background"
                );
            }
        }
    }
}

/// C1b, C1c.
#[test]
fn nothing_below_the_first_shaped_char_or_beside_a_range_is_drawn() {
    assert!(
        cell_shapes(FIRST_SHAPED_CHAR, CELL).is_some(),
        "FIRST_SHAPED_CHAR, U+{:04X}, gives None: it is documented as the lowest code point \
         drawn, and a front-end that skips every code point below it would skip one it draws",
        u32::from(FIRST_SHAPED_CHAR)
    );
    for code_point in 0..u32::from(FIRST_SHAPED_CHAR) {
        let Some(c) = char::from_u32(code_point) else {
            continue;
        };
        if let Some(shapes) = cell_shapes(c, CELL) {
            panic!(
                "U+{code_point:04X}, below FIRST_SHAPED_CHAR U+{:04X}, gives {}: a front-end \
                 that skips every code point below FIRST_SHAPED_CHAR would draw it from the font",
                u32::from(FIRST_SHAPED_CHAR),
                describe_all(&shapes)
            );
        }
    }
    let beside = [
        0x25A0, 0x27FF, 0x2900, 0xE0AF, 0xE0B8, 0x1CCFF, 0x1CDE6, 0x1FAFF, 0x1FB3C,
    ];
    for code_point in beside {
        if let Some(shapes) = cell_shapes(ch(code_point), CELL) {
            panic!(
                "U+{code_point:04X}, just outside a range drawn from code, gives {}: it must \
                 give None and stay with the font",
                describe_all(&shapes)
            );
        }
    }
}

/// C2a, C2b.
#[test]
fn box_lines_meet_at_the_centre() {
    assert_cover(
        "│ (light vertical) is column 4 top to bottom",
        &rect_only_cover('│'),
        &block([4], 0..24),
    );

    let mut plus = block([4], 0..24);
    plus.extend(block(0..10, [11]));
    assert_cover(
        "┼ (light cross) is column 4 and row 11, edge to edge",
        &rect_only_cover('┼'),
        &plus,
    );

    let mut heavy = block([4, 5], 0..24);
    heavy.extend(block(0..10, [11, 12]));
    assert_cover(
        "╋ (heavy cross) is columns 4–5 and rows 11–12, edge to edge: a single column or row \
         means the heavy stroke is not twice the light one",
        &rect_only_cover('╋'),
        &heavy,
    );

    assert_cover(
        "═ (double horizontal) is rows 10 and 12 with row 11 empty between them",
        &rect_only_cover('═'),
        &block(0..10, [10, 12]),
    );
}

/// C2c, C2d.
#[test]
fn a_rounded_corner_is_a_quarter_arc_between_two_stubs() {
    let shapes = shapes('╭');
    let arcs: Vec<&CellShape> = shapes
        .iter()
        .filter(|s| matches!(s, CellShape::Arc { .. }))
        .collect();
    assert_eq!(
        arcs.len(),
        1,
        "╭ must hold exactly one arc, but gives {}",
        describe_all(&shapes)
    );
    let CellShape::Arc {
        from,
        control1,
        control2,
        to,
        width,
    } = arcs[0]
    else {
        unreachable!("filtered to arcs above");
    };
    // The quarter circle's Bézier control distance, as a fraction of the radius.
    let k = 4.0 * (2f64.sqrt() - 1.0) / 3.0;
    let r = 3.5;
    assert_point("╭'s arc start, on the vertical line", from, (4.5, 15.0));
    assert_point(
        "╭'s first control point, up the vertical tangent",
        control1,
        (4.5, 15.0 - r * k),
    );
    assert_point(
        "╭'s second control point, left along the horizontal tangent",
        control2,
        (8.0 - r * k, 11.5),
    );
    assert_point("╭'s arc end, on the horizontal line", to, (8.0, 11.5));
    assert_near("╭'s arc stroke width (light)", *width, 1.0);

    let mut stubs = block([4], 14..24);
    stubs.extend(block(7..10, [11]));
    assert_cover(
        "╭'s rects are a stub down column 4 to the bottom edge and a stub along row 11 to the \
         right edge; none means the arc alone cannot meet the next cell's line",
        &rect_cover(&shapes, 10, 24),
        &stubs,
    );
}

/// C2e.
#[test]
fn blocks_fill_their_fraction_of_the_cell() {
    assert_cover(
        "▀ (upper half) is the top 12 rows",
        &rect_only_cover('▀'),
        &block(0..10, 0..12),
    );
    assert_cover(
        "▗ (lower right quadrant) is the right 5 columns of the bottom 12 rows",
        &rect_only_cover('▗'),
        &block(5..10, 12..24),
    );
}

/// C2f.
#[test]
fn a_shade_is_a_full_cell_fill_at_its_coverage() {
    let shapes = shapes('░');
    let [CellShape::Shade { rect, coverage }] = shapes.as_slice() else {
        panic!(
            "░ must be exactly one shade, but gives {}",
            describe_all(&shapes)
        );
    };
    assert_near("░'s shade left edge", rect.x0, 0.0);
    assert_near("░'s shade top edge", rect.y0, 0.0);
    assert_near("░'s shade right edge", rect.x1, 10.0);
    assert_near("░'s shade bottom edge", rect.y1, 24.0);
    assert_near("░'s coverage (light shade, 25 %)", *coverage, 0.25);
}

/// C2g.
#[test]
fn a_powerline_arrow_is_a_full_height_triangle() {
    let shapes = shapes('\u{E0B0}');
    let [CellShape::Polygon(points)] = shapes.as_slice() else {
        panic!(
            "U+E0B0 must be exactly one polygon, but gives {}",
            describe_all(&shapes)
        );
    };
    let want = [(0.0, 0.0), (10.0, 12.0), (0.0, 24.0)];
    assert_eq!(
        points.len(),
        want.len(),
        "U+E0B0 must be a triangle, but gives {}",
        describe_all(&shapes)
    );
    for (i, (got, want)) in points.iter().zip(want).enumerate() {
        assert_point(
            &format!("U+E0B0's vertex {i} (top-left, right middle, bottom-left)"),
            got,
            want,
        );
    }
}

/// C2h.
#[test]
fn braille_dots_follow_their_bits() {
    assert_cover(
        "U+28FF (all eight dots) is a 2 × 4 grid of 2-pixel dots",
        &rect_only_cover('\u{28FF}'),
        &block([1, 2, 6, 7], [2, 3, 8, 9, 14, 15, 20, 21]),
    );

    let mut dots_1457 = block([1, 2], [2, 3]);
    dots_1457.extend(block([6, 7], [2, 3]));
    dots_1457.extend(block([6, 7], [8, 9]));
    dots_1457.extend(block([1, 2], [20, 21]));
    assert_cover(
        "U+2859 (dots 1, 4, 5 and 7) is the top two dots, the right dot of row 2 and the left \
         dot of row 4",
        &rect_only_cover('\u{2859}'),
        &dots_1457,
    );

    let blank = shapes('\u{2800}');
    assert!(
        blank.is_empty(),
        "U+2800 must draw nothing, but gives {}",
        describe_all(&blank)
    );
}

/// C2i.
#[test]
fn a_chosen_sextant_and_octant_fill_their_named_blocks() {
    let mut sextant_146 = block(0..5, 0..8);
    sextant_146.extend(block(5..10, 8..16));
    sextant_146.extend(block(5..10, 16..24));
    assert_cover(
        "U+1FB27, BLOCK SEXTANT-146, in thirds of the height",
        &rect_only_cover('\u{1FB27}'),
        &sextant_146,
    );

    let mut octant_1458 = block(0..5, 0..6);
    octant_1458.extend(block(5..10, 6..12));
    octant_1458.extend(block(0..5, 12..18));
    octant_1458.extend(block(5..10, 18..24));
    assert_cover(
        "U+1CD89, BLOCK OCTANT-1458, in quarters of the height",
        &rect_only_cover('\u{1CD89}'),
        &octant_1458,
    );
}

/// C3a, C3b.
#[test]
fn the_light_stroke_is_the_underline_in_whole_pixels_at_least_one() {
    for (underline, want) in [(0.3, 1.0), (2.6, 3.0)] {
        let metrics = ShapeMetrics {
            underline_thickness: underline,
            ..CELL
        };
        let shapes = shapes_in('│', metrics);
        let found = rects(&shapes);
        assert!(
            !found.is_empty(),
            "│ at underline {underline} must be drawn with rects, but gives {}",
            describe_all(&shapes)
        );
        for rect in found {
            assert_near(
                &format!(
                    "the width of │'s rect [{}, {}, {}, {}] at underline {underline}, which \
                     rounds to whole pixels and is at least 1",
                    rect.x0, rect.y0, rect.x1, rect.y1
                ),
                rect.x1 - rect.x0,
                want,
            );
        }
    }
}

/// One sextant or octant line of the names file.
struct Named {
    code_point: u32,
    /// The digits after `SEXTANT-` or `OCTANT-`.
    digits: String,
    /// The row count of its grid: 3 for a sextant, 4 for an octant.
    rows: u32,
}

fn parse_names() -> Vec<Named> {
    NAMES
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut fields = line.split(';');
            let code = fields.next().expect("a UCD line has a code point");
            let name = fields.next().expect("a UCD line has a name");
            let code_point = u32::from_str_radix(code, 16)
                .unwrap_or_else(|e| panic!("premise: {code:?} is no hex code point: {e}"));
            let (digits, rows) = if let Some(d) = name.strip_prefix("BLOCK SEXTANT-") {
                (d, 3)
            } else if let Some(d) = name.strip_prefix("BLOCK OCTANT-") {
                (d, 4)
            } else {
                panic!("premise: the names file holds {line:?}, neither a sextant nor an octant");
            };
            Named {
                code_point,
                digits: digits.to_owned(),
                rows,
            }
        })
        .collect()
}

/// C4a, C4b.
#[test]
fn every_sextant_and_octant_matches_its_unicode_name() {
    let names = parse_names();
    let sextants: BTreeSet<u32> = names
        .iter()
        .filter(|n| n.rows == 3)
        .map(|n| n.code_point)
        .collect();
    let octants: BTreeSet<u32> = names
        .iter()
        .filter(|n| n.rows == 4)
        .map(|n| n.code_point)
        .collect();
    assert_eq!(
        (sextants.len(), octants.len()),
        (60, 230),
        "premise: the names file must hold 60 sextant and 230 octant lines, one per code point"
    );
    assert_eq!(
        sextants,
        (0x1FB00..=0x1FB3B).collect::<BTreeSet<u32>>(),
        "premise: the sextant lines must be exactly U+1FB00–1FB3B"
    );
    assert_eq!(
        octants,
        (0x1CD00..=0x1CDE5).collect::<BTreeSet<u32>>(),
        "premise: the octant lines must be exactly U+1CD00–1CDE5"
    );

    for named in &names {
        let shapes = shapes(ch(named.code_point));
        assert!(
            shapes.iter().all(|s| matches!(s, CellShape::Rect(_))),
            "U+{:04X} (digits {}) should be drawn with rects alone, but gives {}",
            named.code_point,
            named.digits,
            describe_all(&shapes)
        );
        let row_height = CELL.height / f64::from(named.rows);
        let positions = 2 * named.rows;
        let mut covered = String::new();
        for position in 1..=positions {
            let col = (position - 1) % 2;
            let row = (position - 1) / 2;
            let x = (f64::from(col) + 0.5) * CELL.width / 2.0;
            let y = (f64::from(row) + 0.5) * row_height;
            if covers_point(&shapes, x, y) {
                covered.push(char::from_digit(position, 10).expect("a position is one digit"));
            }
        }
        assert_eq!(
            covered,
            named.digits,
            "U+{:04X}: the positions whose block centres its rects cover (left) must be the \
             digits of its Unicode name (right); its rects are {}",
            named.code_point,
            describe_all(&shapes)
        );
    }
}

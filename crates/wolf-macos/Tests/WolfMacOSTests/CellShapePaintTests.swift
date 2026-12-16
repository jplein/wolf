// Renders cells drawn from code in a terminal pane and checks that they fill and join their cells.

import AppKit
import CoreText
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// Pixel coverage of the characters `GlyphPainter` draws from code rather than from the font
/// (`specs/architecture.md#cells-drawn-from-code`): at the shipped 180 % line height each fills
/// its whole cell, so lines and blocks join across cell and row boundaries, and underline and
/// strikethrough still draw over them.
///
/// A terminal pane over a real session prints one fixture, white on black:
///
/// - row 0: `│` at 0, `█` at 2, `╭─╮` at 4–6, `▀` at 8, `⡙` at 10, U+E0B0 at 12, `░▒▓` at
///   14–16, `⠉` underlined at 18 and `⠉` struck through at 20, spaces between;
/// - row 1: `│` at 0, 4 and 6, `▄` at 8;
/// - row 2: `│` at 0.
///
/// Positions are bitmap pixels from the capture's top-left. A cell's pixel edges are `X(c)` and
/// `Y(r)`, its device-space edge `v` moved to `floor(v + 0.5)`, the rule the painter snaps by.
/// "fg" and "bg" are white and black within `tolerance`. A message that starts `premise:` means
/// the fixture or the environment is not what the assertions rest on.
@MainActor
final class CellShapePaintTests: XCTestCase {
  /// The fixture, wrapped in a white-on-black SGR, then the cursor moved below it.
  private let command =
    "printf '\\033[38;2;255;255;255;48;2;0;0;0m"
    + "│ █ ╭─╮ ▀ \u{2859} \u{E0B0} ░▒▓ \\033[4m\u{2809}\\033[24m \\033[9m\u{2809}\\033[29m \\r\\n"
    + "│   │ │ ▄\\r\\n"
    + "│\\033[0m\\r\\n'; exec sleep 600"
  /// Every fixture cell that is not a space, as (column, row, text).
  private let fixtureCells: [(Int, Int, String)] = [
    (0, 0, "│"), (2, 0, "█"), (4, 0, "╭"), (5, 0, "─"), (6, 0, "╮"), (8, 0, "▀"),
    (10, 0, "\u{2859}"), (12, 0, "\u{E0B0}"), (14, 0, "░"), (15, 0, "▒"), (16, 0, "▓"),
    (18, 0, "\u{2809}"), (20, 0, "\u{2809}"), (0, 1, "│"), (4, 1, "│"), (6, 1, "│"),
    (8, 1, "▄"), (0, 2, "│"),
  ]
  private let fg = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 1)
  private let bg = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 1)
  /// How far a pixel may sit from an exact colour.
  private let tolerance: CGFloat = 0.02

  /// One capture of the terminal view, addressed in bitmap pixels.
  @MainActor
  private struct CellPixels {
    let capture: RenderedView
    /// Bitmap pixels per point.
    let scale: CGFloat
    /// The terminal view's top-left, in bitmap pixels, unsnapped.
    let originX: CGFloat
    let originY: CGFloat
    /// A cell's size in bitmap pixels.
    let cellWidth: CGFloat
    let cellHeight: CGFloat

    /// Cell column `col`'s left pixel edge.
    func x(_ col: Int) -> Int {
      Int((originX + CGFloat(col) * cellWidth + 0.5).rounded(.down))
    }

    /// Cell row `row`'s top pixel edge.
    func y(_ row: Int) -> Int {
      Int((originY + CGFloat(row) * cellHeight + 0.5).rounded(.down))
    }

    /// The colour of bitmap pixel `(x, y)`.
    func color(_ x: Int, _ y: Int) -> NSColor {
      let root = capture.root
      let bounds = root.bounds
      let down = (CGFloat(y) + 0.5) / scale
      let point = NSPoint(
        x: bounds.minX + (CGFloat(x) + 0.5) / scale,
        y: root.isFlipped ? bounds.minY + down : bounds.maxY - down)
      return capture.color(at: point, in: root)
    }
  }

  private func isColor(_ color: NSColor, _ want: NSColor) -> Bool {
    colorDistance(color, want) <= tolerance
  }

  private func isFg(_ pixels: CellPixels, _ x: Int, _ y: Int) -> Bool {
    isColor(pixels.color(x, y), fg)
  }

  private func isBg(_ pixels: CellPixels, _ x: Int, _ y: Int) -> Bool {
    isColor(pixels.color(x, y), bg)
  }

  /// The share of the way from bg to fg that `color` lies, 0 for bg and 1 for fg.
  private func inkShare(_ color: NSColor) -> CGFloat {
    colorDistance(color, bg) / colorDistance(fg, bg)
  }

  /// The rows of column `x`, from `y0` up to `y1`, that are fg.
  private func fgRows(_ pixels: CellPixels, x: Int, from y0: Int, to y1: Int) -> [Int] {
    (y0..<y1).filter { isFg(pixels, x, $0) }
  }

  /// The columns of row `y`, from `x0` up to `x1`, that are fg.
  private func fgColumns(_ pixels: CellPixels, y: Int, from x0: Int, to x1: Int) -> [Int] {
    (x0..<x1).filter { isFg(pixels, $0, y) }
  }

  private func describe(_ color: NSColor) -> String {
    guard let c = color.usingColorSpace(.sRGB) else { return "\(color)" }
    return String(format: "(%.3f, %.3f, %.3f)", c.redComponent, c.greenComponent, c.blueComponent)
  }

  /// Starts a session printing the fixture, waits until it shows, checks the premises and
  /// captures the terminal view; `nil`, with the test failed, when a step does not happen. The
  /// caller shuts the fixture down.
  private func paint(
    file: StaticString = #filePath, line: UInt = #line
  ) -> (TerminalPaneFixture, CellPixels)? {
    XCTAssertEqual(
      wolf_ffi_load_config().line_height(), 180,
      "premise: the shipped line height must be 180 %, the one that leaves the cell taller than"
        + " the glyph box", file: file, line: line)
    guard let fixture = TerminalPaneFixture(command: command, file: file, line: line) else {
      return nil
    }
    let metrics = fixture.live.metrics
    let glyphBox = CTFontGetAscent(metrics.font) + CTFontGetDescent(metrics.font)
    XCTAssertGreaterThan(
      metrics.cellHeight, glyphBox,
      "premise: the cell height must exceed the font's ascent plus descent, or a glyph drawn"
        + " from the font could reach the cell's edges", file: file, line: line)
    XCTAssertTrue(
      fixture.converge(),
      "premise: the container must host a terminal view and size the session: \(fixture.state)",
      file: file, line: line)
    let shown = fixture.live.waitFor(timeout: TerminalPaneFixture.timeout) {
      let cells = fixture.frame.row_cells(2)
      return cells.count > 0 && cells[0].text().toString() == "│"
    }
    guard shown else {
      XCTFail(
        "premise: the session never printed the fixture's row 2: \(fixture.state)", file: file,
        line: line)
      fixture.shutdown()
      return nil
    }
    let frame = fixture.frame
    for (col, row, text) in fixtureCells {
      let cells = frame.row_cells(UInt16(row))
      let got = cells.count > col ? cells[col].text().toString() : "<none>"
      XCTAssertEqual(
        got, text,
        "premise: cell (\(col), \(row)) must read \(text); a shift means the emulator gave a"
          + " fixture character another width", file: file, line: line)
    }
    let capture = fixture.render()
    guard let view = fixture.terminalViews.first else {
      XCTFail(
        "no TerminalPaneView after a render wake: syncTerminalViews created none", file: file,
        line: line)
      fixture.shutdown()
      return nil
    }
    let root = capture.root
    let scale = CGFloat(capture.bitmap.pixelsWide) / root.bounds.width
    let origin = root.convert(NSPoint.zero, from: view)
    let top = root.isFlipped ? origin.y - root.bounds.minY : root.bounds.maxY - origin.y
    let pixels = CellPixels(
      capture: capture, scale: scale, originX: (origin.x - root.bounds.minX) * scale,
      originY: top * scale, cellWidth: metrics.cellWidth * scale,
      cellHeight: metrics.cellHeight * scale)
    return (fixture, pixels)
  }

  /// B1.
  func testAVerticalLineRunsUnbrokenThroughThreeRows() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    let (x0, x1) = (p.x(0), p.x(1))
    let middle = (p.y(0) + p.y(1)) / 2
    let columns = fgColumns(p, y: middle, from: x0, to: x1)
    XCTAssertTrue(
      !columns.isEmpty && 2 * columns.count < x1 - x0,
      "│ in cell (0, 0) must be a stroke at least a pixel and under half the cell wide: at its"
        + " middle row \(middle), \(columns.count) of the cell's columns \(x0)..<\(x1) are fg"
        + " (\(columns)). None means no solid stroke, as an antialiased font glyph draws; half"
        + " or more means a wider shape")
    let (top, bottom) = (p.y(0), p.y(3))
    for x in columns {
      let gaps = (top..<bottom).filter { !isFg(p, x, $0) }
      XCTAssertTrue(
        gaps.isEmpty,
        "column \(x) of the stacked │ must be fg in every row \(top)..<\(bottom), across the row"
          + " boundaries at \(p.y(1)) and \(p.y(2)); rows \(gaps.prefix(8)) are not. A run of bg"
          + " at the top and bottom of each cell means the line keeps to the glyph box; a lone"
          + " row at a boundary means a cell's edge was not snapped or its clip is short")
    }
  }

  /// B2.
  func testAFullBlockFillsItsCellToEveryEdge() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    let (x0, x1, y0, y1) = (p.x(2), p.x(3), p.y(0), p.y(1))
    var unfilled: [String] = []
    for y in y0..<y1 {
      for x in x0..<x1 where !isFg(p, x, y) {
        unfilled.append("(\(x), \(y)) \(describe(p.color(x, y)))")
      }
    }
    XCTAssertTrue(
      unfilled.isEmpty,
      "█ must make every pixel of cell (2, 0), \(x0)..<\(x1) × \(y0)..<\(y1), fg; these are not"
        + " (first 8): \(unfilled.prefix(8)). Bg rows at the top and bottom mean the block keeps"
        + " to the glyph box; one bg column or row at an edge means the edge was not snapped or"
        + " the clip is short")
    let middle = (y0 + y1) / 2
    for x in [x0 - 1, x1] {
      XCTAssertTrue(
        isBg(p, x, middle),
        "the pixel (\(x), \(middle)) beside █'s cell, in a space's cell, must be bg, not"
          + " \(describe(p.color(x, middle))): fg there means the block spills past its cell")
    }
  }

  /// B3.
  func testARoundedBoxMeetsItsLines() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    let (y0, y1) = (p.y(0), p.y(1))
    for (col, joint) in [(5, "╭ meets ─"), (6, "─ meets ╮")] {
      let edge = p.x(col)
      let left = fgRows(p, x: edge - 1, from: y0, to: y1)
      let right = fgRows(p, x: edge, from: y0, to: y1)
      XCTAssertTrue(
        !left.isEmpty && left == right,
        "\(joint): the fg rows of column \(edge - 1) (left of the cell edge) and of column"
          + " \(edge) (right of it) must be the same, non-empty: they are \(left) and \(right)."
          + " A difference means the stroke changes height or stops short at the boundary")
    }
    let boundary = p.y(1)
    for (col, joint) in [(4, "╭ meets │"), (6, "╮ meets │")] {
      let (x0, x1) = (p.x(col), p.x(col + 1))
      let above = fgColumns(p, y: boundary - 1, from: x0, to: x1)
      let below = fgColumns(p, y: boundary, from: x0, to: x1)
      XCTAssertTrue(
        !above.isEmpty && above == below,
        "\(joint): in columns \(x0)..<\(x1), the fg pixels of row \(boundary - 1) (bottom of row"
          + " 0) and of row \(boundary) (top of row 1) must be the same, non-empty: they are"
          + " \(above) and \(below). Empty above means the corner stops short of its cell's"
          + " bottom edge; a difference means the corner's stroke and the line's are not aligned")
    }
  }

  /// B4.
  func testUpperAndLowerHalvesMeetWithNoSeam() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    let (x0, x1) = (p.x(8), p.x(9))
    let (top, boundary, bottom) = (p.y(0), p.y(1), p.y(2))
    var blended: [String] = []
    for y in top..<bottom {
      for x in x0..<x1 where !isFg(p, x, y) && !isBg(p, x, y) {
        blended.append("(\(x), \(y)) \(describe(p.color(x, y)))")
      }
    }
    XCTAssertTrue(
      blended.isEmpty,
      "every pixel of ▀ over ▄, \(x0)..<\(x1) × \(top)..<\(bottom), must be fg or bg; these"
        + " blend (first 8): \(blended.prefix(8)), an antialiased edge")
    let half = p.cellHeight / 2
    for x in x0..<x1 {
      let upper = fgRows(p, x: x, from: top, to: boundary)
      let upperEnd = (upper.last ?? top - 1) + 1
      XCTAssertTrue(
        upper.first == top && upper.count == upperEnd - top
          && abs(CGFloat(upperEnd) - (CGFloat(top) + half)) <= 1,
        "column \(x) of ▀ must be fg from the cell's top row \(top) without a break to within 1"
          + " px of \(CGFloat(top) + half), half the cell; its fg rows are \(upper)")
      let lower = fgRows(p, x: x, from: boundary, to: bottom)
      let lowerStart = lower.first ?? bottom
      XCTAssertTrue(
        lower.last == bottom - 1 && lower.count == bottom - lowerStart
          && abs(CGFloat(lowerStart) - (CGFloat(boundary) + half)) <= 1,
        "column \(x) of ▄ must be fg without a break from within 1 px of"
          + " \(CGFloat(boundary) + half), half the cell, to the cell's bottom row \(bottom - 1);"
          + " its fg rows are \(lower)")
    }
  }

  /// B5.
  func testBrailleDotsSitWhereTheirBitsSay() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    let (x0, x1, y0, y1) = (p.x(10), p.x(11), p.y(0), p.y(1))
    let subWidth = CGFloat(x1 - x0) / 2
    let subHeight = CGFloat(y1 - y0) / 4
    // U+2859 sets dots 1, 4, 5 and 7, as (column, row) of the 2 × 4 grid.
    let on = [(1, (0, 0)), (4, (1, 0)), (5, (1, 1)), (7, (0, 3))]
    let off = [(2, (0, 1)), (3, (0, 2)), (6, (1, 2)), (8, (1, 3))]
    // The pixels whose centres lie 1 px inside sub-cell `at`, and the sub-cell's centre.
    func subCell(_ at: (Int, Int)) -> (pixels: [(Int, Int)], centre: CGPoint) {
      let left = CGFloat(x0) + CGFloat(at.0) * subWidth
      let top = CGFloat(y0) + CGFloat(at.1) * subHeight
      var pixels: [(Int, Int)] = []
      for y in y0..<y1 {
        for x in x0..<x1 {
          let (cx, cy) = (CGFloat(x) + 0.5, CGFloat(y) + 0.5)
          if cx >= left + 1 && cx < left + subWidth - 1 && cy >= top + 1
            && cy < top + subHeight - 1
          {
            pixels.append((x, y))
          }
        }
      }
      return (pixels, CGPoint(x: left + subWidth / 2, y: top + subHeight / 2))
    }
    for (dot, at) in on {
      let (pixels, centre) = subCell(at)
      let ink = pixels.filter { isFg(p, $0.0, $0.1) }
      XCTAssertFalse(
        ink.isEmpty,
        "dot \(dot) of ⡙ is set, so its sub-cell (column, row) \(at), centred at \(centre), must"
          + " hold fg pixels, but holds none: the dot is missing or drawn elsewhere")
      guard !ink.isEmpty else { continue }
      let n = CGFloat(ink.count)
      let cx = ink.map { CGFloat($0.0) + 0.5 }.reduce(0, +) / n
      let cy = ink.map { CGFloat($0.1) + 0.5 }.reduce(0, +) / n
      let offBy = ((cx - centre.x) * (cx - centre.x) + (cy - centre.y) * (cy - centre.y))
        .squareRoot()
      XCTAssertLessThanOrEqual(
        offBy, 1.5,
        "dot \(dot) of ⡙ must be centred in its sub-cell \(at): its ink's centroid (\(cx), \(cy))"
          + " is \(offBy) px from the sub-cell's centre \(centre), over 1.5")
    }
    for (dot, at) in off {
      let (pixels, _) = subCell(at)
      let ink = pixels.filter { !isBg(p, $0.0, $0.1) }
      XCTAssertTrue(
        ink.isEmpty,
        "dot \(dot) of ⡙ is clear, so its sub-cell \(at) must be bg, but \(ink.count) pixels hold"
          + " ink (first 8: \(ink.prefix(8))): a dot is drawn in another dot's place")
    }
  }

  /// B6.
  func testDecorationsDrawOverADrawnCell() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    // `⠉`'s own dots lie in the cell's top quarter; these rows lie below them.
    let from = Int((CGFloat(p.y(0)) + p.cellHeight / 4 + 1).rounded(.down))
    let rows = from..<(p.y(1) - 1)
    for (col, decoration) in [(18, "underlined"), (20, "struck through")] {
      let (x0, x1) = (p.x(col), p.x(col + 1))
      var strongest: CGFloat = 0
      for y in rows {
        for x in x0..<x1 {
          strongest = max(strongest, inkShare(p.color(x, y)))
        }
      }
      // The thinnest decoration stroke, the face's strikethrough, covers over 0.4 of some pixel row.
      XCTAssertGreaterThanOrEqual(
        strongest, 0.4,
        "⠉ in cell (\(col), 0) is \(decoration), so some pixel of columns \(x0)..<\(x1) in rows"
          + " \(rows) must be at least 0.4 of the way from bg to fg, but the most is"
          + " \(strongest): the decoration is not drawn for a cell drawn from code")
    }
  }

  /// B7.
  func testAPowerlineArrowFillsTheCellHeight() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    let x = p.x(12)
    let (y0, y1) = (p.y(0), p.y(1))
    let from = Int((CGFloat(y0) + p.cellHeight / 8).rounded(.up))
    let to = Int((CGFloat(y0) + 7 * p.cellHeight / 8).rounded(.down))
    let unfilled = (from..<to).filter { !isFg(p, x, $0) }
    XCTAssertTrue(
      unfilled.isEmpty,
      "U+E0B0's left pixel column \(x) must be fg in rows \(from)..<\(to), the middle three"
        + " quarters of the cell; rows \(unfilled.prefix(8)) are not. A blend in every row means"
        + " the left edge is not on a pixel edge; bg means the arrow is missing")
    for y in [y0, y1 - 1] {
      let share = inkShare(p.color(x, y))
      XCTAssertGreaterThanOrEqual(
        share, 0.1,
        "U+E0B0 must reach the cell's top and bottom rows: pixel (\(x), \(y)) is"
          + " \(describe(p.color(x, y))), \(share) of the way from bg to fg, under 0.1. Bg there"
          + " means the arrow keeps to the glyph box or stops short of the cell's edge")
    }
  }

  /// B8.
  func testShadesFillAtTheirCoverage() {
    guard let painted = paint() else { return }
    let (fixture, p) = painted
    defer { fixture.shutdown() }
    // sRGB white blended over black at alpha 0.25, 0.5 and 0.75, as an offscreen capture reads it.
    for (col, char, level) in [(14, "░", 0.251), (15, "▒", 0.502), (16, "▓", 0.749)] {
      let want = NSColor(srgbRed: level, green: level, blue: level, alpha: 1)
      let (x0, x1, y0, y1) = (p.x(col) + 1, p.x(col + 1) - 1, p.y(0) + 1, p.y(1) - 1)
      var wrong: [String] = []
      for y in y0..<y1 {
        for x in x0..<x1 where !isColor(p.color(x, y), want) {
          wrong.append("(\(x), \(y)) \(describe(p.color(x, y)))")
        }
      }
      XCTAssertTrue(
        wrong.isEmpty,
        "\(char) in cell (\(col), 0) must make every pixel 1 px inside the cell, \(x0)..<\(x1)"
          + " × \(y0)..<\(y1), \(describe(want)), fg blended over bg at its coverage; these are"
          + " not (first 8): \(wrong.prefix(8)). Bg and fg pixels mean a pattern or the font's"
          + " glyph; one uniform other grey means another coverage")
    }
  }
}

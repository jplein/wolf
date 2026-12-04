// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class GridRowPaintTests: XCTestCase {

  // `mod flag` bits in `crates/wolf-ffi/src/lib.rs`, as `GlyphStyleTests` mirrors them.
  private let bold: UInt8 = 1 << 0
  private let underline: UInt8 = 1 << 2
  private let strikethrough: UInt8 = 1 << 4

  /// `mod packed_color`'s is-set bit in `crates/wolf-ffi/src/lib.rs`, written out rather than
  /// read from `GridRowPaint`, so the test pins the seam to the bridge.
  private let set: UInt32 = 1 << 24
  /// The row's background, and the colour an unset background takes, in `columns`.
  private let rowBg: UInt32 = 0xAA

  /// `"a 漢 b"`: a glyph, a plain space, a wide character and its empty placeholder, an
  /// underlined space and a glyph; column 1 alone has a background of its own.
  private var columns: GridRowPaint.Columns {
    GridRowPaint.Columns(
      text: Array("a 漢 b".utf8), ends: [1, 2, 5, 5, 6, 7],
      fg: Array(repeating: set | 0x1111, count: 6),
      bg: [set | rowBg, set | 0xBB, set | rowBg, 0, set | rowBg, set | rowBg],
      special: Array(repeating: 0, count: 6), flags: [0, 0, 0, 0, underline, 0])
  }

  private func decode(_ columns: GridRowPaint.Columns) -> GridRowPaint {
    GridRowPaint(columns, background: rowBg, unsetBackground: rowBg)
  }

  /// One cell of `text` with background `bg` and flags `flags`.
  private func cell(_ text: String, bg: UInt32 = 0, flags: UInt8 = 0) -> GridRowPaint.Columns {
    let bytes = Array(text.utf8)
    return GridRowPaint.Columns(
      text: bytes, ends: [UInt32(bytes.count)], fg: [set | 0x1111], bg: [bg], special: [0],
      flags: [flags])
  }

  func testCellsDecodeFromTheJoinedTextAndItsEnds() {
    XCTAssertEqual(
      decode(columns).texts, ["a", " ", "漢", "", " ", "b"],
      "each cell's text is its bytes from the previous end to its own: a cell holding the"
        + " text before it means its start was taken as 0")
  }

  func testACellOnTheRowsBackgroundFillsNothingAndAnotherFillsItsOwn() {
    XCTAssertEqual(
      decode(columns).fills, [GridRowPaint.Fill(col: 1, rgb: 0xBB)],
      "only column 1, on 0xBB, fills, in its own colour: a fill for a column on the row's"
        + " 0xAA repaints what draw already filled, and 0xAA at column 1 paints it the row's")
  }

  func testAnUnsetBackgroundTakesTheUnsetColour() {
    XCTAssertEqual(
      GridRowPaint(cell("x"), background: 0x12_3456, unsetBackground: 0x12_3456).fills, [],
      "an unset background takes the unset colour, here the row's 0x123456, so it fills nothing")
    XCTAssertEqual(
      GridRowPaint(cell("x"), background: 0, unsetBackground: 0x12_3456).fills,
      [GridRowPaint.Fill(col: 0, rgb: 0x12_3456)],
      "an unset background over a row of 0 must fill the unset colour 0x123456: no fill, or"
        + " a fill of 0, means the packed rgb of an unset colour was taken for its colour")
  }

  func testASpaceDrawsNoGlyphUnlessDecorated() {
    XCTAssertEqual(
      decode(cell(" ")).glyphs, [], "a plain space inks nothing, so it must draw nothing")
    for (name, flags) in [("underlined", underline), ("struck", strikethrough)] {
      let glyphs = decode(cell(" ", flags: flags)).glyphs
      XCTAssertEqual(
        glyphs.count, 1,
        "a \(name) space must draw one glyph, for its decoration; none drops the line")
      XCTAssertNil(
        glyphs.first?.text,
        "a \(name) space's glyph carries no text, so it builds no CTLine; \(glyphs)")
    }
  }

  func testAnEmptyCellDrawsNothing() {
    let glyphs = decode(columns).glyphs
    XCTAssertEqual(
      glyphs.map(\.col), [0, 2, 4, 5],
      "the drawing columns are a, 漢, the underlined space and b: column 3, the wide"
        + " character's empty placeholder, drawing would paint over 漢's right half")
  }

  func testAGlyphCarriesItsForegroundAndResolvedStyle() {
    let fg = set | 0x12_3456
    let special = set | 0x65_4321
    let columns = GridRowPaint.Columns(
      text: Array("B".utf8), ends: [1], fg: [fg], bg: [0], special: [special],
      flags: [bold | underline])
    let glyph = decode(columns).glyphs.first
    XCTAssertEqual(glyph?.text, "B", "premise: the cell must draw its glyph")
    XCTAssertEqual(
      glyph?.fg, FfiColor(rgb: 0x12_3456, set: true), "the glyph's fg is the cell's, unpacked")
    XCTAssertEqual(
      glyph?.style.face, .bold, "a cell with the bold bit draws bold; regular means flags were lost"
    )
    XCTAssertEqual(
      glyph?.style.underline, .straight, "a cell with the underline bit draws its underline")
    XCTAssertEqual(
      glyph?.style.underlineColor, FfiColor(rgb: 0x65_4321, set: true),
      "the underline takes the set special colour, not the fg")
  }

  func testColumnsThatDisagreeDecodeToNothing() {
    let cases: [(String, GridRowPaint.Columns)] = [
      (
        "fg one entry longer",
        GridRowPaint.Columns(
          text: Array("ab".utf8), ends: [1, 2], fg: [set, set, set], bg: [set | 0xBB, set | 0xBB],
          special: [0, 0], flags: [0, 0])
      ),
      (
        "ends decreasing",
        GridRowPaint.Columns(
          text: Array("ab".utf8), ends: [2, 1], fg: [set, set], bg: [set | 0xBB, set | 0xBB],
          special: [0, 0], flags: [0, 0])
      ),
      (
        "last end past the text",
        GridRowPaint.Columns(
          text: Array("ab".utf8), ends: [1, 5], fg: [set, set], bg: [set | 0xBB, set | 0xBB],
          special: [0, 0], flags: [0, 0])
      ),
    ]
    for (name, columns) in cases {
      let paint = decode(columns)
      XCTAssert(
        paint.fills.isEmpty && paint.glyphs.isEmpty && paint.texts.isEmpty,
        "columns with \(name) must decode to nothing, since reading them traps on an index;"
          + " they decoded fills \(paint.fills), glyphs \(paint.glyphs), texts \(paint.texts)")
    }
  }

  func testAPackedColourIsSetOnlyWithItsSetBit() {
    XCTAssertEqual(GridRowPaint.colorSet, set, "colorSet must be mod packed_color's SET, 1 << 24")
    XCTAssertEqual(
      GridRowPaint.color(packed: set | 0x12_3456), FfiColor(rgb: 0x12_3456, set: true),
      "a packed colour with its set bit is set, in its low 24 bits")
    XCTAssertEqual(
      GridRowPaint.color(packed: 0x12_3456), FfiColor(rgb: 0x12_3456, set: false),
      "a packed colour without its set bit is unset, whatever its rgb")
    XCTAssertEqual(
      GridRowPaint.color(packed: set), FfiColor(rgb: 0, set: true),
      "the set bit alone is set black")
  }

  func testInkedTextIsNilForAnEmptyCellOrASpace() {
    let paint = decode(columns)
    XCTAssertEqual(paint.inkedText(at: 0), "a", "column 0 inks a")
    XCTAssertEqual(paint.inkedText(at: 2), "漢", "column 2 inks 漢")
    for col in [1, 3, 6] {
      XCTAssertNil(
        paint.inkedText(at: col),
        "column \(col), a space, the empty placeholder or past the row, inks nothing, so a block"
          + " cursor there redraws no glyph")
    }
  }
}

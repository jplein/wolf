// Paints struck-through and plain rows of `x` and checks the strike lies through the letters,
// and checks the strike the shipped face's own metrics give.

import AppKit
import CoreText
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// Where `GlyphPainter` strikes through lowercase letters, at the shipped font and 180 % line
/// height, which leaves the cell far taller than the face: in an editor pane and a terminal pane
/// over a real core. ST4 starts no core and paints nothing: it reads the place and thickness
/// `CellMetrics` gives the shipped face's strike.
///
/// Each painting test paints two rows of eight `x` in the same colours, one struck through and
/// one plain, two cell rows apart, and compares them pixel row by pixel row, counted from each
/// row's top.
/// An ink row is one where some pixel of the plain row is not the background, so the ink rows
/// run from the `x`'s top to its baseline. A stroke row is one where some pixel of the struck row
/// is not the plain row's pixel at the same place, so the stroke rows are the strike alone. The
/// strike lies through the letters when its rows lie strictly inside the ink rows.
///
/// Positions are bitmap pixels from the capture's top-left. A message that starts `premise:`
/// means the fixture or the environment is not what the assertions rest on.
@MainActor
final class StrikethroughPaintTests: XCTestCase {
  /// The family `wolf_ffi_load_config()` defaults to, whose strike the tests place.
  private static let defaultFamily = "iA Writer Mono S"
  /// Both rows' colours, packed RGB: white on a blue no default colour is near.
  nonisolated private static let fgRGB: UInt32 = 0xFF_FFFF
  nonisolated private static let bgRGB: UInt32 = 0x0A_3C78
  /// The cells each row's `x` fill.
  private static let columns = 8
  /// How far two colours may lie apart and still count as the same pixel.
  private static let tolerance: CGFloat = 0.02

  /// The shipped point size on macOS, `DEFAULT_FONT_SIZE_MACOS` in
  /// `crates/wolf-core/src/config.rs`, at which `expectedTop` and `expectedThickness` hold.
  private static let shippedPointSize: CGFloat = 14
  /// The shipped face's strike top above the baseline at `shippedPointSize`, in points: its OS/2
  /// `yStrikeoutPosition`, 309 at 1000 units per em, as measured from the vendored TTF.
  private static let expectedTop = 4.326
  /// The shipped face's strike thickness at `shippedPointSize`, in points: its OS/2
  /// `yStrikeoutSize`, 60 at 1000 units per em, as measured from the vendored TTF. The face's
  /// underline, which a face with no `yStrikeoutSize` takes instead, is as thick.
  private static let expectedThickness = 0.84
  /// How far a strike's measure may lie from the expected one, in points.
  private static let strikeAccuracy = 1e-9

  /// The `:lua` line the editor test types: `x` rows on buffer lines 1 and 3, struck and plain
  /// in otherwise equal highlights, spell off so no undercurl inks below the baseline, and the
  /// cursor on line 4. It holds no `|`, which would end the `:lua` command.
  private static let editorLine =
    "lua local b=vim.api.nvim_get_current_buf()"
    + " local ns=vim.api.nvim_create_namespace('wolf_test_strike')"
    + " vim.api.nvim_set_hl(0,'WolfTestStruck',{fg='#FFFFFF',bg='#0A3C78',strikethrough=true})"
    + " vim.api.nvim_set_hl(0,'WolfTestPlain',{fg='#FFFFFF',bg='#0A3C78'})"
    + " vim.wo.spell=false"
    + " vim.api.nvim_buf_set_lines(b,0,-1,false,{'xxxxxxxx','','xxxxxxxx',''})"
    + " vim.api.nvim_buf_set_extmark(b,ns,0,0,{end_col=8,hl_group='WolfTestStruck'})"
    + " vim.api.nvim_buf_set_extmark(b,ns,2,0,{end_col=8,hl_group='WolfTestPlain'})"
    + " vim.api.nvim_win_set_cursor(0,{4,0}) vim.bo[b].modified=false"

  /// The terminal test's session: the struck row, a blank row and the plain row, in one
  /// truecolour SGR, then the cursor moved below them.
  private static let terminalCommand =
    "printf '\\033[38;2;255;255;255;48;2;10;60;120m\\033[9mxxxxxxxx\\033[29m\\r\\n\\r\\n"
    + "xxxxxxxx\\033[0m\\r\\n'; exec sleep 600"

  /// What a test reads of one cell of the frame core publishes.
  private struct Cell {
    let text: String
    let fg: UInt32
    let bg: UInt32
    /// Whether the cell's style strikes through, as the painter reads it.
    let strikes: Bool

    /// Whether the cell is an `x` in the rows' colours.
    var isX: Bool {
      text == "x" && fg == StrikethroughPaintTests.fgRGB && bg == StrikethroughPaintTests.bgRGB
    }
  }

  /// One capture, addressed in bitmap pixels.
  @MainActor
  private struct Pixels {
    let capture: RenderedView
    /// Bitmap pixels per point.
    let scale: CGFloat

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

  // MARK: - Tests

  /// ST1.
  func testEditorGridStrikesThroughTheXHeight() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    guard checkFace(fixture.live.metrics) else { return }
    let handle = fixture.handle
    fixture.typeEx(Self.editorLine)
    var rows: [[Cell]] = []
    let shown = fixture.wake {
      let frame = handle.read_frame_for_grid(handle.grid_for_win(handle.active_win()))
      let cols = Int(frame.cols())
      let cells = frame.cells()
      guard frame.rows() > 3, cols >= Self.columns, cells.len() >= 3 * cols else { return false }
      rows = [0, 2].map { row in
        (0..<Self.columns).map {
          let cell = cells[row * cols + $0]
          let style = GlyphStyleResolver.resolve(
            flags: cell.flags(), fg: cell.fg(), special: cell.special())
          return Cell(
            text: cell.text().toString(), fg: cell.fg().rgb, bg: cell.bg().rgb,
            strikes: style.strikethrough)
        }
      }
      return rows.joined().allSatisfy { $0.isX }
    }
    guard shown else {
      XCTFail(
        "premise: the active grid never showed \(Self.columns) x in #FFFFFF on #0A3C78 on rows 0"
          + " and 2: the typed :lua line did not run, or its highlights did not apply")
      return
    }
    guard checkFlags(struck: rows[0].map(\.strikes), plain: rows[1].map(\.strikes)) else { return }

    let capture = fixture.render()
    let root = capture.root
    let p = Pixels(capture: capture, scale: CGFloat(capture.bitmap.pixelsWide) / root.bounds.width)
    let metrics = fixture.live.metrics
    guard let height = wholePixels(metrics.cellHeight * p.scale) else { return }
    let background = srgbColour(Self.bgRGB)
    // The grid's first rows lie in the container's top third, below the statusbar strip.
    let scan = Int((root.bounds.height / 3 * p.scale).rounded(.down))
    var box: (x0: Int, x1: Int, y0: Int, y1: Int)?
    for y in 0..<scan {
      for x in 0..<capture.bitmap.pixelsWide
      where colorDistance(p.color(x, y), background) <= Self.tolerance {
        let b = box ?? (x, x, y, y)
        box = (min(b.x0, x), max(b.x1, x), min(b.y0, y), max(b.y1, y))
      }
    }
    guard let box else {
      XCTFail(
        "premise: no pixel of the top \(scan) rows is #0A3C78, so the rows' cells are not found")
      return
    }
    let width = CGFloat(Self.columns) * metrics.cellWidth * p.scale
    XCTAssertTrue(
      abs(CGFloat(box.x1 + 1 - box.x0) - width) <= 1 && abs(box.y1 + 1 - box.y0 - 3 * height) <= 1,
      "premise: the #0A3C78 pixels span columns \(box.x0)...\(box.x1) and rows \(box.y0)...\(box.y1),"
        + " not \(width) px by \(3 * height) px, \(Self.columns) cells by three rows, so they are"
        + " not the two rows' cells alone")
    let bands = measure(
      p, columns: box.x0..<(box.x1 + 1), struckTop: box.y0, plainTop: box.y0 + 2 * height,
      height: height, background: background)
    assertStrikesThroughTheXHeight(
      bands, baseline: metrics.baseline * p.scale, pane: "the editor grid")
  }

  /// ST2.
  func testTerminalPaneStrikesThroughTheXHeight() {
    guard let fixture = TerminalPaneFixture(command: Self.terminalCommand) else { return }
    defer { fixture.shutdown() }
    let metrics = fixture.live.metrics
    guard checkFace(metrics) else { return }
    XCTAssertTrue(
      fixture.converge(),
      "premise: the container must host a terminal view and size the session: \(fixture.state)")
    let shown = fixture.live.waitFor(timeout: TerminalPaneFixture.timeout) {
      let cells = fixture.frame.row_cells(2)
      return cells.count >= Self.columns && cells[Self.columns - 1].text().toString() == "x"
    }
    guard shown else {
      XCTFail("premise: the session never printed the plain row 2: \(fixture.state)")
      return
    }
    let frame = fixture.frame
    let strikethrough = TerminalCellStyle.Flag.strikethrough.rawValue
    let rows = [0, 2].map { row in
      frame.row_cells(UInt16(row)).prefix(Self.columns).map {
        Cell(
          text: $0.text().toString(), fg: $0.fg().rgb, bg: $0.bg().rgb,
          strikes: $0.flags() & strikethrough != 0)
      }
    }
    let painted = rows.joined().allSatisfy { $0.isX }
    guard rows.allSatisfy({ $0.count == Self.columns }), painted else {
      XCTFail(
        "premise: rows 0 and 2 must each hold \(Self.columns) x in #FFFFFF on #0A3C78:"
          + " \(fixture.state)")
      return
    }
    guard checkFlags(struck: rows[0].map(\.strikes), plain: rows[1].map(\.strikes)) else { return }

    let capture = fixture.render()
    guard let view = fixture.terminalViews.first else {
      XCTFail("no TerminalPaneView after a render wake: syncTerminalViews created none")
      return
    }
    let root = capture.root
    let p = Pixels(capture: capture, scale: CGFloat(capture.bitmap.pixelsWide) / root.bounds.width)
    guard let height = wholePixels(metrics.cellHeight * p.scale) else { return }
    let origin = root.convert(NSPoint.zero, from: view)
    let top = (root.isFlipped ? origin.y - root.bounds.minY : root.bounds.maxY - origin.y) * p.scale
    let left = (origin.x - root.bounds.minX) * p.scale
    // A cell's edge `v` moves to `floor(v + 0.5)`, the rule the painter snaps by.
    func snap(_ v: CGFloat) -> Int { Int((v + 0.5).rounded(.down)) }
    let x0 = snap(left)
    let x1 = snap(left + CGFloat(Self.columns) * metrics.cellWidth * p.scale)
    let bands = measure(
      p, columns: x0..<x1, struckTop: snap(top), plainTop: snap(top) + 2 * height, height: height,
      background: srgbColour(Self.bgRGB))
    assertStrikesThroughTheXHeight(
      bands, baseline: metrics.baseline * p.scale, pane: "the terminal pane")
  }

  /// ST4.
  func testDefaultFaceStrikesAtItsOS2Values() {
    guard LiveCore.stageFonts() else { return }
    let metrics = CellMetrics.measured(
      family: Self.defaultFamily, pointSize: Self.shippedPointSize, lineHeightPercent: 180)
    let font = metrics.font
    let family = CTFontCopyFamilyName(font) as String
    guard family == Self.defaultFamily else {
      XCTFail(
        "premise: \(Self.defaultFamily) measured as \(family): its staged tree was not registered"
          + " with CoreText, so the Menlo fallback was measured")
      return
    }
    let fallback = StrikethroughMetrics(
      position: 0, size: 0,
      pointsPerUnit: Double(CTFontGetSize(font)) / Double(CTFontGetUnitsPerEm(font)),
      xHeight: Double(CTFontGetXHeight(font)),
      underlineThickness: Double(metrics.underlineThickness))
    guard abs(fallback.top - Self.expectedTop) > Self.strikeAccuracy else {
      XCTFail(
        "premise: the fallback top, \(fallback.top) pt, centred on half the x-height, is the"
          + " expected \(Self.expectedTop) pt, so the top cannot tell the OS/2 read from it")
      return
    }
    let strike = metrics.strikethrough
    XCTAssertEqual(
      strike.top, Self.expectedTop, accuracy: Self.strikeAccuracy,
      "\(Self.defaultFamily) at \(Self.shippedPointSize) pt must strike \(Self.expectedTop) pt"
        + " above the baseline, its OS/2 yStrikeoutPosition scaled, but strikes \(strike.top) pt;"
        + " \(fallback.top) pt is the fallback, the stroke centred on half the x-height")
    XCTAssertEqual(
      strike.thickness, Self.expectedThickness, accuracy: Self.strikeAccuracy,
      "\(Self.defaultFamily) at \(Self.shippedPointSize) pt must strike \(Self.expectedThickness)"
        + " pt thick, its OS/2 yStrikeoutSize scaled, but strikes \(strike.thickness) pt thick")
  }

  // MARK: - Premises and measures

  /// Checks the line height, the face and the cell the tests rest on; `false`, with the test
  /// failed, when one does not hold.
  private func checkFace(
    _ metrics: CellMetrics, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let config = wolf_ffi_load_config()
    let family = CTFontCopyFamilyName(metrics.font) as String
    let configured = config.font_family().toString()
    guard config.line_height() == 180, configured == Self.defaultFamily,
      family == Self.defaultFamily
    else {
      XCTFail(
        "premise: the tests rest on the shipped 180 % line height and \(Self.defaultFamily),"
          + " but the config gives \(config.line_height()) % and \(configured), and the grid's"
          + " face is \(family)", file: file, line: line)
      return false
    }
    let glyphBox = CTFontGetAscent(metrics.font) + CTFontGetDescent(metrics.font)
    guard metrics.cellHeight > glyphBox else {
      XCTFail(
        "premise: the cell, \(metrics.cellHeight) pt, must be taller than the face's ascent plus"
          + " descent, \(glyphBox) pt, or a fraction of the cell and of the face could agree",
        file: file, line: line)
      return false
    }
    return true
  }

  /// Checks every struck cell strikes through and no plain one does; `false`, with the test
  /// failed, when not.
  private func checkFlags(
    struck: [Bool], plain: [Bool], file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    guard struck.allSatisfy({ $0 }), !plain.contains(true) else {
      XCTFail(
        "premise: the struck row's cells must all carry the strikethrough flag and the plain"
          + " row's none, but they carry \(struck) and \(plain)", file: file, line: line)
      return false
    }
    return true
  }

  /// `pixels` as a whole count; `nil`, with the test failed, when it is not whole.
  private func wholePixels(
    _ pixels: CGFloat, file: StaticString = #filePath, line: UInt = #line
  ) -> Int? {
    guard pixels == pixels.rounded() else {
      XCTFail(
        "premise: the cell is \(pixels) px tall, not whole, so rows two cells apart lie at"
          + " different sub-pixel offsets and their glyphs differ with no strike",
        file: file, line: line)
      return nil
    }
    return Int(pixels)
  }

  /// The ink rows and the stroke rows over `columns`, each counted from its row's top, of the
  /// struck row whose top is `struckTop` and the plain row whose top is `plainTop`.
  private func measure(
    _ p: Pixels, columns: Range<Int>, struckTop: Int, plainTop: Int, height: Int,
    background: NSColor
  ) -> (ink: [Int], stroke: [Int]) {
    var ink: [Int] = []
    var stroke: [Int] = []
    for row in 0..<height {
      let plain = columns.map { p.color($0, plainTop + row) }
      if plain.contains(where: { colorDistance($0, background) > Self.tolerance }) {
        ink.append(row)
      }
      let differs = zip(columns, plain).contains {
        colorDistance(p.color($0.0, struckTop + row), $0.1) > Self.tolerance
      }
      if differs {
        stroke.append(row)
      }
    }
    return (ink, stroke)
  }

  /// Asserts the stroke rows lie strictly inside the ink rows: below the `x`'s top and above its
  /// baseline row. `baseline` is where the metrics put the baseline, in pixels from a row's top.
  private func assertStrikesThroughTheXHeight(
    _ bands: (ink: [Int], stroke: [Int]), baseline: CGFloat, pane: String,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    let (ink, stroke) = bands
    guard ink.count >= 3, let inkTop = ink.first, let inkBottom = ink.last else {
      XCTFail(
        "premise: in \(pane) the plain x must ink at least three pixel rows, but inks \(ink)",
        file: file, line: line)
      return
    }
    guard let strokeTop = stroke.first, let strokeBottom = stroke.last else {
      XCTFail(
        "in \(pane) no pixel of the struck row differs from the plain row's at the same place,"
          + " so no strike is drawn; the x inks rows \(ink)", file: file, line: line)
      return
    }
    XCTAssertGreaterThan(
      strokeTop, inkTop,
      "in \(pane) the strike's first pixel row must lie below the x's first ink row: the stroke"
        + " covers rows \(stroke) and the x inks rows \(ink), with the baseline \(baseline) px"
        + " below the row's top", file: file, line: line)
    XCTAssertLessThan(
      strokeBottom, inkBottom,
      "in \(pane) the strike's last pixel row must lie above the x's last ink row, at its"
        + " baseline: the stroke covers rows \(stroke) and the x inks rows \(ink), with the"
        + " baseline \(baseline) px below the row's top", file: file, line: line)
  }
}

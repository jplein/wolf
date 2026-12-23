// Paints editor rows and the block cursor, and marks the container for display only on a change.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// An editor pane over a live core: its rows and its block cursor paint, sampled through
/// `OffscreenRenderer`, and a render wake marks the container for display exactly when the
/// wake changed a row, the cursor or the rows its scrollbar projects.
///
/// A capture's `cacheDisplay(in:to:)` draws the whole view, whatever was invalidated, so no
/// pixel shows which rects a wake repainted. The wake tests read the invalidation instead,
/// through the container's backing layer's `needsDisplay()`, as `TerminalCursorFocusTests`
/// does, with each premise about it measured rather than assumed.
///
/// With `WOLF_FRAME_STATS` set, `testEveryRowOfATextFullGridInksItsGlyphs` also prints
/// frame-stats reports of its full draws and of a replaced cell's repaint.
@MainActor
final class EditorPaneRepaintTests: XCTestCase {

  /// How many full captures R1 draws, and how many replaced cells it repaints when measuring.
  private static let measuredDraws = 20
  /// The ink R1 and R2 give every `W`, packed and as a colour.
  private static let inkRgb: UInt32 = 0x1E_90FF
  private static let ink = NSColor(srgbRed: 0x1E / 255.0, green: 0x90 / 255.0, blue: 1, alpha: 1)
  /// A pixel within this distance of the ink counts as inked: a glyph's solid strokes, not
  /// its antialiased edges.
  private static let inkDistance: CGFloat = 0.4
  /// A pixel within this distance of a fill counts as that fill.
  private static let fillDistance: CGFloat = 0.1
  /// Inked pixels per `W` cell a row's band must hold at least, a margin under the base
  /// code's measure that the report records.
  private static let inkPixelsPerCell = 8
  /// Glyph-colour pixels the block cursor's cell must hold at least.
  private static let glyphPixels = 4

  /// The `:lua` line of R1: 200 lines of 60 `W`, each `W` in the ink by a match. It holds no
  /// `|`, which would end the command.
  private static let inkLine =
    "lua vim.api.nvim_set_hl(0,'WolfTestInk',{fg='#1E90FF'})"
    + " local l={} for i=1,200 do l[i]=string.rep('W',60) end"
    + " vim.api.nvim_buf_set_lines(0,0,-1,false,l) vim.fn.matchadd('WolfTestInk','W')"
    + " vim.api.nvim_win_set_cursor(0,{1,0})"

  /// The `:lua` line of R2: `W W` on white, the cursor on the first `W`.
  private static let cursorLine =
    "lua vim.api.nvim_set_hl(0,'WolfTestInk',{fg='#1E90FF',bg='#FFFFFF'})"
    + " vim.api.nvim_buf_set_lines(0,0,-1,false,{'W W'}) vim.fn.matchadd('WolfTestInk','W')"
    + " vim.api.nvim_win_set_cursor(0,{1,0})"

  /// The `:lua` line of R3b and R3c: `abc`, the cursor on `a`.
  private static let abcLine =
    "lua vim.api.nvim_buf_set_lines(0,0,-1,false,{'abc'}) vim.api.nvim_win_set_cursor(0,{1,0})"

  /// The `:lua` line of R4: 200 lines of 10 `W`, none wrapping, the cursor on the first.
  private static let shortLinesLine =
    "lua local l={} for i=1,200 do l[i]=string.rep('W',10) end"
    + " vim.api.nvim_buf_set_lines(0,0,-1,false,l) vim.api.nvim_win_set_cursor(0,{1,0})"

  /// The `:lua` line R4 types next: line 151, below the window, replaced by one of 2000 `W`,
  /// which wraps onto more rows than it held, leaving the line count as it was.
  private static let wrapBelowLine =
    "lua vim.api.nvim_buf_set_lines(0,150,151,false,{string.rep('W',2000)})"

  /// The shown pane's grid, and where its cells paint in the container.
  private struct Pane {
    let grid: UInt64
    /// The grid's first cell's origin: the grid rect's plus the geometry's paint offset.
    let origin: CGPoint
    let cellWidth: CGFloat
    let cellHeight: CGFloat
    /// The grid size the pane's geometry fits.
    let cols: Int
    let rows: Int

    /// The rect of `span` cells from `(row, col)`.
    func cells(row: Int, col: Int, span: Int = 1) -> CGRect {
      CGRect(
        x: origin.x + CGFloat(col) * cellWidth, y: origin.y + CGFloat(row) * cellHeight,
        width: CGFloat(span) * cellWidth, height: cellHeight)
    }
  }

  /// One read of the pane's grid through `read_frame_for_grid`, the oracle.
  private struct Oracle {
    let cols: Int
    let rows: Int
    let texts: [String]
    let fg: [FfiColor]
    let bg: [FfiColor]
    let cursorVisible: Bool
    let cursorRow: Int
    let cursorCol: Int
    let cursorShape: UInt8
    let cursorFill: FfiColor
    let cursorGlyph: FfiColor

    init(_ frame: FfiFrame) {
      cols = Int(frame.cols())
      rows = Int(frame.rows())
      let cells = frame.cells()
      texts = (0..<cells.len()).map { cells[$0].text().toString() }
      fg = (0..<cells.len()).map { cells[$0].fg() }
      bg = (0..<cells.len()).map { cells[$0].bg() }
      cursorVisible = frame.cursor_visible()
      cursorRow = Int(frame.cursor_row())
      cursorCol = Int(frame.cursor_col())
      cursorShape = frame.cursor_shape()
      cursorFill = frame.cursor_fill()
      cursorGlyph = frame.cursor_glyph()
    }

    func index(_ row: Int, _ col: Int) -> Int? {
      let index = row * cols + col
      return row < rows && col < cols && index < texts.count ? index : nil
    }

    func text(_ row: Int, _ col: Int) -> String { index(row, col).map { texts[$0] } ?? "" }

    /// The columns of `row` that hold `W` in the ink `rgb`.
    func inkedColumns(_ row: Int, rgb: UInt32) -> [Int] {
      (0..<cols).filter { col in
        guard let index = index(row, col) else { return false }
        return texts[index] == "W" && fg[index].set && fg[index].rgb == rgb
      }
    }
  }

  /// The active pane's grid and geometry, or `nil` before it is bound.
  private func shownPane(_ fixture: TerminalViewFixture) -> Pane? {
    let container = fixture.container
    guard let id = container.activePaneId, let grid = container.panes[id]?.boundGrid,
      let rect = container.paneRects().first(where: { $0.0 == id })?.1
    else { return nil }
    let gridRect = container.gridRect(ofPane: rect)
    let geo = container.geometry(for: gridRect, fullWidth: container.fullWidth(forGrid: grid))
    return Pane(
      grid: grid,
      origin: CGPoint(
        x: gridRect.minX + CGFloat(geo.paintOffsetX), y: gridRect.minY + CGFloat(geo.paintOffsetY)),
      cellWidth: container.metrics.cellWidth, cellHeight: container.metrics.cellHeight,
      cols: geo.cols, rows: geo.rows)
  }

  private func oracle(_ fixture: TerminalViewFixture, _ pane: Pane) -> Oracle {
    Oracle(fixture.handle.read_frame_for_grid(pane.grid))
  }

  /// The colour `rgb` packs, as an sRGB `NSColor`.
  private static func nsColor(_ rgb: UInt32) -> NSColor {
    NSColor(
      srgbRed: CGFloat((rgb >> 16) & 0xFF) / 255, green: CGFloat((rgb >> 8) & 0xFF) / 255,
      blue: CGFloat(rgb & 0xFF) / 255, alpha: 1)
  }

  /// How many of `colors` lie within `distance` of `target`.
  private static func count(_ colors: [NSColor], near target: NSColor, within distance: CGFloat)
    -> Int
  {
    colors.filter { colorDistance($0, target) <= distance }.count
  }

  /// Writes `text` to stdout at once, so it lands before the report `emit()` writes after it.
  private static func label(_ text: String) {
    print("EditorPaneRepaintTests frame stats: \(text)")
    fflush(stdout)
  }

  /// Types `line`, then wakes until the pane's oracle satisfies `holds`; the pane and the
  /// oracle, or `nil` with the test failed as a premise naming `what`.
  private func load(
    _ fixture: TerminalViewFixture, _ line: String, _ what: String,
    until holds: (Pane, Oracle) -> Bool
  ) -> (Pane, Oracle)? {
    fixture.typeEx(line)
    var last: (Pane, Oracle)?
    let held = fixture.wake {
      guard let pane = shownPane(fixture) else { return false }
      let read = oracle(fixture, pane)
      last = (pane, read)
      return holds(pane, read)
    }
    guard held, let last else {
      var seen = "no bound pane"
      if case (let pane, let read)? = last {
        seen =
          "\(read.cols)x\(read.rows) for a \(pane.cols)x\(pane.rows) pane, row 0"
          + " \"\(rowText(0, of: read))\", the cursor at (\(read.cursorRow), \(read.cursorCol))"
      }
      XCTFail("premise: after the :lua line, \(what) never held. The oracle read \(seen)")
      return nil
    }
    return last
  }

  private func rowText(_ row: Int, of oracle: Oracle) -> String {
    (0..<oracle.cols).map { oracle.text(row, $0) }.joined()
  }

  /// R1: every row of a grid full of text paints its glyphs, in their colour, in its own band.
  func testEveryRowOfATextFullGridInksItsGlyphs() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    guard
      let (pane, read) = load(
        fixture, Self.inkLine, "every grid row holding inked W cells, at the pane's size",
        until: { pane, read in
          read.cols == pane.cols && read.rows == pane.rows
            && (0..<read.rows).allSatisfy { !read.inkedColumns($0, rgb: Self.inkRgb).isEmpty }
        })
    else { return }

    if FrameMetrics.enabled {
      Self.label("setup")
      FrameMetrics.emit()
    }
    var capture = fixture.renderer.render()
    for _ in 1..<Self.measuredDraws { capture = fixture.renderer.render() }
    if FrameMetrics.enabled {
      Self.label("\(Self.measuredDraws) full draws")
      FrameMetrics.emit()
    }

    var short: [String] = []
    for row in 0..<read.rows {
      let columns = read.inkedColumns(row, rgb: Self.inkRgb)
      guard let first = columns.first, let last = columns.last else { continue }
      let band = pane.cells(row: row, col: first, span: last - first + 1)
      let inked = Self.count(
        capture.colors(in: band, of: fixture.container), near: Self.ink,
        within: Self.inkDistance)
      let needed = Self.inkPixelsPerCell * columns.count
      if inked < needed { short.append("row \(row): \(inked) of \(needed) in \(band)") }
    }
    XCTAssert(
      short.isEmpty,
      "every grid row's band over its \(read.cols)-column grid's W cells must hold"
        + " \(Self.inkPixelsPerCell) inked pixels per W, of \(read.rows) rows; these fell short:"
        + " \(short). Every row but row 0 short means rows paint at the wrong y; every row short"
        + " means the glyphs paint in another colour or not at all")

    guard FrameMetrics.enabled else { return }
    let container = fixture.container
    let (row, col) = (read.cursorRow, read.cursorCol)
    for round in 0..<Self.measuredDraws {
      let replacement = round.isMultiple(of: 2) ? "X" : "W"
      fixture.typeEx("normal! r\(replacement)")
      let replaced = fixture.live.waitFor(timeout: TerminalViewFixture.timeout) {
        oracle(fixture, pane).text(row, col) == replacement
      }
      XCTAssertTrue(
        replaced, "premise: :normal! r\(replacement) never replaced the cell at (\(row), \(col))")
      guard replaced else { return }
      container.onRenderWake()
      container.displayIfNeeded()
    }
    Self.label("\(Self.measuredDraws) replaced cells")
    FrameMetrics.emit()
  }

  /// R2: a block cursor fills its cell and redraws the glyph under it in its glyph colour,
  /// beside a cell that fills its own background.
  func testABlockCursorFillsItsCellAndRedrawsTheGlyphUnderIt() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let white: UInt32 = 0xFF_FFFF
    guard
      let (pane, read) = load(
        fixture, Self.cursorLine, "`W W` on white with a block cursor on the first W",
        until: { _, read in
          read.text(0, 0) == "W" && read.text(0, 1) == " " && read.text(0, 2) == "W"
            && read.cursorVisible && read.cursorRow == 0 && read.cursorCol == 0
        })
    else { return }
    let bg = [0, 2].compactMap { read.index(0, $0) }.map { read.bg[$0] }
    let defaultBg = WolfColor.packed(fixture.handle.default_bg(), fallback: WolfColor.fallbackBgRgb)
    let fill = Self.nsColor(read.cursorFill.rgb)
    let glyph = Self.nsColor(read.cursorGlyph.rgb)
    let premises = [
      (read.cursorShape == 0, "the cursor shape is \(read.cursorShape), not a block (0)"),
      (
        bg.count == 2 && bg.allSatisfy { $0.set && $0.rgb == white },
        "the W cells' backgrounds are \(bg), not set white"
      ),
      (
        read.cursorFill.set && read.cursorGlyph.set && colorDistance(fill, glyph) >= 0.5,
        "the cursor's fill \(read.cursorFill) and glyph \(read.cursorGlyph) are unset or close"
      ),
      (
        colorDistance(fill, Self.nsColor(white)) >= 0.5,
        "the cursor's fill \(read.cursorFill) is near white, so a cell's own fill passes for it"
      ),
      (
        colorDistance(Self.nsColor(defaultBg), Self.nsColor(white)) >= 0.5,
        "the editor's background \(String(defaultBg, radix: 16)) is near white, so the bounds"
          + " fill passes for the third cell's own"
      ),
    ]
    for (held, what) in premises where !held {
      XCTFail("premise: \(what)")
    }
    guard premises.allSatisfy({ $0.0 }) else { return }

    let capture = fixture.render()
    let container = fixture.container
    let cursorCell = capture.colors(
      in: pane.cells(row: 0, col: 0).insetBy(dx: 1, dy: 1), of: container)
    let filled = Self.count(cursorCell, near: fill, within: Self.fillDistance)
    XCTAssertGreaterThan(
      2 * filled, cursorCell.count,
      "the block cursor's cell must be mostly its fill: \(filled) of \(cursorCell.count)"
        + " interior pixels are within \(Self.fillDistance) of \(read.cursorFill). Few means no"
        + " cursor painted over the white cell and its blue W")
    let inked = Self.count(cursorCell, near: glyph, within: Self.inkDistance)
    XCTAssertGreaterThanOrEqual(
      inked, Self.glyphPixels,
      "the block cursor must redraw the W under it in its glyph colour \(read.cursorGlyph):"
        + " \(inked) of \(Self.glyphPixels) needed interior pixels are near it. None means the"
        + " cursor painted over the cell's glyph and redrew none, or another cell's")
    let third = capture.colors(in: pane.cells(row: 0, col: 2).insetBy(dx: 1, dy: 1), of: container)
    let whites = Self.count(third, near: Self.nsColor(white), within: Self.fillDistance)
    XCTAssertGreaterThan(
      2 * whites, third.count,
      "the third cell, W on its own white background, must be mostly white: \(whites) of"
        + " \(third.count) interior pixels are. Few means its background fill was not painted,"
        + " leaving the editor's \(String(defaultBg, radix: 16))")
  }

  /// The container's layer, or `nil` with the test failed as a premise.
  private func layer(_ fixture: TerminalViewFixture) -> CALayer? {
    let layer = fixture.container.layer
    XCTAssertNotNil(
      layer,
      "premise: the container must be layer-backed after a capture, or no layer's"
        + " needsDisplay() can show an invalidation")
    return layer
  }

  /// R3a: once a wake has nothing new to show, a wake marks nothing for display.
  func testAWakeThatChangesNothingMarksNothingForDisplay() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    _ = fixture.render()
    guard let layer = layer(fixture) else { return }
    XCTAssertFalse(
      layer.needsDisplay(),
      "premise: a capture must leave the container's layer needing no display")
    let container = fixture.container
    let quiet = fixture.live.waitFor(timeout: TerminalViewFixture.timeout) {
      _ = fixture.renderer.render()
      container.onRenderWake()
      return !layer.needsDisplay()
    }
    XCTAssertTrue(
      quiet,
      "a render wake with nothing changed since the previous one must mark nothing for display;"
        + " every wake for \(TerminalViewFixture.timeout) s marked the container, so a still"
        + " editor repaints the whole window on every wake")
  }

  /// Loads `abc` with the cursor on `a` and settles, as `settle` does.
  private func settleOnAbc(_ fixture: TerminalViewFixture) -> (Pane, UInt64, CALayer)? {
    settle(
      fixture, Self.abcLine, "row 0 reading abc with the cursor on a",
      until: { _, read in
        rowText(0, of: read).hasPrefix("abc") && read.cursorRow == 0 && read.cursorCol == 0
      })
  }

  /// Loads `line` until `holds`, as `load` does, wakes until the grid's stamp holds across a
  /// wake, then wakes and captures once; the pane and its stamp, or `nil` with the test failed.
  private func settle(
    _ fixture: TerminalViewFixture, _ line: String, _ what: String,
    until holds: (Pane, Oracle) -> Bool
  ) -> (Pane, UInt64, CALayer)? {
    guard let (pane, _) = load(fixture, line, what, until: holds) else { return nil }
    let handle = fixture.handle
    var stamp = handle.grid_frame(pane.grid).stamp()
    let settled = fixture.wake {
      let next = handle.grid_frame(pane.grid).stamp()
      defer { stamp = next }
      return next == stamp
    }
    XCTAssertTrue(settled, "premise: the grid's stamp never held across a wake: \(stamp)")
    guard settled else { return nil }
    fixture.container.onRenderWake()
    _ = fixture.renderer.render()
    guard let layer = layer(fixture) else { return nil }
    XCTAssertFalse(
      layer.needsDisplay(),
      "premise: a capture after a wake must leave the container's layer needing no display")
    guard !layer.needsDisplay() else { return nil }
    return (pane, handle.grid_frame(pane.grid).stamp(), layer)
  }

  /// R3b: a wake after a cell's text changed marks the container for display.
  func testAReplacedCellMarksTheViewForDisplay() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    guard let (pane, before, layer) = settleOnAbc(fixture) else { return }
    let handle = fixture.handle
    fixture.typeEx("normal! rX")
    var read = oracle(fixture, pane)
    let replaced = fixture.live.waitFor(timeout: TerminalViewFixture.timeout) {
      read = oracle(fixture, pane)
      return read.text(0, 0) == "X" && handle.grid_frame(pane.grid).stamp() != before
    }
    XCTAssertTrue(
      replaced,
      "premise: :normal! rX must replace a with X and move the grid's stamp from \(before):"
        + " row 0 reads \"\(rowText(0, of: read))\", stamp \(handle.grid_frame(pane.grid).stamp())")
    XCTAssertTrue(
      read.cursorRow == 0 && read.cursorCol == 0,
      "premise: the cursor must stay on the replaced cell, or its move, not the row, could mark"
        + " the view: it is at (\(read.cursorRow), \(read.cursorCol))")
    guard replaced, read.cursorRow == 0, read.cursorCol == 0 else { return }
    fixture.container.onRenderWake()
    XCTAssertTrue(
      layer.needsDisplay(),
      "a wake after a replaced cell must mark the container for display; unmarked, the X"
        + " never reaches the screen until something else repaints its row")
  }

  /// R3c: a wake after the cursor moved, with no grid change, marks the container for display.
  func testACursorMoveAloneMarksTheViewForDisplay() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    guard let (pane, before, layer) = settleOnAbc(fixture) else { return }
    let handle = fixture.handle
    fixture.typeEx("normal! l")
    var read = oracle(fixture, pane)
    let moved = fixture.live.waitFor(timeout: TerminalViewFixture.timeout) {
      read = oracle(fixture, pane)
      return read.cursorRow == 0 && read.cursorCol == 1
    }
    XCTAssertTrue(
      moved,
      "premise: :normal! l must move the cursor to (0, 1): it is at (\(read.cursorRow),"
        + " \(read.cursorCol))")
    let after = handle.grid_frame(pane.grid).stamp()
    XCTAssertEqual(
      after, before,
      "premise: a cursor move must not move the grid's stamp, or a row, not the cursor, could"
        + " mark the view; left is the stamp after the move")
    guard moved, after == before else { return }
    fixture.container.onRenderWake()
    XCTAssertTrue(
      layer.needsDisplay(),
      "a wake after the cursor moved must mark the container for display; unmarked, the block"
        + " stays drawn on a and never appears on b")
  }

  /// R4: a wake after rows below the window grew, with no visible row, cursor or line count
  /// changed, marks the container for display, since its scrollbar's thumb shrank.
  func testRowsBelowTheWindowThatWrapMarkTheViewForDisplay() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let container = fixture.container
    guard
      let (pane, before, layer) = settle(
        fixture, Self.shortLinesLine, "200 one-row lines with the cursor on the first",
        until: { _, read in
          handle.scroll_rows_for_win(container.activeWin).total == 200
            && rowText(0, of: read).hasPrefix("WWWWWWWWWW") && read.cursorRow == 0
            && read.cursorCol == 0
        })
    else { return }

    fixture.typeEx(Self.wrapBelowLine)
    var rows = handle.scroll_rows_for_win(container.activeWin)
    let grew = fixture.live.waitFor(timeout: TerminalViewFixture.timeout) {
      rows = handle.scroll_rows_for_win(container.activeWin)
      return rows.total > 200
    }
    XCTAssertTrue(
      grew,
      "premise: 2000 W on line 151 must wrap onto more rows than the 200 the lines held; total"
        + " reads \(rows.total)")
    let read = oracle(fixture, pane)
    let after = handle.grid_frame(pane.grid).stamp()
    XCTAssertTrue(
      after == before && read.cursorRow == 0 && read.cursorCol == 0,
      "premise: a change below the window must leave the grid's stamp \(before) and the cursor"
        + " at (0, 0), or a row or the cursor, not the rows, could mark the view: stamp \(after),"
        + " cursor (\(read.cursorRow), \(read.cursorCol))")
    guard grew, after == before, read.cursorRow == 0, read.cursorCol == 0 else { return }
    container.onRenderWake()
    XCTAssertTrue(
      layer.needsDisplay(),
      "a wake after the document's rows grew to \(rows.total) must mark the container for"
        + " display; unmarked, the scrollbar keeps the thumb of 200 rows")
  }
}

// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class ScrollbarGeometryTests: XCTestCase {

  /// Tolerance for the exact-valued `Double` assertions below.
  private let eps: Double = 1e-9

  /// The worked base: an 840 x 680 pane at the origin, its grid inset by the 20 pt padding
  /// and a 32 pt statusbar. Literals, so a bug in `EditorInset` cannot move the inputs. Its
  /// track is 604 tall from y 54.
  private let basePane = Rect(x: 0, y: 0, w: 840, h: 680)
  private let baseGrid = Rect(x: 20, y: 52, w: 800, h: 608)

  /// The statusbar height the sweep builds its grids with, matching `baseGrid.y - padding`.
  private let statusbarHeight: Double = 32

  // MARK: - Helpers

  private func assertRect(
    _ got: Rect, _ x: Double, _ y: Double, _ width: Double, _ height: Double,
    _ desc: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    XCTAssertTrue(
      abs(got.x - x) < eps && abs(got.y - y) < eps && abs(got.w - width) < eps
        && abs(got.h - height) < eps,
      "\(desc): got \(got), want (x:\(x), y:\(y), w:\(width), h:\(height))",
      file: file, line: line)
  }

  /// The geometry of `total` rows, `above` of them above a window `height` rows tall, or a
  /// failure naming `desc` when the initializer returned `nil`.
  private func geometry(
    pane: Rect, grid: Rect, _ total: UInt64, _ above: UInt64, _ height: UInt64,
    _ desc: String, file: StaticString = #filePath, line: UInt = #line
  ) -> ScrollbarGeometry? {
    let g = ScrollbarGeometry(
      paneRect: pane, gridRect: grid, total: total, above: above, height: height)
    if g == nil {
      XCTFail(
        "\(desc): got nil for scrollable rows \(total)/\(above)/\(height) in pane \(pane), grid "
          + "\(grid); a guard rejects an ordinary window",
        file: file, line: line)
    }
    return g
  }

  /// Asserts the track lies right of the grid's text and inside the pane, so it covers no glyph.
  private func assertTrackInGutter(
    _ g: ScrollbarGeometry, pane: Rect, grid: Rect, _ desc: String,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    XCTAssertGreaterThanOrEqual(
      g.track.x, grid.x + grid.w,
      "\(desc): the track's left edge \(g.track.x) is left of the grid's right edge "
        + "\(grid.x + grid.w), so the bar covers the last text column. The track is measured "
        + "from the grid rect instead of the pane's right edge.",
      file: file, line: line)
    XCTAssertLessThanOrEqual(
      g.track.x + g.track.w, pane.x + pane.w,
      "\(desc): the track's right edge \(g.track.x + g.track.w) is past the pane's right edge "
        + "\(pane.x + pane.w), so the bar paints into the neighbouring pane",
      file: file, line: line)
  }

  // MARK: - Projection

  func testTopOfDocumentPutsThumbAtTopOfTrack() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 0, 50, "200/0/50") else { return }
    assertRect(
      g.track, 830, 54, 8, 604,
      "the track is 8 wide, 2 in from the pane's right edge, and spans the grid's height "
        + "less 2 at each end")
    assertRect(
      g.thumb, 830, 54, 8, 151,
      "a window of 50 of 200 rows is a quarter of the 604 track, at the track's top")
  }

  func testRowsAboveProjectTheThumbsTop() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 100, 50, "200/100/50") else {
      return
    }
    assertRect(
      g.thumb, 830, 356, 8, 151,
      "100 rows above of 200 must put the thumb's top halfway down the track (54 + 302); "
        + "another y means the rows above are not projected as above / total")
  }

  /// SG1: the thumb's length is the window's height over the total rows wherever the window
  /// is, and its top the rows above over the total.
  func testTheThumbKeepsItsSizeWhileTheDocumentScrolls() {
    for above: UInt64 in [0, 100, 300, 570] {
      guard
        let g = geometry(pane: basePane, grid: baseGrid, 600, above, 30, "600/\(above)/30")
      else { continue }
      assertRect(
        g.thumb, 830, 54 + 604 * Double(above) / 600, 8, 30.2,
        "30 of 600 rows with \(above) above must be a 30.2 tall thumb \(above) / 600 down the "
          + "604 track; another height means the thumb's length follows the scroll")
    }
  }

  func testRightHandSplitMeasuresFromItsOwnPane() {
    let pane = Rect(x: 500, y: 0, w: 400, h: 680)
    let grid = Rect(x: 520, y: 52, w: 360, h: 608)
    guard let g = geometry(pane: pane, grid: grid, 200, 0, 50, "right-hand split") else { return }
    assertRect(
      g.track, 890, 54, 8, 604,
      "a pane at x 500 puts its track at 900 - 2 - 8; 390 would mean the pane's origin "
        + "is dropped")
    assertTrackInGutter(g, pane: pane, grid: grid, "right-hand split")
  }

  // MARK: - Floor and travel

  func testTinyWindowAtEndFloorsTheThumbAndEndsItAtTheTracksEnd() {
    guard
      let g = geometry(
        pane: basePane, grid: baseGrid, 100_000, 99_989, 11, "100000/99989/11")
    else { return }
    assertRect(
      g.thumb, 830, 634, 8, 24,
      "11 of 100000 rows must lift the thumb to the 24 floor, and at the last screen its bottom "
        + "must be the track's bottom (658). A y near 658 means the floored thumb travels the "
        + "whole track; a height under 24 means the floor is gone.")
  }

  /// SG2: a thumb the floor lengthens travels the track less itself, `above / (total -
  /// height)` of the way, not `above / total` of the track.
  func testAFlooredThumbTravelsTheTrackLessItself() {
    guard
      let g = geometry(
        pane: basePane, grid: baseGrid, 100_000, 50_000, 11, "100000/50000/11")
    else { return }
    assertRect(
      g.thumb, 830, 54 + 580.0 * 50_000 / 99_989, 8, 24,
      "50000 of the 99989 rows a scroll can put above the window must put the 24 tall thumb "
        + "that far down the 580 points it travels; 356 means it is placed at above / total "
        + "of the track, which its drag cannot invert")
  }

  /// SG3: a window past its last screen, as a pane grown taller is until its rows are counted
  /// again, keeps the thumb at the track's end.
  func testAWindowPastItsLastScreenKeepsTheThumbAtTheTracksEnd() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 100, 95, 10, "100/95/10") else {
      return
    }
    assertRect(
      g.thumb, 830, 597.6, 8, 60.4,
      "95 rows above a 10 row window of 100 must keep the thumb's bottom at the track's bottom "
        + "(658); a bottom past it means the travel is not clamped")
  }

  // MARK: - Short pane: the thumb never exceeds its track

  func testShortPaneThumbNeverExceedsItsTrack() {
    let pane = Rect(x: 0, y: 0, w: 840, h: 92)
    let grid = Rect(x: 20, y: 52, w: 800, h: 20)
    guard let g = geometry(pane: pane, grid: grid, 100, 0, 1, "short pane 100/0/1") else {
      return
    }
    assertRect(g.track, 830, 54, 8, 16, "a 20 tall grid leaves a 16 tall track")
    XCTAssertLessThanOrEqual(
      g.thumb.h, g.track.h,
      "the thumb (\(g.thumb.h)) is taller than its track (\(g.track.h)): the 24 floor is not "
        + "clamped to the track, so a short pane draws its thumb over the pane below")
    XCTAssertGreaterThanOrEqual(
      g.thumb.y, g.track.y, "the thumb's top \(g.thumb.y) is above the track's top \(g.track.y)")
    XCTAssertLessThanOrEqual(
      g.thumb.y + g.thumb.h, g.track.y + g.track.h,
      "the thumb's bottom \(g.thumb.y + g.thumb.h) is below the track's bottom "
        + "\(g.track.y + g.track.h), so it spills out of this pane")
    assertRect(g.thumb, 830, 54, 8, 16, "the clamped thumb fills exactly the 16 tall track")
  }

  // MARK: - No overlap: the track lies in the right padding gutter

  func testTrackCoversNoGlyph() {
    guard let base = geometry(pane: basePane, grid: baseGrid, 200, 0, 50, "base pane") else {
      return
    }
    assertTrackInGutter(base, pane: basePane, grid: baseGrid, "base pane")

    let narrowPane = Rect(x: 0, y: 0, w: 300, h: 680)
    let narrowGrid = Rect(x: 20, y: 52, w: 260, h: 608)
    guard let narrow = geometry(pane: narrowPane, grid: narrowGrid, 200, 0, 50, "narrow pane")
    else { return }
    assertTrackInGutter(narrow, pane: narrowPane, grid: narrowGrid, "narrow pane")
  }

  func testTrackStaysInGutterAcrossPaneWidths() {
    XCTAssertLessThanOrEqual(
      ScrollbarGeometry.inset + ScrollbarGeometry.thickness, EditorInset.padding,
      "the bar needs \(ScrollbarGeometry.inset + ScrollbarGeometry.thickness) pt of gutter but "
        + "the padding is \(EditorInset.padding) pt, so at some width it covers the last "
        + "text column")

    for paneW in [100.0, 320.0, 840.0, 2500.0] {
      let pane = Rect(x: 0, y: 0, w: paneW, h: 680)
      let inset = EditorInset(
        paneWidth: paneW, paneHeight: 680, statusbarHeight: statusbarHeight,
        padding: EditorInset.padding)
      guard let g = geometry(pane: pane, grid: inset.gridRect, 200, 0, 11, "pane width \(paneW)")
      else { continue }
      assertTrackInGutter(g, pane: pane, grid: inset.gridRect, "pane width \(paneW)")
    }
  }

  // MARK: - The strip

  /// SG4: the strip runs from the track's left edge to the pane's right edge over the track's
  /// height, its right and bottom edges excluded.
  func testTheStripRunsFromTheTrackToThePanesEdge() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 0, 50, "200/0/50") else { return }
    assertRect(
      g.strip, 830, 54, 10, 604,
      "the strip must span the track's left edge to the pane's right edge, the track's height")
    let points: [(x: Double, y: Double, on: Bool, desc: String)] = [
      (830, 54, true, "the track's top left corner"),
      (839.999, 657.999, true, "just inside the pane's right edge, at the track's foot"),
      (840, 100, false, "the pane's right edge, the next pane's"),
      (829.9, 100, false, "left of the track"),
      (835, 53.9, false, "above the track"),
      (835, 658, false, "the track's bottom edge"),
    ]
    for point in points {
      XCTAssertEqual(
        g.isOnStrip(x: point.x, y: point.y), point.on,
        "(\(point.x), \(point.y)), \(point.desc), must be \(point.on ? "on" : "off") the strip")
    }
  }

  // MARK: - A drag's row

  /// SG5: the row for a thumb top inverts the projection, clamped to the track, for a thumb
  /// of its own length and for one the floor lengthens.
  func testARowForAThumbTopInvertsTheProjection() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 0, 50, "200/0/50") else { return }
    let rows: [(y: Double, row: UInt64, desc: String)] = [
      (54, 0, "the track's top"),
      (54 + 453, 150, "the thumb at the track's foot, the last screen"),
      (54 + 453 / 2, 75, "halfway along the 453 points the thumb travels"),
      (54 + 453 * 75.6 / 150, 76, "0.6 of a row past row 75, so nearer row 76"),
      (0, 0, "above the track, clamped to its top"),
      (1000, 150, "below the track, clamped to the last screen"),
    ]
    for row in rows {
      XCTAssertEqual(
        g.row(thumbTop: row.y), row.row,
        "a thumb top at \(row.y), \(row.desc), must ask for row \(row.row)")
    }
    for (total, height, aboves) in [
      (UInt64(200), UInt64(50), [UInt64(0), 37, 75, 150]),
      (100_000, 11, [0, 12_345, 50_000, 99_989]),
    ] {
      for above in aboves {
        guard
          let at = geometry(
            pane: basePane, grid: baseGrid, total, above, height, "\(total)/\(above)/\(height)")
        else { continue }
        XCTAssertEqual(
          at.row(thumbTop: at.thumb.y), above,
          "the thumb drawn for \(above) rows above must ask for \(above) where it lies, or a "
            + "dragged thumb leaves the pointer")
      }
    }
  }

  /// SG6: no row for a thumb that fills its track, nor for a non-finite thumb top.
  func testARowNeedsAMovableThumbAndAFiniteTop() {
    let pane = Rect(x: 0, y: 0, w: 840, h: 92)
    let grid = Rect(x: 20, y: 52, w: 800, h: 20)
    if let short = geometry(pane: pane, grid: grid, 100, 0, 1, "short pane 100/0/1") {
      XCTAssertNil(
        short.row(thumbTop: 54), "a thumb that fills its track cannot move, so it asks for no row")
    }
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 0, 50, "200/0/50") else { return }
    XCTAssertNil(g.row(thumbTop: .nan), "a NaN thumb top must ask for no row")
    XCTAssertNil(g.row(thumbTop: .infinity), "an infinite thumb top must ask for no row")
  }

  // MARK: - A press

  /// SG7: a press on the thumb holds it where it was grabbed, under either setting.
  func testAPressOnTheThumbHoldsItWhereItWasGrabbed() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 60, 50, "200/60/50") else {
      return
    }
    for jumpsToSpot in [false, true] {
      let press = g.press(y: 300, jumpsToSpot: jumpsToSpot)
      guard case .drag(let grab)? = press else {
        XCTFail(
          "a press at 300 on the thumb from \(g.thumb.y) must hold it with jumpsToSpot"
            + " \(jumpsToSpot); got \(String(describing: press))")
        continue
      }
      XCTAssertEqual(
        grab, 300 - g.thumb.y, accuracy: eps,
        "the press must hold the thumb by the point it grabbed, 300 less its top")
    }
  }

  /// SG8: a press on the track under "Jump to the next page" pages one window height toward
  /// it, stopping at the first row and at the last screen.
  func testATrackPressPagesUnderJumpToTheNextPage() {
    let pages: [(above: UInt64, y: Double, row: UInt64, desc: String)] = [
      (60, 100, 10, "above the thumb: 60 less a 50 row window"),
      (60, 500, 110, "below the thumb: 60 and a 50 row window"),
      (30, 54, 0, "above the thumb with fewer rows above than a window: the first row"),
      (120, 657, 150, "below the thumb with less than a window below: the last screen, 200 - 50"),
    ]
    for page in pages {
      guard
        let g = geometry(
          pane: basePane, grid: baseGrid, 200, page.above, 50, "200/\(page.above)/50")
      else { continue }
      XCTAssertEqual(
        g.press(y: page.y, jumpsToSpot: false), .page(row: page.row),
        "a press at \(page.y) with \(page.above) rows above, \(page.desc), must page to row"
          + " \(page.row)")
    }
  }

  /// SG9: a press on the track under "Jump to the spot that's clicked" puts the thumb's
  /// middle under the pointer and holds it there, clamped to the track.
  func testATrackPressJumpsUnderJumpToTheSpot() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 60, 50, "200/60/50") else {
      return
    }
    XCTAssertEqual(
      g.press(y: 500, jumpsToSpot: true), .jump(row: 123, grab: 75.5),
      "a press at 500 must jump the 151 tall thumb's top to 424.5, row 123 of the 150 its 453"
        + " points of travel map, and hold it by its middle")
    XCTAssertEqual(
      g.press(y: 100, jumpsToSpot: true), .jump(row: 0, grab: 75.5),
      "a press at 100, nearer the top than half the thumb, must jump to the first row")
  }

  /// SG10: a press off the track does nothing.
  func testAPressOffTheTrackDoesNothing() {
    guard let g = geometry(pane: basePane, grid: baseGrid, 200, 60, 50, "200/60/50") else {
      return
    }
    for y in [53.9, 658, .nan] {
      XCTAssertNil(
        g.press(y: y, jumpsToSpot: false),
        "a press at \(y), off the 54 to 658 track, must do nothing")
    }
  }

  // MARK: - nil rows

  /// One input that must yield no scrollbar.
  private struct NilRow {
    let desc: String
    let pane: Rect
    let grid: Rect
    let total: UInt64
    let above: UInt64
    let height: UInt64
  }

  func testDegenerateInputsReturnNil() {
    let shortGrid = Rect(x: 20, y: 52, w: 800, h: 4)
    let narrowPane = Rect(x: 0, y: 0, w: 9, h: 680)
    let narrowGrid = Rect(x: 20, y: 52, w: 0, h: 608)
    let infinitePane = Rect(x: 0, y: 0, w: .infinity, h: 680)
    let nanGrid = Rect(x: 20, y: .nan, w: 800, h: 608)
    let rows: [NilRow] = [
      NilRow(
        desc: "total 0: an empty document has nothing to scroll",
        pane: basePane, grid: baseGrid, total: 0, above: 0, height: 0),
      NilRow(
        desc: "height 0: a window of no rows",
        pane: basePane, grid: baseGrid, total: 200, above: 10, height: 0),
      NilRow(
        desc: "height == total: the whole document fits",
        pane: basePane, grid: baseGrid, total: 200, above: 0, height: 200),
      NilRow(
        desc: "height > total: a window taller than its document",
        pane: basePane, grid: baseGrid, total: 200, above: 0, height: 300),
      NilRow(
        desc: "grid 4 tall: the track is 0 tall",
        pane: basePane, grid: shortGrid, total: 200, above: 0, height: 50),
      NilRow(
        desc: "pane 9 wide: too narrow to hold the bar",
        pane: narrowPane, grid: narrowGrid, total: 200, above: 0, height: 50),
      NilRow(
        desc: "paneRect.w infinite",
        pane: infinitePane, grid: baseGrid, total: 200, above: 0, height: 50),
      NilRow(
        desc: "gridRect.y NaN",
        pane: basePane, grid: nanGrid, total: 200, above: 0, height: 50),
    ]
    for row in rows {
      let g = ScrollbarGeometry(
        paneRect: row.pane, gridRect: row.grid, total: row.total, above: row.above,
        height: row.height)
      XCTAssertNil(
        g, "\(row.desc): want no scrollbar, got \(String(describing: g)); a guard is missing")
    }
  }
}

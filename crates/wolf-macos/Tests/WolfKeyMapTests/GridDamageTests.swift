// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class GridDamageTests: XCTestCase {

  private typealias Pane = GridDamage.Pane<String>
  private typealias View = GridDamage.View<Int, String>

  private func pane(_ key: String = "j", stamp: UInt64, _ versions: [UInt64]) -> Pane {
    Pane(key: key, stamp: stamp, rowVersions: versions)
  }

  // MARK: - rows

  func testRowsListThoseWhoseVersionDiffers() {
    XCTAssertEqual(
      GridDamage.rows(painted: [3, 3, 3], current: [3, 3, 3]), [],
      "rows whose versions all match must repaint none; any row listed repaints a clean row")
    XCTAssertEqual(
      GridDamage.rows(painted: [3, 3, 3], current: [3, 5, 3]), [1],
      "only row 1, whose version went 3 -> 5, repaints: an empty list misses the changed row,"
        + " and rows 0 or 2 listed repaint rows at an unchanged version")
  }

  func testRowsCompareByInequalitySoALowerVersionRepaints() {
    XCTAssertEqual(
      GridDamage.rows(painted: [3, 3, 3], current: [3, 0, 3]), [1],
      "row 1 went 3 -> 0, as a respawn's fresh grid publishes version 0, and must repaint:"
        + " an empty list means rows compare as newer-than, which keeps the old pixels")
  }

  func testRowsPastThePaintedCountRepaint() {
    XCTAssertEqual(
      GridDamage.rows(painted: [3, 3], current: [3, 3, 7, 7]), [2, 3],
      "a grid grown from 2 to 4 rows must repaint rows 2 and 3, which were never painted;"
        + " missing them leaves those rows blank or stale")
    XCTAssertEqual(
      GridDamage.rows(painted: [3, 3, 3, 3], current: [3, 4]), [1],
      "a grid shrunk from 4 to 2 rows must repaint its changed row 1 alone: rows past the"
        + " current count do not exist to repaint")
  }

  // MARK: - region

  func testRegionIsTheWholePaneWithNothingSampledOrAChangedKey() {
    XCTAssertEqual(
      GridDamage.region(painted: nil, current: pane(stamp: 4, [4, 4])), .pane,
      "a pane with nothing sampled before must repaint whole: nothing says what it shows")
    XCTAssertEqual(
      GridDamage.region(
        painted: pane("j", stamp: 4, [4, 4]), current: pane("k", stamp: 4, [4, 4])),
      .pane,
      "a pane whose key changed, with stamp and versions equal, must repaint whole: its"
        + " rectangle, statusbar or another input of its paint changed, which no row version shows")
  }

  func testAPaneWhoseStampDidNotMoveRepaintsNoRow() {
    XCTAssertNil(
      GridDamage.region(painted: pane(stamp: 5, [1, 1]), current: pane(stamp: 5, [5, 4])),
      "an unmoved stamp (5 -> 5) repaints nothing whatever the versions read: the rule lets the"
        + " caller skip reading them, so a region here means the versions were compared")
  }

  func testAMovedStampRepaintsItsChangedRowsOrNothing() {
    XCTAssertEqual(
      GridDamage.region(painted: pane(stamp: 4, [4, 4]), current: pane(stamp: 5, [5, 4])),
      .rows([0]),
      "stamp 4 -> 5 with row 0 moved must repaint row 0 alone, not the whole pane")
    XCTAssertNil(
      GridDamage.region(painted: pane(stamp: 4, [5, 4]), current: pane(stamp: 5, [5, 4])),
      "a moved stamp with no row version changed has nothing to repaint: an empty .rows or"
        + " .pane here invalidates for nothing")
  }

  // MARK: - damage

  func testDamageIsTheWholeViewWithNothingSampledOrAChangedKeyOrPaneSet() {
    let one = pane(stamp: 4, [4, 4])
    let current = View(key: 1, panes: [10: one, 11: one])
    XCTAssertNil(
      GridDamage.damage(painted: nil, current: current),
      "nothing sampled before must repaint the whole view")
    XCTAssertNil(
      GridDamage.damage(painted: View(key: 2, panes: [10: one, 11: one]), current: current),
      "a changed view key (default colours, cell size, view size) must repaint the whole view")
    XCTAssertNil(
      GridDamage.damage(painted: View(key: 1, panes: [10: one]), current: current),
      "a pane added (11) must repaint the whole view: the divider and its neighbours moved")
    XCTAssertNil(
      GridDamage.damage(
        painted: View(key: 1, panes: [10: one, 11: one, 12: one]), current: current),
      "a pane removed (12) must repaint the whole view: its rectangle holds nothing now")
  }

  func testDamageLeavesOutAPaneWithNothingToRepaint() {
    let still = pane(stamp: 4, [4, 4])
    let painted = View(key: 1, panes: [10: still, 11: still])
    let current = View(key: 1, panes: [10: still, 11: pane(stamp: 5, [4, 5])])
    XCTAssertEqual(
      GridDamage.damage(painted: painted, current: current), [11: .rows([1])],
      "only pane 11, whose row 1 moved, repaints, and only that row; pane 10 listed at all"
        + " invalidates a pane with nothing to repaint")
    XCTAssertEqual(
      GridDamage.damage(painted: painted, current: painted), [:],
      "an unchanged view repaints nothing: nil repaints the whole view, and any entry a pane")
  }

  // MARK: - cursorMarks

  func testCursorMarksAreNoneWhenUnchangedElseTheOldAndTheNew() {
    XCTAssertEqual(
      GridDamage.cursorMarks(previous: 1, current: 1), [],
      "an unchanged cursor repaints no cell")
    XCTAssertEqual(
      GridDamage.cursorMarks(previous: 1, current: 2), [1, 2],
      "a moved cursor repaints the cell it left (1), whose pixels still show it, and the one it"
        + " entered (2)")
    XCTAssertEqual(
      GridDamage.cursorMarks(previous: nil, current: 2), [2],
      "a cursor that appears repaints its new cell alone")
    XCTAssertEqual(
      GridDamage.cursorMarks(previous: 1, current: nil), [1],
      "a cursor that leaves the shown panes repaints the cell it left, or its block stays")
  }
}

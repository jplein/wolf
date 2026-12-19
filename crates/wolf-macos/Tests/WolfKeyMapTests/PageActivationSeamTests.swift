// Which unit an edit-in-place page shows as its active range, and the scripts that tell the page.

import XCTest

@testable import WolfKeyMap

/// `PageActivationSeam`: the activation of a unit core's lookup found, behind a slot of its lines
/// in cells, and the scripts that tell the page. Whether the page shows it is the question of
/// `EditInPlaceActiveRangeTests` in `WolfMacOSTests`.
///
/// | ID | Test |
/// | --- | --- |
/// | PA1 | `testAUnitIsActiveBehindASlotOfItsLines` |
/// | PA2 | `testNoUnitOrCellHeightGivesNoActivation` |
/// | PA3 | `testTheScriptsActivateAndDeactivateThroughThePageLogic` |
/// | PA4 | `testTheSwapReappliesWithTheScrollReadBeforeIt` |
final class PageActivationSeamTests: XCTestCase {

  /// The height of one editor cell the cases pass, in CSS pixels.
  private let cellHeight = 17.5

  /// PA1. A unit is active behind a slot of its count of source lines times the cell height.
  func testAUnitIsActiveBehindASlotOfItsLines() {
    let cases: [(first: UInt32, last: UInt32, height: Double)] = [
      (1, 2, 35.0), (3, 6, 70.0), (7, 7, 17.5),
    ]
    for unit in cases {
      XCTAssertEqual(
        PageActivationSeam.activation(first: unit.first, last: unit.last, cellHeight: cellHeight),
        PageActivationSeam.Activation(first: unit.first, last: unit.last, height: unit.height),
        "the unit \(unit.first)-\(unit.last) must be active behind a slot of its"
          + " \(unit.last - unit.first + 1) lines times the \(cellHeight) cell; another height"
          + " means the slot is not the unit's lines in cells")
    }
  }

  /// PA2. No unit, which core's lookup gives as line 0, and no usable cell height give no
  /// activation.
  func testNoUnitOrCellHeightGivesNoActivation() {
    XCTAssertNil(
      PageActivationSeam.activation(first: 0, last: 0, cellHeight: cellHeight),
      "a first line of 0 is no unit, so nothing is active")
    XCTAssertNil(
      PageActivationSeam.activation(first: 5, last: 4, cellHeight: cellHeight),
      "a last line before the first is no unit, so nothing is active")
    for height in [0, -1, Double.nan, Double.infinity] {
      XCTAssertNil(
        PageActivationSeam.activation(first: 3, last: 6, cellHeight: height),
        "a cell height of \(height) gives no slot height, so nothing is active")
    }
  }

  /// PA3. The activation and deactivation scripts call the page logic, and the unit argument of
  /// a swap carries the activation.
  func testTheScriptsActivateAndDeactivateThroughThePageLogic() {
    let activation = PageActivationSeam.Activation(first: 3, last: 6, height: 70.0)
    XCTAssertEqual(
      PageActivationSeam.activateJS(activation),
      "window.__wolfInPlace&&window.__wolfInPlace.activate(3,6,70.0);",
      "the activation script must call the page logic's activate with the range and height")
    XCTAssertEqual(
      PageActivationSeam.deactivateJS,
      "window.__wolfInPlace&&window.__wolfInPlace.deactivate();",
      "the deactivation script must call the page logic's deactivate")
    XCTAssertEqual(
      PageActivationSeam.swapUnit(activation), [3, 6, 70.0],
      "a swap's unit argument must carry the first line, the last line and the height")
    XCTAssertEqual(
      PageActivationSeam.swapUnit(nil), [],
      "a swap with no unit to activate must pass an empty unit argument")
  }

  /// PA4. The swap reads the scroll position before it swaps, then reapplies with it and
  /// activates the unit argument, in one function body.
  func testTheSwapReappliesWithTheScrollReadBeforeIt() {
    XCTAssertEqual(
      [PageActivationSeam.swapArgumentNames.html, PageActivationSeam.swapArgumentNames.unit],
      ["h", "u"], "the swap's argument names are the keys its caller's arguments use")
    XCTAssertEqual(
      PageActivationSeam.swapJS(),
      "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "if (!window.__wolfUpdate(h, 0, 0)) { return 0; }\n"
        + "window.__wolfInPlace.reapply(y);\n"
        + "if (u.length === 3) {\n"
        + "  window.__wolfInPlace.activate(u[0], u[1], u[2]);\n"
        + "}\n"
        + "return 1;",
      "the swap must read the scroll before the swap, swap through __wolfUpdate with no cursor,"
        + " reapply with the position it read and activate the unit argument. A reapply with no"
        + " position holds the scroll a shorter page clamped")
  }
}

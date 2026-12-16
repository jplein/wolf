// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

/// A strikethrough's place and thickness from a face's OS/2 values, and the fallback each takes
/// on its own where its value is 0, as for a face with no OS/2 table.
final class StrikethroughMetricsTests: XCTestCase {

  /// Tolerance for the exact-valued `Double` assertions below.
  private let eps: Double = 1e-9

  /// ST3.
  func testFaceValuesAndTheirFallbacks() {
    // The regular iA Writer Mono S at 14 pt: 1000 units per em, an x-height of 7.224 pt.
    let pointsPerUnit = 0.014
    let xHeight = 7.224
    let underlineThickness = 1.5
    // (position, size, top, thickness), each expected value worked by hand.
    let table: [(Double, Double, Double, Double)] = [
      // Both from the face: 309 * 0.014 and 60 * 0.014.
      (309, 60, 4.326, 0.84),
      // The top centres the face's 0.84 on half the x-height: (7.224 + 0.84) / 2.
      (0, 60, 4.032, 0.84),
      // The thickness falls back to the underline's; the top is still the face's.
      (309, 0, 4.326, 1.5),
      // Both fall back: (7.224 + 1.5) / 2 and the underline's 1.5.
      (0, 0, 4.362, 1.5),
    ]
    for (position, size, top, thickness) in table {
      let strike = StrikethroughMetrics(
        position: position, size: size, pointsPerUnit: pointsPerUnit, xHeight: xHeight,
        underlineThickness: underlineThickness)
      XCTAssertEqual(
        strike.thickness, thickness, accuracy: eps,
        "yStrikeoutSize \(size) must give a thickness of \(thickness), but gave"
          + " \(strike.thickness): \(size * pointsPerUnit) is the face's own value scaled, and"
          + " \(underlineThickness) the underline's fallback")
      XCTAssertEqual(
        strike.top, top, accuracy: eps,
        "yStrikeoutPosition \(position) with yStrikeoutSize \(size) must put the top \(top) above"
          + " the baseline, but put it \(strike.top): \(position * pointsPerUnit) is the face's own"
          + " value scaled, and \((xHeight + strike.thickness) / 2) the stroke centred on half"
          + " the x-height")
    }
  }
}

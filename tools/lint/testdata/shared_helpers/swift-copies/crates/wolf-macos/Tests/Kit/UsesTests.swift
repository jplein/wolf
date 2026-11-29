import XCTest

final class UsesTests: XCTestCase {
  private func typeEx() {}
  private func hidden() {}

  func testUses() {
    XCTAssertEqual(srgbColour(1), 1)
  }
}

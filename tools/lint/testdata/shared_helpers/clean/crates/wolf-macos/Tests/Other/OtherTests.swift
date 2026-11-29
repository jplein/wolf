import XCTest

final class OtherTests: XCTestCase {
  private func srgbColour(_ x: Int) -> Int { x }

  func testOther() {
    XCTAssertEqual(srgbColour(1), 1)
  }
}

// The session picker's row titles, and what choosing a row does.

import XCTest

@testable import WolfKeyMap

/// `SessionPickerSeam`: the rows of the running and saved sessions, and a row's activation.
final class SessionPickerSeamTests: XCTestCase {

  /// The home directory every case abbreviates against.
  private let home = "/Users/u"

  /// A running session under home and a saved one, in the listing's order.
  private let sessions = [
    SessionPickerSeam.Session(id: "run-1", dir: "/Users/u/proj", running: true),
    SessionPickerSeam.Session(id: "saved-2", dir: "/Users/u/old", running: false),
  ]

  /// M6a: a row is titled by its directory, home as `~`, and a saved session says so.
  func testRowsTitleSessionsUnderHomeWithATilde() {
    let rows = SessionPickerSeam.rows(sessions, query: "", home: home)
    let want = ["~/proj", "~/old (saved)"]
    XCTAssertEqual(
      rows.map(\.title), want,
      "the rows of a running and a saved session under home \(home) must be titled \(want);"
        + " \"/Users/u/proj\" means home is not abbreviated, and a saved title with no"
        + " \"(saved)\" that a saved session reads as running")
    XCTAssertEqual(
      rows.map(\.session), sessions,
      "each row must carry its session, in the listing's order")
  }

  /// M6b: choosing a session a tab shows raises that tab; any other opens the session.
  func testASessionATabShowsIsRaised() {
    let rows = SessionPickerSeam.rows(sessions, query: "", home: home)
    guard rows.count == 2 else {
      XCTFail("premise: both sessions must have a row; the rows are \(rows)")
      return
    }
    let openTabs = ["run-1": 7]
    XCTAssertEqual(
      SessionPickerSeam.activation(rows[0], openTabs: openTabs), .raise(tab: 7),
      "choosing session run-1, which tab 7 shows, must raise tab 7; .open means a second tab"
        + " attaches to a session a tab already shows")
    XCTAssertEqual(
      SessionPickerSeam.activation(rows[1], openTabs: openTabs), .open(sessions[1]),
      "choosing session saved-2, which no tab shows, must open it")
  }
}

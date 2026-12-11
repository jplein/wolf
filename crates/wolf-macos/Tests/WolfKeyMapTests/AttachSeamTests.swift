// What a tab attached to a session does on a wake, and how long it waits between reconnects.

import XCTest

@testable import WolfKeyMap

/// `AttachSeam`: a wake's action from whether the session ended and whether the connection was
/// lost, the delay before each attempt to reattach, and when the attempts stop.
final class AttachSeamTests: XCTestCase {

  /// M3: an ended session closes its tab, lost or not; a lost connection alone reconnects; and
  /// neither goes on with the live tab.
  func testWakeActions() {
    XCTAssertEqual(
      AttachSeam.wakeAction(ended: true, lost: false), .closeTab,
      "a session that ended must close its tab unasked; .live means the tab stays on a session"
        + " that is gone")
    XCTAssertEqual(
      AttachSeam.wakeAction(ended: true, lost: true), .closeTab,
      "a session that ended and whose connection then closed must close its tab: .reconnect"
        + " means the closed connection was taken for a lost one, so the tab offers to restart"
        + " a session ended on purpose")
    XCTAssertEqual(
      AttachSeam.wakeAction(ended: false, lost: true), .reconnect,
      "a lost connection to a session that did not end must reconnect; .live means the tab"
        + " stays on a dead connection, and .closeTab that it closes over a running session")
    XCTAssertEqual(
      AttachSeam.wakeAction(ended: false, lost: false), .live,
      "a connected session that did not end must go on with the live tab")
  }

  /// M4: the first reattach waits `firstRetry`, each later one twice the last, up to `maxRetry`.
  func testRetryDelayDoublesToItsCap() {
    let rows: [(attempt: Int, want: TimeInterval)] = [
      (0, AttachSeam.firstRetry),
      (1, AttachSeam.firstRetry * 2),
      (2, AttachSeam.firstRetry * 4),
      (100, AttachSeam.maxRetry),
    ]
    XCTAssertLessThan(
      AttachSeam.firstRetry * 4, AttachSeam.maxRetry,
      "premise: the cap must lie above the third delay, or the doubling rows read the cap")
    for row in rows {
      let got = AttachSeam.retryDelay(attempt: row.attempt)
      XCTAssertEqual(
        got, row.want, accuracy: 1e-9,
        "attempt \(row.attempt) must wait \(row.want) s; it waits \(got) s. The first delay at"
          + " every attempt means the delay never backs off, and one past \(AttachSeam.maxRetry)"
          + " s that it is not capped")
    }
  }

  /// RT1: the reconnect goes on below `attemptLimit` attempts and gives up at the limit.
  func testTheReconnectGivesUpAtItsLimit() {
    let limit = AttachSeam.attemptLimit
    XCTAssertGreaterThan(limit, 1, "premise: the limit must leave attempts to make before it")
    let attempts = [0, limit - 1, limit]
    XCTAssertEqual(
      attempts.map { AttachSeam.givesUp(attempt: $0) }, [false, false, true],
      "givesUp at attempts \(attempts) must be [false, false, true]: the reconnect goes on below"
        + " the limit \(limit) and stops at it")
  }
}

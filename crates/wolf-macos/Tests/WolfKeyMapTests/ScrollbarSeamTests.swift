// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

/// A thumb drag's pacing, one row asked for a frame, and when an overlay scrollbar shows.
final class ScrollbarSeamTests: XCTestCase {

  // MARK: - A drag's pacing

  /// BD1: a frame asks for the latest row a move left waiting, once.
  func testAFrameAsksForTheLatestRowOnce() {
    var drag = ScrollbarDrag(grab: 5)
    XCTAssertNil(drag.frame(), "a drag no move reached must ask for nothing")
    drag.move(to: 10)
    drag.move(to: 20)
    XCTAssertEqual(
      drag.frame(), 20, "a frame after two moves must ask for the latest row, 20, not 10")
    XCTAssertEqual(drag.sent, 20, "the row a frame asks for must become the row last asked for")
    XCTAssertNil(drag.frame(), "a second frame with no move between must ask for nothing")
  }

  /// BD2: no row waits for the row last asked for, a jump's included.
  func testNoRowWaitsForTheRowLastAskedFor() {
    var drag = ScrollbarDrag(grab: 5)
    drag.move(to: 20)
    _ = drag.frame()
    drag.move(to: 20)
    XCTAssertNil(drag.frame(), "a move to the row last asked for must leave nothing waiting")
    drag.move(to: 30)
    drag.move(to: 20)
    XCTAssertNil(
      drag.frame(), "a move back to the row last asked for must replace the row 30 left waiting")

    var jump = ScrollbarDrag(grab: 5, sent: 7)
    jump.move(to: 7)
    XCTAssertNil(jump.frame(), "a move to the row a jump asked for must leave nothing waiting")
    jump.move(to: 8)
    XCTAssertEqual(jump.frame(), 8, "a move off the jump's row must wait for the next frame")
  }

  /// BD3: the frame interval is the screen's, or the fallback where there is none to read.
  func testTheFrameIntervalIsTheScreensOrTheFallback() {
    XCTAssertEqual(
      ScrollbarDrag.frameInterval(screen: 1.0 / 120), 1.0 / 120,
      "a 120 Hz screen must pace a drag at 1/120 s")
    for screen: TimeInterval? in [nil, 0, -1, .infinity, .nan] {
      XCTAssertEqual(
        ScrollbarDrag.frameInterval(screen: screen), ScrollbarDrag.fallbackFrameInterval,
        "no screen interval to use, \(String(describing: screen)), must pace at the fallback")
    }
  }

  // MARK: - When a bar shows

  /// BF1: a legacy scroller's bar always shows.
  func testALegacyBarAlwaysShows() {
    XCTAssertEqual(
      ScrollbarFade.alpha(overlay: false, held: false, elapsed: 1e9), 1,
      "a legacy bar must show long after the last scroll")
  }

  /// BF2: an overlay bar shows whatever the time while the pointer is over a strip or holds
  /// a thumb.
  func testAHeldOverlayBarShowsWhateverTheTime() {
    XCTAssertEqual(
      ScrollbarFade.alpha(overlay: true, held: true, elapsed: 1e9), 1,
      "an overlay bar the pointer is over must show long after the last scroll, so it can be"
        + " grabbed without scrolling first")
  }

  /// BF3: an overlay bar no pointer holds shows for the delay after the last scroll or the
  /// pointer's leaving, then fades out over the duration.
  func testAnOverlayBarFadesAfterTheDelay() {
    let delay = ScrollbarFade.delay
    let duration = ScrollbarFade.duration
    let times: [(elapsed: TimeInterval, alpha: Double, desc: String)] = [
      (0, 1, "at the scroll or the leaving"),
      (delay * 0.99, 1, "within the delay"),
      (delay + duration / 2, 0.5, "halfway through the fade"),
      (delay + duration, 0, "at the fade's end"),
      (1e9, 0, "long after"),
    ]
    for time in times {
      XCTAssertEqual(
        ScrollbarFade.alpha(overlay: true, held: false, elapsed: time.elapsed), time.alpha,
        accuracy: 1e-9, "an overlay bar \(time.desc), \(time.elapsed) s on, must be \(time.alpha)")
    }
  }
}

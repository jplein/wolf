// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md#wakepasstestsswift

import XCTest

@testable import WolfKeyMap

final class WakePassTests: XCTestCase {

  /// M1: a tab whose full pass never ran runs it on its first wake, whatever else holds.
  func testTheFirstWakeRunsTheFullPass() {
    let pass = WakePass.decide(
      generation: 5, painted: nil, intentsPending: false, backgroundTab: false)
    XCTAssertEqual(
      pass, .full,
      "a tab with no full pass yet (painted nil) must run the full pass on generation 5, not "
        + "\(pass): .terminals means a nil painted is read as matching the generation")
  }

  /// M2: a wake that moved `generation` past the one the last full pass read runs the full
  /// pass, in a background tab too.
  func testAMovedGenerationRunsTheFullPass() {
    let pass = WakePass.decide(
      generation: 6, painted: 5, intentsPending: false, backgroundTab: true)
    XCTAssertEqual(
      pass, .full,
      "generation 6 after a full pass that read 5 must run the full pass, not \(pass): .skip "
        + "means a changed generation is not compared, so a background tab misses the change")
  }

  /// M3: a pending layout intent forces the full pass although `generation` did not move.
  func testAPendingIntentRunsTheFullPass() {
    let pass = WakePass.decide(
      generation: 5, painted: 5, intentsPending: true, backgroundTab: true)
    XCTAssertEqual(
      pass, .full,
      "a wake with an intent pending must run the full pass, which drains it, not \(pass): "
        + ".skip means the intent waits until something else moves the generation")
  }

  /// M4: in the tab its window shows, an unmoved `generation` runs only the terminal panes.
  func testAnUnmovedGenerationInTheShownTabRunsTerminals() {
    let pass = WakePass.decide(
      generation: 5, painted: 5, intentsPending: false, backgroundTab: false)
    XCTAssertEqual(
      pass, .terminals,
      "a shown tab's wake that moved no generation and brought no intent must run only the "
        + "terminal panes, not \(pass): .skip leaves a terminal publish unpainted")
  }

  /// M5: in a background tab, an unmoved `generation` runs nothing.
  func testAnUnmovedGenerationInABackgroundTabSkips() {
    let pass = WakePass.decide(
      generation: 5, painted: 5, intentsPending: false, backgroundTab: true)
    XCTAssertEqual(
      pass, .skip,
      "a background tab's wake that moved no generation and brought no intent must run "
        + "nothing, not \(pass): .terminals repaints panes no one sees")
  }

  /// M6: a background tab shows none of its sessions.
  func testABackgroundTabShowsNoSession() {
    let shown = WakePass.shownSessions(
      sessions: [1: 7], onScreen: [1], backgroundTab: true)
    XCTAssertEqual(
      shown, [],
      "a background tab's panes are not on screen, so no session may be shown, not \(shown)")
  }

  /// M7: the tab its window shows shows the sessions of its on-screen panes only: session 7
  /// once although a zoomed-away pane shares it, and not session 8, whose pane is off screen.
  func testTheShownTabShowsTheSessionsOfItsOnScreenPanes() {
    let shown = WakePass.shownSessions(
      sessions: [1: 7, 2: 8, 3: 7], onScreen: [1], backgroundTab: false)
    XCTAssertEqual(
      shown, [7],
      "only pane 1 is on screen, so only its session 7 may be shown, not \(shown): 8 in it "
        + "means a session is shown for a pane off screen")
  }
}

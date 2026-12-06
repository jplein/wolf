// A click's focus request, held against wakes that still read Neovim's window from before it.

import XCTest

@testable import WolfKeyMap

/// The F ids, panes and windows are those of `crates/wolf-gnome/tests/pending_focus.rs`, so a
/// case added on one side belongs on the other. The wiring of a click and a wake into
/// `PaneContainerView` is a person's check.
final class PendingFocusTests: XCTestCase {

  // MARK: - Fixtures: P1 shows window A and P2 window B; C is a window neither shows

  private let p1: PaneId = 1
  private let p2: PaneId = 2

  private let winA: Int64 = 1000
  private let winB: Int64 = 1001
  private let winC: Int64 = 1002

  /// The panes the view binds in every case but F6.
  private func bothBound(_ pane: PaneId) -> Bool {
    pane == p1 || pane == p2
  }

  /// A request for P2 made while Neovim was on A, the click every case but F5's second starts
  /// from.
  private func clickedP2FromA(file: StaticString = #filePath, line: UInt = #line) -> PendingFocus {
    var pending = PendingFocus()
    pending.request(pane: p2, win: winB, current: winA)
    XCTAssertEqual(
      pending.pane, p2,
      "a click on P2 (window B) while Neovim is on A must leave P2 pending, not "
        + "\(String(describing: pending.pane)): nil means the request was never recorded, so "
        + "every hold below has nothing to hold", file: file, line: line)
    return pending
  }

  // MARK: - F1 to F6

  /// F1: wakes that still read A keep the clicked pane, however many land before Neovim moves.
  func testAClickHoldsItsPaneAgainstWakesStillReadingTheOldWindow() {
    var pending = clickedP2FromA()
    let first = pending.holds(activeWin: winA, isBound: bothBound)
    XCTAssertTrue(
      first,
      "the first wake after a click on P2 still reads A, Neovim's window at the click, so it "
        + "must hold P2 (true), not \(first): false lets the wake set the active pane back to A's"
    )
    let second = pending.holds(activeWin: winA, isBound: bothBound)
    XCTAssertTrue(
      second,
      "a second wake still reading A must hold P2 too (true), not \(second): false after a true "
        + "means a request holds only one wake, so the next wake flips the pane back")
    XCTAssertEqual(
      pending.pane, p2,
      "after two held wakes P2 must still be pending, not \(String(describing: pending.pane))")
  }

  /// F2: the wake that reads the clicked window drops the request, and follows Neovim.
  func testAWakeReadingTheClickedWindowDropsTheRequest() {
    var pending = clickedP2FromA()
    let held = pending.holds(activeWin: winB, isBound: bothBound)
    XCTAssertFalse(
      held,
      "a wake reading B, the clicked window, is Neovim's report of the move, so it must not "
        + "hold (false), not \(held): true means a window other than A's is held as unmoved")
    XCTAssertNil(
      pending.pane,
      "once Neovim reported B the request must be dropped (nil), not "
        + "\(String(describing: pending.pane)): 2 means it outlives Neovim's report and holds a "
        + "later wake reading A")
  }

  /// F3: the task's whole sequence. After Neovim honoured the click, a move back to A is
  /// Neovim's own, and the view follows it.
  func testAWakeAfterTheDropFollowsNeovimBackToTheOldWindow() {
    var pending = clickedP2FromA()
    let before = pending.holds(activeWin: winA, isBound: bothBound)
    XCTAssertTrue(before, "a wake reading A before Neovim moves must hold P2 (true), not \(before)")
    let reported = pending.holds(activeWin: winB, isBound: bothBound)
    XCTAssertFalse(reported, "the wake reading B must not hold (false), not \(reported)")
    let after = pending.holds(activeWin: winA, isBound: bothBound)
    XCTAssertFalse(
      after,
      "a wake reading A after Neovim reported B is a real move back, so it must not hold "
        + "(false) and the view follows Neovim to A, not \(after): true means the request "
        + "survived Neovim's report and P2 stays active on a window Neovim left")
  }

  /// F4: a wake reading a window that is neither the old nor the clicked one is a move Neovim
  /// made since, and drops the request.
  func testAWakeReadingAThirdWindowDropsTheRequest() {
    var pending = clickedP2FromA()
    let held = pending.holds(activeWin: winC, isBound: bothBound)
    XCTAssertFalse(
      held,
      "a wake reading C, neither A nor the clicked B, must not hold (false), not \(held): true "
        + "means only the clicked window ends the hold, so a move made after the click is missed"
    )
    XCTAssertNil(
      pending.pane,
      "after a wake reading C the request must be dropped (nil), not "
        + "\(String(describing: pending.pane))")
  }

  /// F5: a click on the pane of Neovim's current window replaces an earlier request and leaves
  /// nothing pending.
  func testAClickOnNeovimsCurrentWindowLeavesNothingPending() {
    var pending = clickedP2FromA()
    pending.request(pane: p1, win: winA, current: winA)
    XCTAssertNil(
      pending.pane,
      "a click on P1 while Neovim is already on its window A must leave nothing pending (nil), "
        + "not \(String(describing: pending.pane)): 1 means a request is recorded that no wake "
        + "can predate; 2 means the earlier click on P2 was kept rather than replaced")
    let held = pending.holds(activeWin: winA, isBound: bothBound)
    XCTAssertFalse(held, "with nothing pending a wake reading A must not hold (false), not \(held)")
  }

  /// F6: a request whose pane is no longer bound is dropped, and the wake follows Neovim.
  func testARequestForAnUnboundPaneIsDropped() {
    var pending = clickedP2FromA()
    let held = pending.holds(activeWin: winA, isBound: { $0 == self.p1 })
    XCTAssertFalse(
      held,
      "with P2 no longer bound a wake reading A must not hold (false), not \(held): true keeps "
        + "a pane active that the view no longer has")
    XCTAssertNil(
      pending.pane,
      "the unbound pane's request must be dropped (nil), not "
        + "\(String(describing: pending.pane)): 2 means it stays pending for a pane that is gone")
  }
}

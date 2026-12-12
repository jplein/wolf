// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import Foundation
import XCTest

@testable import WolfKeyMap

final class SessionSeamTests: XCTestCase {

  /// A folder tab's directory.
  private let folder = "/Users/alice/projects/notes"

  /// The file of the orphan tab, named after nothing the assertions look for but its own tab.
  private let fileC = "/Users/alice/projects/notes/gamma.md"

  // MARK: - Closing a view (C2)

  func testClosingTheLastViewKeepsItsSubtree() {
    XCTAssertEqual(
      SessionSeam.closeCommit(terminating: false, otherLiveViews: 0), .keepSubtree,
      "closing the last window quits the app, so its files must be committed as they are: "
        + ".dropSubtree commits `windows: []` and the next launch opens one empty window, "
        + ".skip leaves the session at whatever the last unrelated trigger wrote")
  }

  func testClosingWhileTerminatingCommitsNothing() {
    for others in [0, 3] {
      XCTAssertEqual(
        SessionSeam.closeCommit(terminating: true, otherLiveViews: others), .skip,
        "a view closing during termination (\(others) other live views) must commit nothing: "
          + "applicationWillTerminate has already committed the whole tree, and a drop here "
          + "would overwrite it with one window fewer")
    }
    for others in [1, 2] {
      XCTAssertEqual(
        SessionSeam.closeCommit(terminating: false, otherLiveViews: others), .dropSubtree,
        "closing one of several windows (\(others) others live) must commit without it: "
          + ".keepSubtree resurrects a window the user closed, .skip leaves it in the window state "
          + "until some unrelated commit")
    }
  }

  /// What a `CloseBurst` under test did: its reads, commits and scheduled ends.
  private final class BurstRecord {
    /// The trees `read` returns, one per call, in order.
    let reads: [String]
    var readCount = 0
    var committed: [String] = []
    /// The end closures `scheduleEnd` received, held and never run unless a test runs them.
    var ends: [() -> Void] = []

    init(reads: [String]) { self.reads = reads }

    /// Runs and drops every scheduled end, as the next main-queue turn would.
    func runEnds() {
      let pending = ends
      ends = []
      for end in pending { end() }
    }
  }

  /// The tree read while both tabs of a two-tab window are still live and grouped.
  private let bothTabs = "a1+a2"
  /// The tree read once the first tab is torn down: the second tab alone.
  private let secondTab = "a2"

  private func makeBurst(_ record: BurstRecord) -> SessionSeam.CloseBurst<String> {
    SessionSeam.CloseBurst<String>(
      scheduleEnd: { record.ends.append($0) },
      read: {
        defer { record.readCount += 1 }
        guard record.readCount < record.reads.count else { return "read past the list" }
        return record.reads[record.readCount]
      },
      commit: { record.committed.append($0) })
  }

  func testATabGroupClosedInOneTurnKeepsEveryTab() {
    let record = BurstRecord(reads: [bothTabs, secondTab])
    let burst = makeBurst(record)

    XCTAssertEqual(
      burst.close(terminating: false, otherLiveViews: 1), .dropSubtree,
      "the first tab of a two-tab window closing by the red button still has a live sibling, "
        + "so it must drop; .keepSubtree commits before the rest of the group has closed")
    XCTAssertEqual(
      record.committed, [], "a dropping close must commit nothing; a commit here wrote a tree")

    XCTAssertEqual(
      burst.close(terminating: false, otherLiveViews: 0), .keepSubtree,
      "the group's last tab closing in the same turn is quitting and must keep its subtree")
    XCTAssertEqual(
      record.committed, [bothTabs],
      "the keep must commit the tree read at the burst's first close, with both tabs: "
        + "[\"\(secondTab)\"] means it read again after the first tab was torn down and "
        + "lost it, [] means .keepSubtree skipped the commit")
    XCTAssertEqual(
      record.readCount, 1,
      "one burst must read the tree once, at its first close; 2 means every close re-reads")
    XCTAssertEqual(
      record.ends.count, 1,
      "one burst must schedule one end; 0 leaves it open forever, 2 opened a second burst")
  }

  func testATabClosedAloneDoesNotReturnAfterItsTurn() {
    let record = BurstRecord(reads: [bothTabs, secondTab])
    let burst = makeBurst(record)

    XCTAssertEqual(
      burst.close(terminating: false, otherLiveViews: 1), .dropSubtree,
      "a tab closed alone while its sibling lives must drop")
    XCTAssertEqual(
      record.ends.count, 1, "the lone close must schedule its burst's end on the next turn")
    record.runEnds()

    XCTAssertEqual(
      burst.close(terminating: false, otherLiveViews: 0), .keepSubtree,
      "closing the remaining tab on a later turn quits the app and must keep its subtree")
    XCTAssertEqual(
      record.committed, [secondTab],
      "a later close opens a burst of its own and commits a fresh read, the remaining tab: "
        + "[\"\(bothTabs)\"] means the end closure did not close the first burst, so the "
        + "tab the user closed returns at relaunch")
    XCTAssertEqual(
      record.readCount, 2,
      "two bursts must read twice; 1 means the second close reused the first burst's tree")
  }

  func testATerminatingCloseOpensNoBurst() {
    let record = BurstRecord(reads: [bothTabs, secondTab])
    let burst = makeBurst(record)

    XCTAssertEqual(
      burst.close(terminating: true, otherLiveViews: 0), .skip,
      "a close during termination must skip: the terminate commit already wrote the tree")
    XCTAssertEqual(
      record.readCount, 0,
      "a terminating close must not read: the read walks views that are being torn down")
    XCTAssertEqual(record.committed, [], "a terminating close must commit nothing")
    XCTAssertTrue(
      record.ends.isEmpty,
      "a terminating close must open no burst; a scheduled end means it opened one")

    XCTAssertEqual(
      burst.close(terminating: false, otherLiveViews: 0), .keepSubtree,
      "a non-terminating last close after it must keep; anything else voids the checks above")
    XCTAssertEqual(
      record.committed, [bothTabs],
      "the first non-terminating close must commit the first read: [\"\(secondTab)\"] means "
        + "the terminating close consumed a read, [] means the keep skipped its commit")
  }

  func testAWalkWithNoLiveViewOrNoWindowCommitsNothing() {
    XCTAssertNil(
      SessionSeam.committedWindows(liveViews: 0, windows: ["w"]),
      "with no live view the walk read only torn-down controllers; committing it writes a "
        + "nil-handle, cwd \"\" window over the saved session")
    XCTAssertNil(
      SessionSeam.committedWindows(liveViews: 1, windows: [String]()),
      "a walk that produced no window (every core failed) must commit nothing: committing "
        + "`windows: []` erases the session the failed launch could not restore")
    XCTAssertEqual(
      SessionSeam.committedWindows(liveViews: 1, windows: ["w"]), ["w"],
      "a walk with a live view and a window must commit exactly that window; nil here means "
        + "no session is ever written")
  }

  /// S4: the quit captures every view, then commits, then flushes, then tears every view down.
  func testTerminateCapturesEveryViewBeforeTheFinalWriteAndFlushesBeforeTeardown() {
    var log: [String] = []
    SessionSeam.terminate(
      ["a", "b"], capture: { log.append("capture \($0)") }, commit: { log.append("commit") },
      flush: { log.append("flush") }, teardown: { log.append("teardown \($0)") })
    XCTAssertEqual(
      log, ["capture a", "capture b", "commit", "flush", "teardown a", "teardown b"],
      "every view must be captured before the final write, and the write flushed before any"
        + " Neovim exits (§4). A commit before a capture writes the cursors of the last focus"
        + " change; a teardown before the flush can lose the write")
  }

  // MARK: - Orphaned slots (C6)

  func testUnmaterializedSlotsAreCarriedInSavedOrder() {
    let slot: (Int, Int) -> SessionSeam.TabSlot = {
      SessionSeam.TabSlot(groupIndex: $0, positionInGroup: $1)
    }
    XCTAssertEqual(
      SessionSeam.orphanedSlots(savedTabCounts: [3, 2], materialized: [slot(0, 0), slot(0, 2)]),
      [
        SessionSeam.OrphanGroup(groupIndex: 0, positions: [1]),
        SessionSeam.OrphanGroup(groupIndex: 1, positions: [0, 1]),
      ],
      "every saved slot without a live view must be carried, by window and in saved order: "
        + "a missing slot drops that tab from the window state, an extra one duplicates a live tab")
    XCTAssertEqual(
      SessionSeam.orphanedSlots(
        savedTabCounts: [1, 1, 1], materialized: [slot(1, 0)]),
      [
        SessionSeam.OrphanGroup(groupIndex: 0, positions: [0]),
        SessionSeam.OrphanGroup(groupIndex: 2, positions: [0]),
      ],
      "a fully materialized window must yield no group, and the others keep ascending order")
    XCTAssertEqual(
      SessionSeam.orphanedSlots(
        savedTabCounts: [2, 1], materialized: [slot(0, 0), slot(0, 1), slot(1, 0)]),
      [],
      "with every slot materialized nothing is orphaned; any group here duplicates a tab")
  }

  // MARK: - The window state a commit writes (SS1 to SS4)

  /// Distinct frames, by which each test tells the returned windows apart.
  private let frame1 = CGRect(x: 10, y: 20, width: 800, height: 600)
  private let frame2 = CGRect(x: 300, y: 40, width: 1000, height: 700)
  private let frameO = CGRect(x: 600, y: 60, width: 900, height: 500)

  /// A lone-leaf folder tab on `file`: an orphan, a saved tab no core holds.
  private func savedTab(_ file: String) -> RestoreSeam.SavedTab {
    RestoreSeam.SavedTab(
      cwd: folder, sidebarVisible: true, layout: .leaf(path: file, preview: false))
  }

  /// The core tab ID of live tab `id`, distinct per tab.
  private func wolfTabId(_ id: Int) -> String {
    "00000000-0000-4000-8000-00000000000\(id)"
  }

  private func liveTab(_ id: Int) -> SessionSeam.LiveTab {
    SessionSeam.LiveTab(id: id, wolfTabId: wolfTabId(id))
  }

  /// The ID of window `n`, distinct per window.
  private func windowId(_ n: Int) -> String {
    "00000000-0000-4000-8000-0000000000a\(n)"
  }

  /// `W1`: tabs 1, 2 and 3, `selected` selected.
  private func w1(selected: Int?) -> SessionSeam.LiveWindow {
    SessionSeam.LiveWindow(
      id: windowId(1), frame: frame1, tabs: [liveTab(1), liveTab(2), liveTab(3)],
      selected: selected)
  }

  /// `W2`: tab 4 alone, selected.
  private var w2: SessionSeam.LiveWindow {
    SessionSeam.LiveWindow(id: windowId(2), frame: frame2, tabs: [liveTab(4)], selected: 4)
  }

  /// Tab 3 focused last, tab 2 before it, and tab 4 first.
  private var focusOrder: StackingOrder {
    var stacking = StackingOrder()
    stacking.focus(4)
    stacking.focus(2)
    stacking.focus(3)
    return stacking
  }

  func testTheWindowStateIsInStackingOrderWithEachWindowsCoreTabs() {
    let windows = SessionSeam.windowState(
      live: [w2, w1(selected: 3)], stacking: focusOrder, orphans: [])
    XCTAssertEqual(
      windows.map(\.frame), [frame1, frame2],
      "W1 holds the most recently focused tab, so it must come first although it was passed "
        + "second; [W2, W1] means windowState keeps the input order, not the stacking order")
    guard let first = windows.first else { return }
    XCTAssertEqual(
      first.tabs, [1, 2, 3].map { .core(id: wolfTabId($0)) },
      "W1 must name each of its tabs by its core tab ID, in tab order; a missing tab is one the"
        + " commit left for its core to fill, which only the store may judge")
    XCTAssertEqual(
      first.activeTab, 2,
      "the selected tab 3 is W1's third tab, so activeTab must be 2")
    XCTAssertEqual(
      first.recency, [2, 1, 0],
      "tab 3 was focused after tab 2, and tab 1 never, so recency lists index 2, then 1, then 0;"
        + " [0, 1, 2] means recency is the tab order")
    XCTAssertEqual(
      windows.map(\.minimized), [false, false], "neither window was minimized")
  }

  func testAWindowWithNoSelectedTabTakesTheMostRecentTab() {
    let windows = SessionSeam.windowState(
      live: [w2, w1(selected: nil)], stacking: focusOrder, orphans: [])
    XCTAssertEqual(
      windows.first?.frame, frame1, "premise: W1 comes first, as in the sibling test")
    XCTAssertEqual(
      windows.first?.activeTab, 2,
      "with no tab selected the active tab must be the most recently focused one, tab 3 at"
        + " index 2; 0 means the fallback is the first tab")
  }

  func testAWindowWithNoTabIsDropped() {
    let empty = SessionSeam.LiveWindow(id: windowId(0), frame: frameO, tabs: [], selected: nil)
    let windows = SessionSeam.windowState(
      live: [empty, w2], stacking: focusOrder, orphans: [])
    XCTAssertEqual(
      windows.map(\.frame), [frame2],
      "a window with no tab must be absent; a window with no tabs is not a §2 window, and an"
        + " extra entry here writes one")
  }

  func testOrphansMergeByMinimizedThenStackingOrder() {
    var stacking = StackingOrder()
    stacking.focus(4)
    stacking.focus(2)
    stacking.minimize([1, 2, 3])
    let orphan = WindowStateCodec.Window(
      id: windowId(9), frame: frameO, activeTab: 0, minimized: false,
      tabs: [.saved(savedTab(fileC))], recency: [])
    let windows = SessionSeam.windowState(
      live: [w1(selected: 2), w2], stacking: stacking, orphans: [orphan])
    XCTAssertEqual(
      windows.map(\.frame), [frame2, frameO, frame1],
      "the order must be the live window that is not minimized, then the orphan that is not, "
        + "then the minimized live W1; [W2, W1, O] means orphans are appended after every "
        + "live window, minimized ones included")
    XCTAssertEqual(
      windows.map(\.minimized), [false, false, true],
      "W1's tabs were all minimized through the stacking, so its window must be written "
        + "minimized; false means windowState never asks the stacking")
    XCTAssertEqual(
      windows.dropFirst().first?.tabs, [.saved(savedTab(fileC))],
      "the orphan must keep its saved tab as given")
  }

  // MARK: - Window IDs (Q1 to Q3)

  /// Q1: each written window carries its own live window's ID, and an orphan its saved one.
  func testEachWindowIsWrittenWithItsId() {
    let orphan = WindowStateCodec.Window(
      id: windowId(9), frame: frameO, activeTab: 0, minimized: false,
      tabs: [.saved(savedTab(fileC))], recency: [])
    let windows = SessionSeam.windowState(
      live: [w2, w1(selected: 3)], stacking: focusOrder, orphans: [orphan])
    XCTAssertEqual(
      windows.map(\.frame), [frame1, frame2, frameO],
      "premise: W1 holds the tab focused last, so the order is W1, W2, then the orphan")
    XCTAssertEqual(
      windows.map(\.id), [windowId(1), windowId(2), windowId(9)],
      "each written window must carry its own window's ID, W1 \(windowId(1)), W2 \(windowId(2)) "
        + "and the orphan \(windowId(9)); one ID on two windows means a window is written under "
        + "another window's ID")
  }

  /// Q2: a saved window none of whose tabs started keeps its saved ID.
  func testAWhollyOrphanedWindowKeepsItsSavedId() {
    XCTAssertEqual(
      SessionSeam.orphanWindowId(saved: "s", anyMaterialized: false, mint: { "fresh" }), "s",
      "a window none of whose tabs started has no live group holding its ID, so it must keep "
        + "its saved ID \"s\"; \"fresh\" means the next launch restores it under a new ID")
  }

  /// Q3: the orphans of a saved window that partly started take a fresh ID.
  func testAPartlyOrphanedWindowTakesAFreshId() {
    XCTAssertEqual(
      SessionSeam.orphanWindowId(saved: "s", anyMaterialized: true, mint: { "fresh" }), "fresh",
      "a window some of whose tabs started has a live group holding its saved ID, so its "
        + "orphans must take the minted \"fresh\"; \"s\" means two written windows share one ID")
  }

  // MARK: - A tab a later attach opened (LR1)

  /// The saved tab `id` on its own file in the folder, as an orphan holds it.
  private func orphanTab(_ id: String) -> WindowStateCodec.Tab {
    .saved(
      RestoreSeam.SavedTab(
        cwd: folder, sidebarVisible: true,
        layout: .leaf(path: "\(folder)/\(id).md", preview: false),
        id: id))
  }

  /// LR1: a saved tab a later attach opened leaves the orphans. Its window keeps its other tabs
  /// with its active tab and recency moved with them, a window it leaves with no tab drops, and
  /// a tab none of them holds changes nothing. Shares its id and rows with wolf-gnome's
  /// `app_state_seam.rs`.
  func testATabALaterAttachOpenedLeavesTheOrphans() {
    let first = WindowStateCodec.Window(
      id: windowId(1), frame: frame1, activeTab: 2, minimized: false,
      tabs: ["a", "b", "c", "d"].map(orphanTab), recency: [2, 0, 1, 3])
    let second = WindowStateCodec.Window(
      id: windowId(2), frame: frame2, activeTab: 0, minimized: false, tabs: [orphanTab("e")],
      recency: [0])
    let orphans = [first, second]

    XCTAssertEqual(
      SessionSeam.orphans(orphans, without: "a"),
      [
        WindowStateCodec.Window(
          id: windowId(1), frame: frame1, activeTab: 1, minimized: false,
          tabs: ["b", "c", "d"].map(orphanTab), recency: [1, 0, 2]),
        second,
      ],
      "the orphans without the opened tab a must keep the first window with b c d, its active"
        + " tab c at index 1 and its recency moved with its tabs, and the second window as it"
        + " was; a present means the opened tab is written twice, an active tab of 2 that the"
        + " active index was not moved with the tabs before it, and a missing second window that"
        + " a window holding no opened tab was dropped")
    XCTAssertEqual(
      SessionSeam.orphans(orphans, without: "e"), [first],
      "the orphans without the opened tab e must drop the second window, left with no tab, and"
        + " keep the first as it was; a second window with no tab is written as an empty window")
    XCTAssertEqual(
      SessionSeam.orphans(orphans, without: "f"), orphans,
      "the orphans without a tab none of them holds must be unchanged")
  }
}

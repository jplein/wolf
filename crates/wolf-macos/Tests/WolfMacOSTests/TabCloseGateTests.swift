// Checks that a drained close_tab AppKit declines leaves the tab's next Close Tab asking.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A window delegate that hands `windowShouldClose(_:)` to its `TabCloseGate`, as
/// `WolfWindowController` does, for a live tab whose Neovim has unsaved changes, and counts what
/// AppKit and the gate did.
@MainActor
private final class CountingDelegate: NSObject, NSWindowDelegate {
  /// The gate under test.
  let gate = TabCloseGate()
  /// How often the gate ran Close Tab's check, which asks the tab's Neovim.
  private(set) var asks = 0
  /// How often the window closed.
  private(set) var willClose = 0

  func windowShouldClose(_ sender: NSWindow) -> Bool {
    gate.shouldClose(
      sender, coordinator: nil, liveness: { .alive },
      ask: {
        asks += 1
        return .refused
      })
  }

  func windowWillClose(_ notification: Notification) {
    willClose += 1
  }
}

/// `TabCloseGate` over a never-shown window, with AppKit's own `performClose(_:)`. Every close
/// is `CommandDispatcher.dispatch(.closeTab)`, the drain's call and the menu's Close Tab; with no
/// coordinator, and a never-shown window's group the window alone, a close takes the one-tab
/// check. Premise, measured on the worker and asserted here: AppKit declines `performClose(_:)`
/// without asking the delegate while the window's close button is disabled, as a sheet leaves it.
@MainActor
final class TabCloseGateTests: XCTestCase {
  /// A titled, closable window that ARC alone releases, with `delegate` as its delegate. The
  /// caller keeps `delegate`, which the window holds weakly.
  private static func makeWindow(delegate: CountingDelegate) -> NSWindow {
    // AppKit's drawing machinery is set up by the shared application.
    _ = NSApplication.shared
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 400, height: 300),
      styleMask: [.titled, .closable], backing: .buffered, defer: true)
    // The default adds an unbalanced release on close, which would free the window twice.
    window.isReleasedWhenClosed = false
    window.delegate = delegate
    return window
  }

  /// Close Tab on `window`, as the drain and the File menu dispatch it.
  private static func closeTab(_ window: NSWindow) {
    CommandDispatcher.dispatch(
      .closeTab, window: window, coordinator: nil, originatingCwd: "", controller: nil)
  }

  /// TG1a and TG1b. A drained `close_tab` AppKit declines is confirmed only while it runs, so
  /// the tab's next Close Tab asks its Neovim, which refuses, and the window stays.
  func testADeclinedDrainedCloseLeavesTheNextCloseAsking() {
    let delegate = CountingDelegate()
    let window = Self.makeWindow(delegate: delegate)
    guard let button = window.standardWindowButton(.closeButton) else {
      XCTFail("premise: a titled, closable window must have a close button to disable")
      return
    }

    button.isEnabled = false
    delegate.gate.closeDrained { Self.closeTab(window) }
    guard delegate.asks == 0, delegate.willClose == 0 else {
      XCTFail(
        "premise: AppKit must decline performClose unasked while the close button is disabled;"
          + " asks=\(delegate.asks) (windowShouldClose's checks) and"
          + " willClose=\(delegate.willClose) (closes) must both be 0, or this test cannot"
          + " reach a declined drained close")
      return
    }

    button.isEnabled = true
    Self.closeTab(window)

    XCTAssertEqual(
      delegate.asks, 1,
      "asks counts the checks of the Close Tab after a declined drained close: 0 means it went"
        + " through without asking the tab's Neovim, so an unsaved tab closes unchecked; more"
        + " than 1 means one close asked more than once")
    XCTAssertEqual(
      delegate.willClose, 0,
      "willClose counts the window's closes: 1 means the Close Tab closed a tab whose Neovim"
        + " refused, or the declined drained close closed it after all")
  }

  /// TG2a and TG2b. A drained `close_tab`, Neovim's own verdict, closes the window without
  /// asking again, and clears the mark of an earlier close its Neovim did not check.
  func testADrainedCloseClosesUnaskedAndClearsTheUncheckedMark() {
    let delegate = CountingDelegate()
    let window = Self.makeWindow(delegate: delegate)
    XCTAssertEqual(
      window.standardWindowButton(.closeButton)?.isEnabled, true,
      "premise: a built window's close button must be present and enabled, or AppKit declines"
        + " the close before the gate sees it")
    delegate.gate.closeUnchecked = true

    delegate.gate.closeDrained { Self.closeTab(window) }

    XCTAssertEqual(
      delegate.asks, 0,
      "asks counts the checks of a drained close: 1 means it was not confirmed and asked the"
        + " tab's Neovim again, which refuses here, so the drained close_tab cannot close")
    XCTAssertEqual(
      delegate.willClose, 1,
      "willClose counts the window's closes: 0 means the drained close_tab left the tab open")
    XCTAssertFalse(
      delegate.gate.closeUnchecked,
      "closeUnchecked is still true after a drained close_tab: the tab's teardown would kill a"
        + " Neovim whose check passed")
  }
}

// An empty tab's empty state sits below the pane container's toast and overlays.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The empty state `PaneContainerView.addEmptyState(_:)` adds to a production `MainWindow`'s
/// pane container: it lies below the toast, so a refusal's toast shows in an empty tab, and it
/// becomes the view terminal and preview views are added below, so it covers them.
///
/// The order is read from `subviews`, back to front, which is the order AppKit draws siblings
/// in; the window is never shown.
@MainActor
final class EmptyStateLayeringTests: XCTestCase {

  /// MT1a: the empty state is added below the toast.
  func testTheEmptyStateSitsBelowTheToast() {
    guard let fixture = MainWindowFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let empty = EmptyStateView()

    container.addEmptyState(empty)
    let subviews = container.subviews
    guard let emptyIndex = subviews.firstIndex(of: empty),
      let toastIndex = subviews.firstIndex(of: container.toastView)
    else {
      XCTFail(
        "MT1a: the container's subviews must hold the empty state and the toast; they are"
          + " \(subviews)")
      return
    }
    XCTAssertLessThan(
      emptyIndex, toastIndex,
      "MT1a: the empty state, at index \(emptyIndex) of \(subviews.count) subviews, must lie"
        + " below the toast, at index \(toastIndex); above it, the empty state hides a"
        + " refusal's toast in an empty tab")
  }

  /// MT1b: once added, the empty state is the floor terminal and preview views go below.
  func testTheEmptyStateBecomesTheOverlayFloor() {
    guard let fixture = MainWindowFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    XCTAssertTrue(
      container.overlayFloor === container.toastView,
      "premise: with no empty state, the floor must be the toast; it is \(container.overlayFloor)")
    let empty = EmptyStateView()

    container.addEmptyState(empty)
    XCTAssertTrue(
      container.overlayFloor === empty,
      "MT1b: once added, the empty state must be the overlay floor; the floor is"
        + " \(container.overlayFloor), so a terminal or preview view added later lands above the"
        + " empty state and shows through an empty tab")
  }
}

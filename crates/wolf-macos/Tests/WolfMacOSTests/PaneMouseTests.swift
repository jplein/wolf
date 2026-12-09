// The pane container's mouse handlers and its area report, over a live core and Neovim.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// Drives `PaneContainerView`'s mouse handlers with synthesized events over two panes side by
/// side, and reads what reached core's pane model from `paneLayout` and `activePaneId`, which
/// the view reads from core's published layout.
///
/// A divider drag's floor is `DividerDragSeam`'s, in points, and core's own floor is the
/// smallest pane in cells over the area the view reports. The view's is the stricter, so the
/// two tell a drag the view clamped from one core clamped alone.
///
/// A failure prefixed `premise:` is a setup step that did not happen.
@MainActor
final class PaneMouseTests: XCTestCase {

  /// Tolerance of a weight a drag sets: a pointer position is a point, a fraction of the span.
  private let weightAccuracy = 1e-3

  /// Splits the fixture's editor side by side and wakes until both panes are bound and the
  /// root has one divider; `false`, with the test failed, when that never happens.
  private func splitSideBySide(
    _ fixture: TerminalViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let container = fixture.container
    container.splitActivePane(.vertical)
    let split = fixture.wake {
      container.paneCount == 2 && container.editorDividers().count == 1
        && container.panes.values.allSatisfy { $0.boundGrid != nil }
    }
    XCTAssertTrue(
      split,
      "premise: the split must bind two panes side by side: \(container.paneCount) pane(s),"
        + " dividers \(container.editorDividers())", file: file, line: line)
    return split
  }

  /// The root split's weights, empty while the root is no split.
  private func rootWeights(_ container: PaneContainerView) -> [Double] {
    if case .split(_, _, let weights)? = container.paneLayout { return weights }
    return []
  }

  // MARK: - W1: a divider drag

  /// A drag of the divider sets the root's weights in core's layout as it moves, stops at
  /// `DividerDragSeam`'s floor, and its release records the layout.
  func testADividerDragReachesCoresLayout() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard splitSideBySide(fixture), let divider = container.editorDividers().first else { return }
    let line = divider.lineRect
    let y = line.y + line.h / 2
    guard let down = fixture.mouseEvent(.leftMouseDown, at: CGPoint(x: line.x, y: y)),
      let quarter = fixture.mouseEvent(
        .leftMouseDragged, at: CGPoint(x: divider.pairStart + divider.pairSpan / 4, y: y)),
      let edge = fixture.mouseEvent(.leftMouseDragged, at: CGPoint(x: divider.pairStart, y: y)),
      let up = fixture.mouseEvent(.leftMouseUp, at: CGPoint(x: divider.pairStart, y: y))
    else { return }

    container.mouseDown(with: down)
    container.mouseDragged(with: quarter)
    let quartered = rootWeights(container)
    XCTAssertTrue(
      quartered.count == 2 && abs(quartered[0] - 0.25) < weightAccuracy
        && abs(quartered[1] - 0.75) < weightAccuracy,
      "a drag of the divider to a quarter of the pair must give the root weights [0.25, 0.75]"
        + " before any wake; read \(quartered). [0.5, 0.5] means the drag never reached core,"
        + " or the view did not read the layout back")

    container.mouseDragged(with: edge)
    let floored = rootWeights(container)
    let minCols = Double(wolf_ffi_min_pane_cols())
    let floor =
      (minCols * Double(container.metrics.cellWidth) + 2 * EditorInset.padding) / divider.pairSpan
    XCTAssertTrue(
      floored.count == 2 && abs(floored[0] - floor) < weightAccuracy,
      "a drag to the pair's left edge must stop the left pane at DividerDragSeam's floor"
        + " \(floor), \(minCols) cells and both paddings over the \(divider.pairSpan) pt pair;"
        + " read \(floored)")

    var layoutChanges = 0
    container.onLayoutChanged = { layoutChanges += 1 }
    container.mouseUp(with: up)
    XCTAssertEqual(
      layoutChanges, 1,
      "releasing a divider drag must call onLayoutChanged once, so the window state records the"
        + " weights; 0 means the release dropped them")
  }

  // MARK: - W2: the pane area

  /// A resize of core's layout to nothing stops at the smallest pane over the area the view
  /// reported, in the cells it sizes grid 1 in.
  func testTheViewReportsItsPaneAreaToCore() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard splitSideBySide(fixture) else { return }

    fixture.handle.pane_resize(RustVec<UInt32>(), 0, 0.0)
    container.onRenderWake()
    let weights = rootWeights(container)
    let areaCols = Int(container.bounds.width / container.metrics.cellWidth)
    let minCols = Int(wolf_ffi_min_pane_cols())
    let floor = Double(minCols) / Double(areaCols)
    XCTAssertTrue(
      weights.count == 2 && abs(weights[0] - floor) < 1e-9,
      "a resize to 0 must stop the left pane at \(minCols) of the \(areaCols) columns the view"
        + " spans, \(floor); read \(weights). A weight near 0 means core holds no pane area")
  }

  // MARK: - W3: a click

  /// A click in a pane Neovim is not on makes it the active pane at once, and it stays active
  /// at every wake until Neovim reaches its window.
  func testAClickMakesItsPaneActiveAtOnce() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let container = fixture.container
    guard splitSideBySide(fixture) else { return }
    let leaves = container.paneLayout?.leaves() ?? []
    guard leaves.count == 2, let left = leaves.first, let right = leaves.last,
      let leftWin = container.panes[left]?.win,
      let rect = container.paneRects().first(where: { $0.0 == left })?.1
    else {
      XCTFail("premise: the split must read two bound leaves with rects: \(leaves)")
      return
    }
    let onRight = fixture.wake {
      container.activePaneId == right && handle.active_win() == container.panes[right]?.win
    }
    XCTAssertTrue(
      onRight,
      "premise: the split's pane \(right) must be active in the view and Neovim: view"
        + " \(String(describing: container.activePaneId)), Neovim \(handle.active_win())")
    guard onRight,
      let down = fixture.mouseEvent(.leftMouseDown, at: CGPoint(x: rect.midX, y: rect.midY)),
      let up = fixture.mouseEvent(.leftMouseUp, at: CGPoint(x: rect.midX, y: rect.midY))
    else { return }

    container.mouseDown(with: down)
    container.mouseUp(with: up)
    XCTAssertEqual(
      container.activePaneId, left,
      "a click in the left pane must make it active before any wake, not"
        + " \(String(describing: container.activePaneId)); \(right) means the click reached core"
        + " no focus, or the view did not read the layout back")

    var elsewhere: [String] = []
    let reached = fixture.wake {
      if container.activePaneId != left {
        elsewhere.append(
          "view \(String(describing: container.activePaneId)), Neovim \(handle.active_win())")
      }
      return handle.active_win() == leftWin
    }
    XCTAssertTrue(reached, "Neovim must reach the clicked pane's window \(leftWin)")
    XCTAssertEqual(
      elsewhere, [],
      "the clicked pane \(left) must stay active at every wake before Neovim reaches its window"
        + " \(leftWin); another pane means a wake read Neovim's old window over the click")
  }
}

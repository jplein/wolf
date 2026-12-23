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
/// A pane drag's tests, W4 to W9, press on a pane's title strip or with Command and read the
/// fill over the drop target, `dropOverlay`, and the drag's phase from the view.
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

  // MARK: - W4 to W9: a pane drag

  /// How long a wake loop watches for something that must not happen, such as Neovim's window
  /// moving: past the time a press reaching Neovim takes to come back.
  private let quietPeriod: TimeInterval = 1
  /// `kVK_Escape`.
  private let escapeKey: UInt16 = 0x35

  /// Two panes side by side: the left and right pane's ids and rects. Waits until the right one,
  /// the split's new pane, is active in the view and in Neovim, so a press that reached the left
  /// one would show.
  private func sides(
    _ fixture: TerminalViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> (left: PaneId, right: PaneId, l: CGRect, r: CGRect)? {
    let container = fixture.container
    guard splitSideBySide(fixture, file: file, line: line) else { return nil }
    let leaves = container.paneLayout?.leaves() ?? []
    let rects = Dictionary(container.paneRects(), uniquingKeysWith: { first, _ in first })
    guard leaves.count == 2, let left = leaves.first, let right = leaves.last,
      let l = rects[left], let r = rects[right]
    else {
      XCTFail(
        "premise: the split must read two leaves with rects: \(leaves)", file: file, line: line)
      return nil
    }
    let onRight = fixture.wake {
      container.activePaneId == right
        && fixture.handle.active_win() == container.panes[right]?.win
    }
    XCTAssertTrue(
      onRight, "premise: the split's pane \(right) must be active in the view and Neovim",
      file: file, line: line)
    return onRight ? (left, right, l, r) : nil
  }

  /// The point a press on `rect`'s title strip lands on.
  private func strip(_ container: PaneContainerView, _ rect: CGRect) -> CGPoint {
    let strip = container.statusbarRect(ofPane: rect)
    return CGPoint(x: strip.midX, y: strip.midY)
  }

  /// Whether `got` is `want` within a hundredth of a point on every edge.
  private func near(_ got: CGRect, _ want: CGRect) -> Bool {
    abs(got.minX - want.minX) < 0.01 && abs(got.minY - want.minY) < 0.01
      && abs(got.width - want.width) < 0.01 && abs(got.height - want.height) < 0.01
  }

  /// W4: a press on the left pane's title strip, moved past the threshold to the right pane's
  /// right edge, fills that edge's half of it in `systemBlue` at `PaneDragSeam.overlayOpacity`,
  /// shows nothing once the pointer leaves the view, and its release moves the left pane to that
  /// edge and records the layout, with no press reaching the left pane.
  func testATitleStripDragMovesThePane() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let (left, right, l, r) = sides(fixture) else { return }
    let start = strip(container, l)
    let edge = CGPoint(x: r.maxX - 2, y: r.midY)
    guard let down = fixture.mouseEvent(.leftMouseDown, at: start),
      let begun = fixture.mouseEvent(
        .leftMouseDragged, at: CGPoint(x: start.x + 4 * PaneDragSeam.threshold, y: start.y)),
      let over = fixture.mouseEvent(.leftMouseDragged, at: edge),
      let away = fixture.mouseEvent(.leftMouseDragged, at: CGPoint(x: r.maxX + 40, y: -40)),
      let back = fixture.mouseEvent(.leftMouseDragged, at: edge),
      let up = fixture.mouseEvent(.leftMouseUp, at: edge)
    else { return }

    container.mouseDown(with: down)
    container.mouseDragged(with: begun)
    container.mouseDragged(with: over)
    let overlay = container.dropOverlay
    let half = CGRect(x: r.midX, y: r.minY, width: r.width / 2, height: r.height)
    XCTAssertTrue(
      !overlay.isHidden && overlay.superview === container && near(overlay.frame, half),
      "a drag over the right pane's right edge must fill its right half \(half); read hidden"
        + " \(overlay.isHidden), frame \(overlay.frame). Hidden means the drag shows no target")
    XCTAssertEqual(
      Double(overlay.layer?.backgroundColor?.alpha ?? 0), PaneDragSeam.overlayOpacity,
      accuracy: 1e-6, "the fill must be systemBlue at PaneDragSeam.overlayOpacity")

    container.mouseDragged(with: away)
    XCTAssertTrue(
      overlay.isHidden,
      "the pointer outside the view must show no target; a fill means it kept the last one")

    container.mouseDragged(with: back)
    var layoutChanges = 0
    container.onLayoutChanged = { layoutChanges += 1 }
    container.mouseUp(with: up)
    XCTAssertEqual(
      container.paneLayout?.leaves(), [right, left],
      "releasing over the right pane's right edge must move the left pane there, before any"
        + " wake; [\(left), \(right)] means the release sent core no move")
    XCTAssertEqual(
      layoutChanges, 1,
      "the release of a move must call onLayoutChanged once, so the window state records it")
    XCTAssertEqual(
      container.activePaneId, right,
      "the drag must leave the active pane \(right); \(left) means its press reached the pane")
  }

  /// W5: a Command press in the left pane's grid, dragged to the right pane's top edge, stacks
  /// the left pane above it, and no mouse event reaches Neovim, whose window stays the right
  /// pane's.
  func testACommandDragMovesThePaneAndReachesNoNeovim() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    guard let (left, right, l, r) = sides(fixture), let rightWin = container.panes[right]?.win
    else { return }
    let start = CGPoint(x: l.midX, y: l.midY)
    let top = CGPoint(x: r.midX, y: r.minY + 2)
    guard
      let down = fixture.mouseEvent(.leftMouseDown, at: start, modifierFlags: .command),
      let begun = fixture.mouseEvent(
        .leftMouseDragged, at: CGPoint(x: start.x, y: start.y + 4 * PaneDragSeam.threshold),
        modifierFlags: .command),
      let over = fixture.mouseEvent(.leftMouseDragged, at: top, modifierFlags: .command),
      let up = fixture.mouseEvent(.leftMouseUp, at: top, modifierFlags: .command)
    else { return }

    container.mouseDown(with: down)
    container.mouseDragged(with: begun)
    container.mouseDragged(with: over)
    container.mouseUp(with: up)
    guard case .split(.horizontal, _, _)? = container.paneLayout,
      container.paneLayout?.leaves() == [left, right]
    else {
      XCTFail(
        "a Command drag to the right pane's top edge must stack the left pane \(left) above it;"
          + " read \(String(describing: container.paneLayout)). Side by side means the press"
          + " armed no drag")
      return
    }
    var moved: Int64 = 0
    fixture.live.waitFor(timeout: quietPeriod) {
      container.onRenderWake()
      moved = handle.active_win()
      return moved != rightWin
    }
    XCTAssertEqual(
      moved, rightWin,
      "Neovim's window must stay the right pane's \(rightWin) through a drag; \(moved) means a"
        + " press of the drag reached Neovim")
  }

  /// W6: a press on the left pane's title strip released short of the threshold is the click
  /// it is with no drag, and makes the left pane active.
  func testATitleStripClickFocusesItsPane() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let (left, right, l, _) = sides(fixture) else { return }
    let start = strip(container, l)
    let short = CGPoint(x: start.x + PaneDragSeam.threshold / 2, y: start.y)
    guard let down = fixture.mouseEvent(.leftMouseDown, at: start),
      let nudge = fixture.mouseEvent(.leftMouseDragged, at: short),
      let up = fixture.mouseEvent(.leftMouseUp, at: short)
    else { return }

    container.mouseDown(with: down)
    container.mouseDragged(with: nudge)
    container.mouseUp(with: up)
    XCTAssertEqual(
      container.activePaneId, left,
      "a click on the left pane's title strip must make it active; \(right) means the held"
        + " press was never delivered")
  }

  /// W7: Escape during a drag hides the fill, and the release after it changes nothing.
  func testEscapeCancelsADrag() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let (left, right, l, r) = sides(fixture) else { return }
    let start = strip(container, l)
    let edge = CGPoint(x: r.maxX - 2, y: r.midY)
    guard let down = fixture.mouseEvent(.leftMouseDown, at: start),
      let over = fixture.mouseEvent(.leftMouseDragged, at: edge),
      let up = fixture.mouseEvent(.leftMouseUp, at: edge),
      let escape = fixture.keyEvent(escapeKey, characters: "\u{1b}")
    else { return }

    container.mouseDown(with: down)
    container.mouseDragged(with: over)
    XCTAssertFalse(
      container.dropOverlay.isHidden, "premise: the drag must fill the right pane's right edge")
    container.keyDown(with: escape)
    XCTAssertTrue(
      container.dropOverlay.isHidden,
      "Escape must hide the drag's fill; shown means the key never reached the drag")
    container.mouseUp(with: up)
    XCTAssertEqual(
      container.paneLayout?.leaves(), [left, right],
      "the release after Escape must change nothing; [\(right), \(left)] means it still moved")
  }

  /// W8: a wheel over the left pane during a drag scrolls nothing, where the same wheel after
  /// the drag scrolls the pane.
  func testAWheelDuringADragReachesNoNeovim() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    guard let (left, _, l, _) = sides(fixture) else { return }
    fixture.markEditor()
    let grid = container.panes[left]?.boundGrid ?? 0
    let filled = fixture.wake { handle.grid_viewport(grid).linecount > 40 }
    XCTAssertTrue(filled, "premise: the marked buffer must fill the left pane's window")
    let start = strip(container, l)
    let middle = CGPoint(x: l.midX, y: l.midY)
    guard filled, let down = fixture.mouseEvent(.leftMouseDown, at: start),
      let over = fixture.mouseEvent(.leftMouseDragged, at: middle),
      let up = fixture.mouseEvent(.leftMouseUp, at: middle),
      let wheel = fixture.wheelEvent(lines: -3, at: middle)
    else { return }
    let top = handle.grid_viewport(grid).topline

    container.mouseDown(with: down)
    container.mouseDragged(with: over)
    container.scrollWheel(with: wheel)
    container.mouseUp(with: up)
    var scrolled = top
    fixture.live.waitFor(timeout: quietPeriod) {
      container.onRenderWake()
      scrolled = handle.grid_viewport(grid).topline
      return scrolled != top
    }
    XCTAssertEqual(
      scrolled, top,
      "a wheel during a drag must scroll nothing; topline \(scrolled) from \(top) means it"
        + " reached Neovim")

    container.scrollWheel(with: wheel)
    let after = fixture.wake { handle.grid_viewport(grid).topline != top }
    XCTAssertTrue(
      after, "premise: the same wheel after the drag must scroll the left pane from \(top)")
  }

  /// W9: no drag starts where core refuses one: from a lone pane, from a zoomed pane, or from
  /// the drawer, each pressed on its title strip and moved past the threshold.
  func testNoDragStartsWhereCoreRefusesIt() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container

    // Presses `rect`'s title strip, moves past the threshold and answers whether a drag held.
    func dragHeld(from rect: CGRect) -> Bool {
      let start = strip(container, rect)
      let past = CGPoint(x: start.x + 4 * PaneDragSeam.threshold, y: start.y + rect.height / 2)
      guard let down = fixture.mouseEvent(.leftMouseDown, at: start),
        let moved = fixture.mouseEvent(.leftMouseDragged, at: past),
        let up = fixture.mouseEvent(.leftMouseUp, at: past)
      else { return false }
      container.mouseDown(with: down)
      container.mouseDragged(with: moved)
      let held = container.paneDrag.isActive
      container.mouseUp(with: up)
      return held
    }

    if let lone = container.paneRects().first?.1 {
      XCTAssertFalse(dragHeld(from: lone), "a lone tree pane must start no drag")
    }
    guard let (_, right, _, _) = sides(fixture) else { return }
    container.toggleZoom()
    if container.zoomedPaneId == right, let zoomed = container.paneRects().first?.1 {
      XCTAssertFalse(dragHeld(from: zoomed), "the zoomed pane \(right) must start no drag")
    } else {
      XCTFail("premise: Zoom Pane must zoom the active pane \(right)")
    }
    container.toggleZoom()
    container.toggleTerminal()
    let opened = fixture.wake {
      container.drawerPaneId.flatMap { container.panes[$0]?.boundGrid } != nil
    }
    let drawer = container.paneRects().first { $0.0 == container.drawerPaneId }?.1
    if opened, let drawer {
      XCTAssertFalse(dragHeld(from: drawer), "the drawer must start no drag")
    } else {
      XCTFail("premise: Toggle Terminal must open the drawer with a grid")
    }
  }
}

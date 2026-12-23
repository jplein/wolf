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
/// A pane drag's tests, W4 to W9 and W15 to W17, press on a pane's title strip or with Command
/// and read the fill over the drop target, `dropOverlay`, the ghost of the dragged pane's title
/// strip, `dragGhost`, and the drag's phase from the view.
///
/// A scrollbar's tests, W10 to W14, build the `ScrollbarGeometry` they press from the rows core
/// publishes and the pane's rects, never through the view's own `scrollbar(of:at:)`, so a bar
/// the view placed wrongly misses their press.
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

  // MARK: - W10 to W14: a scrollbar

  /// The `:lua` line W10 and W11 type: 80 lines of 300 `w`, each wrapping onto several rows of
  /// a half-width pane. It holds no `|`, which would end the command.
  private static let wrappedLine =
    "lua local l={} for i=1,80 do l[i]=string.rep('w',300) end"
    + " vim.api.nvim_buf_set_lines(0,0,-1,false,l)"

  /// The bar of the pane at `rect` over `total` rows, `above` of them above a window `height`
  /// rows tall, built as the view places it: at the pane's rect and its inset grid rect.
  private func projectedBar(
    _ container: PaneContainerView, _ rect: CGRect, total: UInt64, above: UInt64, height: UInt64
  ) -> ScrollbarGeometry? {
    ScrollbarGeometry(
      paneRect: container.rect(from: rect),
      gridRect: container.rect(from: container.gridRect(ofPane: rect)),
      total: total, above: above, height: height)
  }

  /// The bar of the pane at `rect` showing window `win`, from its published rows.
  private func projectedBar(
    _ fixture: TerminalViewFixture, _ rect: CGRect, win: Int64
  ) -> ScrollbarGeometry? {
    let rows = fixture.handle.scroll_rows_for_win(win)
    return projectedBar(
      fixture.container, rect, total: rows.total, above: rows.above, height: rows.height)
  }

  /// The middle of `bar`'s thumb, at `y` when given.
  private func onThumb(_ bar: ScrollbarGeometry, y: Double? = nil) -> CGPoint {
    CGPoint(
      x: bar.thumb.x + ScrollbarGeometry.thickness / 2, y: y ?? bar.thumb.y + bar.thumb.h / 2)
  }

  /// Two panes side by side, as `sides` gives them, over `wrappedLine`'s buffer: the left
  /// pane's window, its rect, its rows' bar, and the right pane, still active. Waits until the
  /// left window's rows count more than its 80 lines, none above, at its grid's height.
  private func wrappedSides(
    _ fixture: TerminalViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> (leftWin: Int64, l: CGRect, bar: ScrollbarGeometry, right: PaneId, rightWin: Int64)? {
    let container = fixture.container
    let handle = fixture.handle
    guard let (left, right, l, _) = sides(fixture, file: file, line: line),
      let leftWin = container.panes[left]?.win, let leftGrid = container.panes[left]?.boundGrid,
      let rightWin = container.panes[right]?.win
    else { return nil }
    fixture.typeEx(Self.wrappedLine)
    var rows = handle.scroll_rows_for_win(leftWin)
    let wrapped = fixture.wake {
      rows = handle.scroll_rows_for_win(leftWin)
      return rows.total > 80 && rows.above == 0
        && rows.height == UInt64(handle.grid_size(leftGrid).rows)
    }
    XCTAssertTrue(
      wrapped,
      "premise: 80 lines of 300 w must count more than 80 rows in the left window \(leftWin),"
        + " none above, at its grid's \(handle.grid_size(leftGrid).rows) rows: read total"
        + " \(rows.total), above \(rows.above), height \(rows.height)", file: file, line: line)
    guard wrapped,
      let bar = projectedBar(
        container, l, total: rows.total, above: rows.above, height: rows.height)
    else {
      if wrapped {
        XCTFail("premise: the left pane's rows must draw a bar", file: file, line: line)
      }
      return nil
    }
    let divider = container.editorDividers().first?.lineRect.x ?? .infinity
    let far = abs(Double(onThumb(bar).x) - divider) > Double(PaneContainerView.dividerHitTolerance)
    XCTAssertTrue(
      far,
      "premise: the thumb's middle \(onThumb(bar).x) must lie farther than the divider's"
        + " \(PaneContainerView.dividerHitTolerance) pt band from its line at \(divider), or a"
        + " press there grabs the divider", file: file, line: line)
    return far ? (leftWin, l, bar, right, rightWin) : nil
  }

  /// Every wake through `quietPeriod` at which Neovim's window is not `win` or the view's
  /// active pane is not `pane`, described; empty when both held throughout.
  private func strayFocus(_ fixture: TerminalViewFixture, win: Int64, pane: PaneId) -> [String] {
    let container = fixture.container
    var stray: [String] = []
    fixture.live.waitFor(timeout: quietPeriod) {
      container.onRenderWake()
      let neovim = fixture.handle.active_win()
      if neovim != win || container.activePaneId != pane {
        stray.append("Neovim \(neovim), view \(String(describing: container.activePaneId))")
      }
      return false
    }
    return stray
  }

  /// W10: a press on the left pane's thumb holds it, reaching no pane, and a drag scrolls the
  /// left window to the row under the pointer before the release, the thumb staying under the
  /// pointer where it was grabbed, with Neovim's window and the active pane left on the right.
  func testAThumbDragScrollsItsWindowToTheRowUnderThePointer() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    guard let (leftWin, l, bar, right, rightWin) = wrappedSides(fixture) else { return }
    let press = onThumb(bar)
    let grab = Double(press.y) - bar.thumb.y
    let travel = bar.track.h - bar.thumb.h
    let to = CGPoint(x: press.x, y: press.y + travel / 2)
    guard let want = bar.row(thumbTop: Double(to.y) - grab) else {
      XCTFail("premise: the left bar's thumb must move along its track: \(bar)")
      return
    }
    guard let down = fixture.mouseEvent(.leftMouseDown, at: press),
      let dragged = fixture.mouseEvent(.leftMouseDragged, at: to),
      let up = fixture.mouseEvent(.leftMouseUp, at: to)
    else { return }

    container.mouseDown(with: down)
    XCTAssertNil(
      container.mouseDragGrid,
      "a press on the thumb must reach no pane; grid \(String(describing: container.mouseDragGrid))"
        + " means it went to Neovim as a click")
    XCTAssertNotNil(container.scrollbarDrag, "a press on the thumb must hold it")

    container.mouseDragged(with: dragged)
    var rows = handle.scroll_rows_for_win(leftWin)
    let followed = fixture.wake {
      rows = handle.scroll_rows_for_win(leftWin)
      return rows.above == want
    }
    XCTAssertTrue(
      followed,
      "before the release, a drag of the thumb's top to \(Double(to.y) - grab) must scroll the"
        + " left window to row \(want); it has \(rows.above) rows above of \(rows.total). 0"
        + " means no request reached core during the drag")
    if followed,
      let moved = projectedBar(
        container, l, total: rows.total, above: rows.above, height: rows.height)
    {
      let halfRow = travel / Double(bar.total - bar.height) / 2
      XCTAssertEqual(
        moved.thumb.y, Double(to.y) - grab, accuracy: halfRow + 1e-9,
        "the thumb drawn for row \(want) must lie under the pointer where it was grabbed, its top"
          + " within half a row's \(halfRow) pt of \(Double(to.y) - grab); it is at"
          + " \(moved.thumb.y)")
    }

    container.mouseUp(with: up)
    XCTAssertNil(container.scrollbarDrag, "the release must let go of the thumb")
    XCTAssertEqual(
      strayFocus(fixture, win: rightWin, pane: right), [],
      "a thumb drag must leave Neovim's window \(rightWin) and the active pane \(right) as they"
        + " were at every wake; another means its press or drag reached the left pane")
  }

  /// W11: a press on the track below the thumb pages one window height under "Jump to the next
  /// page" and jumps the thumb's middle to the press under "Jump to the spot that's clicked",
  /// the setting read at each press, with Neovim's window left on the right pane.
  func testATrackPressPagesOrJumpsAsTheSettingReadsAtThePress() {
    let defaults = UserDefaults.standard
    let saved = defaults.volatileDomain(forName: UserDefaults.argumentDomain)
    defer { defaults.setVolatileDomain(saved, forName: UserDefaults.argumentDomain) }
    func jumpsToSpot(_ on: Bool) {
      var domain = saved
      domain[ScrollbarGeometry.jumpsToSpotKey] = on
      defaults.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
    }

    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    guard let (leftWin, l, bar, right, rightWin) = wrappedSides(fixture) else { return }
    let y = bar.track.y + 0.75 * bar.track.h
    let below = y >= bar.thumb.y + bar.thumb.h && bar.height < bar.total - bar.height
    XCTAssertTrue(
      below,
      "premise: \(y) must lie below the thumb \(bar.thumb), and a window of \(bar.height) rows"
        + " be shorter than the \(bar.total - bar.height) a page down can reach")
    guard below, let down = fixture.mouseEvent(.leftMouseDown, at: onThumb(bar, y: y)),
      let up = fixture.mouseEvent(.leftMouseUp, at: onThumb(bar, y: y))
    else { return }

    jumpsToSpot(false)
    container.mouseDown(with: down)
    container.mouseUp(with: up)
    var rows = handle.scroll_rows_for_win(leftWin)
    let paged = fixture.wake {
      rows = handle.scroll_rows_for_win(leftWin)
      return rows.above == bar.height
    }
    XCTAssertTrue(
      paged,
      "under Jump to the next page, a press below the thumb must page the left window down one"
        + " height to row \(bar.height); it has \(rows.above) rows above. A row near"
        + " \(bar.row(thumbTop: y - bar.thumb.h / 2) ?? 0) means it jumped to the spot")
    guard paged,
      let bar2 = projectedBar(
        container, l, total: rows.total, above: rows.above, height: rows.height),
      let jump = bar2.row(thumbTop: y - bar2.thumb.h / 2)
    else { return }
    let distinct =
      y >= bar2.thumb.y + bar2.thumb.h && jump != rows.above && jump != rows.above + rows.height
    XCTAssertTrue(
      distinct,
      "premise: after the page, \(y) must lie below the thumb \(bar2.thumb), and the jump's row"
        + " \(jump) differ from row \(rows.above) and a second page's \(rows.above + rows.height)")
    guard distinct else { return }

    jumpsToSpot(true)
    container.mouseDown(with: down)
    container.mouseUp(with: up)
    let jumped = fixture.wake {
      rows = handle.scroll_rows_for_win(leftWin)
      return rows.above == jump
    }
    XCTAssertTrue(
      jumped,
      "under Jump to the spot that's clicked, the same press must put the thumb's middle under"
        + " it, at row \(jump); the left window has \(rows.above) rows above."
        + " \(bar2.above + bar2.height) means it paged, as the setting read before the press")
    XCTAssertEqual(
      strayFocus(fixture, win: rightWin, pane: right), [],
      "a track press must leave Neovim's window \(rightWin) and the active pane \(right) as they"
        + " were at every wake")
  }

  /// W12: a thumb drag in the drawer's terminal pane moves its scrollback to the row under the
  /// pointer, and no press or drag on the bar's strip reaches the session.
  func testAThumbDragInATerminalPaneMovesItsScrollbackAndReachesNoSession() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    container.toggleTerminal()
    var session: UInt64 = 0
    let opened = fixture.wake {
      guard let drawer = container.drawerPaneId, container.panes[drawer]?.boundGrid != nil,
        let shown = container.terminalByPane[drawer]
      else { return false }
      session = shown
      return true
    }
    XCTAssertTrue(opened, "premise: Toggle Terminal must open the drawer on a session")
    guard opened else { return }

    fixture.runLine("i=1; while [ $i -le 300 ]; do echo L$i; i=$((i+1)); done", in: session)
    var frame = handle.terminal_frame(session)
    let filled = fixture.wake {
      frame = handle.terminal_frame(session)
      return fixture.text(of: session).contains("L300")
        && frame.scrollbar_total() > frame.scrollbar_len()
        && frame.scrollbar_offset() == frame.scrollbar_total() - frame.scrollbar_len()
    }
    XCTAssertTrue(
      filled,
      "premise: 300 echoed lines must show L300 at the bottom of a scrollback longer than the"
        + " screen: offset \(frame.scrollbar_offset()), len \(frame.scrollbar_len()), total"
        + " \(frame.scrollbar_total())")
    guard filled,
      let drawerRect = container.paneRects().first(where: { $0.0 == container.drawerPaneId })?.1,
      let bar = projectedBar(
        container, drawerRect, total: frame.scrollbar_total(), above: frame.scrollbar_offset(),
        height: frame.scrollbar_len())
    else { return }

    let grid = container.gridRect(ofPane: drawerRect)
    let middle = CGPoint(x: grid.midX, y: grid.midY)
    let onStrip = CGPoint(x: bar.strip.x + bar.strip.w / 2, y: bar.track.y + bar.track.h / 2)
    guard let rightDown = fixture.mouseEvent(.rightMouseDown, at: middle),
      let rightUp = fixture.mouseEvent(.rightMouseUp, at: middle),
      let stripDown = fixture.mouseEvent(.rightMouseDown, at: onStrip),
      let stripUp = fixture.mouseEvent(.rightMouseUp, at: onStrip)
    else { return }
    container.rightMouseDown(with: rightDown)
    let control = container.terminalDrag != nil
    container.rightMouseUp(with: rightUp)
    XCTAssertTrue(
      control && container.terminalDrag == nil,
      "premise: a right press on the drawer's grid must start a terminal drag and its release"
        + " end it, or no drag the strip starts can show")
    container.rightMouseDown(with: stripDown)
    XCTAssertNil(
      container.terminalDrag,
      "a right press on the scrollbar's strip must reach no session; a terminal drag means it"
        + " was sent to the program")
    container.rightMouseUp(with: stripUp)

    let press = onThumb(bar)
    let travel = bar.track.h - bar.thumb.h
    let to = CGPoint(x: press.x, y: press.y - travel / 2)
    guard let want = bar.row(thumbTop: bar.thumb.y - travel / 2),
      let down = fixture.mouseEvent(.leftMouseDown, at: press),
      let dragged = fixture.mouseEvent(.leftMouseDragged, at: to),
      let up = fixture.mouseEvent(.leftMouseUp, at: to)
    else { return }
    container.mouseDown(with: down)
    XCTAssertNil(
      container.terminalDrag,
      "a press on the thumb must reach no session; a terminal drag means it was sent there")
    container.mouseDragged(with: dragged)
    var offset = handle.terminal_frame(session).scrollbar_offset()
    let followed = fixture.wake {
      offset = handle.terminal_frame(session).scrollbar_offset()
      return offset == want
    }
    XCTAssertTrue(
      followed,
      "a drag of the thumb up by half its travel must move the scrollback to offset \(want);"
        + " it is at \(offset), the bottom \(bar.above) meaning no request reached the session")
    container.mouseUp(with: up)
    let selected = handle.terminal_selection_text(session).toString()
    XCTAssertEqual(
      selected, "",
      "a thumb drag must select no text; a selection means its press and drag reached the"
        + " session as a left drag")
  }

  /// W13: with an overlay scroller, the pointer over a pane's strip shows the bar for as long as
  /// it stays, leaving starts the fade, which ends at 0, and the pointer's leaving the view ends
  /// a hover.
  func testThePointerOverAStripShowsAnOverlayBarUntilItLeaves() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    fixture.markEditor()
    let win = container.activeWin
    var shown: (rect: CGRect, bar: ScrollbarGeometry)?
    let marked = fixture.wake {
      guard handle.scroll_rows_for_win(win).total == 80,
        let rect = container.paneRects().first?.1, let bar = projectedBar(fixture, rect, win: win)
      else { return false }
      shown = (rect, bar)
      return true
    }
    XCTAssertTrue(marked, "premise: the 80 marked lines must give window \(win) a bar")
    guard marked, let (rect, bar) = shown else { return }
    let onStrip = CGPoint(x: bar.strip.x + bar.strip.w / 2, y: bar.track.y + bar.track.h / 2)
    guard let enter = fixture.mouseEvent(.mouseMoved, at: onStrip),
      let leave = fixture.mouseEvent(.mouseMoved, at: CGPoint(x: rect.midX, y: rect.midY)),
      let back = fixture.mouseEvent(.mouseMoved, at: onStrip)
    else { return }

    container.scrollerStyle = .overlay
    container.lastScrollbarActivity = .distantPast
    XCTAssertEqual(
      container.currentScrollbarAlpha(), 0,
      "premise: an overlay bar long after any activity must be hidden, or no show can be seen")
    container.mouseMoved(with: enter)
    XCTAssertEqual(
      container.currentScrollbarAlpha(), 1,
      "the pointer over the strip must show the overlay bar; 0 means only a scroll shows it")
    XCTAssertTrue(container.scrollbarHovered, "the pointer over the strip must hover the bar")
    XCTAssertNil(
      container.scrollbarFadeTimer, "premise: no fade must run while the pointer is over the strip")
    fixture.live.waitFor(timeout: ScrollbarFade.delay + ScrollbarFade.duration + 0.2) { false }
    XCTAssertEqual(
      container.currentScrollbarAlpha(), 1,
      "the bar must stay shown while the pointer rests on the strip past the fade's delay and"
        + " duration; less means it fades under the pointer")

    container.mouseMoved(with: leave)
    XCTAssertEqual(
      container.currentScrollbarAlpha(), 1,
      "the bar must stay shown just after the pointer leaves the strip, its fade starting then;"
        + " 0 means leaving hid it at once")
    XCTAssertNotNil(
      container.scrollbarFadeTimer, "leaving the strip must start the fade's repaints")
    var alpha = container.currentScrollbarAlpha()
    let faded = fixture.live.waitFor(timeout: ScrollbarFade.delay + ScrollbarFade.duration + 1) {
      alpha = container.currentScrollbarAlpha()
      return alpha == 0
    }
    XCTAssertTrue(faded, "the bar must fade out once the pointer has left; its alpha is \(alpha)")

    container.mouseMoved(with: back)
    XCTAssertTrue(
      container.scrollbarHovered, "premise: the pointer back on the strip must hover the bar")
    container.mouseExited(with: back)
    XCTAssertFalse(
      container.scrollbarHovered,
      "the pointer leaving the view must end the hover, or the bar stays shown until it returns")
  }

  /// W14: a crash-restart's reset lets go of a held thumb and stops its drag's frames.
  func testACrashRestartDropsAHeldThumb() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    fixture.markEditor()
    let win = container.activeWin
    var shown: ScrollbarGeometry?
    let marked = fixture.wake {
      guard handle.scroll_rows_for_win(win).total == 80, let rect = container.paneRects().first?.1
      else { return false }
      shown = projectedBar(fixture, rect, win: win)
      return shown != nil
    }
    XCTAssertTrue(marked, "premise: the 80 marked lines must give window \(win) a bar")
    guard marked, let bar = shown, let down = fixture.mouseEvent(.leftMouseDown, at: onThumb(bar)),
      let up = fixture.mouseEvent(.leftMouseUp, at: onThumb(bar))
    else { return }

    container.mouseDown(with: down)
    let held = container.scrollbarDrag != nil && container.scrollbarFrameTimer != nil
    XCTAssertTrue(held, "premise: a press on the thumb must hold it and run its drag's frames")
    guard held else { return }
    container.resetAfterRestart()
    XCTAssertTrue(
      container.scrollbarDrag == nil && container.scrollbarFrameTimer == nil,
      "a crash-restart's reset must let go of the held thumb and stop its frames: held"
        + " \(container.scrollbarDrag != nil), frames \(container.scrollbarFrameTimer != nil). A"
        + " held thumb would scroll a window the fresh Neovim numbers anew")
    container.mouseUp(with: up)
  }

  // MARK: - W15 to W17: a pane drag's ghost

  /// The largest sRGB distance a ghost's pixel may lie from the strip's pixel it copies.
  private let ghostColorTolerance: CGFloat = 0.02
  /// The most a ghost's pixel's alpha may stray from `PaneDragSeam.ghostOpacity`.
  private let ghostAlphaTolerance: CGFloat = 0.01

  /// Whether the drag's ghost shows in `container`.
  private func ghostShows(_ container: PaneContainerView) -> Bool {
    !container.dragGhost.isHidden && container.dragGhost.superview === container
  }

  /// Whether `lower` is `container`'s subview directly below its subview `upper`.
  private func directlyBelow(
    _ lower: NSView, _ upper: NSView, in container: PaneContainerView
  ) -> Bool {
    guard let i = container.subviews.firstIndex(where: { $0 === lower }),
      let j = container.subviews.firstIndex(where: { $0 === upper })
    else { return false }
    return i + 1 == j
  }

  /// `container`'s subviews by type, bottom first.
  private func stack(_ container: PaneContainerView) -> [String] {
    container.subviews.map { String(describing: type(of: $0)) }
  }

  /// Checks that the ghost's own capture copies strip `s` as `reference`, the container's
  /// capture before the press, shows it: over the strip's left half, clear of the divider and
  /// the scrollbar, the ghost's rows from its top match the strip's from `skip` below the strip's
  /// top, each at `PaneDragSeam.ghostOpacity`. It prints the largest deviations it read.
  ///
  /// Rests on a capture of a view carrying the view's own `alphaValue` in its pixels, and on its
  /// content not depending on where the view's frame lies, both measured in a scratch window.
  private func assertGhostCopies(
    _ s: CGRect, skip: CGFloat, of reference: RenderedView, in container: PaneContainerView,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    let ghost = container.dragGhost
    let width = (s.width / 2).rounded(.down)
    let rows = min(ghost.bounds.height, s.height - skip).rounded(.down)
    let want = reference.colors(
      in: CGRect(x: s.minX, y: s.minY + skip, width: width, height: rows), of: container)
    let got = OffscreenRenderer.capture(ghost).colors(
      in: CGRect(x: 0, y: 0, width: width, height: rows), of: ghost)
    guard let first = want.first, want.contains(where: { colorDistance($0, first) > 0.25 })
    else {
      XCTFail(
        "premise: the strip's \(width) by \(rows) pt left half from \(skip) pt below its top must"
          + " hold ink, or a blank ghost would match it", file: file, line: line)
      return
    }
    guard got.count == want.count else {
      XCTFail(
        "premise: the ghost's \(width) by \(rows) pt must capture as many pixels as the strip's:"
          + " \(got.count) of \(want.count)", file: file, line: line)
      return
    }
    let opacity = CGFloat(PaneDragSeam.ghostOpacity)
    let distance = zip(got, want).map { colorDistance($0, $1) }.max() ?? 0
    let alpha = got.map { abs($0.alphaComponent - opacity) }.max() ?? 0
    print(
      "ghost pixel check over \(got.count) pixels: largest distance \(distance), largest alpha"
        + " deviation \(alpha)")
    XCTAssertLessThan(
      distance, ghostColorTolerance,
      "the ghost's \(width) by \(rows) pt from its top must copy the strip's left half from"
        + " \(skip) pt below its top; a pixel lies \(distance) in sRGB from the strip's, past"
        + " \(ghostColorTolerance)", file: file, line: line)
    XCTAssertLessThan(
      alpha, ghostAlphaTolerance,
      "every ghost pixel's alpha must be PaneDragSeam.ghostOpacity \(opacity); one strays"
        + " \(alpha), past \(ghostAlphaTolerance). Near 0.5 means an opaque or a clear pixel",
      file: file, line: line)
  }

  /// W15: a press on the left pane's title strip, a quarter of the way into it, shows no ghost
  /// short of the threshold. Past it, a translucent copy of the strip keeps the grabbed point
  /// under the pointer, directly below `overlayFloor`, and takes no click. Over a target it lies
  /// directly above the fill, clipped to the view; outside the window it hides; the drop hides it.
  func testAStripDragsGhostFollowsThePointerUntilTheDrop() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let ghost = container.dragGhost
    guard let (left, right, l, r) = sides(fixture) else { return }
    let s = container.statusbarRect(ofPane: l)
    let threshold = PaneDragSeam.threshold
    let start = CGPoint(x: s.minX + s.width / 4, y: s.minY + s.height / 4)
    let begun = CGPoint(x: start.x + 4 * threshold, y: start.y)
    let over = CGPoint(x: r.maxX - 2, y: r.midY)
    let outside = CGPoint(x: container.bounds.maxX + 8, y: r.midY)
    guard let down = fixture.mouseEvent(.leftMouseDown, at: start),
      let nudge = fixture.mouseEvent(
        .leftMouseDragged, at: CGPoint(x: start.x + threshold / 2, y: start.y)),
      let past = fixture.mouseEvent(.leftMouseDragged, at: begun),
      let onTarget = fixture.mouseEvent(.leftMouseDragged, at: over),
      let away = fixture.mouseEvent(.leftMouseDragged, at: outside),
      let back = fixture.mouseEvent(.leftMouseDragged, at: over),
      let up = fixture.mouseEvent(.leftMouseUp, at: over)
    else { return }
    // The strip moved by the pointer's motion from `start` to `point`, unclipped.
    func carried(to point: CGPoint) -> CGRect {
      s.offsetBy(dx: point.x - start.x, dy: point.y - start.y)
    }
    let reference = fixture.renderer.render()

    container.mouseDown(with: down)
    container.mouseDragged(with: nudge)
    guard case .held = container.paneDrag.phase else {
      XCTFail("premise: the nudged press on the strip must be held: \(container.paneDrag.phase)")
      return
    }
    XCTAssertTrue(
      ghost.isHidden,
      "a press moved short of the threshold must show no ghost; read frame \(ghost.frame), in the"
        + " container \(ghost.superview === container)")

    container.mouseDragged(with: past)
    let whole = carried(to: begun)
    XCTAssertTrue(
      ghostShows(container) && near(ghost.frame, whole),
      "past the threshold the ghost must show the strip moved with the pointer, \(whole); read"
        + " hidden \(ghost.isHidden), in the container \(ghost.superview === container), frame"
        + " \(ghost.frame)")
    XCTAssertEqual(
      ghost.alphaValue, CGFloat(PaneDragSeam.ghostOpacity), accuracy: 1e-6,
      "the ghost must be at PaneDragSeam.ghostOpacity")
    XCTAssertTrue(
      directlyBelow(ghost, container.overlayFloor, in: container),
      "the ghost must be the subview directly below overlayFloor, above every pane's view; read"
        + " \(stack(container)), bottom first")
    let middle = container.convert(
      CGPoint(x: ghost.frame.midX, y: ghost.frame.midY), to: container.superview)
    let hit = container.hitTest(middle)
    XCTAssertFalse(
      hit === ghost,
      "a click over the ghost must reach what lies under it, not the ghost; read"
        + " \(String(describing: hit))")
    assertGhostCopies(s, skip: 0, of: reference, in: container)

    container.mouseDragged(with: onTarget)
    let clipped = carried(to: over).intersection(container.bounds)
    XCTAssertTrue(
      ghostShows(container) && near(ghost.frame, clipped),
      "over the right pane's right edge the ghost must show the part of \(carried(to: over))"
        + " inside the view, \(clipped); read hidden \(ghost.isHidden), frame \(ghost.frame)."
        + " \(whole) means it stayed where the drag began")
    XCTAssertFalse(
      container.dropOverlay.isHidden, "premise: the drag must fill the right pane's right edge")
    XCTAssertTrue(
      directlyBelow(container.dropOverlay, ghost, in: container)
        && directlyBelow(ghost, container.overlayFloor, in: container),
      "the fill must be directly below the ghost, and the ghost directly below overlayFloor;"
        + " read \(stack(container)), bottom first")

    container.mouseDragged(with: away)
    let part = carried(to: outside).intersection(container.bounds)
    XCTAssertFalse(
      part.isEmpty,
      "premise: the view must hold part of the strip moved to \(outside), or the clip alone hides"
        + " the ghost")
    XCTAssertTrue(
      ghost.isHidden,
      "the pointer at \(outside), outside the window, must hide the ghost, of which the view"
        + " holds \(part); read frame \(ghost.frame)")

    container.mouseDragged(with: back)
    XCTAssertTrue(
      ghostShows(container), "premise: the pointer back over the right edge must show the ghost")
    container.mouseUp(with: up)
    XCTAssertEqual(
      container.paneLayout?.leaves(), [right, left],
      "premise: the release over the right pane's right edge must move the left pane there")
    XCTAssertTrue(
      ghost.isHidden, "the drop must hide the ghost; read frame \(ghost.frame) still shown")
  }

  /// W16: a Command press in the right pane, below its strip, dragged past the threshold shows
  /// the strip's copy with the press's offset from its left edge and its vertical middle on the
  /// pointer. Above the view's top it shows the part inside, the strip's rows from that depth,
  /// and a release over no target hides it.
  func testACommandDragsGhostCentresTheStripOnThePointerUntilACancel() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let ghost = container.dragGhost
    guard let (left, right, l, r) = sides(fixture) else { return }
    let s = container.statusbarRect(ofPane: r)
    guard s.minX == s.minX.rounded() else {
      XCTFail(
        "premise: the right strip must start on a whole point, \(s.minX), or its pixels and the"
          + " ghost's fall in different columns")
      return
    }
    let threshold = PaneDragSeam.threshold
    let clip: CGFloat = 6
    let start = CGPoint(x: r.minX + r.width / 4, y: r.midY)
    let p1 = CGPoint(x: start.x - 4 * threshold, y: start.y)
    let p2 = CGPoint(x: l.midX, y: s.minY + s.height / 2 - clip)
    let middle = CGPoint(x: l.midX, y: l.midY)
    guard let down = fixture.mouseEvent(.leftMouseDown, at: start, modifierFlags: .command),
      let first = fixture.mouseEvent(.leftMouseDragged, at: p1, modifierFlags: .command),
      let second = fixture.mouseEvent(.leftMouseDragged, at: p2, modifierFlags: .command),
      let none = fixture.mouseEvent(.leftMouseDragged, at: middle, modifierFlags: .command),
      let up = fixture.mouseEvent(.leftMouseUp, at: middle, modifierFlags: .command)
    else { return }
    // The strip with the press's offset from its left edge and its middle on `point`, unclipped.
    func centred(on point: CGPoint) -> CGRect {
      CGRect(
        x: point.x - (start.x - s.minX), y: point.y - s.height / 2, width: s.width,
        height: s.height)
    }
    let reference = fixture.renderer.render()

    container.mouseDown(with: down)
    container.mouseDragged(with: first)
    let whole = centred(on: p1)
    XCTAssertTrue(
      ghostShows(container) && near(ghost.frame, whole),
      "a Command drag's ghost must lie \(start.x - s.minX) pt left of the pointer at \(p1) and"
        + " centred on its y, \(whole); read hidden \(ghost.isHidden), frame \(ghost.frame)")

    container.mouseDragged(with: second)
    let clipped = centred(on: p2).intersection(container.bounds)
    XCTAssertTrue(
      abs(clipped.height - (s.height - clip)) < 0.01,
      "premise: the strip centred on \(p2) must reach \(clip) pt above the view, leaving"
        + " \(clipped)")
    XCTAssertTrue(
      ghostShows(container) && near(ghost.frame, clipped),
      "the ghost reaching \(clip) pt above the view must show the part inside it, \(clipped);"
        + " read hidden \(ghost.isHidden), frame \(ghost.frame)")
    assertGhostCopies(s, skip: clip, of: reference, in: container)

    container.mouseDragged(with: none)
    XCTAssertTrue(
      container.dropOverlay.isHidden, "premise: the left pane's middle must be no drop target")
    container.mouseUp(with: up)
    XCTAssertTrue(
      ghost.isHidden,
      "a release over no target must hide the ghost; read frame \(ghost.frame) still shown")
    XCTAssertEqual(
      container.paneLayout?.leaves(), [left, right],
      "premise: a release over no target must move nothing")
  }

  /// W17: Escape during a strip drag hides its ghost, and so does a crash-restart's reset during
  /// another.
  func testEscapeAndACrashRestartRemoveTheGhost() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let ghost = container.dragGhost
    guard let (_, _, l, _) = sides(fixture) else { return }
    let start = strip(container, l)
    let past = CGPoint(x: start.x + 4 * PaneDragSeam.threshold, y: start.y)
    guard let down = fixture.mouseEvent(.leftMouseDown, at: start),
      let moved = fixture.mouseEvent(.leftMouseDragged, at: past),
      let up = fixture.mouseEvent(.leftMouseUp, at: past),
      let escape = fixture.keyEvent(escapeKey, characters: "\u{1b}"),
      let downAgain = fixture.mouseEvent(.leftMouseDown, at: start),
      let movedAgain = fixture.mouseEvent(.leftMouseDragged, at: past),
      let upAgain = fixture.mouseEvent(.leftMouseUp, at: past)
    else { return }

    container.mouseDown(with: down)
    container.mouseDragged(with: moved)
    XCTAssertTrue(ghostShows(container), "premise: a strip drag must show the ghost")
    container.keyDown(with: escape)
    XCTAssertTrue(
      ghost.isHidden, "Escape must hide the drag's ghost; read frame \(ghost.frame) still shown")
    container.mouseUp(with: up)

    container.mouseDown(with: downAgain)
    container.mouseDragged(with: movedAgain)
    XCTAssertTrue(ghostShows(container), "premise: a second strip drag must show the ghost")
    container.resetAfterRestart()
    XCTAssertTrue(
      ghost.isHidden,
      "a crash-restart's reset must hide the drag's ghost; read frame \(ghost.frame) still shown")
    container.mouseUp(with: upAgain)
  }
}

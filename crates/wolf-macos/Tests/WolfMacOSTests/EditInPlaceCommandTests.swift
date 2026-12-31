// Edit in Place, Edit and Edit in Another Pane through PaneContainerView, over a live core and
// Neovim.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// Edit in Place's dispatch reaches `PaneContainerView.editInPlace()` through
/// `WolfWindowController.editInPlace()`, so each test calls the container's method over a real
/// core and Neovim, as Edit's calls `editSource()`: Edit in Place over a plain Markdown pane and
/// over a preview brings the pane's page where it stands, Edit over a pane in place brings its grid
/// with no refusal (`specs/pane-model.md#the-edit-in-place-command`), and Edit in Another Pane from
/// a lone pane in place puts a plain grid on the left and the page on the right
/// (`specs/pane-model.md#edit-in-place`).
///
/// A shown page is one hosted web view, loaded and covering the pane's grid, as
/// `EditInPlacePageTests`' IP3 reads it. A failure prefixed `premise:` is a setup step that did not
/// happen.
///
/// | ID | Test |
/// | --- | --- |
/// | MC1 | `testEditInPlaceOverAPlainMarkdownPaneShowsItsPage` |
/// | MC2 | `testEditInPlaceOverAPreviewShowsItsSourcesPageInThePane` |
/// | MC3 | `testEditOverAPaneInPlaceShowsItsGridWithNoRefusal` |
/// | MC4 | `testEditInAnotherPaneFromAPaneInPlaceLeavesAPlainGridLeftAndThePageRight` |
@MainActor
final class EditInPlaceCommandTests: XCTestCase {

  /// The web views the container hosts.
  private func hostedWebViews(_ container: PaneContainerView) -> [WKWebView] {
    container.subviews.compactMap { $0 as? WKWebView }
  }

  /// Whether the active pane's grid is covered, as `draw` decides it, for the page of `win`.
  private func gridOccluded(_ container: PaneContainerView, win: Int64) -> Bool {
    guard let id = container.activePaneId, let grid = container.panes[id]?.boundGrid,
      let rect = container.paneRects().first(where: { $0.0 == id })?.1
    else { return false }
    return container.isGridOccluded(paneRect: rect, grid: grid, win: win)
  }

  /// Core's toast lines, each its chunks' text, as `RefusalToastTests` reads them.
  private func toastLines(_ handle: WolfCoreHandle) -> [String] {
    let lines = handle.toast().lines()
    return (0..<lines.len()).map { index in
      let chunks = lines[index].chunks()
      return (0..<chunks.len()).map { chunks[$0].text().toString() }.joined()
    }
  }

  /// Makes the container `window`'s first responder; `false`, with the test failed, when it
  /// does not take it.
  private func focus(_ container: PaneContainerView, in window: NSWindow) -> Bool {
    guard window.makeFirstResponder(container), window.firstResponder === container else {
      XCTFail(
        "premise: the container must accept first responder; it is"
          + " \(String(describing: window.firstResponder))")
      return false
    }
    return true
  }

  /// MC1. Over the lone pane, plain on `probe.md`, Edit in Place brings the pane's page, the
  /// pane staying active and the container first responder.
  func testEditInPlaceOverAPlainMarkdownPaneShowsItsPage() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    var cwd = ""
    guard
      fixture.wake(until: {
        cwd = handle.cwd().toString()
        return !cwd.isEmpty
      })
    else {
      XCTFail("premise: Neovim never reported its working directory")
      return
    }
    let probePath = (cwd as NSString).appendingPathComponent("probe.md")
    do {
      try PreviewViewFixture.probeSource.write(toFile: probePath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(probePath): \(error)")
      return
    }
    guard fixture.edit(probePath),
      fixture.wake(until: { handle.is_markdown_active() && container.activeWin != 0 })
    else {
      XCTFail("premise: the pane must show \(probePath), a Markdown buffer")
      return
    }
    let window = fixture.renderer.window
    guard focus(container, in: window) else { return }
    let (paneId, win) = (container.activePaneId, container.activeWin)
    XCTAssertTrue(
      hostedWebViews(container).isEmpty && !container.activePaneEditsInPlace,
      "premise: the plain pane hosts no web view and the layout reads it plain")

    container.editInPlace()

    var (webs, loaded, occluded) = (0, false, false)
    let shown = fixture.wake(until: {
      let hosted = hostedWebViews(container)
      webs = hosted.count
      loaded = container.previewLoadedWins.contains(win)
      occluded = gridOccluded(container, win: win)
      return webs == 1 && hosted.first === container.previewWebViews[win] && loaded && occluded
    })
    XCTAssertTrue(
      shown,
      "Edit in Place over the plain pane on probe.md must show its page: one hosted web view,"
        + " loaded, covering the grid; it hosts \(webs) web view(s), the page loaded \(loaded),"
        + " the grid covered \(occluded)")
    XCTAssertEqual(
      container.activePaneId, paneId,
      "the pane must stay active; left is the active pane, right the one before")
    XCTAssertTrue(
      window.firstResponder === container,
      "the container must stay first responder; it is"
        + " \(String(describing: window.firstResponder))")
  }

  /// MC2. Over the lone pane previewing `probe.md`, Edit in Place brings the source's page in
  /// that pane, which stays active and is read as edit in place, the container first responder.
  func testEditInPlaceOverAPreviewShowsItsSourcesPageInThePane() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.previewWin
    let window = fixture.window
    guard focus(container, in: window) else { return }
    let paneId = container.activePaneId
    XCTAssertTrue(
      container.activePaneIsPreview && !container.activePaneEditsInPlace,
      "premise: the active pane is a preview, which the layout reads as no pane in place")

    container.editInPlace()

    var (kind, loaded, previewing) = (container.pageKinds[win], false, true)
    let shown = fixture.base.wake(until: {
      kind = container.pageKinds[win]
      loaded = container.previewLoadedWins.contains(win)
      previewing = container.activePaneIsPreview
      return kind == .editInPlace && loaded && !previewing
    })
    XCTAssertTrue(
      shown,
      "Edit in Place over the preview must show its source's page in place in window \(win):"
        + " its page's kind \(String(describing: kind)), loaded \(loaded), the pane a preview"
        + " \(previewing)")
    XCTAssertEqual(
      container.activePaneId, paneId,
      "the pane must stay active; left is the active pane, right the one before")
    XCTAssertTrue(
      window.firstResponder === container,
      "the container must stay first responder; it is"
        + " \(String(describing: window.firstResponder))")
    XCTAssertTrue(
      container.activePaneEditsInPlace,
      "the layout the container applied must read the pane in place; false means the menu's"
        + " gates read it as a plain pane")
  }

  /// MC3. Over a pane in place on `probe.md`, Edit brings the pane's grid, with no hosted web
  /// view and the grid uncovered, and shows no refusal.
  func testEditOverAPaneInPlaceShowsItsGridWithNoRefusal() {
    guard let fixture = EditInPlaceViewFixture.loaded(source: PreviewViewFixture.probeSource)
    else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    let before = toastLines(handle)

    container.editSource()

    var (webs, occluded) = (0, true)
    let plain = fixture.base.wake(until: {
      webs = hostedWebViews(container).count
      occluded = gridOccluded(container, win: win)
      return webs == 0 && !occluded
    })
    XCTAssertTrue(
      plain,
      "Edit over the pane in place must show its grid: no hosted web view and the grid not"
        + " covered; it hosts \(webs) web view(s), the grid covered \(occluded)")
    let marker = "edit in place command marker"
    handle.echo_error(marker)
    var lines: [String] = []
    XCTAssertTrue(
      fixture.base.wake(until: {
        lines = toastLines(handle)
        return lines.contains(marker)
      }),
      "premise: the marker echoed after Edit must show in the toast; it reads \(lines)")
    let refused = lines.filter { !before.contains($0) && $0.contains(RefusalSeam.sourceNotEdited) }
    XCTAssertEqual(
      refused, [],
      "Edit over a pane in place must show no refusal; the toast's new lines holding"
        + " \(RefusalSeam.sourceNotEdited.debugDescription) are left")
  }

  /// Whether the grid of `pane` is covered, as `draw` decides it, for the page of its window.
  private func gridOccluded(_ container: PaneContainerView, pane: PaneId) -> Bool {
    guard let binding = container.panes[pane], let grid = binding.boundGrid,
      let rect = container.paneRects().first(where: { $0.0 == pane })?.1
    else { return false }
    return container.isGridOccluded(paneRect: rect, grid: grid, win: binding.win)
  }

  /// MC4. Over the lone pane in place on `probe.md`, Edit in Another Pane leaves two panes: on the
  /// left the active one, hosting no page and showing its grid, and on the right one showing the
  /// page, its grid covered.
  func testEditInAnotherPaneFromAPaneInPlaceLeavesAPlainGridLeftAndThePageRight() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    var cwd = ""
    guard
      fixture.wake(until: {
        cwd = handle.cwd().toString()
        return !cwd.isEmpty
      })
    else {
      XCTFail("premise: Neovim never reported its working directory")
      return
    }
    let probePath = (cwd as NSString).appendingPathComponent("probe.md")
    do {
      try PreviewViewFixture.probeSource.write(toFile: probePath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(probePath): \(error)")
      return
    }
    guard fixture.edit(probePath),
      fixture.wake(until: { handle.is_markdown_active() && container.activeWin != 0 })
    else {
      XCTFail("premise: the pane must show \(probePath), a Markdown buffer")
      return
    }
    let win = container.activeWin
    container.editInPlace()
    guard
      fixture.wake(until: {
        container.previewLoadedWins.contains(win) && gridOccluded(container, win: win)
          && container.activePaneEditsInPlace
      })
    else {
      XCTFail("premise: Edit in Place over the plain pane on probe.md must show its page")
      return
    }

    container.editInOtherPane()

    var seen = "no two panes"
    let split = fixture.wake(until: {
      let rects = container.paneRects().sorted { $0.1.minX < $1.1.minX }
      guard rects.count == 2, let left = container.panes[rects[0].0],
        let right = container.panes[rects[1].0]
      else { return false }
      let leftActive = container.activePaneId == rects[0].0
      let leftHosts = container.previewWebViews[left.win] != nil
      let leftKind = container.pageKinds[left.win]
      let leftCovered = gridOccluded(container, pane: rects[0].0)
      let rightKind = container.pageKinds[right.win]
      let rightLoaded = container.previewLoadedWins.contains(right.win)
      let rightCovered = gridOccluded(container, pane: rects[1].0)
      seen =
        "left (window \(left.win)): active \(leftActive), hosts a web view \(leftHosts), page"
        + " kind \(String(describing: leftKind)), grid covered \(leftCovered); right (window"
        + " \(right.win)): page kind \(String(describing: rightKind)), loaded \(rightLoaded),"
        + " grid covered \(rightCovered)"
      return leftActive && !leftHosts && leftKind == nil && !leftCovered
        && rightKind == .editInPlace && rightLoaded && rightCovered
    })
    XCTAssertTrue(
      split,
      "Edit in Another Pane from the pane in place must leave two panes, the left active with no"
        + " page over its grid and the right showing the edit-in-place page, loaded over its"
        + " grid; read \(seen)")
    XCTAssertFalse(
      container.activePaneEditsInPlace,
      "the active left pane must read plain in the applied layout, so the menu's gates offer"
        + " Edit in Place there; true means the layout holds it in place")
  }
}

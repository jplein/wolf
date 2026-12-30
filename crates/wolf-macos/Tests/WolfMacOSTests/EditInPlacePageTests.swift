// The page of an edit pane that edits in place, hosted in a real web view over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The page of an edit pane that edits in place (`specs/pane-model.md#edit-in-place`): each test
/// makes the lone pane such a pane on a Markdown file through `EditInPlaceViewFixture`, and
/// drives the container over a real core and Neovim. The page is hosted as a preview's is, so a
/// test reads it through the same `previewWebViews`, `previewLoadedWins` and `previewWorld` a
/// preview's tests read. Its tests
/// also assert the rules of `specs/markdown-stylesheet.md#colours`,
/// `specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll`,
/// `specs/preview-trust.md#4-following-a-clicked-link` and
/// `specs/edit-in-place-page.md#page-rules`.
///
/// A loaded page is `container.previewLoadedWins.contains(win)`. AppKit routes no event
/// offscreen, so a click's focus message, a wheel and a clicked link are the container's methods
/// that AppKit and the page's handlers call, called directly.
///
/// | ID | Test |
/// | --- | --- |
/// | IP1 | `testThePageHoldsItsBuffersRenderedTextAndAnEdit` |
/// | IP2 | `testThePageRootCarriesTheColoursAndTheWidthRule` |
/// | IP3 | `testThePaneLeavesThePageForTheGridAndReturns` |
/// | IP4 | `testTheContainmentProofCoversThePage` |
/// | IP5 | `testAScrollOverThePageReachesNoNeovimInput` |
/// | IP6 | `testTheGatesReadThePaneAsAnEditPane` |
/// | IP7 | `testAClickOrAWakeGivesTheKeyboardBackToTheContainer` |
/// | IP8 | `testAClickedLocalLinkOpensTheFileInThePaneInPlace` |
/// | IP9 | `testMovingTheCursorFarDownScrollsThePageToIt` |
/// | IP10 | `testTheSyntheticScrollbarIsHiddenBesideThePage` |
/// | IP11 | `testThePanesPaintKeyCarriesWhetherItHostsAPage` |
@MainActor
final class EditInPlacePageTests: XCTestCase {

  /// The script that answers the page's root `style` attribute.
  private let rootStyle = "return document.documentElement.getAttribute('style') ?? '';"

  /// How long a wheel that must change nothing is given to change something anyway.
  private let settle: TimeInterval = 1.5

  // MARK: - Helpers

  /// An `EditInPlaceViewFixture` over `source` whose page has loaded; `nil`, with the test
  /// failed, when either does not happen. The caller shuts the fixture down.
  private func loadedFixture(
    source: String = PreviewViewFixture.probeSource, file: StaticString = #filePath,
    line: UInt = #line
  ) -> EditInPlaceViewFixture? {
    guard let fixture = EditInPlaceViewFixture(source: source, file: file, line: line) else {
      return nil
    }
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// The active pane, its bound grid and its rect; `nil` before it binds.
  private func activePane(_ container: PaneContainerView) -> (
    id: PaneId, grid: UInt64, rect: CGRect
  )? {
    guard let id = container.activePaneId, let grid = container.panes[id]?.boundGrid,
      let rect = container.paneRects().first(where: { $0.0 == id })?.1
    else { return nil }
    return (id, grid, rect)
  }

  /// Whether the active pane's grid is covered, as `draw` decides it.
  private func gridOccluded(_ fixture: EditInPlaceViewFixture) -> Bool {
    guard let pane = activePane(fixture.container) else { return false }
    return fixture.container.isGridOccluded(
      paneRect: pane.rect, grid: pane.grid, win: fixture.win)
  }

  /// The web views the container hosts.
  private func hostedWebViews(_ container: PaneContainerView) -> [WKWebView] {
    container.subviews.compactMap { $0 as? WKWebView }
  }

  /// The `;`-separated declarations of `style` that are not empty.
  private func declarations(_ style: String) -> [String] {
    style.split(separator: ";").map(String.init).filter { !$0.isEmpty }
  }

  /// A line-unit wheel event of three lines down at `windowPoint`, in window coordinates; `nil`,
  /// with the test failed, when AppKit cannot make one there.
  ///
  /// Premise, measured under the worker's Seatbelt with no screen: an `NSEvent` made from a
  /// `CGEvent` scroll reads its `locationInWindow` as the CG location with `y` negated, offset by
  /// what a location of `(0, 0)` reads. So it reads that offset first, and fails as a premise
  /// when the rebuilt event does not land on `windowPoint`.
  private func wheelEvent(
    at windowPoint: CGPoint, file: StaticString = #filePath, line: UInt = #line
  ) -> NSEvent? {
    func cgWheel(at location: CGPoint) -> CGEvent? {
      let event = CGEvent(
        scrollWheelEvent2Source: nil, units: .line, wheelCount: 1, wheel1: -3, wheel2: 0,
        wheel3: 0)
      event?.location = location
      return event
    }
    guard let origin = cgWheel(at: .zero).flatMap(NSEvent.init(cgEvent:))?.locationInWindow,
      let event = cgWheel(
        at: CGPoint(x: windowPoint.x - origin.x, y: origin.y - windowPoint.y)
      ).flatMap(NSEvent.init(cgEvent:))
    else {
      XCTFail("premise: could not synthesize a scroll-wheel event", file: file, line: line)
      return nil
    }
    let at = event.locationInWindow
    guard abs(at.x - windowPoint.x) < 0.001, abs(at.y - windowPoint.y) < 0.001 else {
      XCTFail(
        "premise: the wheel event must land at \(windowPoint) in the window, but it reads"
          + " \(at), from an origin reading \(origin)", file: file, line: line)
      return nil
    }
    return event
  }

  /// IP5's source: a heading and 200 lines, so Neovim's window shows a part of the buffer and
  /// the synthetic scrollbar has a thumb to draw.
  private let longLines =
    "# Probe\n\n" + (1...200).map { "Line \($0) of a long document." }.joined(separator: "\n")
    + "\n"

  // MARK: - IP1

  /// IP1. The pane hosts its page in a web view that loads, the page holds the buffer's rendered
  /// text outside the slot that shows the active range as raw source, and an edit made through
  /// Neovim reaches the page.
  func testThePageHoldsItsBuffersRenderedTextAndAnEdit() {
    guard let fixture = EditInPlaceViewFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    var hosted: [WKWebView] = []
    let shown = fixture.base.wake(until: {
      hosted = hostedWebViews(container)
      return hosted.contains { $0 === container.previewWebViews[win] }
    })
    XCTAssertTrue(
      shown,
      "the in-place pane's window \(win) must host its page in a web view among the container's"
        + " subviews; the container hosts \(hosted.count) web view(s), and previewWebViews holds"
        + " the windows \(container.previewWebViews.keys.sorted()). None means no page is hosted"
        + " for an edit-in-place window")
    guard shown else { return }
    let loaded = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return container.previewLoadedWins.contains(win)
    }
    XCTAssertTrue(
      loaded,
      "the page of window \(win) must finish loading within \(PreviewViewFixture.pageTimeout) s,"
        + " at \(String(describing: fixture.web?.url)); a page that never loads leaves the grid"
        + " painted under a blank web view")
    guard loaded else { return }

    let heading = fixture.evaluateInPage("return document.querySelector('h1')?.textContent ?? '';")
    XCTAssertEqual(
      heading, "Probe",
      "the page's h1 must be the rendered heading of probe.md's `# Probe`; left is the h1's"
        + " text, empty for a page with no h1")
    let body = fixture.evaluateInPage(EditInPlaceViewFixture.renderedText) ?? ""
    XCTAssertTrue(
      body.contains("A short document to preview.") && !body.contains("# Probe"),
      "outside its slot, the page's body must hold probe.md's paragraph and not its raw `# Probe`"
        + " source line; with every .wolf-slot removed it reads \(body.debugDescription)")

    let typed = "Typed through Neovim"
    fixture.base.typeEx("call setline(3, '\(typed)')")
    let after = fixture.answer(EditInPlaceViewFixture.renderedText) { $0.contains(typed) }
    XCTAssertTrue(
      after.contains(typed),
      "after Neovim set line 3 to \(typed.debugDescription), the page must show it rendered;"
        + " outside its slot it reads \(after.debugDescription). The paragraph unchanged means"
        + " the page never took a body pushed after its first")
  }

  // MARK: - IP2

  /// IP2. The page's root carries Neovim's colours and the column cap, as a preview's does, and
  /// drops the cap when its buffer turns full width.
  func testThePageRootCarriesTheColoursAndTheWidthRule() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    var colours: [String] = []
    guard
      fixture.base.wake(until: {
        colours = self.declarations(handle.preview_colour_properties().toString())
        return !colours.isEmpty
      })
    else {
      XCTFail("premise: Neovim must report the colours preview_colour_properties() writes")
      return
    }

    let missing: (String) -> [String] = { style in
      let declared = Set(self.declarations(style))
      return colours.filter { !declared.contains($0) }
    }
    let capped: (String) -> Bool = { style in
      let declared = self.declarations(style)
      return declared.contains { $0.hasPrefix("max-width:") }
        && declared.contains("margin-left:auto")
    }
    let style = fixture.answer(rootStyle) { style in
      colours = self.declarations(handle.preview_colour_properties().toString())
      return !colours.isEmpty && missing(style).isEmpty && capped(style)
    }
    XCTAssertTrue(
      missing(style).isEmpty,
      "the page's root style must carry every declaration of preview_colour_properties(); it"
        + " lacks \(missing(style)) in \(style.debugDescription). All of them missing means the"
        + " container sends the page no colours")
    XCTAssertTrue(
      capped(style),
      "the page's root style must cap its content, a max-width: with margin-left:auto, for a"
        + " buffer never toggled to full width; it reads \(style.debugDescription)")

    handle.toggle_full_width()
    let full = fixture.answer(rootStyle) { style in
      !self.declarations(style).contains { $0.hasPrefix("max-width:") }
    }
    XCTAssertFalse(
      declarations(full).contains { $0.hasPrefix("max-width:") },
      "after Use full width for content the page's root style must hold no max-width:; it reads"
        + " \(full.debugDescription). A cap that stays means the page does not follow its"
        + " buffer's full-width flag")
  }

  // MARK: - IP3

  /// IP3. The pane leaves its page for its grid when it turns plain and when it shows a file that
  /// is not Markdown, and returns to the page each time, keeping the focus throughout.
  func testThePaneLeavesThePageForTheGridAndReturns() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let window = fixture.window
    let win = fixture.win
    guard window.makeFirstResponder(container), window.firstResponder === container else {
      XCTFail(
        "premise: the container must accept first responder; it is"
          + " \(String(describing: window.firstResponder))")
      return
    }
    let paneId = container.activePaneId
    let notesPath = (fixture.probePath as NSString).deletingLastPathComponent + "/notes.txt"
    do {
      try "plain notes\n".write(toFile: notesPath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(notesPath): \(error)")
      return
    }

    let steps: [(what: String, act: () -> Bool, page: Bool)] = [
      (
        "Edit to plain",
        {
          container.editSource()
          return true
        }, false
      ),
      (
        "Edit in Place back in place",
        {
          container.editInPlace()
          return true
        }, true
      ),
      (":edit of notes.txt", { fixture.base.edit(notesPath) }, false),
      (":edit of probe.md", { fixture.base.edit(fixture.probePath) }, true),
    ]
    for step in steps {
      guard step.act() else { return }
      var webs = 0
      var loaded = false
      var occluded = false
      let reached = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
        container.onRenderWake()
        let hosted = hostedWebViews(container)
        webs = hosted.count
        loaded = container.previewLoadedWins.contains(win)
        occluded = gridOccluded(fixture)
        if step.page {
          let current = container.previewWebViews[win]
          return webs == 1 && hosted.first === current && loaded && occluded
        }
        return webs == 0 && !occluded
      }
      let want =
        step.page
        ? "show its page again: one hosted web view, loaded, covering the grid"
        : "show its grid: no hosted web view and the grid not covered"
      XCTAssertTrue(
        reached,
        "after \(step.what) the pane must \(want); it hosts \(webs) web view(s), the page"
          + " loaded \(loaded), the grid covered \(occluded)")
      XCTAssertEqual(
        container.activePaneId, paneId,
        "after \(step.what) the pane must stay active; left is the active pane, right the one"
          + " before")
      XCTAssertTrue(
        window.firstResponder === container,
        "after \(step.what) the container must stay first responder; it is"
          + " \(String(describing: window.firstResponder))")
      guard reached else { return }
    }
  }

  // MARK: - IP4

  /// IP4. A loaded page proves its pane's grid covered, by the web view's frame holding the grid
  /// rect the pane paints.
  func testTheContainmentProofCoversThePage() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let pane = activePane(container) else {
      XCTFail("premise: the active pane must be bound to a grid")
      return
    }
    XCTAssertTrue(
      container.isGridOccluded(paneRect: pane.rect, grid: pane.grid, win: fixture.win),
      "the loaded page of window \(fixture.win) must prove its pane's grid covered, so draw skips"
        + " it; the occluder reads \(String(describing: container.previewOccluder(forWin: fixture.win)))"
    )
    let grid = container.geometry(
      for: container.gridRect(ofPane: pane.rect), fullWidth: container.fullWidth(forGrid: pane.grid)
    ).gridRect
    guard let frame = container.previewOccluder(forWin: fixture.win)?.frame else {
      XCTFail("window \(fixture.win) must have an occluder once its page loaded; it has none")
      return
    }
    XCTAssertTrue(
      frame.x <= grid.x && frame.y <= grid.y && frame.x + frame.w >= grid.x + grid.w
        && frame.y + frame.h >= grid.y + grid.h,
      "the page's web view frame \(frame) must contain the grid rect \(grid) the pane paints")
  }

  // MARK: - IP5

  /// IP5. A wheel over the page reaches no Neovim input: the window's top line and cursor stay
  /// where they were. The same wheel over the pane once plain scrolls Neovim, which shows the
  /// event reaches it whenever the container forwards it.
  func testAScrollOverThePageReachesNoNeovimInput() {
    guard let fixture = loadedFixture(source: longLines) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let pane = activePane(container), let web = fixture.web else {
      XCTFail("premise: the active pane must be bound to a grid and host its page")
      return
    }
    var line0: UInt32 = 0
    guard
      fixture.base.wake(until: {
        line0 = fixture.cursorLine() ?? 0
        return line0 > 0
      })
    else {
      XCTFail("premise: window \(win)'s in_place() row must carry a reported cursor")
      return
    }
    let top0 = handle.grid_viewport(pane.grid).topline
    let centre = CGPoint(x: web.frame.midX, y: web.frame.midY)
    guard let event = wheelEvent(at: container.convert(centre, to: nil)) else { return }

    container.scrollWheel(with: event)
    var moves: [String] = []
    _ = fixture.base.live.waitFor(timeout: settle) {
      container.onRenderWake()
      let top = handle.grid_viewport(pane.grid).topline
      let line = fixture.cursorLine()
      if top != top0 || line != line0 {
        moves.append("top line \(top), cursor line \(String(describing: line))")
      }
      return false
    }
    XCTAssertTrue(
      moves.isEmpty,
      "a wheel over the page must reach no Neovim input, so the top line \(top0) and the cursor"
        + " line \(line0) stay through a \(settle) s settle; the wakes read \(moves)")

    container.editSource()
    guard fixture.base.wake(until: { container.previewWebViews[win] == nil }) else {
      XCTFail("premise: the pane Edit made plain must leave its page")
      return
    }
    container.scrollWheel(with: event)
    var top = top0
    XCTAssertTrue(
      fixture.base.wake(until: {
        top = handle.grid_viewport(pane.grid).topline
        return top != top0
      }),
      "premise: the same wheel over the pane once plain must scroll Neovim, but the top line"
        + " stayed \(top); the event never reaches Neovim, so the assertion above proves"
        + " nothing")
  }

  // MARK: - IP6

  /// IP6. The gates that read a pane's kind read the page's pane as an edit pane that edits in
  /// place: Preview and Edit are offered, Edit in Place and Edit in Another Pane are not, it
  /// previews nothing, and its statusbar names its file. `PaneModeSeamTests`' MK1 holds the rule
  /// that turns these inputs into the offers.
  ///
  /// A bare `AppDelegate` has no key controller and `WolfWindowController` cannot be built
  /// offscreen, so the test reads the inputs `validateMenuItem` and the statusbar read.
  func testTheGatesReadThePaneAsAnEditPane() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    guard let pane = activePane(container) else {
      XCTFail("premise: the active pane must be bound to a grid")
      return
    }
    XCTAssertTrue(
      handle.is_markdown_active(),
      "is_markdown_active() must be true over the page's pane, so Preview and Preview in Another"
        + " Pane are offered; false means core reads the pane as no Markdown edit pane")
    XCTAssertTrue(
      container.activePaneEditsInPlace,
      "activePaneEditsInPlace must be true over the page's pane, so Edit is offered and Edit in"
        + " Place is not; false means the layout the container applied reads the pane plain")
    XCTAssertFalse(
      handle.is_preview_active(),
      "is_preview_active() must be false over the page's pane, so Edit in Another Pane is not"
        + " offered; true means core reads the pane as a preview")
    XCTAssertFalse(
      container.activePaneIsPreview,
      "activePaneIsPreview must be false over the page's pane, so a file opened from the sidebar"
        + " edits rather than previews")
    XCTAssertNil(
      container.activePreviewSourcePath,
      "activePreviewSourcePath must be nil over the page's pane, which previews no source")
    XCTAssertNil(
      container.previewNamesByGrid[pane.grid],
      "previewNamesByGrid must hold no name for the page's grid \(pane.grid), or its statusbar"
        + " reads a preview's")
    XCTAssertEqual(
      handle.pane_status_for_grid(pane.grid).filename().toString(), "probe.md",
      "the page's pane's statusbar must name its file, as an edit pane's does; left is the"
        + " filename core gives grid \(pane.grid)")
  }

  // MARK: - IP7

  /// IP7. When the page's web view is first responder, as an explicit call can make it though no
  /// click does, the click's focus message gives the keyboard back to the container at once, and
  /// so does any render wake.
  func testAClickOrAWakeGivesTheKeyboardBackToTheContainer() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let window = fixture.window
    guard let web = fixture.web else {
      XCTFail("premise: the loaded page must have a web view")
      return
    }
    let legs: [(what: String, act: () -> Void)] = [
      ("the click's focus message", { container.focusPreviewPane(win: fixture.win) }),
      ("a render wake", { container.onRenderWake() }),
    ]
    for leg in legs {
      guard window.makeFirstResponder(web), window.firstResponder === web else {
        XCTFail(
          "premise: makeFirstResponder(_:) must make the page's web view first responder; it is"
            + " \(String(describing: window.firstResponder))")
        return
      }
      leg.act()
      XCTAssertTrue(
        window.firstResponder === container,
        "after \(leg.what) the container must be first responder, so typed keys reach Neovim;"
          + " it is \(String(describing: window.firstResponder)). The web view means the page"
          + " kept the keyboard")
    }
  }

  // MARK: - IP8

  /// IP8. A clicked link to a local Markdown file opens it in the pane, which stays an edit pane
  /// that edits in place, and previews nothing.
  func testAClickedLocalLinkOpensTheFileInThePaneInPlace() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    let otherPath = (fixture.probePath as NSString).deletingLastPathComponent + "/other.md"
    do {
      try "# Other\n".write(toFile: otherPath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(otherPath): \(error)")
      return
    }

    container.previewFile(win: win, path: otherPath, fragment: nil)
    var current = ""
    let opened = fixture.base.wake(until: {
      current = handle.current_file().toString()
      return current == otherPath
    })
    XCTAssertTrue(
      opened,
      "the clicked other.md must open in the pane; current_file() reads"
        + " \(current.debugDescription). Empty means the pane became a preview, whose scratch is"
        + " unnamed; probe.md means nothing opened")
    var previews: [Int64] = []
    for preview in handle.previews() {
      previews.append(preview.win())
    }
    XCTAssertTrue(
      previews.isEmpty, "the click must preview nothing; previews() holds windows \(previews)")
    XCTAssertFalse(
      container.activePaneIsPreview, "the pane must stay an edit pane after the click")
    var rows: [String] = []
    let inPlace = fixture.base.wake(until: {
      rows = []
      for row in handle.in_place() {
        rows.append("window \(row.win()) on \(row.source_path().toString())")
      }
      return rows.contains("window \(win) on \(otherPath)")
    })
    XCTAssertTrue(
      inPlace,
      "the pane must still edit in place on other.md, so window \(win) carries its page; in_place()"
        + " holds \(rows)")
  }

  // MARK: - IP9

  /// IP9. Moving the cursor far down the document scrolls the page down to it.
  func testMovingTheCursorFarDownScrollsThePageToIt() {
    let source =
      "# Probe\n\n" + (1...200).map { "Paragraph \($0) of a long document.\n\n" }.joined()
    guard let fixture = loadedFixture(source: source) else { return }
    defer { fixture.shutdown() }
    let scrollY = "return String(window.scrollY);"
    guard let before = fixture.evaluateInPage(scrollY).flatMap(Double.init) else {
      XCTFail("premise: the page must answer its scrollY before the move")
      return
    }

    fixture.base.typeEx("call cursor(150, 1)")
    guard fixture.waitForCursorLine(150) else { return }
    let after = fixture.answer(scrollY) { (Double($0) ?? before) > before }
    XCTAssertGreaterThan(
      Double(after) ?? before, before,
      "after `:call cursor(150, 1)` the page must scroll down to the cursor's unit; its scrollY"
        + " was \(before) before the move and reads \(after.debugDescription) at the last of the"
        + " wakes. The same value means the page never followed the cursor")
  }

  // MARK: - IP10

  /// IP10. The container draws no synthetic scrollbar over a pane that hosts a page, though
  /// Neovim's window shows a part of the buffer.
  ///
  /// The capture is taken with the page's web view hidden, so it holds what the container itself
  /// drew. A thumb pixel is one in the thumb's rect that stands apart from the pane's background,
  /// read in the gutter right of the bar; the scrollbars are drawn always under `.legacy`.
  func testTheSyntheticScrollbarIsHiddenBesideThePage() {
    guard let fixture = loadedFixture(source: longLines) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    let style = container.scrollerStyle
    container.scrollerStyle = .legacy
    defer { container.scrollerStyle = style }
    container.onRenderWake()
    guard let pane = activePane(container), let web = fixture.web else {
      XCTFail("premise: the active pane must be bound to a grid and host its page")
      return
    }
    var rows = fixture.handle.scroll_rows_for_win(win)
    let counted = fixture.base.wake(until: {
      rows = fixture.handle.scroll_rows_for_win(win)
      return rows.height > 0 && rows.total > rows.height
    })
    guard counted,
      let bar = ScrollbarGeometry(
        paneRect: container.rect(from: pane.rect),
        gridRect: container.rect(from: container.gridRect(ofPane: pane.rect)),
        total: rows.total, above: rows.above, height: rows.height)
    else {
      XCTFail(
        "premise: Neovim's window must show a part of the buffer, so a scrollbar has a thumb; its"
          + " scroll rows read \(rows.total) in all, \(rows.above) above and \(rows.height) high")
      return
    }
    web.isHidden = true
    let thumb = NSRect(x: bar.thumb.x, y: bar.thumb.y, width: bar.thumb.w, height: bar.thumb.h)
    let gutter = NSPoint(x: pane.rect.maxX - 1, y: thumb.midY)
    let thumbPixels: (RenderedView) -> Int = { capture in
      let background = capture.color(at: gutter, in: container)
      return capture.colors(in: thumb, of: container).filter {
        colorDistance($0, background) > 0.1
      }.count
    }

    let kind = container.pageKinds[win]
    container.pageKinds[win] = nil
    let unhosted = thumbPixels(OffscreenRenderer.capture(container))
    container.pageKinds[win] = kind
    guard Double(unhosted) >= thumb.width * thumb.height / 2 else {
      XCTFail(
        "premise: with window \(win) recorded as hosting no page, the capture must draw the thumb"
          + " in \(thumb); \(unhosted) of its pixels stand apart from the gutter's colour, so a"
          + " capture with none proves nothing")
      return
    }
    let hosted = thumbPixels(OffscreenRenderer.capture(container))
    XCTAssertEqual(
      hosted, 0,
      "the container must draw no synthetic scrollbar over the pane hosting window \(win)'s page;"
        + " left is the thumb pixels in \(thumb), \(unhosted) with the page unrecorded")
  }

  // MARK: - IP11

  /// IP11. The pane's paint key says whether its window hosts a page, so hosting one or leaving
  /// it repaints the pane whole.
  func testThePanesPaintKeyCarriesWhetherItHostsAPage() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    container.onRenderWake()
    guard let pane = container.activePaneId else {
      XCTFail("premise: the container must have an active pane")
      return
    }
    XCTAssertEqual(
      container.paintedView?.panes[pane]?.key.hostsPage, true,
      "the paint key of the pane hosting window \(win)'s page must read hostsPage true; nil means"
        + " no wake sampled the pane")

    container.editSource()
    guard fixture.base.wake(until: { container.previewWebViews[win] == nil }) else {
      XCTFail("premise: the pane Edit made plain must leave its page")
      return
    }
    container.onRenderWake()
    XCTAssertEqual(
      container.paintedView?.panes[pane]?.key.hostsPage, false,
      "the paint key of the pane turned plain must read hostsPage false; nil means no wake"
        + " sampled the pane")
  }
}

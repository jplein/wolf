// The completion popup of an edit pane that edits in place, opened under its cell in the page.

import AppKit
import WebKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// Where the completion popup anchored to a cell of an edit-in-place pane's grid opens: under the
/// box the page draws that cell in (`specs/edit-in-place-page.md#the-cell`), as the page scrolls
/// and as a presented frame moves it, under a cell on the view's top row while its cell lies
/// above the view, and, in a plain pane, above the command line at the editor's left edge.
///
/// Each test builds an `EditInPlaceViewFixture` over `source`, waits for its page, sets
/// `completeopt=menuone,noinsert`, moves to `anchorLine` and waits for the page to present its
/// unit, then types `A`, a space and Ctrl+N, and runs render wakes until the popup is shown at
/// the place wanted, then samples it through a settle. The place wanted is read from the page's
/// own cursor, `.wolf-slot .wolf-cursor`: the popup's text column, its left edge plus
/// `leadingTextInset`, at the cursor's left edge, and its top edge at the cursor's bottom edge,
/// each in the container's coordinates through the web view's frame and within `tolerance`.
///
/// A scroll by script fires no scroll report offscreen, where no animation frame runs, so a test
/// that scrolls posts the report into `PreviewScrollSeam.stateHandlerName` itself.
///
/// Reading a failure: a popup above the command line at the editor's left edge was placed by no
/// answer of the page; one off by the web view's origin placed the page's box as if in the
/// container's coordinates; one at the place it held before a scroll or a present was placed by
/// an answer read before it.
///
/// ## Premises about the components
///
/// - P1b: with `completeopt=menuone,noinsert`, Ctrl+N after a space opens the menu anchored to
///   the cursor's own cell, and a typed letter filters it with its anchor unmoved. Each test
///   checks it as a `premise:` against `pum()`'s anchor and the presented cursor.
///
/// | ID | Test |
/// | --- | --- |
/// | CA1–CA4 | `testThePopupOpensUnderTheCursorsCellInThePage` |
/// | CA5 | `testAPlainPanesPopupOpensAboveTheCommandLine` |
@MainActor
final class EditInPlaceCompletionTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The source line the menu is opened on, the first of a paragraph of eight lines.
  private static let anchorLine: UInt32 = 83

  /// The rows of the unit the anchor line opens, `83-91`, as the source writes them.
  private static let anchorRows = [
    "Anchor line", "line two", "line three", "line four", "line five", "line six",
    "line seven", "line eight", "",
  ]

  /// A heading, forty one-line paragraphs, the paragraph of `anchorRows` on `anchorLine`, then
  /// forty more one-line paragraphs, each paragraph followed by a blank line.
  private static let source: String = {
    let filler = { (n: Int) in "Filler paragraph \(n).\n\n" }
    return "# Completion heading\n\n" + (1...40).map(filler).joined()
      + anchorRows.dropLast().joined(separator: "\n") + "\n\n" + (41...80).map(filler).joined()
  }()

  /// How far the popup may stray from the place wanted, in points.
  private static let tolerance: CGFloat = 1

  // MARK: - Reading the page and the popup

  /// The page's cursor, its cell and its viewport, in the viewport's CSS pixels, which are the
  /// web view's points at the font scale of 1 these tests keep.
  private struct PageCursor: Decodable, CustomStringConvertible {
    /// The drawn cursor's left edge, top edge and height.
    let left: Double
    let top: Double
    let height: Double
    /// `metrics()`'s cell.
    let cellWidth: Double
    let cellHeight: Double
    /// The slot's bottom edge.
    let slotBottom: Double
    /// `innerHeight`.
    let viewport: Double

    var description: String {
      "{cursor left \(left), top \(top), height \(height); cell \(cellWidth) x \(cellHeight);"
        + " slot bottom \(slotBottom); viewport \(viewport)}"
    }

    /// Whether the cursor's box lies wholly inside the viewport.
    var inView: Bool { top >= 0 && top + height <= viewport }
  }

  /// The script that answers the page's `PageCursor` as JSON, or `''` without a cursor, a slot or
  /// a cell.
  private static let cursorScript = """
    const logic = window.__wolfInPlace;
    const box = document.querySelector('.wolf-slot .wolf-cursor');
    const slot = document.querySelector('.wolf-slot');
    const m = logic ? logic.metrics() : null;
    if (!box || !slot || !m) { return ''; }
    const r = box.getBoundingClientRect();
    return JSON.stringify({
      left: r.left, top: r.top, height: r.height, cellWidth: m.width, cellHeight: m.height,
      slotBottom: slot.getBoundingClientRect().bottom, viewport: innerHeight,
    });
    """

  /// The page's cursor now, or why there is none.
  private func pageCursor(_ fixture: Fixture) -> Result<PageCursor, PageScriptError> {
    guard let web = fixture.web else {
      return .failure(PageScriptError(description: "window \(fixture.win) hosts no web view"))
    }
    switch runInPage(Self.cursorScript, in: web) {
    case .success(let raw):
      guard let cursor = try? JSONDecoder().decode(PageCursor.self, from: Data(raw.utf8)) else {
        return .failure(PageScriptError(description: "no cursor, slot or cell: \(raw)"))
      }
      return .success(cursor)
    case .failure(let error):
      return .failure(error)
    }
  }

  /// The container's completion popup.
  private func popup(_ fixture: Fixture) -> CompletionPopupView? {
    fixture.container.subviews.lazy.compactMap { $0 as? CompletionPopupView }.first
  }

  /// One sample of the popup against the place wanted.
  private struct Sample: CustomStringConvertible {
    let shown: Bool
    let frame: CGRect
    let want: CGPoint?
    let cursor: String

    /// Whether the popup is shown with its text column's top-left at `want`, within `tolerance`.
    func at(inset: CGFloat, tolerance: CGFloat) -> Bool {
      guard shown, let want else { return false }
      return abs(frame.minX + inset - want.x) <= tolerance && abs(frame.minY - want.y) <= tolerance
    }

    var description: String {
      "{shown \(shown), frame \(frame), wanted text column's top-left"
        + " \(want.map { "\($0)" } ?? "none"), page \(cursor)}"
    }
  }

  /// Samples the popup and the place `want` answers for the page's cursor now.
  private func sample(_ fixture: Fixture, want: (PageCursor, CGRect) -> CGPoint) -> Sample {
    let view = popup(fixture)
    let cursor = pageCursor(fixture)
    var point: CGPoint?
    var text = ""
    switch cursor {
    case .success(let c):
      point = fixture.web.map { want(c, $0.frame) }
      text = "\(c)"
    case .failure(let error):
      text = "(\(error))"
    }
    return Sample(
      shown: view.map { !$0.isHidden } ?? false, frame: view?.frame ?? .zero, want: point,
      cursor: text)
  }

  /// Runs render wakes until the popup is shown with its text column's top-left at the place
  /// `want` answers, then samples it at every wake of a settle; answers why it never got there or
  /// left it, or `nil` when it held.
  private func notHeld(_ fixture: Fixture, at want: (PageCursor, CGRect) -> CGPoint) -> String? {
    guard let inset = popup(fixture)?.leadingTextInset else { return "no popup in the container" }
    var last = sample(fixture, want: want)
    let reached = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      last = sample(fixture, want: want)
      return last.at(inset: inset, tolerance: Self.tolerance)
    }
    guard reached else {
      return "never there within \(PreviewViewFixture.pageTimeout) s; the last sample is \(last)"
    }
    var strays: [String] = []
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      fixture.container.onRenderWake()
      let now = sample(fixture, want: want)
      if !now.at(inset: inset, tolerance: Self.tolerance) {
        strays.append("\(now)")
      }
      return false
    }
    return strays.isEmpty ? nil : "it left it through a \(Fixture.settle) s settle: \(strays)"
  }

  /// The place wanted for a cell in view: the page cursor's bottom-left, moved `cells` of the
  /// page's cells left, in the container's coordinates.
  private func underCursor(cellsLeft cells: Double = 0) -> (PageCursor, CGRect) -> CGPoint {
    { c, web in
      CGPoint(
        x: web.minX + CGFloat(c.left - cells * c.cellWidth), y: web.minY + CGFloat(c.top + c.height)
      )
    }
  }

  // MARK: - Keys and Neovim's menu

  /// Types `A`, a space and Ctrl+N, opening the menu on an empty base after the space.
  private func openMenu(_ fixture: Fixture) {
    fixture.type("A ")
    fixture.handle.send_key(
      FfiKeyEvent(
        kind: KeyKind.char.rawValue, ch: UnicodeScalar("n").value, fnum: 0, ctrl: true,
        shift: false, alt: false, meta: false))
  }

  /// The menu's anchor as `pum()` holds it: its grid, row and column, `nil` while it is hidden.
  private func pumAnchor(_ fixture: Fixture) -> (grid: Int64, row: Int64, col: Int64)? {
    let pum = fixture.handle.pum()
    guard pum.visible() else { return nil }
    return (pum.anchor_grid(), pum.anchor_row(), pum.anchor_col())
  }

  /// The presented cursor's row and column, from core's presentation of the pane's window.
  private func presentedCursor(_ fixture: Fixture) -> (row: Int64, col: Int64)? {
    let text = fixture.handle.in_place_frame(fixture.win, true).presentation().toString()
    guard
      let object = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
      let cursor = object["cursor"] as? [String: Any],
      let row = (cursor["row"] as? NSNumber)?.int64Value,
      let col = (cursor["col"] as? NSNumber)?.int64Value
    else { return nil }
    return (row, col)
  }

  /// Runs render wakes until `pum()`'s anchor and the presented cursor satisfy `done`, and
  /// answers the last of each read.
  private func awaitMenu(
    _ fixture: Fixture,
    until done: ((grid: Int64, row: Int64, col: Int64)?, (row: Int64, col: Int64)?) -> Bool
  ) -> (anchor: (grid: Int64, row: Int64, col: Int64)?, cursor: (row: Int64, col: Int64)?) {
    var anchor = pumAnchor(fixture)
    var cursor = presentedCursor(fixture)
    _ = fixture.base.wake(until: {
      anchor = pumAnchor(fixture)
      cursor = presentedCursor(fixture)
      return done(anchor, cursor)
    })
    return (anchor, cursor)
  }

  /// Scrolls the page to `y`, a script expression over `scrollY` and the cell's `h`, and posts
  /// the scroll report the page posts after a scroll.
  private func scrollPage(_ fixture: Fixture, to y: String) -> Bool {
    let script = """
      const h = window.__wolfInPlace.metrics().height;
      window.scrollTo(0, Math.round(\(y)));
      const doc = document.documentElement;
      const m = Math.max(0, doc.scrollHeight - innerHeight);
      window.webkit.messageHandlers.\(PreviewScrollSeam.stateHandlerName).postMessage(
        { a: null, s: scrollY, m: m });
      return String(scrollY);
      """
    return fixture.evaluateInPage(script) != nil
  }

  /// A loaded fixture over `source`, with `completeopt` set and the page presenting the anchor
  /// line's unit; `nil`, with the test failed, when any of it does not happen.
  private func anchoredFixture(file: StaticString = #filePath, line: UInt = #line) -> Fixture? {
    guard let fixture = Fixture.loaded(source: Self.source, file: file, line: line) else {
      return nil
    }
    fixture.base.typeEx("set completeopt=menuone,noinsert")
    guard fixture.moveCursor(to: Self.anchorLine, file: file, at: line) else {
      fixture.shutdown()
      return nil
    }
    let unit = "\(Self.anchorLine)-\(Self.anchorLine + 8)"
    let read = fixture.read { fixture.presents($0, unit: unit, rows: Self.anchorRows) }
    if let wrong = fixture.notPresented(read, unit: unit, rows: Self.anchorRows) {
      XCTFail(
        "premise: the page must present the unit \(unit) on line \(Self.anchorLine); \(wrong)",
        file: file, line: line)
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  // MARK: - CA1 to CA4

  /// CA1 to CA4. The popup opens under the cursor's cell in the page, not where the native cells
  /// put it; follows the cell as the page scrolls (CA2) and as a presented frame scrolls it back
  /// (CA3); and opens under a cell on the view's top row while its cell lies above the view (CA4).
  func testThePopupOpensUnderTheCursorsCellInThePage() {
    guard let fixture = anchoredFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let grid = fixture.boundGrid(), let web = fixture.web, let view = popup(fixture) else {
      XCTFail(
        "premise: the pane must have a bound grid, a web view and the container a popup; grid"
          + " \(String(describing: fixture.boundGrid())), web view \(String(describing: fixture.web))"
      )
      return
    }

    openMenu(fixture)
    let opened = awaitMenu(fixture) { anchor, cursor in
      guard let anchor, let cursor else { return false }
      return anchor.row == cursor.row && anchor.col == cursor.col
    }
    guard let anchor = opened.anchor, let cursor = opened.cursor, anchor.row == cursor.row,
      anchor.col == cursor.col, anchor.grid == Int64(grid)
    else {
      XCTFail(
        "premise P1b: Ctrl+N after a space must open the menu anchored to the presented cursor's"
          + " cell on the pane's grid \(grid); pum() reads \(String(describing: opened.anchor))"
          + " and the presented cursor \(String(describing: opened.cursor))")
      return
    }

    // CA1
    if let wrong = notHeld(fixture, at: underCursor()) {
      XCTFail(
        "CA1: the popup must open with its text column at the left edge of the cursor's cell in"
          + " the page and its top on the cell's bottom edge; \(wrong). The web view's frame is"
          + " \(web.frame)")
      return
    }
    guard case .success(let c1) = pageCursor(fixture) else {
      XCTFail("premise: the page must answer its cursor after CA1")
      return
    }
    let x1 = web.frame.minX + CGFloat(c1.left) - view.leadingTextInset
    guard x1 >= 0, x1 <= container.bounds.width - view.frame.width else {
      XCTFail(
        "premise: the popup's place, x \(x1) and \(view.frame.width) wide, must need no clamp in"
          + " the container's \(container.bounds.width) pt, or the clamp hides where it opens")
      return
    }
    guard let pane = container.paneForWin(fixture.win),
      let rect = container.paneRects().first(where: { $0.0 == pane })?.1
    else {
      XCTFail("premise: window \(fixture.win)'s pane must have a rect")
      return
    }
    let pageTop = web.frame.minY + CGFloat(c1.top)
    let nativeTop =
      container.gridOrigin(ofPane: rect, grid: grid).y
      + CGFloat(anchor.row) * container.metrics.cellHeight
    guard abs(pageTop - nativeTop) > container.metrics.cellHeight else {
      XCTFail(
        "premise: the cell's top in the page, \(pageTop), must differ from the native cell's,"
          + " \(nativeTop), by more than a native cell, \(container.metrics.cellHeight), or a popup"
          + " placed by the native cells passes CA1")
      return
    }

    // CA2
    guard scrollPage(fixture, to: "scrollY - 2 * h"),
      case .success(let c2) = pageCursor(fixture)
    else { return }
    guard c2.slotBottom > c2.viewport, c2.inView, abs(c2.top - c1.top) > 1 else {
      XCTFail(
        "premise: the scroll up by two cells must move the slot's bottom out of the view and"
          + " keep the cursor's cell in it, at another place; the page reads \(c2), and read \(c1)"
          + " before")
      return
    }
    if let wrong = notHeld(fixture, at: underCursor()) {
      XCTFail(
        "CA2: after the page scrolled and reported it, the popup must open under the cursor's"
          + " cell where the scroll moved it; \(wrong). Before the scroll the page read \(c1)")
      return
    }
    guard let row2 = pumAnchor(fixture)?.row, row2 == anchor.row else {
      XCTFail(
        "premise: the scroll must leave the menu's anchor row \(anchor.row); pum() reads"
          + " \(String(describing: pumAnchor(fixture)))")
      return
    }

    // CA3
    fixture.type("F")
    let filtered = awaitMenu(fixture) { now, cursor in
      guard let now, let cursor else { return false }
      return now.col == anchor.col && cursor.col == anchor.col + 1
    }
    guard let now = filtered.anchor, now.row == anchor.row, now.col == anchor.col,
      filtered.cursor?.col == anchor.col + 1
    else {
      XCTFail(
        "premise P1b: `F` must filter the menu with its anchor unmoved at (\(anchor.row),"
          + " \(anchor.col)) and the cursor one cell past it; pum() reads"
          + " \(String(describing: filtered.anchor)) and the presented cursor"
          + " \(String(describing: filtered.cursor))")
      return
    }
    if let wrong = notHeld(fixture, at: underCursor(cellsLeft: 1)) {
      XCTFail(
        "CA3: after `F` the page presents the frame and scrolls the slot back into view, and the"
          + " popup must open under the anchor's cell, one page cell left of the cursor's; \(wrong)."
          + " Before `F` the page read \(c2)")
      return
    }
    guard case .success(let c3) = pageCursor(fixture), abs(c3.top - c2.top) > 1 else {
      XCTFail(
        "premise: the present must have moved the cursor's cell from CA2's place, \(c2), or CA3"
          + " passes with the popup left there; the page reads \(pageCursor(fixture))")
      return
    }

    // CA4
    guard scrollPage(fixture, to: "scrollY + Math.ceil(\(c3.top + c3.height)) + 2 * h"),
      case .success(let c4) = pageCursor(fixture)
    else { return }
    guard c4.top + c4.height <= 0 else {
      XCTFail(
        "premise: the scroll must put the cursor's cell wholly above the view; it reads \(c4)")
      return
    }
    let onTopRow: (PageCursor, CGRect) -> CGPoint = { c, web in
      CGPoint(x: web.minX + CGFloat(c.left - c.cellWidth), y: web.minY + CGFloat(c.height))
    }
    if let wrong = notHeld(fixture, at: onTopRow) {
      XCTFail(
        "CA4: with the cursor's cell above the view, the popup must open as under a cell on the"
          + " view's top row: its top a cell's height below the view's top, its text column at the"
          + " anchor's cell; \(wrong)")
    }
  }

  // MARK: - CA5

  /// CA5. In a plain pane, a popup anchored to a cell of its grid opens above the command line's
  /// row at the editor's left edge, shifted left by its text inset.
  func testAPlainPanesPopupOpensAboveTheCommandLine() {
    guard let fixture = anchoredFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    container.editSource()
    guard fixture.base.wake(until: { container.previewWebViews[win] == nil }) else {
      XCTFail("premise: the pane Edit made plain must leave its page, so it hosts no web view")
      return
    }
    guard let grid = fixture.boundGrid(), let view = popup(fixture) else {
      XCTFail("premise: the plain pane must have a bound grid and the container a popup")
      return
    }

    openMenu(fixture)
    let opened = awaitMenu(fixture) { anchor, _ in anchor?.grid == Int64(grid) }
    guard opened.anchor?.grid == Int64(grid) else {
      XCTFail(
        "premise: Ctrl+N must open the menu anchored to the pane's grid \(grid); pum() reads"
          + " \(String(describing: opened.anchor))")
      return
    }
    var frame = view.frame
    var shown = false
    let want = { () -> CGPoint in
      let x = max(
        0,
        min(
          CGFloat(EditorInset.padding) - view.leadingTextInset,
          container.bounds.width - view.frame.width))
      return CGPoint(x: x, y: container.bounds.height - view.frame.height)
    }
    let placed = fixture.base.wake(until: {
      frame = view.frame
      shown = !view.isHidden
      let w = want()
      return shown && abs(frame.minX - w.x) <= Self.tolerance
        && abs(frame.minY - w.y) <= Self.tolerance
    })
    XCTAssertTrue(
      placed,
      "CA5: in a plain pane the popup must open above the command line's row at the editor's"
        + " left edge less its text inset, at \(want()); it is shown \(shown) at \(frame) in"
        + " bounds \(container.bounds)")
  }
}

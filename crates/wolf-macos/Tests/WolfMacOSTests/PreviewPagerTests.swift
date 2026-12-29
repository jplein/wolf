// A preview's page scrolled by the pager keys and by a scroll, over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A preview's page as a pager (`specs/preview-navigation.md#the-keys`,
/// `specs/preview-navigation.md#the-cursor-and-the-page`, `specs/preview-navigation.md#the-view`):
/// keys typed in the preview pane scroll its page by cells, half viewports and viewports less
/// two, `gg`, `G` and `{count}G` scroll it to the cursor's place by Neovim's rule, `zt`, `zz`
/// and `zb` align that place, and a scroll that takes the place out of the viewport moves the
/// scratch's cursor onto the first block in view, in a preview that is not the active pane too.
///
/// Each test builds a `PreviewViewFixture` over `source`, 120 one-line paragraphs, so paragraph
/// `k` is source lines `2k − 1` to `2k`, the unit `[data-wolf-unit^="2k−1-"]`, and line `k` of
/// the scratch. A reading answers `scrollY`, `innerHeight`, `scrollHeight`, the cell, the
/// `--wolf-baseline` the page logic takes it from, and each paragraph's place: the box of its
/// first character in the document's coordinates, where a cursor at its line's start stands.
/// `n` is `max(1, floor(innerHeight / cell))`. Every expected scroll is worked out from the
/// reading by the spec's rules, so it holds at any viewport the fixture lays out.
///
/// In a regina worker the view fires no `scroll` event after a `scrollTo`, so a test whose
/// behaviour runs through the page's scroll report dispatches `scroll` on `document` itself.
/// Outside a worker the engine fires its own about 25 ms after a `scrollTo` that moves the page,
/// as `EditInPlaceScrollTests` measures, so such a test holds whether or not that one came before
/// its own: PN45 dispatches one as soon as the page has followed its source, which makes that
/// order in a worker. A test that counts the page logic's scrolls wraps `window.scrollTo` in
/// `PaneContainerView.previewWorld`, where the page logic runs, before its stimulus. A test reads
/// whether the scratch's cursor moved through `preview_pager(win)`, whose place changes with it,
/// at every wake, and reads the cursor itself through `readback`.
///
/// PN43 and PN44 preview a document of their own, `tallImageSource` or `tallBlockSource`, whose
/// tall box holds no character in the viewport they scroll to, and read what `view()` answers
/// there by the rule for a viewport that holds no character.
///
/// ## Premises about the components
///
/// - In `WKWebView`, a page of `source` at 960 by 600 CSS pixels puts each paragraph one cell,
///   24 px, below the one before it. The fixture's page, which the tests read, puts the first
///   paragraph's first character's box from 21.03 to 42.95 px, as PN23 printed on stderr; the
///   probe's page lacks the fixture's top offset and puts it from 1.03 to 22.95 px. On either,
///   one cell's scroll takes the first line's place out of the viewport (PN23). The probe
///   printed `{"cell":24,"inner":600,"scrollHeight":2880,"p1":[1.03125,22.953125],...}`:
///
///   ~~~sh
///   for k in $(seq 1 120); do printf 'Paragraph %d is one line of the pager document.\n\n' $k
///     done > pager.md
///   nix develop --command tools/webview-probe.sh --size 960x600 --markdown pager.md --js
///     "const t = document.createTreeWalker(document.querySelector('[data-wolf-unit^=\"1-\"]'),
///     NodeFilter.SHOW_TEXT).nextNode(); const r = document.createRange(); r.setStart(t, 0);
///     r.setEnd(t, 1); const b = r.getBoundingClientRect(); return {cell: parseFloat(
///     getComputedStyle(document.body).getPropertyValue('--wolf-baseline')), inner: innerHeight,
///     scrollHeight: document.documentElement.scrollHeight, p1: [b.top, b.bottom]};"
///   ~~~
///
/// | ID | Test |
/// | --- | --- |
/// | PN20 | `testJKAndACountedJScrollTheViewportByCells` |
/// | PN21 | `testCtrlDAndCtrlFScrollByHalfAndTheViewportLessTwo` |
/// | PN22 | `testGScrollsToTheEndOnceAndMovesNoCursor` |
/// | PN23 | `testGgScrollsToTheTopFromAScrolledPage` |
/// | PN24 | `testCountGTakesTheLeastScrollNearAndCentresFar` |
/// | PN25 | `testZtZzZbAlignTheCursorsPlace` |
/// | PN26 | `testAScrollThatLeavesTheCursorOutMovesItToTheFirstBlockInView` |
/// | PN27 | `testAScrollThatKeepsTheCursorInViewMovesNone` |
/// | PN28 | `testAPreviewFollowingItsSourcesCursorMovesTheScratchCursor` |
/// | PN29 | `testAKeysScrollThatLeavesTheCursorOutMovesItWithNoScrollReport` |
/// | PN43 | `testAViewInAnImageTallerThanTheViewportNamesTheNextUnit` |
/// | PN44 | `testAViewBelowARawBlockTallerThanTheViewportNamesTheBlock` |
/// | PN45 | `testAScrollEventRightAfterTheFollowMovesTheScratchCursor` |
@MainActor
final class PreviewPagerTests: XCTestCase {
  typealias Key = PreviewViewFixture.Key

  /// How many paragraphs `source` holds.
  static let paragraphs = 120

  /// One-line paragraphs, each followed by a blank line, and no other block.
  static let source = (1...paragraphs).map {
    "Paragraph \($0) is one line of the pager document.\n\n"
  }.joined()

  /// Every key a test types, which `layoutTypes` checks the keyboard layout spells.
  private static let typed: [Key] =
    [.j, .k, .g, .shiftG, .z, .t, .b, .controlD, .controlF] + (0...9).flatMap { Key.digits($0) }

  /// The script that answers a `Reading` as JSON, with `count` bound to the paragraphs.
  private static let readingScript = """
    const cell = parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
    const boxes = [];
    for (let k = 1; k <= count; k++) {
      const e = document.querySelector('[data-wolf-unit^="' + (2 * k - 1) + '-"]');
      const t = e ? document.createTreeWalker(e, NodeFilter.SHOW_TEXT).nextNode() : null;
      if (!t) { return 'paragraph ' + k + ' has no text on the page'; }
      const r = document.createRange();
      r.setStart(t, 0);
      r.setEnd(t, 1);
      const b = r.getBoundingClientRect();
      boxes.push([b.top + window.scrollY, b.bottom + window.scrollY]);
    }
    return JSON.stringify({
      scrollY: window.scrollY, inner: window.innerHeight,
      scrollHeight: document.documentElement.scrollHeight, cell, boxes,
    });
    """

  /// The script that wraps `window.scrollTo` in the page logic's world, keeping the original as
  /// `__wolfTestScrollTo`, and starts the record of the page logic's calls afresh.
  private static let wrapScript = """
    if (!window.__wolfTestScrollTo) {
      window.__wolfTestScrollTo = window.scrollTo.bind(window);
      window.scrollTo = function (x, y) {
        window.__wolfTestScrolls.push(typeof x === 'object' && x ? x.top : y);
        return window.__wolfTestScrollTo(x, y);
      };
    }
    window.__wolfTestScrolls = [];
    return 'wrapped';
    """

  /// One reading of the page.
  struct Reading: Decodable {
    let scrollY: Double
    let inner: Double
    let scrollHeight: Double
    let cell: Double
    /// Paragraph `k`'s place, `boxes[k − 1]`, as its top and bottom in the document's
    /// coordinates.
    let boxes: [[Double]]

    /// The viewport's whole cells, `n`.
    var cells: Int { max(1, Int((inner / cell).rounded(.down))) }

    /// The furthest the page scrolls.
    var scrollMax: Double { max(0, scrollHeight - inner) }

    func top(_ k: Int) -> Double { boxes[k - 1][0] }
    func bottom(_ k: Int) -> Double { boxes[k - 1][1] }

    /// The first paragraph whose place lies wholly inside the viewport, `nil` for none.
    var firstInView: Int? {
      (1...boxes.count).first { top($0) >= scrollY && bottom($0) <= scrollY + inner }
    }

    /// The scroll that puts paragraph `k`'s place in the viewport's middle, clamped.
    func centred(_ k: Int) -> Double {
      clamp(((top(k) + bottom(k) - inner) / 2).rounded())
    }

    /// `y` clamped to the scrolls the page can make.
    func clamp(_ y: Double) -> Double { min(max(0, y), scrollMax) }

    /// The reading without its boxes, for a failure message.
    var summary: String {
      "{scrollY \(scrollY), innerHeight \(inner), scrollHeight \(scrollHeight), cell \(cell),"
        + " n \(cells)}"
    }
  }

  // MARK: - Helpers

  /// A lone preview of `source`, the active pane, whose page has loaded, with the container
  /// first responder; `nil`, with the test failed as a premise, when any of it does not happen.
  private func pager(file: StaticString = #filePath, line: UInt = #line) -> PreviewViewFixture? {
    guard
      let fixture = PreviewViewFixture(split: false, source: Self.source, file: file, line: line)
    else { return nil }
    guard fixture.waitForPage(file: file, line: line),
      fixture.layoutTypes(Self.typed, file: file, line: line),
      fixture.focusContainer(file: file, line: line)
    else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// One reading of `web`'s page; `nil`, with the test failed as a premise, when the script
  /// fails or a paragraph has no text.
  private func read(
    _ web: WKWebView, file: StaticString = #filePath, line: UInt = #line
  ) -> Reading? {
    guard
      let answer = evaluateInLoadedPage(
        Self.readingScript, in: web, arguments: ["count": Self.paragraphs], file: file,
        line: line)
    else { return nil }
    guard let reading = try? JSONDecoder().decode(Reading.self, from: Data(answer.utf8)) else {
      XCTFail("premise: the page answered no reading: \(answer)", file: file, line: line)
      return nil
    }
    return reading
  }

  /// `web`'s `scrollY`, or `nil` when the page cannot be read.
  private func scrollY(_ web: WKWebView) -> Double? {
    if case .success(let answer) = runInPage("return String(window.scrollY);", in: web) {
      return Double(answer)
    }
    return nil
  }

  /// Types `keys` into the active pane, then runs render wakes until the page's `scrollY` is
  /// `want`, and answers the last `scrollY` read.
  private func scroll(
    _ fixture: PreviewViewFixture, by keys: [Key], to want: Double, in web: WKWebView? = nil
  ) -> Double? {
    let web = web ?? fixture.web
    fixture.typeKeys(keys)
    var y: Double?
    _ = fixture.base.wake(until: {
      y = scrollY(web)
      return y == want
    })
    return y
  }

  /// Wraps `window.scrollTo` in `web`'s page as `wrapScript` does; `false`, with the test
  /// failed as a premise, when the script fails.
  private func wrapScrollTo(_ web: WKWebView, file: StaticString = #filePath, line: UInt = #line)
    -> Bool
  {
    evaluateInLoadedPage(Self.wrapScript, in: web, file: file, line: line) == "wrapped"
  }

  /// The targets of the page logic's `scrollTo` calls since `wrapScrollTo`, or `nil` when the
  /// page cannot be read.
  private func scrollCalls(_ web: WKWebView) -> [Double]? {
    guard
      case .success(let answer) = runInPage(
        "return JSON.stringify(window.__wolfTestScrolls || null);", in: web)
    else { return nil }
    return (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [Double]
  }

  /// Scrolls `web`'s page to `y` with the original `scrollTo`, then dispatches `scroll` on
  /// `document`, as an engine's own scroll report would come; `false`, with the test failed as a
  /// premise, when the script fails.
  private func userScroll(
    _ web: WKWebView, to y: Double, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let script =
      "(window.__wolfTestScrollTo || window.scrollTo.bind(window))(0, y);"
      + " document.dispatchEvent(new Event('scroll', { bubbles: true }));"
      + " return String(window.scrollY);"
    return evaluateInLoadedPage(script, in: web, arguments: ["y": y], file: file, line: line)
      .flatMap(Double.init) == y
  }

  /// Window `win`'s cursor as Neovim holds it, as its 1-based line and 0-based byte column.
  private func cursor(
    _ fixture: PreviewViewFixture, of win: Int64, file: StaticString = #filePath,
    line: UInt = #line
  ) -> (line: Int, col: Int)? {
    guard
      let values = fixture.readback(
        ["vim.api.nvim_win_get_cursor(\(win))[1]", "vim.api.nvim_win_get_cursor(\(win))[2]"],
        file: file, line: line),
      values.count == 2, let row = Int(values[0]), let col = Int(values[1])
    else { return nil }
    return (row, col)
  }

  /// Runs render wakes for `EditInPlaceViewFixture.settle`, reading `preview_pager(win)` at
  /// every wake, and answers each string it read that differs from `start`.
  private func presentationChanges(
    _ fixture: PreviewViewFixture, of win: Int64, from start: String
  ) -> [String] {
    var changes: [String] = []
    _ = fixture.base.live.waitFor(timeout: EditInPlaceViewFixture.settle) {
      fixture.container.onRenderWake()
      let now = fixture.handle.preview_pager(win).toString()
      if now != start, changes.last != now { changes.append(now) }
      return false
    }
    return changes
  }

  /// Runs render wakes for `EditInPlaceViewFixture.settle`.
  private func settle(_ fixture: PreviewViewFixture) {
    _ = fixture.base.live.waitFor(timeout: EditInPlaceViewFixture.settle) {
      fixture.container.onRenderWake()
      return false
    }
  }

  /// The paragraph whose unit the place of `presentation`, a string `preview_pager` answers,
  /// names, or `nil` for a presentation with no place or none at all.
  private func placedParagraph(_ presentation: String) -> Int? {
    guard
      let object = try? JSONSerialization.jsonObject(with: Data(presentation.utf8)),
      let place = (object as? [String: Any])?["place"] as? [Int], let first = place.first
    else { return nil }
    return (first + 1) / 2
  }

  /// Runs render wakes until `preview_pager(win)` differs from `start`, and answers whether it
  /// did.
  private func presentationMoves(
    _ fixture: PreviewViewFixture, of win: Int64, from start: String
  ) -> Bool {
    fixture.base.wake(until: { fixture.handle.preview_pager(win).toString() != start })
  }

  // MARK: - PN20

  /// PN20. From the top, `j` scrolls the page one cell down, `k` back up, and `5j` five cells.
  func testJKAndACountedJScrollTheViewportByCells() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    guard let r = read(fixture.web) else { return }
    guard r.scrollY == 0, r.scrollMax > 5 * r.cell else {
      XCTFail("premise: the page stands at its top and runs past five cells: \(r.summary)")
      return
    }
    let one = r.clamp((r.scrollY + r.cell).rounded())
    let downOne = scroll(fixture, by: [.j], to: one)
    XCTAssertEqual(
      downOne, one,
      "`j` from scrollY \(r.scrollY) must scroll one cell, \(r.cell) px, down; left is scrollY"
        + " after it. \(r.summary)")
    let back = scroll(fixture, by: [.k], to: r.scrollY)
    XCTAssertEqual(
      back, r.scrollY,
      "`k` after `j` must scroll back up one cell to \(r.scrollY); left is scrollY after it")
    let five = r.clamp((r.scrollY + 5 * r.cell).rounded())
    let downFive = scroll(fixture, by: Key.digits(5) + [.j], to: five)
    XCTAssertEqual(
      downFive, five,
      "`5j` from scrollY \(r.scrollY) must scroll five cells down; left is scrollY after it. One"
        + " cell, \(one), means the count was dropped")
  }

  // MARK: - PN21

  /// PN21. `<C-d>` scrolls the page `floor(n / 2)` cells and `<C-f>` then `max(n − 2, 1)`.
  func testCtrlDAndCtrlFScrollByHalfAndTheViewportLessTwo() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    guard let r = read(fixture.web) else { return }
    let n = r.cells
    let half = r.clamp((r.scrollY + Double(n / 2) * r.cell).rounded())
    let page = r.clamp((half + Double(max(n - 2, 1)) * r.cell).rounded())
    guard r.scrollY == 0, page < r.scrollMax else {
      XCTFail(
        "premise: the page stands at its top and runs past a half and a viewport less two, so"
          + " neither step is clamped: \(r.summary), the steps' ends \(half) and \(page)")
      return
    }
    let afterHalf = scroll(fixture, by: [.controlD], to: half)
    XCTAssertEqual(
      afterHalf, half,
      "`<C-d>` from the top must scroll floor(n / 2) = \(n / 2) cells, to \(half); left is"
        + " scrollY after it. \(r.summary)")
    let afterPage = scroll(fixture, by: [.controlF], to: page)
    XCTAssertEqual(
      afterPage, page,
      "`<C-f>` from \(half) must scroll max(n − 2, 1) = \(max(n - 2, 1)) cells, to \(page);"
        + " left is scrollY after it. \(r.summary)")
  }

  // MARK: - PN22

  /// PN22. `G` scrolls the page to its end in one `scrollTo` of the page logic's, and a scroll
  /// report after it leaves the cursor on the last line, whose place the page shows.
  func testGScrollsToTheEndOnceAndMovesNoCursor() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    let web = fixture.web
    guard let r = read(web), wrapScrollTo(web) else { return }
    let end = r.scrollMax
    let reached = scroll(fixture, by: [.shiftG], to: end)
    XCTAssertEqual(
      reached, end,
      "`G` must scroll the page to its end, scrollHeight − innerHeight = \(end); left is"
        + " scrollY after it. \(r.summary)")
    let start = fixture.handle.preview_pager(fixture.previewWin).toString()
    let changes = presentationChanges(fixture, of: fixture.previewWin, from: start)
    XCTAssertEqual(
      scrollCalls(web), [end],
      "`G` must reach the end in one scrollTo of the page logic's, and none after it through a"
        + " \(EditInPlaceViewFixture.settle) s settle; left is each call's target. Two calls mean"
        + " the page moved twice for one key")
    XCTAssertEqual(
      changes, [],
      "premise: no presentation may change during the settle after `G`, or the scroll calls"
        + " above count another key's; these were handed")
    guard userScroll(web, to: end) else { return }
    let after = presentationChanges(fixture, of: fixture.previewWin, from: start)
    let at = cursor(fixture, of: fixture.previewWin)
    XCTAssertEqual(
      at?.line, Self.paragraphs,
      "after `G` and a scroll report at the page's end, the scratch's cursor must stay on its"
        + " last line, \(Self.paragraphs), whose place the page shows; left is its line, the"
        + " presentation changing \(after.count) times. The first paragraph in view,"
        + " \(String(describing: read(web)?.firstInView)), means the view moved a cursor it"
        + " held")
  }

  // MARK: - PN23

  /// PN23. From the top, `j`, then `gg`, scrolls the page back to 0. It writes whether the first
  /// line's place stayed wholly in view after `j` to standard error: when it did, the cursor
  /// stays at `gg` and only its edge scrolls the page; when it did not, the cursor moves back to
  /// the first line.
  func testGgScrollsToTheTopFromAScrolledPage() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    let web = fixture.web
    guard let r = read(web), r.scrollY == 0 else {
      XCTFail("premise: the page stands at its top")
      return
    }
    let one = r.clamp(r.cell.rounded())
    guard scroll(fixture, by: [.j], to: one) == one, let after = read(web) else {
      XCTFail("premise: `j` scrolls the page one cell down, to \(one)")
      return
    }
    let kept = after.top(1) >= after.scrollY && after.bottom(1) <= after.scrollY + after.inner
    let place = String(format: "%.3f to %.3f", after.top(1), after.bottom(1))
    let line =
      "PN23: after j, the first line's place, \(place), \(kept ? "lies" : "does not lie")"
      + " wholly inside the viewport from \(after.scrollY)\n"
    FileHandle.standardError.write(Data(line.utf8))
    let top = scroll(fixture, by: [.g, .g], to: 0)
    XCTAssertEqual(
      top, 0,
      "`gg` after `j` must scroll the page to its top, 0, the first line's edge, though its"
        + " place's top is \(r.top(1)); left is scrollY after it")
  }

  // MARK: - PN24

  /// PN24. From the top, `{k}G` to the paragraph furthest below the viewport whose place's
  /// bottom lies at most `ceil(n / 2)` cells below it puts that bottom at the viewport's bottom;
  /// the next one, past that, is centred. From the end, the paragraph furthest above whose top
  /// lies less than `max(floor(n / 2) − 1, 2)` cells above puts that top at the viewport's top,
  /// and the next one above is centred.
  func testCountGTakesTheLeastScrollNearAndCentresFar() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    guard let r = read(fixture.web), r.scrollY == 0 else {
      XCTFail("premise: the page stands at its top")
      return
    }
    let n = r.cells
    let below = Int((Double(n) / 2).rounded(.up))
    let above = max(n / 2 - 1, 2)
    let cellsBelow = { (k: Int, view: Double) in
      Int(((r.bottom(k) - (view + r.inner)) / r.cell).rounded(.up))
    }
    let cellsAbove = { (k: Int, view: Double) in
      Int(((view - r.top(k)) / r.cell).rounded(.up))
    }
    let paragraphs = Array(1...Self.paragraphs)
    let nearBelow = paragraphs.last { cellsBelow($0, 0) > 0 && cellsBelow($0, 0) <= below }
    let farBelow = nearBelow.map { $0 + 1 }
    let end = r.scrollMax
    let nearAbove = paragraphs.first { cellsAbove($0, end) > 0 && cellsAbove($0, end) < above }
    let farAbove = nearAbove.map { $0 - 1 }
    guard let nearBelow, let farBelow, let nearAbove, let farAbove,
      cellsBelow(farBelow, 0) > below, cellsAbove(farAbove, end) >= above
    else {
      XCTFail(
        "premise: the page holds, below the viewport at its top, a paragraph within"
          + " ceil(n / 2) = \(below) cells and the next past it, and above it at its end one"
          + " within less than \(above) cells and the one before it: \(r.summary)")
      return
    }
    let cases: [(what: String, from: [Key], fromY: Double, k: Int, want: Double)] = [
      (
        "from the top, paragraph \(nearBelow), \(cellsBelow(nearBelow, 0)) cells below", [.g, .g],
        0, nearBelow, r.clamp((r.bottom(nearBelow) - r.inner).rounded(.up))
      ),
      (
        "from the top, paragraph \(farBelow), \(cellsBelow(farBelow, 0)) cells below", [.g, .g],
        0, farBelow, r.centred(farBelow)
      ),
      (
        "from the end, paragraph \(nearAbove), \(cellsAbove(nearAbove, end)) cells above",
        [.shiftG], end, nearAbove, r.clamp(r.top(nearAbove).rounded(.down))
      ),
      (
        "from the end, paragraph \(farAbove), \(cellsAbove(farAbove, end)) cells above",
        [.shiftG], end, farAbove, r.centred(farAbove)
      ),
    ]
    for c in cases {
      guard scroll(fixture, by: c.from, to: c.fromY) == c.fromY else {
        XCTFail("premise: \(c.from.map(\.characters)) scrolls the page to \(c.fromY)")
        return
      }
      let got = scroll(fixture, by: Key.digits(c.k) + [.shiftG], to: c.want)
      XCTAssertEqual(
        got, c.want,
        "`\(c.k)G` \(c.what) must scroll the page to \(c.want): the least scroll that shows a"
          + " place within ceil(n / 2) = \(below) cells below or less than \(above) above, and"
          + " the place's middle at the viewport's middle farther off; left is scrollY after it."
          + " \(r.summary)")
    }
  }

  // MARK: - PN25

  /// PN25. With the cursor on paragraph 60, `zt` puts its place's top at the viewport's top,
  /// `zz` its middle at the middle and `zb` its bottom at the bottom.
  func testZtZzZbAlignTheCursorsPlace() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    let k = 60
    guard let r = read(fixture.web) else { return }
    let centred = r.centred(k)
    guard scroll(fixture, by: Key.digits(k) + [.shiftG], to: centred) == centred else {
      XCTFail("premise: `\(k)G` from the top scrolls the page to \(centred), centring it")
      return
    }
    for (spec, keys, want) in [
      ("zt", [Key.z, .t], r.clamp(r.top(k).rounded(.down))),
      ("zz", [Key.z, .z], r.centred(k)),
      ("zb", [Key.z, .b], r.clamp((r.bottom(k) - r.inner).rounded(.up))),
    ] {
      let got = scroll(fixture, by: keys, to: want)
      XCTAssertEqual(
        got, want,
        "`\(spec)` with the cursor on paragraph \(k), whose place runs \(r.top(k)) to"
          + " \(r.bottom(k)), must scroll the page to \(want); left is scrollY after it."
          + " \(r.summary)")
    }
  }

  // MARK: - PN26

  /// PN26. With the cursor on the first line at the page's top, a scroll far down that a scroll
  /// report follows moves the scratch's cursor to the start of the first paragraph wholly in the
  /// viewport, and the page logic scrolls nothing after it.
  func testAScrollThatLeavesTheCursorOutMovesItToTheFirstBlockInView() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    let web = fixture.web
    let win = fixture.previewWin
    guard let r = read(web), r.scrollY == 0, let before = cursor(fixture, of: win),
      before.line == 1
    else {
      XCTFail("premise: the page stands at its top with the scratch's cursor on line 1")
      return
    }
    let y = r.clamp((r.scrollMax / 2).rounded())
    let start = fixture.handle.preview_pager(win).toString()
    guard wrapScrollTo(web), userScroll(web, to: y), let scrolled = read(web),
      let first = scrolled.firstInView, first > 1
    else {
      XCTFail("premise: the page scrolls to \(y), past the first line's place")
      return
    }
    let moved = presentationMoves(fixture, of: win, from: start)
    let at = cursor(fixture, of: win)
    XCTAssertTrue(
      moved && at?.line == first && at?.col == 0,
      "a scroll to \(y) that takes the cursor's line 1 out of view must move the scratch's"
        + " cursor to the start of paragraph \(first), the first wholly in view; it stands at"
        + " \(String(describing: at)), and the presentation moved \(moved)")
    settle(fixture)
    XCTAssertEqual(
      scrollCalls(web), [],
      "the cursor's move onto the first block in view must scroll nothing; left is the target of"
        + " each scrollTo the page logic made after the scroll, through a"
        + " \(EditInPlaceViewFixture.settle) s settle")
  }

  // MARK: - PN27

  /// PN27. With the cursor on a paragraph in the middle of the viewport, a scroll of one cell
  /// that a scroll report follows moves no cursor.
  func testAScrollThatKeepsTheCursorInViewMovesNone() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    let web = fixture.web
    let win = fixture.previewWin
    let k = 60
    guard let r = read(web) else { return }
    let centred = r.centred(k)
    guard scroll(fixture, by: Key.digits(k) + [.shiftG], to: centred) == centred else {
      XCTFail("premise: `\(k)G` from the top scrolls the page to \(centred), centring it")
      return
    }
    settle(fixture)
    let start = fixture.handle.preview_pager(win).toString()
    let y = r.clamp(centred + r.cell)
    guard userScroll(web, to: y), let scrolled = read(web),
      scrolled.top(k) >= y, scrolled.bottom(k) <= y + scrolled.inner
    else {
      XCTFail("premise: a scroll to \(y) keeps paragraph \(k)'s place wholly in view")
      return
    }
    let changes = presentationChanges(fixture, of: win, from: start)
    let at = cursor(fixture, of: win)
    XCTAssertTrue(
      changes.isEmpty && at?.line == k,
      "a scroll of one cell that keeps paragraph \(k)'s place in view must move no cursor; it"
        + " stands at \(String(describing: at)), and the presentation changed \(changes.count)"
        + " times in a \(EditInPlaceViewFixture.settle) s settle")
  }

  // MARK: - PN28 and PN45

  /// PN28. With the source's editor beside its preview and active, `90G` in the editor makes
  /// the preview's page follow, and a scroll report of that page then moves the preview's
  /// scratch cursor onto the first paragraph wholly in its viewport.
  func testAPreviewFollowingItsSourcesCursorMovesTheScratchCursor() {
    followedPageMovesTheScratchCursor(engineFirst: false)
  }

  /// PN45. PN28 in the order the engine gives outside a regina worker, where it fires its own
  /// `scroll` event after the follow's `scrollTo`: a `scroll` dispatched on `document` as soon as
  /// the page has followed brings the scroll report that moves the cursor before the test's own
  /// scroll.
  func testAScrollEventRightAfterTheFollowMovesTheScratchCursor() {
    followedPageMovesTheScratchCursor(engineFirst: true)
  }

  /// PN28's and PN45's body. With `engineFirst`, it dispatches `scroll` on `document` once the
  /// page has followed and before the settle. It then waits for the presentation to place the
  /// cursor on the first paragraph in view, which holds whichever scroll report moved it.
  private func followedPageMovesTheScratchCursor(engineFirst: Bool) {
    guard let fixture = PreviewViewFixture(inOtherPane: true, source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage(), fixture.layoutTypes(Self.typed), fixture.focusContainer()
    else { return }
    let web = fixture.web
    let win = fixture.previewWin
    guard let before = cursor(fixture, of: win), before.line == 1 else {
      XCTFail("premise: the preview's scratch cursor stands on line 1")
      return
    }
    fixture.typeKeys(Key.digits(90) + [.shiftG])
    var followed: Double?
    let scrolled = fixture.base.wake(until: {
      followed = scrollY(web)
      return (followed ?? 0) > 0
    })
    guard scrolled else {
      XCTFail(
        "premise: `90G` in the editor makes the preview's page follow its source's cursor down;"
          + " its scrollY stays \(String(describing: followed))")
      return
    }
    if engineFirst {
      guard let y = scrollY(web), userScroll(web, to: y) else {
        XCTFail("premise: the followed page takes a `scroll` dispatched on `document` in place")
        return
      }
    }
    settle(fixture)
    guard let y = scrollY(web), userScroll(web, to: y), let r = read(web),
      let first = r.firstInView, first > 1
    else {
      XCTFail("premise: the followed page shows no paragraph wholly, or still the first")
      return
    }
    var placed: Int?
    _ = fixture.base.wake(until: {
      placed = placedParagraph(fixture.handle.preview_pager(win).toString())
      return placed == first
    })
    let at = cursor(fixture, of: win)
    XCTAssertTrue(
      placed == first && at?.line == first,
      "a scroll report of the preview's page, which followed its source to \(y), must move the"
        + " preview's scratch cursor from line 1 to paragraph \(first), the first wholly in its"
        + " viewport, though the preview is not the active pane"
        + (engineFirst ? ", with a `scroll` dispatched as soon as the page followed" : "")
        + "; it stands at \(String(describing: at)), and the presentation places it on paragraph"
        + " \(String(describing: placed))")
  }

  // MARK: - PN29

  /// PN29. With the cursor on the first line at the page's top, `<C-d>` scrolls the first line's
  /// place out of the viewport and moves the scratch's cursor to the start of the first
  /// paragraph wholly in view, with no scroll report: in a regina worker the view fires none
  /// after a `scrollTo`, so there the move comes from the view the container asks after the
  /// presentation. Outside a worker the engine fires its own after that `scrollTo`, so only a
  /// worker's run shows the move without one.
  func testAKeysScrollThatLeavesTheCursorOutMovesItWithNoScrollReport() {
    guard let fixture = pager() else { return }
    defer { fixture.shutdown() }
    let web = fixture.web
    let win = fixture.previewWin
    guard let r = read(web), r.scrollY == 0, let before = cursor(fixture, of: win),
      before.line == 1
    else {
      XCTFail("premise: the page stands at its top with the scratch's cursor on line 1")
      return
    }
    let half = r.clamp((Double(r.cells / 2) * r.cell).rounded())
    guard scroll(fixture, by: [.controlD], to: half) == half, let scrolled = read(web),
      let first = scrolled.firstInView, first > 1
    else {
      XCTFail("premise: `<C-d>` scrolls the page to \(half), past the first line's place")
      return
    }
    var placed: Int?
    _ = fixture.base.wake(until: {
      placed = placedParagraph(fixture.handle.preview_pager(win).toString())
      return placed == first
    })
    let at = cursor(fixture, of: win)
    XCTAssertTrue(
      placed == first && at?.line == first && at?.col == 0,
      "`<C-d>`'s scroll to \(half), which takes the cursor's line 1 out of view, must move the"
        + " scratch's cursor to the start of paragraph \(first), the first wholly in view, with no"
        + " scroll report; it stands at \(String(describing: at)), and the presentation places"
        + " it on paragraph \(String(describing: placed))")
  }

  // MARK: - PN43 and PN44

  /// Paragraphs around an image 3000 px tall, whose own paragraph has no rendered text: units
  /// 1-2, the image's 3-4, `bravo paragraph`'s 5-6 and 7-7.
  static let tallImageSource: String = {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='100' height='3000'/>"
    let image = "data:image/svg+xml;base64," + Data(svg.utf8).base64EncodedString()
    return "alpha paragraph\n\n![](\(image))\n\nbravo paragraph\n\nlast paragraph\n"
  }()

  /// Two paragraphs, then last a raw-markup block 3000 px tall whose one word, `charlie`, stands
  /// at its top: units 1-2, 3-4 and the block's 5-5.
  static let tallBlockSource =
    "alpha paragraph\n\nbravo paragraph\n\n<div style=\"height:3000px\">charlie</div>\n"

  /// The script that answers the box of the first element `selector` matches, in the document's
  /// coordinates, with the viewport's height and the page's furthest scroll, as JSON, or `none`.
  private static let boxScript = """
    const e = document.querySelector(selector);
    if (!e) { return 'none'; }
    const b = e.getBoundingClientRect();
    return JSON.stringify({ top: b.top + window.scrollY, height: b.height,
      inner: window.innerHeight,
      scrollMax: document.documentElement.scrollHeight - window.innerHeight });
    """

  /// The script that scrolls the page to `y` and answers the `scrollY` it reached and what
  /// `window.__wolfPager.view()` answers there, `null` for none, as JSON.
  private static let viewAtScript = """
    window.scrollTo(0, y);
    const view = window.__wolfPager ? window.__wolfPager.view() : null;
    return JSON.stringify({ y: window.scrollY, view: view });
    """

  /// A box `boxScript` answers.
  struct Box: Decodable {
    let top: Double
    let height: Double
    let inner: Double
    let scrollMax: Double
  }

  /// What `viewAtScript` answers.
  struct ViewAt: Decodable {
    let y: Double
    let view: String?
  }

  /// The box of `selector`'s element in `web`'s page, or `nil` when it cannot be read.
  private func box(of selector: String, in web: WKWebView) -> Box? {
    guard
      case .success(let answer) = runInPage(
        Self.boxScript, in: web, arguments: ["selector": selector])
    else { return nil }
    return try? JSONDecoder().decode(Box.self, from: Data(answer.utf8))
  }

  /// `web`'s page scrolled to `y`, with its view there, or `nil` when it cannot be read.
  private func view(at y: Double, in web: WKWebView) -> ViewAt? {
    guard case .success(let answer) = runInPage(Self.viewAtScript, in: web, arguments: ["y": y])
    else { return nil }
    return try? JSONDecoder().decode(ViewAt.self, from: Data(answer.utf8))
  }

  /// The `first` and `last` positions a view names, each as `[first line, last line, offset]`.
  private func positions(_ view: String?) -> [[Int]]? {
    guard let view,
      let object = (try? JSONSerialization.jsonObject(with: Data(view.utf8))) as? [String: Any],
      let first = object["first"] as? [Int], let last = object["last"] as? [Int]
    else { return nil }
    return [first, last]
  }

  // MARK: - PN43

  /// PN43. Scrolled into the middle of `tallImageSource`'s image, so that no character lies in
  /// the viewport, `view()` names `bravo paragraph`, the unit below the image, whole.
  func testAViewInAnImageTallerThanTheViewportNamesTheNextUnit() {
    guard let fixture = PreviewViewFixture(split: false, source: Self.tallImageSource) else {
      return
    }
    defer { fixture.shutdown() }
    guard fixture.waitForPage() else { return }
    let web = fixture.web
    var image: Box?
    _ = fixture.base.wake(until: {
      image = box(of: "img", in: web)
      return (image?.height ?? 0) >= 3000
    })
    guard let image, image.height >= 2 * image.inner else {
      XCTFail(
        "premise: the image lays out 3000 px tall, past twice the viewport; its box is"
          + " \(String(describing: image))")
      return
    }
    let y = (image.top + (image.height - image.inner) / 2).rounded()
    let seen = view(at: y, in: web)
    guard let seen, seen.y == y else {
      XCTFail(
        "premise: the page scrolls to \(y), inside the image; it read \(String(describing: seen))")
      return
    }
    let bravo = "bravo paragraph"
    XCTAssertEqual(
      positions(seen.view), [[5, 6, 0], [5, 6, bravo.utf8.count - 1]],
      "scrolled to \(y), inside the image from \(image.top) to \(image.top + image.height), the"
        + " view must name the unit below it, \(bravo)'s 5-6, from its first character to its"
        + " last; left is its first and last positions of the view \(seen.view ?? "null"). 3-4"
        + " or 1-2 means it named a unit above")
  }

  // MARK: - PN44

  /// PN44. Once its scratch holds the block's `charlie` and its page counts the block's text,
  /// `tallBlockSource`'s page scrolled to its end, where no character lies in the viewport and no
  /// unit below it, has `view()` name the block, whole.
  func testAViewBelowARawBlockTallerThanTheViewportNamesTheBlock() {
    guard let fixture = PreviewViewFixture(split: false, source: Self.tallBlockSource) else {
      return
    }
    defer { fixture.shutdown() }
    guard fixture.waitForPage() else { return }
    let web = fixture.web
    let lineOf =
      "(vim.api.nvim_buf_get_lines(vim.api.nvim_win_get_buf(\(fixture.previewWin)), 2, 3,"
      + " false)[1] or '')"
    var held: [String]?
    let taken = fixture.base.wake(until: {
      held = fixture.readback([lineOf])
      return held == ["charlie"]
    })
    var block: Box?
    _ = fixture.base.wake(until: {
      block = box(of: "div[style*='3000px']", in: web)
      return (block?.height ?? 0) >= 3000
    })
    guard let block, block.scrollMax - block.top > block.inner else {
      XCTFail(
        "premise: the block lays out 3000 px tall, its top more than a viewport above the page's"
          + " end; its box is \(String(describing: block))")
      return
    }
    let y = block.scrollMax.rounded(.down)
    let charlie = [[5, 5, 0], [5, 5, "charlie".utf8.count - 1]]
    var seen: ViewAt?
    _ = fixture.base.wake(until: {
      seen = view(at: y, in: web)
      return seen?.y == y && positions(seen?.view) == charlie
    })
    XCTAssertEqual(
      positions(seen?.view), charlie,
      "scrolled to the page's end, \(y), inside the block from \(block.top), the view must name"
        + " the block, 5-5, from charlie's first character to its last, as the nearest unit with"
        + " rendered text; left is its first and last positions of the view"
        + " \(seen?.view ?? "null") at scrollY \(String(describing: seen?.y)), the scratch's line"
        + " 3 reading \(String(describing: held)), charlie taken \(taken). 3-4 means the page"
        + " counted no text in the block")
  }
}

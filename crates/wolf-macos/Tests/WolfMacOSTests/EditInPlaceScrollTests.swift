// An edit-in-place page scrolled through an active range taller than its viewport, over a core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The page of an edit pane that edits in place, scrolled through an active range taller than
/// its viewport (`specs/edit-in-place.md#the-slice`, `specs/edit-in-place-page.md#page-rules`):
/// the container hands the page's view to core, so Neovim's window shows the rows the viewport
/// covers, the answer to a scroll scrolls nothing, and the stream of views it sends settles.
///
/// Each test but ES3 builds an `EditInPlaceViewFixture` over `source`, whose fenced code block is
/// several times taller than the viewport, moves the cursor into the block, waits for core's
/// frame of the block's unit and the page hiding that unit behind one slot, then lets the page
/// settle. Range row `r` is the source line `first + r`, `first` read from core's frame, since
/// no row wraps. "Every row in the viewport holds its text" is `missingRows`'s rule: each range
/// row whose box in the slot meets the viewport has a drawn `.wolf-row` at that box's top holding
/// its source line.
///
/// A test scrolls with `window.scrollTo` to a whole number of pixels and then dispatches a
/// `scroll` event on `document`, in one script, since in a regina worker a window never shown
/// fires none. Outside a worker the engine fires its own after that `scrollTo` too.
///
/// ## Premises about the components
///
/// - In a window never shown in a regina worker, `window.scrollTo` moves `scrollY` but fires no
///   `scroll` event, and a `scroll` event dispatched on `document` reaches a listener on
///   `window`, as an engine's own does. Over a heading and a fenced block of 120 rows, this
///   printed `[500,0,1]` there, the scroll position, the events before the dispatch and those
///   after. Run outside a worker it printed `[500,1,2]`: the engine fired its own within the 3 s
///   wait, and the dispatched one made two.
///
///   ~~~sh
///   { printf '# Tall\n\n```text\n'; seq -f 'row %03g of the tall block' 120; printf '```\n'; } \
///     > scroll.md
///   nix develop --command tools/webview-probe.sh --markdown scroll.md --js "let n = 0;
///     addEventListener('scroll', () => n++); scrollTo(0, 500); const y = scrollY;
///     await new Promise((r) => setTimeout(r, 3000)); const before = n;
///     document.dispatchEvent(new Event('scroll', { bubbles: true })); return [y, before, n];"
///   ~~~
/// - Outside a regina worker, the engine fires one `scroll` event about 25 ms after a
///   `window.scrollTo` that moves the page, and none for a `scrollTo` to where the page stands.
///   Over a `scroll.md` of 200 one-line paragraphs, run outside a worker, this printed
///   `[500,[25]]`, the scroll position and the time of each event after the first `scrollTo`,
///   in ms:
///
///   ~~~sh
///   nix develop --command tools/webview-probe.sh --markdown scroll.md --js 'window.__t = [];
///     const t0 = performance.now(); document.addEventListener("scroll", () => {
///     window.__t.push(Math.round(performance.now() - t0)); }); window.scrollTo(0, 500);
///     return new Promise(r => setTimeout(() => { window.scrollTo(0, 500); setTimeout(() =>
///     r(JSON.stringify([window.scrollY, window.__t])), 500); }, 1000));'
///   ~~~
/// - The block's rows are too short to wrap. The setup checks it as a `premise:`, against the
///   page's columns and against the frame's rows, which are then the unit's lines.
///
/// | ID | Test |
/// | --- | --- |
/// | ES1 | `testScrollingToTheBlocksMiddleDrawsItsRowsAndScrollsNothing` |
/// | ES2 | `testScrollingPastTheBlockKeepsTheSlotAndKBringsTheCursorBack` |
/// | ES3 | `testAUnitThatFitsTakesNoSliceWhenThePageScrolls` |
/// | ES4 | `testOneScrollForwardsOneViewAndTheExchangeSettles` |
/// | ES5 | `testAPreviewBesideThePaneIsAskedItsPagersViewAlone` |
/// | ES6 | `testAJumpInsideTheBlockDrawsTheRowsThePageFollowsTo` |
/// | ES7 | `testAHeightChangeThatKeepsTheGridForwardsTheNewHeight` |
/// | ES8 | `testAPageWithAFullLoadInFlightIsAskedNothing` |
/// | ES9 | `testHoldingJDownTheBlockDrawsTheCursorAndItsRowAtEveryWake` |
/// | ES10 | `testAKindChangeRoundTripNamesANewerBodyInThePagesView` |
/// | ES11 | `testAPageWithAFullLoadInFlightIsPresentedNothing` |
@MainActor
final class EditInPlaceScrollTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The source's lines: a heading, a fenced `text` block of 120 rows, then 40 paragraphs, each
  /// followed by a blank line, so the page can scroll the block wholly above its viewport.
  static let lines: [String] = {
    var lines = ["# Tall block", "", "```text"]
    lines += (1...120).map { String(format: "row %03d of the tall block", $0) }
    lines += ["```", ""]
    for k in 1...40 {
      lines += [String(format: "After paragraph %02d.", k), ""]
    }
    return lines
  }()

  /// The source every test but ES3 edits, ending in a newline.
  static let source = lines.joined(separator: "\n") + "\n"

  /// The line the setup moves the cursor to, the block's first row.
  private let blockLine: UInt32 = 4

  /// The scroll that puts the middle of the slot `s` in the middle of the viewport.
  private let middle = "s.top + s.height / 2 - innerHeight / 2"

  /// The script that answers what `missingRows` reads, as JSON, or `null` while no slot stands
  /// or the page answers no cell: the slot's top and height in the viewport, the cell height,
  /// `innerHeight`, `scrollY`, each drawn row's top in the viewport and its text with its
  /// trailing spaces trimmed, since a row holds every cell of the grid's width, and the drawn
  /// cursor's top in the viewport, `null` with none.
  private static let viewportScript = """
    const logic = window.__wolfInPlace;
    const slot = document.querySelector('.wolf-slot');
    const m = logic ? logic.metrics() : null;
    if (!slot || !m) { return 'null'; }
    const box = slot.getBoundingClientRect();
    const rows = Array.prototype.map.call(slot.querySelectorAll('.wolf-row'), (e) => ({
      top: e.getBoundingClientRect().top,
      text: e.textContent.replace(/ +$/, ''),
    }));
    const c = slot.querySelector('.wolf-cursor');
    return JSON.stringify({
      slotTop: box.top, slotHeight: box.height, cell: m.height, viewport: innerHeight,
      scrollY: window.scrollY, rows, cursorTop: c ? c.getBoundingClientRect().top : null,
    });
    """

  /// One reading of the page's viewport against its slot.
  struct ViewportReading: Decodable {
    /// A drawn row: its top in the viewport and its trimmed text.
    struct Row: Decodable {
      let top: Double
      let text: String
    }
    let slotTop: Double
    let slotHeight: Double
    let cell: Double
    let viewport: Double
    let scrollY: Double
    let rows: [Row]
    /// The drawn cursor's top in the viewport, `nil` with no cursor.
    let cursorTop: Double?

    /// The reading without its rows, for a failure message.
    var summary: String {
      "{slot top \(slotTop), slot height \(slotHeight), cell \(cell), viewport \(viewport),"
        + " scrollY \(scrollY), \(rows.count) rows drawn}"
    }
  }

  // MARK: - Helpers

  /// The text of the source's 1-based line `line`, or `nil` past its end.
  private func text(ofLine line: Int) -> String? {
    Self.lines.indices.contains(line - 1) ? Self.lines[line - 1] : nil
  }

  /// A fixture over `source` whose page has loaded, with the cursor on the block's first row,
  /// core's frame naming the block's unit and the page hiding that unit behind one slot, and
  /// that frame; `nil`, with the test failed as a premise, when any of it does not happen.
  ///
  /// It runs render wakes for `Fixture.settle` before it answers: a present asks the page its
  /// view as a scroll does, so a present of the setup's that came after a test's scroll would
  /// forward the scrolled view in the scroll's stead.
  private func blockFixture(file: StaticString = #filePath, line: UInt = #line) -> (
    Fixture, Fixture.CoreFrame
  )? {
    guard let fixture = Fixture.loaded(source: Self.source, file: file, line: line) else {
      return nil
    }
    guard fixture.moveCursor(to: blockLine, file: file, at: line) else {
      fixture.shutdown()
      return nil
    }
    let want = Int(blockLine)
    var frame: Fixture.CoreFrame?
    let read = fixture.read { reading in
      frame = fixture.coreFrame()
      guard let f = frame, f.first <= want, want <= f.last else { return false }
      return reading.hidden == ["\(f.first)-\(f.last)"] && reading.slots == 1
    }
    guard let frame, frame.first <= want, want <= frame.last,
      read.reading?.hidden == ["\(frame.first)-\(frame.last)"], read.reading?.slots == 1
    else {
      XCTFail(
        "premise: with the cursor on line \(want), core's frame must name the block's unit and"
          + " the page hide it behind one slot; the frame is \(String(describing: frame)) and"
          + " the reading \(read.summary)", file: file, line: line)
      fixture.shutdown()
      return nil
    }
    let longest = Self.lines.map(\.count).max() ?? 0
    guard let grid = fixture.pageGrid(), grid.cols >= longest,
      frame.rows == frame.last - frame.first + 1
    else {
      XCTFail(
        "premise: no row of the block may wrap, so range row r is line first + r: the page's"
          + " grid \(String(describing: fixture.pageGrid())) must hold \(longest) columns and"
          + " the frame \(frame) one row per line", file: file, line: line)
      fixture.shutdown()
      return nil
    }
    fixture.settle()
    return (fixture, frame)
  }

  /// Scrolls `web`'s page to `y`, a JavaScript expression that may read `s`, the page logic's
  /// `slot()`, rounded to a whole pixel, then dispatches a `scroll` event on `document`, and
  /// answers `scrollY` after; `nil`, with the test failed as a premise, when the script fails.
  private func scroll(
    _ web: WKWebView, to y: String, file: StaticString = #filePath, line: UInt = #line
  ) -> Double? {
    let script =
      "const s = window.__wolfInPlace ? window.__wolfInPlace.slot() : null;"
      + " window.scrollTo(0, Math.round(\(y)));"
      + " document.dispatchEvent(new Event('scroll', { bubbles: true }));"
      + " return String(window.scrollY);"
    guard let answer = evaluateInLoadedPage(script, in: web, file: file, line: line),
      let scrolled = Double(answer)
    else { return nil }
    return scrolled
  }

  /// One reading of the pane's page against its slot, with no render wake; `nil` while no slot
  /// stands, and the raw answer or the error.
  private func readViewport(_ fixture: Fixture) -> (reading: ViewportReading?, raw: String) {
    guard let web = fixture.web else { return (nil, "(no web view)") }
    switch runInPage(Self.viewportScript, in: web) {
    case .success(let raw):
      return (try? JSONDecoder().decode(ViewportReading.self, from: Data(raw.utf8)), raw)
    case .failure(let error):
      return (nil, "(\(error))")
    }
  }

  /// Each range row of `frame` whose box in the slot meets the viewport and has no drawn row at
  /// that top holding its source line, described with what is drawn there.
  private func missingRows(_ reading: ViewportReading, _ frame: Fixture.CoreFrame) -> [String] {
    let tolerance = Fixture.tolerance
    var missing: [String] = []
    for r in 0..<frame.rows {
      let top = reading.slotTop + Double(r) * reading.cell
      guard top < reading.viewport - tolerance, top + reading.cell > tolerance else { continue }
      let line = frame.first + r
      let want = text(ofLine: line) ?? ""
      let at = reading.rows.filter { abs($0.top - top) <= tolerance }
      if !at.contains(where: { $0.text == want }) {
        missing.append(
          "row \(r), line \(line), at \(top): \(at.map(\.text).debugDescription) not"
            + " \(want.debugDescription)")
      }
    }
    return missing
  }

  /// Runs render wakes, reading the page after each and handing every reading to `each`, until
  /// every row in its viewport holds its text or `PreviewViewFixture.pageTimeout` passes; answers
  /// the last reading and its missing rows, or why there is no reading.
  private func awaitRows(
    _ fixture: Fixture, _ frame: Fixture.CoreFrame, each: (ViewportReading) -> Void = { _ in }
  ) -> (reading: ViewportReading?, missing: [String]) {
    var last: (reading: ViewportReading?, missing: [String]) = (nil, ["(no reading)"])
    _ = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      let read = readViewport(fixture)
      guard let reading = read.reading else {
        last = (nil, ["no reading: \(read.raw)"])
        return false
      }
      each(reading)
      last = (reading, missingRows(reading, fixture.coreFrame() ?? frame))
      return last.missing.isEmpty
    }
    return last
  }

  /// Runs render wakes for `Fixture.settle`, reading the page after each and handing every
  /// reading to `each`.
  private func sample(_ fixture: Fixture, each: (ViewportReading) -> Void) {
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      fixture.container.onRenderWake()
      if let reading = readViewport(fixture).reading {
        each(reading)
      }
      return false
    }
  }

  /// Why the cursor's row, that of `cursorLine()` in `frame`, is not wholly inside the viewport
  /// of `reading`, within `Fixture.tolerance`; `nil` when it is.
  private func cursorRowOutside(
    _ fixture: Fixture, _ frame: Fixture.CoreFrame, _ reading: ViewportReading
  ) -> String? {
    guard let line = fixture.cursorLine() else { return "the window reports no cursor line" }
    let row = Int(line) - frame.first
    let top = reading.slotTop + Double(row) * reading.cell
    let bottom = top + reading.cell
    let tolerance = Fixture.tolerance
    if top >= -tolerance, bottom <= reading.viewport + tolerance { return nil }
    return "the cursor's line \(line), range row \(row), spans \(top) to \(bottom) in a viewport"
      + " \(reading.viewport) tall"
  }

  /// The asks of the page of window `win` and the views forwarded from it, 0 while it has no
  /// record.
  private func counts(_ fixture: Fixture, _ win: Int64? = nil) -> (asks: Int, forwards: Int) {
    let record = fixture.container.pageViews[win ?? fixture.win]
    return (record?.asks ?? 0, record?.forwards ?? 0)
  }

  // MARK: - ES1

  /// ES1. A scroll to the block's middle has every row in the viewport hold its text, the
  /// cursor's row inside the viewport, and the page still where the scroll left it.
  func testScrollingToTheBlocksMiddleDrawsItsRowsAndScrollsNothing() {
    guard case (let fixture, let frame)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    guard let web = fixture.web, let set = scroll(web, to: middle) else { return }

    var moved: [String] = []
    let check: (ViewportReading) -> Void = { reading in
      if abs(reading.scrollY - set) > Fixture.tolerance {
        moved.append("\(reading.scrollY)")
      }
    }
    let drawn = awaitRows(fixture, frame, each: check)
    var last = drawn.reading
    sample(fixture) {
      check($0)
      last = $0
    }

    XCTAssertEqual(
      drawn.missing, [],
      "after a scroll to the block's middle, \(set) px, every range row in the viewport must hold"
        + " its line once the exchange settles; these do not, the reading being"
        + " \(String(describing: drawn.reading?.summary)). Empty rows are rows of the range"
        + " Neovim's window does not show")
    if let last {
      XCTAssertNil(
        cursorRowOutside(fixture, fixture.coreFrame() ?? frame, last),
        "after a scroll to the block's middle the cursor's row must lie wholly in the viewport;"
          + " the reading is \(last.summary)")
    } else {
      XCTFail("the page answered no reading after the scroll")
    }
    XCTAssertEqual(
      moved, [],
      "the page's scrollY must stay \(set), where the scroll left it, at every wake through the"
        + " exchange and a \(Fixture.settle) s settle; these readings differ")
  }

  // MARK: - ES2

  /// ES2. A scroll past the block's end keeps the slot's height and the page's scroll, and puts
  /// the cursor on the block's last line; a `k` then scrolls the page back to the cursor's row.
  func testScrollingPastTheBlockKeepsTheSlotAndKBringsTheCursorBack() {
    guard case (let fixture, let frame)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    guard let web = fixture.web, let set = scroll(web, to: "Math.ceil(s.top + s.height) + 50")
    else { return }
    guard let start = readViewport(fixture).reading,
      start.slotTop + start.slotHeight <= Fixture.tolerance
    else {
      XCTFail(
        "premise: the scroll to \(set) px must leave the slot wholly above the viewport; the"
          + " reading is \(readViewport(fixture).raw)")
      return
    }

    var moved: [String] = []
    var last = start
    let check: (ViewportReading) -> Void = { reading in
      last = reading
      if abs(reading.scrollY - set) > Fixture.tolerance {
        moved.append("\(reading.scrollY)")
      }
    }
    var line: UInt32?
    let reached = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      if let reading = readViewport(fixture).reading {
        check(reading)
      }
      line = fixture.cursorLine()
      return line == UInt32(frame.last)
    }
    sample(fixture, each: check)
    let now = fixture.coreFrame() ?? frame

    XCTAssertEqual(
      last.slotHeight, Double(now.rows) * last.cell, accuracy: Fixture.tolerance,
      "the slot scrolled out of view must keep the height of core's frame, \(now.rows) rows of"
        + " \(last.cell) px; left is its height. Fewer rows' height is a slot sized to the rows"
        + " Neovim's window shows")
    XCTAssertEqual(
      moved, [],
      "the page's scrollY must stay \(set), where the scroll left it, at every wake through the"
        + " exchange and a \(Fixture.settle) s settle; these readings differ")
    XCTAssertTrue(
      reached,
      "the cursor must reach the block's last line, \(frame.last), once the page is scrolled past"
        + " the block; it reads \(String(describing: line)). A line above it means the slice"
        + " stopped short of the range's end, the first row that no slice moved")
    guard reached else { return }

    fixture.type("k")
    guard fixture.waitForCursorLine(UInt32(frame.last - 1)) else { return }
    var outside: String? = "(no reading)"
    _ = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      guard let reading = readViewport(fixture).reading else { return false }
      last = reading
      outside = cursorRowOutside(fixture, fixture.coreFrame() ?? frame, reading)
      return outside == nil
    }
    XCTAssertNil(
      outside,
      "after `k` the page must scroll the cursor's row into view; the reading is"
        + " \(last.summary). The scroll of \(set) px kept means the page did not follow the cursor")
    XCTAssertLessThan(
      last.scrollY, set,
      "after `k` the page must scroll up from \(set) px, the slot lying above the viewport; left"
        + " is its scrollY")
  }

  // MARK: - ES3

  /// ES3. A scroll over a unit that fits the window, its first row half above the viewport,
  /// moves neither the cursor, core's frame nor Neovim's window, though its view is forwarded.
  func testAUnitThatFitsTakesNoSliceWhenThePageScrolls() {
    guard let fixture = Fixture.loaded(source: EditInPlaceActiveRangeTests.source) else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 3) else { return }
    let bravo = ["Bravo paragraph one", "bravo paragraph two", ""]
    let presented = fixture.read { fixture.presents($0, unit: "3-5", rows: bravo) }
    if let wrong = fixture.notPresented(presented, unit: "3-5", rows: bravo) {
      XCTFail("premise: the page must present the unit 3-5 on line 3; \(wrong)")
      return
    }
    guard let grid = fixture.boundGrid(), let web = fixture.web else {
      XCTFail("premise: the pane must be bound to a grid and host its page")
      return
    }
    fixture.settle()
    let frame = fixture.coreFrame()
    let top = fixture.handle.grid_viewport(grid).topline
    let forwards = counts(fixture).forwards

    guard
      scroll(web, to: "Math.ceil(s.top + window.__wolfInPlace.metrics().height / 2)") != nil
    else { return }
    var now = forwards
    guard
      fixture.base.wake(until: {
        now = counts(fixture).forwards
        return now > forwards
      })
    else {
      XCTFail(
        "premise: the scroll must forward the page's view, so core reads one; the views"
          + " forwarded stay \(now)")
      return
    }
    var moved: [String] = []
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      fixture.container.onRenderWake()
      let line = fixture.cursorLine()
      let current = fixture.coreFrame()
      let topline = fixture.handle.grid_viewport(grid).topline
      if line != 3 || current != frame || topline != top {
        moved.append(
          "cursor line \(String(describing: line)), frame \(String(describing: current)), top"
            + " line \(topline)")
      }
      return false
    }
    XCTAssertEqual(
      moved, [],
      "a view of a unit that fits must take no slice, so the cursor stays on line 3, core's frame"
        + " stays \(String(describing: frame)) and Neovim's top line \(top) at every wake of a"
        + " \(Fixture.settle) s settle; these wakes differ")
  }

  // MARK: - ES4

  /// ES4. One scroll forwards one view, and then the asks and the views forwarded stop, with no
  /// key typed.
  func testOneScrollForwardsOneViewAndTheExchangeSettles() {
    guard case (let fixture, let frame)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    guard let web = fixture.web else { return }
    let before = counts(fixture)

    guard scroll(web, to: middle) != nil else { return }
    let drawn = awaitRows(fixture, frame)
    guard drawn.missing.isEmpty else {
      XCTFail(
        "premise: the scroll must draw every row in the viewport, so the exchange ran; these are"
          + " missing: \(drawn.missing)")
      return
    }
    var seen = counts(fixture)
    var since = Date()
    var changes: [String] = []
    let settled = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      let now = counts(fixture)
      if now != seen {
        changes.append("asks \(now.asks), forwards \(now.forwards)")
        seen = now
        since = Date()
      }
      return Date().timeIntervalSince(since) >= Fixture.settle
    }

    XCTAssertTrue(
      settled,
      "within \(PreviewViewFixture.pageTimeout) s of the scroll a whole \(Fixture.settle) s must"
        + " pass with neither the asks nor the views forwarded changing; from asks"
        + " \(before.asks), forwards \(before.forwards) they read \(changes.suffix(5))")
    XCTAssertEqual(
      seen.forwards - before.forwards, 1,
      "one scroll must forward one view, the slice's frame answering the same view again; left is"
        + " the views forwarded since the scroll, from \(before.forwards) to \(seen.forwards)")
  }

  // MARK: - ES5

  /// ES5. A preview of the source beside the pane is asked its pager's view, and no
  /// edit-in-place view, when its page scrolls.
  ///
  /// The preview's window can host an edit-in-place page for a moment as the split opens, so the
  /// test compares the preview's asks across its scroll rather than asking for no record.
  func testAPreviewBesideThePaneIsAskedItsPagersViewAlone() {
    guard case (let fixture, _)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let probePath = fixture.probePath
    container.previewInOtherPane()
    var other: Int64 = 0
    let previewed = fixture.base.wake(until: {
      other = 0
      // `previews()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.previews()
      where row.win() != fixture.win && row.source_path().toString() == probePath {
        other = row.win()
      }
      return other != 0
    })
    guard previewed, container.activeWin == fixture.win else {
      XCTFail(
        "premise: Preview in Another Pane must preview probe.md in a window other than"
          + " \(fixture.win), leaving that one active; found window \(other), the active one"
          + " being \(container.activeWin)")
      return
    }
    guard
      waitForLoadedPage(
        of: other, in: container, live: fixture.base.live, file: #filePath, line: #line),
      let preview = container.previewWebViews[other], let page = fixture.web
    else { return }
    fixture.settle()

    let asks = counts(fixture).asks
    guard scroll(page, to: middle) != nil else { return }
    var now = asks
    guard
      fixture.base.wake(until: {
        now = counts(fixture).asks
        return now > asks
      })
    else {
      XCTFail(
        "premise: a scroll of the edit-in-place page must ask it its view, or the preview's"
          + " count below proves nothing; its asks stay \(now)")
      return
    }
    fixture.settle()
    let pagerAsks = { container.pagerViews[other]?.asks ?? 0 }
    let before = (pager: pagerAsks(), page: counts(fixture, other).asks)
    guard let scrolled = scroll(preview, to: "innerHeight"), scrolled > 0 else {
      XCTFail("premise: the preview's page must scroll down")
      return
    }
    var pager = before.pager
    _ = fixture.base.wake(until: {
      pager = pagerAsks()
      return pager > before.pager
    })
    fixture.settle()
    XCTAssertGreaterThan(
      pagerAsks(), before.pager,
      "a scroll of the preview's page, window \(other), must ask it its pager's view; left is"
        + " its pager asks after the scroll and a \(Fixture.settle) s settle, right those before")
    XCTAssertEqual(
      counts(fixture, other).asks, before.page,
      "a scroll of the preview's page, window \(other), must ask it no edit-in-place view; left"
        + " is its edit-in-place asks after the scroll and a \(Fixture.settle) s settle, right"
        + " those before")
  }

  // MARK: - ES6

  /// ES6. A jump to a line inside the block, from its middle, draws every row in the viewport
  /// the page follows the cursor to.
  func testAJumpInsideTheBlockDrawsTheRowsThePageFollowsTo() {
    guard case (let fixture, let frame)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    guard let web = fixture.web, scroll(web, to: middle) != nil else { return }
    let drawn = awaitRows(fixture, frame)
    guard drawn.missing.isEmpty else {
      XCTFail(
        "premise: the scroll to the block's middle must draw every row in the viewport; these are"
          + " missing: \(drawn.missing)")
      return
    }

    fixture.base.typeEx("call cursor(115, 1)")
    guard fixture.waitForCursorLine(115) else { return }
    let after = awaitRows(fixture, frame)
    XCTAssertEqual(
      after.missing, [],
      "after a jump to line 115 every range row in the viewport the page follows the cursor to"
        + " must hold its line once the exchange settles; these do not, the reading being"
        + " \(String(describing: after.reading?.summary))")
  }

  // MARK: - ES7

  /// ES7. A change of the pane's height that keeps its grid's size forwards the view of the new
  /// height.
  ///
  /// The height moves to the whole number of points nearest the middle of the heights whose
  /// rows of cells, `ceil(innerHeight / h)`, are the page's now, so the grid it fits stays.
  func testAHeightChangeThatKeepsTheGridForwardsTheNewHeight() {
    guard case (let fixture, _)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    let win = fixture.win
    let measure = "return JSON.stringify([innerHeight, window.__wolfInPlace.metrics().height]);"
    guard let page = fixture.pageGrid(), let grid = fixture.gridCells(),
      let answer = fixture.evaluateInPage(measure),
      let pair = try? JSONDecoder().decode([Double].self, from: Data(answer.utf8)), pair.count == 2,
      fixture.container.pageViews[win]?.forwarded != nil
    else {
      XCTFail(
        "premise: the page must answer its grid, its height and its cell, and a view must have"
          + " been forwarded; the grid reads \(String(describing: fixture.pageGrid()))")
      return
    }
    let (height, cell) = (pair[0], pair[1])
    let cells = (height / cell).rounded(.up)
    var target = ((cells - 0.5) * cell).rounded()
    if target == height {
      target -= 1
    }
    let delta = height - target
    let size = TerminalViewFixture.windowSize
    fixture.window.setContentSize(NSSize(width: size.width, height: size.height - delta))
    defer { fixture.window.setContentSize(size) }

    var inner = height
    guard
      fixture.base.wake(until: {
        inner = fixture.evaluateInPage("return String(innerHeight);").flatMap(Double.init) ?? height
        return inner != height
      })
    else {
      XCTFail("premise: the page's innerHeight must change from \(height) with the window")
      return
    }
    fixture.settle()
    guard fixture.pageGrid() == page, fixture.gridCells() == grid else {
      XCTFail(
        "premise: a height of \(inner) px, from \(height) px, with cells \(cell) px tall must keep"
          + " the page's grid \(page) and Neovim's \(grid); they read"
          + " \(String(describing: fixture.pageGrid())) and"
          + " \(String(describing: fixture.gridCells()))")
      return
    }
    let want = inner / cell
    var forwarded: Double?
    let reached = fixture.base.wake(until: {
      forwarded = fixture.container.pageViews[win]?.forwarded.flatMap { view in
        let object = try? JSONSerialization.jsonObject(with: Data(view.utf8)) as? [String: Any]
        return (object?["height"] as? NSNumber)?.doubleValue
      }
      return forwarded.map { abs($0 - want) <= 1e-6 } ?? false
    })
    XCTAssertTrue(
      reached,
      "after the page's height went from \(height) px to \(inner) px with its grid kept, the view"
        + " forwarded must carry its new height, \(want) cells; it carries"
        + " \(String(describing: forwarded)), \(height / cell) being the old height")
  }

  // MARK: - ES8

  /// The navigation ES8 and ES11 mark the page's full load in flight with. It lives for the whole
  /// process: a bare `WKNavigation` released from `previewNavigations` crashed the test process
  /// (exit 139), and one a `static let` keeps alive did not.
  private static let inFlight = WKNavigation()

  /// ES8. A page whose full load is in flight is asked no view.
  func testAPageWithAFullLoadInFlightIsAskedNothing() {
    guard case (let fixture, _)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    guard container.previewNavigations[win] == nil, container.pageViews[win]?.asking != true
    else {
      XCTFail(
        "premise: the settled page must have no full load in flight and no ask out; the"
          + " navigation reads \(String(describing: container.previewNavigations[win])), the asks"
          + " \(String(describing: container.pageViews[win]))")
      return
    }
    let before = counts(fixture).asks

    container.previewNavigations[win] = Self.inFlight
    container.askPageView(win: win)
    let during = counts(fixture).asks
    _ = LiveCore.spin(timeout: PreviewViewFixture.pageTimeout) {
      container.pageViews[win]?.asking != true
    }
    container.previewNavigations[win] = nil
    let after = counts(fixture).asks
    container.askPageView(win: win)
    guard counts(fixture).asks == after + 1 else {
      XCTFail(
        "premise: with no full load in flight the same call must ask the page its view, raising"
          + " its asks from \(after); they read \(counts(fixture).asks)")
      return
    }
    XCTAssertEqual(
      during, before,
      "a page with a full load in flight must be asked nothing; left is its asks after the call,"
        + " right those before")
  }

  // MARK: - ES11

  /// ES11. A page whose full load is in flight is presented nothing: the presentation would land
  /// in the page that load replaces (specs/edit-in-place.md#presenting-frames).
  func testAPageWithAFullLoadInFlightIsPresentedNothing() {
    guard case (let fixture, _)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    guard container.previewNavigations[win] == nil, container.presentedFrames[win] != nil else {
      XCTFail(
        "premise: the settled page must have no full load in flight and a presentation; the"
          + " navigation reads \(String(describing: container.previewNavigations[win])), the"
          + " presentation \(String(describing: container.presentedFrames[win]))")
      return
    }

    container.presentedFrames[win] = nil
    container.previewNavigations[win] = Self.inFlight
    container.presentPageFrames(container.hostedPages())
    let during = container.presentedFrames[win]
    container.previewNavigations[win] = nil
    container.presentPageFrames(container.hostedPages())
    guard container.presentedFrames[win] != nil else {
      XCTFail(
        "premise: with no full load in flight the same call must present the page its window's"
          + " frame, but the container records no presentation for it, so the call tells no"
          + " page in flight from one with nothing to present")
      return
    }
    XCTAssertNil(
      during,
      "a page with a full load in flight must be presented nothing, but the container recorded"
        + " a presentation handed to it: \(String(describing: during))")
  }

  // MARK: - ES9

  /// What the presentation the container last handed the pane's page holds of the cursor: its
  /// row, or that it holds none, or that the page was handed none.
  private func handedCursor(_ fixture: Fixture) -> String {
    guard let handed = fixture.container.presentedFrames[fixture.win] else {
      return "the page was handed no presentation"
    }
    let object = (try? JSONSerialization.jsonObject(with: Data(handed.utf8))) as? [String: Any]
    guard let cursor = object?["cursor"] as? [String: Any] else {
      return "the presentation the page was handed holds no cursor"
    }
    return "the presentation the page was handed holds the cursor at row \(cursor["row"] ?? "?")"
  }

  /// ES9. Holding `j` down the block from its first row, every reading of the page taken after a
  /// render wake that shows the slot draws the cursor, and text in the row at the cursor's top,
  /// while the cursor reaches the window's last row with rows of the range below it. It prints
  /// how many readings showed the slot, how many of those drew no cursor, and the page grid's
  /// rows; at least as many readings as those rows must show the slot, as a premise.
  func testHoldingJDownTheBlockDrawsTheCursorAndItsRowAtEveryWake() {
    guard case (let fixture, _)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    guard let page = fixture.pageGrid(), let grid = fixture.gridCells() else {
      XCTFail(
        "premise: the page must answer its grid and the pane hold Neovim's; they read"
          + " \(String(describing: fixture.pageGrid())) and"
          + " \(String(describing: fixture.gridCells()))")
      return
    }
    var blank: [String] = []
    var judged = 0
    var cursorless = 0
    var atEdge = false
    for n in 1...(page.rows + 10) {
      fixture.type("j")
      guard fixture.waitForCursorLine(blockLine + UInt32(n)) else { return }
      fixture.container.onRenderWake()
      if let frame = fixture.coreFrame(), let line = fixture.cursorLine(),
        Int(line) - frame.first - frame.anchor == grid.rows - 1,
        frame.anchor + grid.rows < frame.rows
      {
        atEdge = true
      }
      guard let reading = readViewport(fixture).reading else { continue }
      judged += 1
      guard let top = reading.cursorTop else {
        cursorless += 1
        blank.append(
          "after j \(n), on line \(Int(blockLine) + n), the page drew no cursor, and"
            + " \(handedCursor(fixture)), in \(reading.summary)")
        continue
      }
      let at = reading.rows.filter { abs($0.top - top) <= Fixture.tolerance }
      if !at.contains(where: { !$0.text.isEmpty }) {
        blank.append(
          "after j \(n), on line \(Int(blockLine) + n), the rows at the cursor's top \(top) read"
            + " \(at.map(\.text).debugDescription) in \(reading.summary)")
      }
    }
    print(
      "EditInPlaceScrollTests ES9 readings: \(judged) showed the slot, \(cursorless) of them drew"
        + " no cursor, of a page grid of \(page.rows) rows")
    guard atEdge, judged >= page.rows else {
      XCTFail(
        "premise: some j must put the cursor on the window's last row, \(grid.rows - 1), with rows"
          + " of the range below it, and at least as many readings as the page's grid has rows,"
          + " \(page.rows), must show the slot, so a page that lost its slot on most wakes is"
          + " judged and not skipped; the first happened: \(atEdge), and \(judged) readings"
          + " showed the slot")
      return
    }
    XCTAssertEqual(
      blank, [],
      "every reading after a wake through \(page.rows + 10) j's down the block that shows the slot"
        + " must draw the cursor and the cursor's row with its text, within \(Fixture.tolerance) px"
        + " of the cursor's top; of \(judged) such readings, these drew no cursor, no row there or"
        + " an empty one")
  }

  // MARK: - ES10

  /// The body version the view last forwarded from the pane's page names, `nil` while none was
  /// forwarded.
  private func forwardedVersion(_ fixture: Fixture) -> UInt64? {
    guard let view = fixture.container.pageViews[fixture.win]?.forwarded,
      let object = try? JSONSerialization.jsonObject(with: Data(view.utf8)) as? [String: Any],
      let frame = object["frame"] as? [String: Any]
    else { return nil }
    return (frame["version"] as? NSNumber)?.uint64Value
  }

  /// ES10. After `open_preview()` then `edit_in_place()`, the view the page forwards names a newer
  /// body version than the one it named before.
  func testAKindChangeRoundTripNamesANewerBodyInThePagesView() {
    guard case (let fixture, let frame)? = blockFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let win = fixture.win
    guard let v1 = forwardedVersion(fixture) else {
      XCTFail(
        "premise: the settled page must have forwarded a view naming a body version; the"
          + " records read \(String(describing: fixture.container.pageViews[win]))")
      return
    }

    let scratch = handle.open_preview()
    guard scratch > 0, fixture.waitForPage() else {
      XCTFail("premise: open_preview() must show the pane's preview; it answered \(scratch)")
      return
    }
    fixture.settle()
    guard fixture.container.pageViews[win] == nil else {
      XCTFail(
        "premise: once the pane shows its preview the container must hold no view record for"
          + " window \(win), so the view after the round trip is forwarded again; it holds"
          + " \(String(describing: fixture.container.pageViews[win]))")
      return
    }

    let changed = handle.edit_in_place()
    let unit = "\(frame.first)-\(frame.last)"
    guard changed, fixture.waitForPage() else {
      XCTFail("premise: edit_in_place() must bring the pane back in place; it answered \(changed)")
      return
    }
    let back = fixture.read { $0.hidden == [unit] && $0.slots == 1 }
    guard back.reading?.hidden == [unit], back.reading?.slots == 1 else {
      XCTFail(
        "premise: back in place, the page must hide exactly \(unit) behind one slot; the reading"
          + " is \(back.summary)")
      return
    }
    fixture.settle()
    var v2: UInt64?
    guard
      fixture.base.wake(until: {
        v2 = forwardedVersion(fixture)
        return v2 != nil
      }), let v2
    else {
      XCTFail("premise: back in place, the page must forward a view naming a body version")
      return
    }
    print("ES10 readings: the view names body version \(v1) before the round trip, \(v2) after")
    XCTAssertGreaterThan(
      v2, v1,
      "after open_preview() then edit_in_place(), the page's view must name a newer body than the"
        + " one before; left is the version it names after the round trip, right before. Equal"
        + " versions mean the round trip kept the body the page showed")
  }
}

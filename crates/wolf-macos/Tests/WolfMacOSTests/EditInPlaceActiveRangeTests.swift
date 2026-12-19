// The active range of an edit-in-place page, hosted in a real web view over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The active range of the page of an edit pane that edits in place
/// (`specs/markdown-stylesheet.md#active-range`): the page hides the unit that holds the window's
/// cursor line behind an empty slot as tall as the unit's source lines in editor cells, retargets
/// as the cursor moves between units, and a preview's page has none. Each test builds an
/// `EditInPlaceViewFixture` over `source`, waits for its page, and polls the page's reading with
/// render wakes, which run the container's activation pass.
///
/// A reading is `slot`, the box `window.__wolfInPlace.slot()` answers or `null`; `hidden`, the
/// `data-wolf-unit` of each tagged element whose computed `display` is `none`; `scroll`, how far
/// the root's top sits above the viewport's; `viewport`, `innerHeight`; and `slots`, the count of
/// `.wolf-slot` elements. A height compares within 1/32 px of the one asked, since WebKit lays a
/// height out in 1/64 px units, and so does a slot's edge against the viewport's.
///
/// | ID | Test |
/// | --- | --- |
/// | IA1 | `testThePageHidesTheCursorsUnitBehindASlot` |
/// | IA2 | `testMovingTheCursorIntoAnotherUnitRetargets` |
/// | IA3 | `testMovingWithinAUnitChangesNothing` |
/// | IA4 | `testAnEditThatAddsALineGrowsTheSlot` |
/// | IA5 | `testAPreviewOfThePaneHasNothingActive` |
/// | IA6 | `testAPreviewBesideThePaneHasNothingActive` |
/// | IA7 | `testFlippingThePanePlainAndBackActivatesTheCursorsUnit` |
@MainActor
final class EditInPlaceActiveRangeTests: XCTestCase {

  /// The source every test edits, ending in a newline. Its units, written out by hand: `1-2`,
  /// `3-5`, `6-7`, `8-9`, a filler's `(8+2k)-(9+2k)` for k from 1 to 60, and `130-130`.
  static let source: String = {
    var lines = [
      "# Alpha heading", "", "Bravo paragraph one", "bravo paragraph two", "", "Charlie paragraph",
      "", "## Delta heading", "",
    ]
    for k in 1...60 {
      lines += [String(format: "Filler paragraph %02d.", k), ""]
    }
    lines.append("Zulu paragraph")
    return lines.joined(separator: "\n") + "\n"
  }()

  /// The script that answers the page's reading, as JSON.
  private let readingScript = """
    const logic = window.__wolfInPlace;
    const hidden = Array.prototype.filter.call(
      document.querySelectorAll('[data-wolf-unit]'),
      (e) => getComputedStyle(e).display === 'none'
    ).map((e) => e.getAttribute('data-wolf-unit'));
    return JSON.stringify({
      slot: logic ? logic.slot() : null,
      hidden,
      scroll: -document.documentElement.getBoundingClientRect().top,
      viewport: innerHeight,
      slots: document.querySelectorAll('.wolf-slot').length,
    });
    """

  /// How far a height or an edge may stray from the one asked, in CSS pixels.
  private let tolerance = 1.0 / 32

  /// How long a move that must change nothing is given to change something anyway.
  private let settle: TimeInterval = 1.5

  /// One reading of a page.
  private struct Reading: Decodable {
    struct Box: Decodable {
      let top: Double
      let left: Double
      let width: Double
      let height: Double
    }
    let slot: Box?
    let hidden: [String]
    let scroll: Double
    let viewport: Double
    let slots: Int
  }

  // MARK: - Helpers

  /// An `EditInPlaceViewFixture` over `source` whose page has loaded; `nil`, with the test
  /// failed, when either does not happen. The caller shuts the fixture down.
  private func loadedFixture(file: StaticString = #filePath, line: UInt = #line)
    -> EditInPlaceViewFixture?
  {
    guard let fixture = EditInPlaceViewFixture(source: Self.source, file: file, line: line) else {
      return nil
    }
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// `raw` decoded as a reading, or `nil` when it is none, as when the script failed.
  private func decode(_ raw: String) -> Reading? {
    try? JSONDecoder().decode(Reading.self, from: Data(raw.utf8))
  }

  /// Runs render wakes, reading the pane's page after each, until the reading satisfies `done`
  /// or `PreviewViewFixture.pageTimeout` passes; answers the last reading and its raw text.
  private func read(_ fixture: EditInPlaceViewFixture, until done: (Reading) -> Bool) -> (
    reading: Reading?, raw: String
  ) {
    let raw = fixture.answer(readingScript) { decode($0).map(done) ?? false }
    return (decode(raw), raw)
  }

  /// One reading of `web`'s page, with no render wake; `nil`, with the test failed, when the
  /// script answers none.
  private func readOnce(
    _ web: WKWebView, file: StaticString = #filePath, line: UInt = #line
  ) -> (reading: Reading?, raw: String) {
    let raw = evaluateInLoadedPage(readingScript, in: web, file: file, line: line) ?? ""
    return (decode(raw), raw)
  }

  /// The height of one editor cell, in CSS pixels.
  private func cellHeight(_ fixture: EditInPlaceViewFixture) -> Double {
    Double(fixture.container.metrics.cellHeight)
  }

  /// Whether `reading` hides exactly the unit `unit` behind one slot `cells` cells tall.
  private func shows(
    _ reading: Reading, unit: String, cells: Double, _ fixture: EditInPlaceViewFixture
  ) -> Bool {
    guard reading.hidden == [unit], reading.slots == 1, let slot = reading.slot else {
      return false
    }
    return abs(slot.height - cells * cellHeight(fixture)) <= tolerance
  }

  /// Asserts that `read` hides exactly `unit` behind one slot `cells` cells tall, after `what`.
  private func assertShows(
    _ read: (reading: Reading?, raw: String), unit: String, cells: Double, after what: String,
    _ fixture: EditInPlaceViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) {
    let want = cells * cellHeight(fixture)
    XCTAssertEqual(
      read.reading?.hidden, [unit],
      "after \(what) the page must hide exactly the unit \(unit), the cursor's; the reading is"
        + " \(read.raw). [] means no unit is active; another unit means the cursor's line was"
        + " looked up in another table or not sent; a nil reading means the script failed",
      file: file, line: line)
    XCTAssertEqual(
      read.reading?.slots, 1,
      "after \(what) the page must hold one slot; the reading is \(read.raw)", file: file,
      line: line)
    let height = read.reading?.slot?.height
    XCTAssertTrue(
      height.map { abs($0 - want) <= tolerance } ?? false,
      "after \(what) the slot must be \(cells) cells of \(cellHeight(fixture)) px, \(want) px,"
        + " within \(tolerance) px; it reads \(String(describing: height)), nil meaning no slot."
        + " The reading is \(read.raw)", file: file, line: line)
  }

  /// Runs render wakes until the window's `in_place()` row reads cursor line `want`; fails the
  /// test with a `premise:` message and answers `false` when it never does.
  private func waitForCursorLine(
    _ want: UInt32, _ fixture: EditInPlaceViewFixture, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    var seen: UInt32?
    let reached = fixture.base.wake(until: {
      seen = fixture.cursorLine()
      return seen == want
    })
    if !reached {
      XCTFail(
        "premise: window \(fixture.win)'s in_place() row must read cursor line \(want); it reads"
          + " \(String(describing: seen))", file: file, line: line)
    }
    return reached
  }

  /// Moves the cursor to `line`, column 1, and waits for the row to report it.
  private func moveCursor(
    to line: UInt32, _ fixture: EditInPlaceViewFixture, file: StaticString = #filePath,
    at callLine: UInt = #line
  ) -> Bool {
    fixture.base.typeEx("call cursor(\(line), 1)")
    return waitForCursorLine(line, fixture, file: file, line: callLine)
  }

  // MARK: - IA1

  /// IA1. On arrival, with the cursor on line 1, the page hides the heading's unit `1-2` behind
  /// a slot of 2 cells.
  func testThePageHidesTheCursorsUnitBehindASlot() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard waitForCursorLine(1, fixture) else { return }
    let arrival = read(fixture) { shows($0, unit: "1-2", cells: 2, fixture) }
    assertShows(arrival, unit: "1-2", cells: 2, after: "the page's arrival", fixture)
  }

  // MARK: - IA2

  /// IA2. A move into another unit hides that unit and shows the one left; a move to the end
  /// scrolls just enough to show the slot whole.
  func testMovingTheCursorIntoAnotherUnitRetargets() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard waitForCursorLine(1, fixture) else { return }
    let arrival = read(fixture) { shows($0, unit: "1-2", cells: 2, fixture) }
    assertShows(arrival, unit: "1-2", cells: 2, after: "the page's arrival", fixture)

    guard moveCursor(to: 6, fixture) else { return }
    let charlie = read(fixture) { shows($0, unit: "6-7", cells: 2, fixture) }
    assertShows(charlie, unit: "6-7", cells: 2, after: "a move to line 6", fixture)

    guard moveCursor(to: 130, fixture) else { return }
    let tolerance = self.tolerance
    let inView: (Reading) -> Bool = { reading in
      guard let slot = reading.slot else { return false }
      return reading.scroll <= slot.top + tolerance
        && slot.top + slot.height <= reading.scroll + reading.viewport + tolerance
    }
    let zulu = read(fixture) { shows($0, unit: "130-130", cells: 1, fixture) && inView($0) }
    assertShows(zulu, unit: "130-130", cells: 1, after: "a move to line 130", fixture)
    XCTAssertTrue(
      zulu.reading.map(inView) ?? false,
      "after a move to line 130 the slot must be wholly in view, its top at or below the scroll"
        + " position and its bottom at or above the scroll position plus the viewport, within"
        + " \(tolerance) px; the reading is \(zulu.raw)")
  }

  // MARK: - IA3

  /// IA3. A move within the active unit changes nothing: the page keeps the scroll position a
  /// person left it at, with the unit's slot out of view, and the same unit hidden.
  func testMovingWithinAUnitChangesNothing() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard moveCursor(to: 3, fixture) else { return }
    let bravo = read(fixture) { shows($0, unit: "3-5", cells: 3, fixture) }
    assertShows(bravo, unit: "3-5", cells: 3, after: "a move to line 3", fixture)
    guard bravo.reading?.slot != nil, let web = fixture.web else { return }
    // A cursor follow is debounced, so the settle runs any follow of line 3 before the scroll it
    // would undo, and a follow of line 4 fails the check below rather than the premise.
    _ = fixture.base.live.waitFor(timeout: settle) {
      fixture.container.onRenderWake()
      return false
    }

    _ = fixture.evaluateInPage(
      "const s = window.__wolfInPlace.slot();"
        + " window.scrollTo(0, Math.ceil(s.top + s.height) + 50); return '';")
    let before = readOnce(web)
    guard let start = before.reading, let slot = start.slot else { return }
    guard slot.top + slot.height <= start.scroll else {
      XCTFail(
        "premise: the scroll must leave the slot of 3-5 wholly above the viewport, so a scroll"
          + " to show it would move the page; the reading is \(before.raw)")
      return
    }

    guard moveCursor(to: 4, fixture) else { return }
    var moved: [String] = []
    _ = fixture.base.live.waitFor(timeout: settle) {
      fixture.container.onRenderWake()
      let now = readOnce(web)
      if now.reading?.scroll != start.scroll || now.reading?.hidden != ["3-5"] {
        moved.append(now.raw)
      }
      return false
    }
    XCTAssertTrue(
      moved.isEmpty,
      "a move from line 3 to line 4, within the unit 3-5, must change nothing through a \(settle)"
        + " s settle: the scroll stays \(start.scroll) and 3-5 stays the hidden unit. The readings"
        + " that differ are \(moved); a scroll back to the slot means the unit was sent again, and"
        + " a scroll up means the page followed the cursor's hidden marker")
  }

  // MARK: - IA4

  /// IA4. An edit that adds a line to the active unit grows its slot by a cell once the body
  /// with the line arrives.
  func testAnEditThatAddsALineGrowsTheSlot() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard moveCursor(to: 6, fixture) else { return }
    let before = read(fixture) { shows($0, unit: "6-7", cells: 2, fixture) }
    assertShows(before, unit: "6-7", cells: 2, after: "a move to line 6", fixture)

    fixture.base.typeEx("call append(6, 'Charlie added line')")
    let grown = read(fixture) { shows($0, unit: "6-8", cells: 3, fixture) }
    guard waitForCursorLine(6, fixture) else { return }
    assertShows(
      grown, unit: "6-8", cells: 3, after: "appending a line after line 6, in the unit 6-7",
      fixture)
  }

  // MARK: - IA5

  /// IA5. Preview over the pane keeps its page and releases the active range.
  func testAPreviewOfThePaneHasNothingActive() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    guard waitForCursorLine(1, fixture) else { return }
    let arrival = read(fixture) { shows($0, unit: "1-2", cells: 2, fixture) }
    assertShows(arrival, unit: "1-2", cells: 2, after: "the page's arrival", fixture)
    _ = fixture.evaluateInPage("document.documentElement.dataset.iaKept = '1'; return '';")

    container.openPreview()
    guard fixture.base.wake(until: { container.pageKinds[win] == .preview }) else {
      XCTFail(
        "premise: Preview over the pane must make window \(win)'s page a preview's; its kind"
          + " reads \(String(describing: container.pageKinds[win]))")
      return
    }
    let released = read(fixture) { $0.slots == 0 && $0.hidden.isEmpty && $0.slot == nil }
    XCTAssertEqual(
      released.reading?.hidden, [],
      "a preview's page must hide no unit; the reading is \(released.raw). 1-2 hidden means the"
        + " range was never deactivated")
    XCTAssertEqual(
      released.reading?.slots, 0,
      "a preview's page must hold no slot; the reading is \(released.raw)")
    XCTAssertTrue(
      released.reading != nil && released.reading?.slot == nil,
      "a preview's page logic must answer no slot; the reading is \(released.raw)")
    let kept = fixture.evaluateInPage(
      "return document.documentElement.dataset.iaKept ?? '';")
    XCTAssertEqual(
      kept, "1",
      "premise: the page must not reload when the pane turns preview, or the assertions above"
        + " read a fresh page that never had a range; the mark reads"
        + " \(String(describing: kept))")
  }

  // MARK: - IA6

  /// IA6. A preview of the same source in another pane has nothing active, while the in-place
  /// page keeps its cursor's unit hidden.
  func testAPreviewBesideThePaneHasNothingActive() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let probePath = fixture.probePath
    guard waitForCursorLine(1, fixture) else { return }

    container.previewInOtherPane()
    var other: Int64 = 0
    var cursorLine: UInt32 = 0
    let previewed = fixture.base.wake(until: {
      other = 0
      // `previews()` yields borrowed refs valid only in the loop body, so copy the scalars out.
      for row in handle.previews()
      where row.win() != fixture.win && row.source_path().toString() == probePath {
        other = row.win()
        cursorLine = row.source_cursor_line()
      }
      return other != 0 && cursorLine > 0
    })
    guard previewed else {
      XCTFail(
        "premise: Preview in Another Pane must preview probe.md in a window other than"
          + " \(fixture.win), its row carrying the source's cursor line, so the preview's page"
          + " has a cursor whose unit it could show; found window \(other) at line \(cursorLine)")
      return
    }
    guard
      waitForLoadedPage(
        of: other, in: container, live: fixture.base.live, file: #filePath, line: #line),
      let web = container.previewWebViews[other]
    else { return }

    var active: [String] = []
    _ = fixture.base.live.waitFor(timeout: settle) {
      container.onRenderWake()
      let now = readOnce(web)
      if now.reading?.slots != 0 || now.reading?.hidden != [] {
        active.append(now.raw)
      }
      return false
    }
    XCTAssertTrue(
      active.isEmpty,
      "the preview in window \(other) must hide no unit and hold no slot through a \(settle) s"
        + " settle, though its row carries cursor line \(cursorLine); the readings that do are"
        + " \(active)")
    let inPlace = read(fixture) { shows($0, unit: "1-2", cells: 2, fixture) }
    assertShows(inPlace, unit: "1-2", cells: 2, after: "a preview opened beside the pane", fixture)
  }

  // MARK: - IA7

  /// IA7. Flipping the pane plain and back, with the cursor moved meanwhile, gives the page its
  /// cursor's unit.
  func testFlippingThePanePlainAndBackActivatesTheCursorsUnit() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    guard moveCursor(to: 3, fixture) else { return }
    let bravo = read(fixture) { shows($0, unit: "3-5", cells: 3, fixture) }
    assertShows(bravo, unit: "3-5", cells: 3, after: "a move to line 3", fixture)

    container.toggleEditInPlace()
    guard fixture.base.wake(until: { container.previewWebViews[win] == nil }) else {
      XCTFail("premise: the pane turned plain must leave its page")
      return
    }
    fixture.base.typeEx("call cursor(6, 1)")
    container.toggleEditInPlace()
    guard waitForCursorLine(6, fixture), fixture.waitForPage() else { return }
    let charlie = read(fixture) { shows($0, unit: "6-7", cells: 2, fixture) }
    assertShows(
      charlie, unit: "6-7", cells: 2, after: "a flip to plain, a move to line 6 and a flip back",
      fixture)
  }
}

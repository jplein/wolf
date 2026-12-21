// Vim's scroll commands in an edit-in-place page, through a live core and a real web view.

import AppKit
import WebKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// Vim's scroll commands in the page of an edit pane that edits in place
/// (`specs/edit-in-place.md#vims-scroll-commands`), one test for each row of its table: `zt`
/// scrolls the page, `<C-d>` moves the page and the cursor, and `L` moves the cursor to the
/// viewport's bottom.
///
/// Each test builds an `EditInPlaceViewFixture` over `source`, moves the cursor onto a
/// paragraph, waits for the page to present that paragraph's unit, then runs render wakes for
/// `Fixture.settle`, so the view the page answers after it presents reaches Neovim before the
/// test types its key. Paragraph `k` stands on line `2k - 1`, and its unit is `(2k-1)-(2k)`.
///
/// A reading names the unit the page shows at a height of its viewport by the rule the page's
/// view names it by (`specs/markdown-stylesheet.md#the-view`): of the unit's displayed boxes and
/// the slot, the one whose top is least among those whose bottom lies below the height. The
/// viewport's rows are the `floor(innerHeight / cell)` whole cells from its top.
///
/// | ID | Test |
/// | --- | --- |
/// | EK1 | `testZtPutsTheCursorsRowAtTheViewportsTop` |
/// | EK2 | `testCtrlDMovesThePageAndTheCursorIntoARawUnit` |
/// | EK3 | `testLPutsTheCursorInTheUnitDrawnAtTheViewportsBottom` |
@MainActor
final class EditInPlaceScrollCommandTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The source every test edits: 80 one-line paragraphs, each followed by a blank line but the
  /// last, so each key has room below it, ending in a newline.
  static let source: String =
    (1...80).map { String(format: "Scroll paragraph %02d.", $0) }.joined(separator: "\n\n") + "\n"

  /// The script that answers a reading as JSON: `metrics()`'s cell height, `innerHeight`,
  /// `scrollY`, the root's `scrollHeight`, the hidden units, the drawn cursor's top in the
  /// viewport, and the units the page shows at the middle of the viewport's last whole row and of
  /// the row two above it, by the rule the type's doc gives.
  private static let readingScript = """
    const logic = window.__wolfInPlace;
    const m = logic ? logic.metrics() : null;
    const first = document.body.firstChild;
    const key = first && first.nodeType === Node.ELEMENT_NODE
      ? first.getAttribute('data-wolf-key') : null;
    const unitOf = (e) => {
      const r = /^(\\d+-\\d+) (\\S+)$/.exec(e.getAttribute('data-wolf-unit'));
      return r && r[2] === key ? r[1] : null;
    };
    const tagged = Array.prototype.filter.call(
      document.querySelectorAll('[data-wolf-unit]'), (e) => unitOf(e) !== null
    );
    const hidden = tagged.filter((e) => getComputedStyle(e).display === 'none').map(unitOf);
    const boxes = tagged.filter((e) => getComputedStyle(e).display !== 'none').map((e) => {
      const r = e.getBoundingClientRect();
      return { unit: unitOf(e), top: r.top, bottom: r.bottom };
    });
    const slot = document.querySelector('.wolf-slot');
    if (slot && hidden.length === 1) {
      const r = slot.getBoundingClientRect();
      boxes.push({ unit: hidden[0], top: r.top, bottom: r.bottom });
    }
    const shownAt = (y) => {
      let best = null;
      for (const b of boxes) {
        if (b.bottom > y && (best === null || b.top < best.top)) { best = b; }
      }
      return best ? best.unit : null;
    };
    const cursor = slot ? slot.querySelector('.wolf-cursor') : null;
    const n = m ? Math.max(1, Math.floor(innerHeight / m.height)) : 0;
    return JSON.stringify({
      cell: m ? m.height : null,
      viewport: innerHeight,
      scrollY: window.scrollY,
      scrollHeight: document.documentElement.scrollHeight,
      hidden,
      cursorTop: cursor ? cursor.getBoundingClientRect().top : null,
      bottom: m ? shownAt((n - 0.5) * m.height) : null,
      higher: m ? shownAt((n - 2.5) * m.height) : null,
    });
    """

  /// One reading, as `readingScript` answers it.
  struct Reading: Decodable {
    let cell: Double?
    let viewport: Double
    let scrollY: Double
    let scrollHeight: Double
    let hidden: [String]
    let cursorTop: Double?
    let bottom: String?
    let higher: String?

    /// The reading for a failure message.
    var summary: String {
      "{cell \(String(describing: cell)), viewport \(viewport), scrollY \(scrollY), scrollHeight"
        + " \(scrollHeight), hidden \(hidden), cursor top \(String(describing: cursorTop)),"
        + " bottom \(String(describing: bottom)), two rows higher \(String(describing: higher))}"
    }
  }

  // MARK: - Helpers

  /// One reading of the pane's page, with no render wake, or why there is none.
  private func readPage(_ fixture: Fixture) -> (reading: Reading?, raw: String) {
    guard let web = fixture.web else { return (nil, "(no web view)") }
    switch runInPage(Self.readingScript, in: web) {
    case .success(let raw):
      return (try? JSONDecoder().decode(Reading.self, from: Data(raw.utf8)), raw)
    case .failure(let error):
      return (nil, "(\(error))")
    }
  }

  /// Runs render wakes, reading the page after each, until `done` holds of a reading or
  /// `PreviewViewFixture.pageTimeout` passes; answers whether it held and the last reading.
  private func awaitReading(_ fixture: Fixture, until done: (Reading) -> Bool) -> (
    held: Bool, last: Reading?
  ) {
    var last: Reading?
    let held = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      guard let reading = readPage(fixture).reading else { return false }
      last = reading
      return done(reading)
    }
    return (held, last)
  }

  /// The unit of the paragraph on `line`, as a reading names it.
  private func unit(ofLine line: UInt32) -> String {
    "\(line)-\(line + 1)"
  }

  /// A fixture over `source` whose page has loaded, with the cursor on `line` and the page
  /// presenting its unit, settled; `nil`, with the test failed as a premise, when any of it does
  /// not happen.
  private func presented(at line: UInt32, file: StaticString = #filePath, callLine: UInt = #line)
    -> Fixture?
  {
    guard let fixture = Fixture.loaded(source: Self.source, file: file, line: callLine) else {
      return nil
    }
    guard fixture.moveCursor(to: line, file: file, at: callLine) else {
      fixture.shutdown()
      return nil
    }
    let want = unit(ofLine: line)
    let shown = awaitReading(fixture) { $0.hidden == [want] && $0.cursorTop != nil }
    guard shown.held else {
      XCTFail(
        "premise: with the cursor on line \(line) the page must present its unit \(want) with a"
          + " drawn cursor; the last reading is \(shown.last?.summary ?? "none")", file: file,
        line: callLine)
      fixture.shutdown()
      return nil
    }
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      fixture.container.onRenderWake()
      return false
    }
    return fixture
  }

  /// Presses Ctrl and `c`.
  private func pressControl(_ fixture: Fixture, _ c: UnicodeScalar) {
    fixture.handle.send_key(
      FfiKeyEvent(
        kind: KeyKind.char.rawValue, ch: c.value, fnum: 0, ctrl: true, shift: false, alt: false,
        meta: false))
  }

  // MARK: - EK1

  /// EK1. `zt` scrolls the page so the cursor's row stands at the viewport's top.
  func testZtPutsTheCursorsRowAtTheViewportsTop() {
    guard let fixture = presented(at: 19) else { return }
    defer { fixture.shutdown() }
    guard let before = readPage(fixture).reading, let cell = before.cell,
      let top = before.cursorTop, top >= cell,
      before.scrollY + top <= before.scrollHeight - before.viewport
    else {
      XCTFail(
        "premise: the cursor's row must stand at least a cell below the viewport's top, and the"
          + " page must be able to scroll it to the top; the reading is \(readPage(fixture).raw)")
      return
    }

    fixture.type("zt")
    let aligned = awaitReading(fixture) { reading in
      reading.cursorTop.map { $0 >= 0 && $0 < 1 } ?? false
    }
    XCTAssertTrue(
      aligned.held,
      "after zt the drawn cursor's top must lie in [0, 1) px of the viewport's top, the page"
        + " scrolled by a whole pixel from \(before.scrollY) px; before it the cursor's top read"
        + " \(top) px, and the last reading is \(aligned.last?.summary ?? "none"). The top"
        + " unchanged is a zt that scrolled no page, and one near \(before.viewport / 2) px a"
        + " scroll to the middle")
  }

  // MARK: - EK2

  /// EK2. `<C-d>` scrolls the page by about half its viewport and moves the cursor into a later
  /// unit, which the page then shows raw, with the cursor keeping its place in the viewport.
  ///
  /// The cursor's row starts at least a cell below the viewport's top: a slot that stood a row
  /// too high there would be above the viewport, and the page's follow would place it at the
  /// top, where it stands anyway.
  func testCtrlDMovesThePageAndTheCursorIntoARawUnit() {
    let from: UInt32 = 5
    guard let fixture = presented(at: from) else { return }
    defer { fixture.shutdown() }
    guard let before = readPage(fixture).reading, let cell = before.cell,
      let top = before.cursorTop, top >= cell,
      before.scrollY + before.viewport <= before.scrollHeight - before.viewport
    else {
      XCTFail(
        "premise: the page must have a viewport of room below its scroll, and the drawn cursor's"
          + " top must stand at least a cell below the viewport's top; the reading is"
          + " \(readPage(fixture).raw)")
      return
    }
    let rise = before.viewport / 2 - cell

    pressControl(fixture, "d")
    var line: UInt32?
    let moved = awaitReading(fixture) { reading in
      line = fixture.cursorLine()
      guard let now = line, now > from else { return false }
      return reading.hidden == [unit(ofLine: now)] && reading.scrollY - before.scrollY >= rise
    }
    guard let last = moved.last else {
      XCTFail("the page answered no reading after <C-d>")
      return
    }
    XCTAssertGreaterThanOrEqual(
      last.scrollY - before.scrollY, rise,
      "<C-d> must scroll the page by at least half its \(before.viewport)-px viewport less a cell,"
        + " \(rise) px; left is how far it scrolled from \(before.scrollY) px. 0 is a <C-d> that"
        + " moved no page")
    XCTAssertGreaterThan(
      line ?? 0, from,
      "<C-d> must move the cursor from line \(from) to a later unit's line; left is its line")
    XCTAssertEqual(
      last.hidden, line.map { [unit(ofLine: $0)] } ?? [],
      "the page must show raw the unit <C-d> moved the cursor into, line"
        + " \(String(describing: line)); left is the hidden units. The reading is \(last.summary)")
    let kept = last.cursorTop.map { abs($0 - top) <= 1 } ?? false
    XCTAssertTrue(
      kept,
      "after <C-d> the drawn cursor's top must stand within 1 px of its top before, \(top) px; it"
        + " is \(String(describing: last.cursorTop)) px, with a cell of \(cell) px. The reading"
        + " is \(last.summary)")
  }

  // MARK: - EK3

  /// EK3. `L` moves the cursor to the unit the page shows at its viewport's last whole row.
  func testLPutsTheCursorInTheUnitDrawnAtTheViewportsBottom() {
    let from: UInt32 = 5
    guard let fixture = presented(at: from) else { return }
    defer { fixture.shutdown() }
    guard let before = readPage(fixture).reading, let bottom = before.bottom,
      bottom != before.higher, bottom != unit(ofLine: from),
      let first = bottom.split(separator: "-").first.flatMap({ UInt32($0) })
    else {
      XCTFail(
        "premise: the page must show a unit at the middle of its viewport's last whole row that"
          + " is not the cursor's and not the one two rows higher, so an L two rows short lands"
          + " elsewhere; the reading is \(readPage(fixture).raw)")
      return
    }

    fixture.type("L")
    var line: UInt32?
    _ = fixture.base.wake(until: {
      line = fixture.cursorLine()
      return line == first
    })
    XCTAssertEqual(
      line, first,
      "L must move the cursor to line \(first), the first of \(bottom), the unit the page showed"
        + " at its viewport's last whole row; left is the cursor's line. The unit two rows higher"
        + " was \(String(describing: before.higher)), and the reading \(before.summary)")
  }
}

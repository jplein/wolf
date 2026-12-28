// An edit-in-place page while a search or `:` line is typed, in a real web view.

import AppKit
import WebKit
import XCTest

@testable import WolfMacOS

/// The page of an edit pane that edits in place while a command line is typed. For a `/` line
/// (`specs/page-search.md#the-landing-range`, `specs/edit-in-place-page.md#page-rules`), typing
/// `/` and a prefix of a word far below leaves the page rendered and hides the match's unit behind
/// the range's slot, whose rows are Neovim's own from the match's row down, none drawn above the
/// range, and places those rows where Neovim's window shows them, each its window row's cells
/// below the viewport's top; `<Esc>` brings the page back to where it stood; and Return lands on
/// the match's unit and holds the page, the cursor's row where Neovim's window drew the match.
/// A `:` substitute over the document
/// shows the window whole, with Neovim's preview in a row, and one on the cursor's line previews in
/// the range's rows with the page rendered around them (`specs/page-search.md#a-colon-line`).
///
/// Each test builds an `EditInPlaceViewFixture` over `source`, eighty one-line paragraphs, each
/// with a blank line after it but the last, far taller than the viewport, whose only `zephyr`
/// stands in paragraph 45, the unit 89-90. It waits for the cursor on line 1 and the page
/// presenting the unit 1-2. "The fixed slot" is a `.wolf-slot` whose computed `position` is
/// `fixed`, "the grid" a reading's 5 by 5 viewport points, 1 px in from its edges, and "the
/// column" its points every 4 px down the content column's centre. "The range's rows" are the
/// `.wolf-row`s inside the range's slot and outside the fixed slot, each with its `data-row`, the
/// window row it draws.
///
/// | ID | Test |
/// | --- | --- |
/// | EWM1 | `testTypingASearchFramesTheMatchsUnitAndEscapeReturns` |
/// | EWM2 | `testReturnHoldsTheMatchsRowWhereNeovimsWindowDrewIt` |
/// | EWM3 | `testTypingASubstituteOverTheDocumentShowsTheWindowWholeAndEscapeReturns` |
/// | EWM4 | `testASubstituteOnTheCursorsLinePreviewsInTheRangesRows` |
@MainActor
final class EditInPlaceWholeTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The fixture's source: eighty paragraphs, the forty-fifth holding `zephyr`, with enough below
  /// it that a hold of row 0 on its unit is unclamped too, as EWM2's premise checks.
  private static let source =
    (1...80).map { k in
      "Paragraph \(k < 10 ? "0" : "")\(k) holds \(k == 45 ? "zephyr" : "plain") words."
    }.joined(separator: "\n\n") + "\n"

  /// The unit of line 1, where the cursor stands until Return.
  private static let firstUnit = "1-2"

  /// The unit of the paragraph that holds `zephyr`.
  private static let zephyrUnit = "89-90"

  /// What the tests type after `/`: a prefix of `zephyr`.
  private static let typed = "zeph"

  /// The word a row of the match's unit holds, which no other paragraph holds.
  nonisolated private static let word = "zephyr"

  /// What EWM3 types: a substitute of the word on every line.
  private static let over = ":%s/zephyr/QUUX"

  /// What EWM4 types on the cursor's line, line 1.
  private static let onLine = ":s/Paragraph/QUUX"

  /// The replacement both substitutes type, which no line of `source` holds.
  nonisolated private static let replacement = "QUUX"

  /// The line of the paragraph that holds `zephyr`.
  private static let zephyrLine = 89

  /// How far the cursor's row may stand from where the hold puts it beyond `Fixture.tolerance`:
  /// the hold scrolls to a whole pixel, rounded.
  private static let rounding = 0.5

  /// The script that answers, as JSON, the page's `scrollY`, `innerHeight` and root
  /// `scrollHeight`, the cell's height while no fixed slot stands, the hidden units, the range's
  /// slot's viewport top and bottom and its cursor's viewport top, the fixed slot's rect, whether
  /// its parent lies in a `.wolf-slot`, and its rows' viewport tops and texts, the texts of the
  /// range's rows and each one's `data-row`, top less the slot's top and text, the grid and the
  /// column. It reads an element as tagged only when its
  /// `data-wolf-unit` carries the key the body's first node declares
  /// (specs/preview.md#the-key).
  private static let wholeScript = """
    const logic = window.__wolfInPlace;
    const first = document.body.firstChild;
    const key = first && first.nodeType === Node.ELEMENT_NODE
      ? first.getAttribute('data-wolf-key') : null;
    const unitOf = (e) => {
      const parts = (e.getAttribute('data-wolf-unit') || '').split(' ');
      return parts.length === 2 && parts[1] === key ? parts[0] : null;
    };
    const slots = Array.from(document.querySelectorAll('.wolf-slot'));
    const fixed = slots.find((s) => getComputedStyle(s).position === 'fixed') || null;
    const range = slots.find((s) => getComputedStyle(s).position !== 'fixed') || null;
    const inFixed = (e) => !!(e && fixed && fixed.contains(e));
    const hidden = Array.from(document.querySelectorAll('[data-wolf-unit]'))
      .filter((e) => unitOf(e) !== null && getComputedStyle(e).display === 'none').map(unitOf);
    const w = innerWidth, h = innerHeight;
    const points = [];
    for (let i = 0; i < 5; i++) {
      for (let j = 0; j < 5; j++) {
        points.push(inFixed(document.elementFromPoint(1 + i * (w - 2) / 4, 1 + j * (h - 2) / 4)));
      }
    }
    const bs = getComputedStyle(document.body), bb = document.body.getBoundingClientRect();
    const left = parseFloat(bs.paddingLeft), right = parseFloat(bs.paddingRight);
    const x = bb.left + left + (bb.width - left - right) / 2;
    const column = [];
    for (let y = 2; y < h - 1; y += 4) {
      const c = document.elementFromPoint(x, y);
      const tagged = c ? c.closest('[data-wolf-unit]') : null;
      column.push({ y, unit: tagged ? unitOf(tagged) : null, inSlot: !!(c && c.closest('.wolf-slot')) });
    }
    const m = fixed === null && logic ? logic.metrics() : null;
    const rb = range ? range.getBoundingClientRect() : null;
    let cur = range ? range.querySelector('.wolf-cursor') : null;
    if (inFixed(cur)) { cur = null; }
    const fb = fixed ? fixed.getBoundingClientRect() : null;
    return JSON.stringify({
      scrollY, innerHeight: h, scrollHeight: document.documentElement.scrollHeight,
      cell: m ? m.height : null, hidden,
      range: rb ? { top: rb.top, bottom: rb.bottom } : null,
      cursor: cur ? cur.getBoundingClientRect().top : null,
      fixed: fb ? {
        left: fb.left, top: fb.top, width: fb.width, height: fb.height,
        inSlot: !!(fixed.parentElement && fixed.parentElement.closest('.wolf-slot')),
        rows: Array.from(fixed.querySelectorAll('.wolf-row'),
          (r) => ({ top: r.getBoundingClientRect().top, text: r.textContent })),
      } : null,
      rangeRows: range
        ? Array.from(range.querySelectorAll('.wolf-row')).filter((r) => !inFixed(r))
          .map((r) => r.textContent)
        : [],
      rangeAt: range
        ? Array.from(range.querySelectorAll('.wolf-row')).filter((r) => !inFixed(r))
          .map((r) => ({ row: Number(r.getAttribute('data-row')),
            offset: r.getBoundingClientRect().top - rb.top, text: r.textContent }))
        : [],
      points, column,
    });
    """

  /// One answer of `wholeScript`.
  private struct Whole: Decodable {
    /// A slot's viewport top and bottom.
    struct Edges: Decodable {
      let top: Double
      let bottom: Double
    }
    /// A row of the fixed slot: its viewport top and text.
    struct Row: Decodable {
      let top: Double
      let text: String
    }
    /// The fixed slot: its viewport rect, whether its parent lies in a `.wolf-slot`, its rows.
    struct Fixed: Decodable {
      let left: Double
      let top: Double
      let width: Double
      let height: Double
      let inSlot: Bool
      let rows: [Row]
    }
    /// One of the range's rows: its `data-row`, its top less the slot's top, and its text.
    struct RangeRow: Decodable {
      let row: Int
      let offset: Double
      let text: String
    }
    /// A point of the column: its viewport `y`, the unit of the tagged element there, and
    /// whether it lies in a `.wolf-slot`.
    struct Point: Decodable {
      let y: Double
      let unit: String?
      let inSlot: Bool
    }
    let scrollY: Double
    let innerHeight: Double
    let scrollHeight: Double
    let cell: Double?
    let hidden: [String]
    let range: Edges?
    let cursor: Double?
    let fixed: Fixed?
    /// The texts of the range's rows.
    let rangeRows: [String]
    let rangeAt: [RangeRow]
    let points: [Bool]
    let column: [Point]

    /// Whether a point of the column with `y` that `ys` accepts hits a rendered unit, a tagged
    /// element outside every slot.
    func hitsUnit(where ys: (Double) -> Bool = { _ in true }) -> Bool {
      column.contains { ys($0.y) && $0.unit != nil && !$0.inSlot }
    }

    /// How many points of the grid lie in the fixed slot.
    var covered: Int { points.filter { $0 }.count }

    /// The first of the range's rows whose text holds the word.
    var wordAt: RangeRow? { rangeAt.first { $0.text.contains(EditInPlaceWholeTests.word) } }

    /// The `data-row` of the first of the range's rows whose text holds the word.
    var wordRow: Int? { wordAt?.row }

    /// The viewport top of the first of the range's rows whose text holds the word.
    var wordTop: Double? { range.flatMap { edges in wordAt.map { edges.top + $0.offset } } }

    /// The index of the first row of the fixed slot whose text holds the replacement.
    var replacedRow: Int? {
      fixed?.rows.firstIndex { $0.text.contains(EditInPlaceWholeTests.replacement) }
    }

    /// Whether a row of the range holds the replacement.
    var rangeReplaced: Bool {
      rangeRows.contains { $0.contains(EditInPlaceWholeTests.replacement) }
    }
  }

  // MARK: - Helpers

  /// A fixture over `source` whose page has loaded and presents the unit 1-2 with the cursor on
  /// line 1, settled; `nil`, with the test failed as a premise, when any of it does not happen.
  private func presented(file: StaticString = #filePath, line: UInt = #line) -> Fixture? {
    guard let fixture = Fixture.loaded(source: Self.source, file: file, line: line) else {
      return nil
    }
    let read = fixture.read { $0.hidden == [Self.firstUnit] && $0.slots == 1 }
    guard fixture.waitForCursorLine(1, file: file, line: line),
      read.reading?.hidden == [Self.firstUnit], read.reading?.slots == 1
    else {
      XCTFail(
        "premise: with the cursor on line 1, the page must hide exactly \(Self.firstUnit) behind"
          + " one slot; the reading is \(read.summary)", file: file, line: line)
      fixture.shutdown()
      return nil
    }
    fixture.settle()
    return fixture
  }

  /// Runs render wakes until `wholeScript`'s answer satisfies `done` or the page's timeout passes,
  /// then settles and answers the answer after the settle, `nil` when it does not decode; `raw`
  /// holds its text.
  private func whole(
    _ fixture: Fixture, raw: inout String, until done: (Whole) -> Bool = { _ in true }
  ) -> Whole? {
    let decode = { (text: String) in
      try? JSONDecoder().decode(Whole.self, from: Data(text.utf8))
    }
    _ = fixture.answer(Self.wholeScript) { decode($0).map(done) ?? false }
    fixture.settle()
    raw = fixture.evaluateInPage(Self.wholeScript) ?? "(no answer)"
    return decode(raw)
  }

  /// Whether a reading frames the match: no fixed slot, the match's unit alone hidden, and a row
  /// of the range holding the word.
  private static func framesMatch(_ w: Whole) -> Bool {
    w.fixed == nil && w.hidden == [zephyrUnit] && w.wordRow != nil
  }

  // MARK: - EWM1

  /// EWM1. `/zeph` leaves the page with no fixed slot, the unit 89-90 alone hidden behind the
  /// range's slot and a rendered unit down the content column, and the range's rows are two, each
  /// at or below the slot's top, the first holding `zephyr`, with no cursor; the page stands at a
  /// whole `scrollY` with that row, whose `data-row` is `r`, `r` of the cell before the search
  /// below the viewport's top, where Neovim's window shows it; `<Esc>` brings `scrollY` back to its
  /// value before the search, with no fixed slot, the unit 1-2 alone hidden and the units rendered
  /// again.
  func testTypingASearchFramesTheMatchsUnitAndEscapeReturns() {
    guard let fixture = presented() else { return }
    defer { fixture.shutdown() }
    var raw = ""
    guard let r0 = whole(fixture, raw: &raw), r0.fixed == nil, r0.hitsUnit() else {
      XCTFail(
        "premise: before the search the page must stand with no fixed slot and a rendered unit"
          + " down the content column; it read \(raw)")
      return
    }
    print("EditInPlaceWholeTests readings: before the search, \(raw)")

    fixture.type("/" + Self.typed)
    let r1 = whole(fixture, raw: &raw, until: Self.framesMatch)
    print("EditInPlaceWholeTests readings: after /\(Self.typed), \(raw)")
    XCTAssertEqual(
      r1.map { $0.fixed == nil && $0.hidden == [Self.zephyrUnit] && $0.hitsUnit() }, true,
      "after /\(Self.typed), no fixed slot may stand, the range's slot must hide"
        + " \(Self.zephyrUnit), the match's unit, alone, and a rendered unit must show down the"
        + " content column; left is whether all hold, nil for no answer, of \(raw). A fixed slot"
        + " is the window shown whole; \(Self.firstUnit) hidden a range that stayed where the line"
        + " opened")
    let rows = r1.map { r in
      r.rangeAt.count == 2 && r.rangeAt.allSatisfy { $0.offset >= -Fixture.tolerance }
        && r.rangeAt.first?.text.contains(Self.word) == true && r.cursor == nil
    }
    XCTAssertEqual(
      rows, true,
      "after /\(Self.typed), the range must hold two rows, each at or below the slot's top within"
        + " \(Fixture.tolerance)px, the first holding \(Self.word), and no cursor; left is whether"
        + " it does, nil for no answer, of \(raw). A row above the slot's top is a row drawn above"
        + " the range")
    if let cell = r0.cell, let r1, let row = r1.wordRow, let top = r1.wordTop {
      let want = Double(row) * cell
      if Double(row + 1) * cell > r1.innerHeight {
        XCTFail(
          "premise: after /\(Self.typed), \(Self.word)'s data-row \(row) and the row after it,"
            + " \(Double(row + 1) * cell)px of the cell \(cell), must fit the innerHeight"
            + " \(r1.innerHeight), so Neovim's placement shows the row; \(raw)")
      }
      XCTAssertEqual(
        abs(top - want) <= Self.rounding + Fixture.tolerance, true,
        "after /\(Self.typed), the range's row holding \(Self.word), data-row \(row), must stand"
          + " \(row) times the cell \(cell), \(want)px, below the viewport's top, within"
          + " \(Self.rounding)px and \(Fixture.tolerance)px, where Neovim's window shows it; it"
          + " stands at \(top)px with scrollY \(r1.scrollY). A row far below the viewport is a page"
          + " that stayed where the line opened")
      XCTAssertEqual(
        r1.scrollY, r1.scrollY.rounded(),
        "after /\(Self.typed), scrollY must be a whole number of pixels; left is scrollY")
    } else {
      XCTFail(
        "premise: before the search the page must answer its cell, and after /\(Self.typed) a"
          + " range's row holding \(Self.word) with the slot's top; the readings are \(raw)")
    }

    fixture.pressEscape()
    let r2 = whole(fixture, raw: &raw) { $0.fixed == nil && $0.hidden == [Self.firstUnit] }
    print("EditInPlaceWholeTests readings: after <Esc>, \(raw)")
    XCTAssertEqual(
      r2.map { abs($0.scrollY - r0.scrollY) <= Fixture.tolerance }, true,
      "after /\(Self.typed) and <Esc>, scrollY must be the \(r0.scrollY) it was before the"
        + " search; left is whether it is, nil for no answer, of \(raw)")
    XCTAssertEqual(
      r2.map { $0.fixed == nil && $0.hidden == [Self.firstUnit] && $0.hitsUnit() }, true,
      "after <Esc>, no fixed slot may stand, the range's slot must hide \(Self.firstUnit), the"
        + " unit the line opened from, alone, and a rendered unit must show down the content"
        + " column; left is whether all hold, nil for no answer, of \(raw)")
  }

  // MARK: - EWM2

  /// EWM2. `/zeph` draws `zephyr` in the range's row whose `data-row` is `r`, the window row
  /// Neovim drew it on, and Return lands on the match's unit, raw behind the range's slot with no
  /// fixed slot, its cursor `r` cells below the viewport's top, and rendered units above and below
  /// the slot, holding the page at the `scrollY` it stood at after `/zeph`.
  func testReturnHoldsTheMatchsRowWhereNeovimsWindowDrewIt() {
    guard let fixture = presented() else { return }
    defer { fixture.shutdown() }
    var raw = ""
    guard let cell = whole(fixture, raw: &raw)?.cell else {
      XCTFail("premise: before the search the page must answer its cell; it read \(raw)")
      return
    }

    fixture.type("/" + Self.typed)
    guard let r1 = whole(fixture, raw: &raw, until: Self.framesMatch), let row = r1.wordRow else {
      XCTFail(
        "premise: /\(Self.typed) must frame the match with a row of the range holding"
          + " \(Self.word); it read \(raw)")
      return
    }
    print(
      "EditInPlaceWholeTests readings: after /\(Self.typed), row \(row) of cell \(cell), \(raw)")

    fixture.pressReturn()
    let r3 = whole(fixture, raw: &raw) { $0.fixed == nil && $0.hidden == [Self.zephyrUnit] }
    print("EditInPlaceWholeTests readings: after Return, \(raw)")
    guard let r3 else {
      XCTFail("after Return the page must answer a reading; it answered \(raw)")
      return
    }
    let room = r3.scrollHeight - r3.innerHeight
    let rowZero = r3.cursor.map { r3.scrollY + $0 }
    guard r3.scrollY > 1, let top = rowZero, top < room - 1 else {
      XCTFail(
        "premise: after Return scrollY \(r3.scrollY) must lie more than a pixel above 0, and the"
          + " cursor's top in the document, \(String(describing: rowZero)), where a hold of row 0"
          + " scrolls to, more than a pixel below the scrollHeight less the innerHeight, \(room),"
          + " so no clamp reaches the hold nor that one; \(raw)")
      return
    }
    XCTAssertTrue(
      r3.hidden == [Self.zephyrUnit] && r3.fixed == nil && r3.range != nil,
      "after /\(Self.typed) and Return, the range's slot must hide \(Self.zephyrUnit), the"
        + " match's unit, alone, with no fixed slot standing; the reading is \(raw)")
    let want = Double(row) * cell
    XCTAssertEqual(
      r3.cursor.map { abs($0 - want) <= Self.rounding + Fixture.tolerance }, true,
      "after /\(Self.typed) and Return, the cursor must stand row \(row) times the cell \(cell),"
        + " \(want)px, below the viewport's top, within \(Self.rounding)px and"
        + " \(Fixture.tolerance)px; left is whether it does, nil for no cursor, at"
        + " \(String(describing: r3.cursor)). A cursor at the viewport's top is a hold that took"
        + " row 0")
    XCTAssertEqual(
      abs(r3.scrollY - r1.scrollY) <= Fixture.tolerance, true,
      "after /\(Self.typed) and Return, the page must hold at the scrollY \(r1.scrollY) it stood at"
        + " after /\(Self.typed), within \(Fixture.tolerance)px, since the cursor's row shows"
        + " there; it stands at \(r3.scrollY). Another scrollY is a landing that scrolled")
    let around = r3.range.map { edges in
      r3.hitsUnit { $0 < edges.top } && r3.hitsUnit { $0 > edges.bottom }
    }
    XCTAssertEqual(
      around, true,
      "after /\(Self.typed) and Return, the content column must hit a rendered unit above the"
        + " range's slot and one below it; left is whether it does, nil for no slot, of \(raw)")
  }

  // MARK: - EWM3

  /// The lines `getline(zephyrLine)` and `&modified` read, through a typed `writefile`; empty when
  /// Neovim never writes both.
  private func buffer(_ fixture: Fixture) -> [String] {
    let path = (fixture.probePath as NSString).deletingLastPathComponent + "/buffer.txt"
    try? FileManager.default.removeItem(atPath: path)
    fixture.base.typeEx("call writefile([getline(\(Self.zephyrLine)), &modified], '\(path)')")
    var lines: [String] = []
    _ = fixture.base.wake(until: {
      lines =
        (try? String(contentsOfFile: path, encoding: .utf8))?
        .split(separator: "\n", omittingEmptySubsequences: false).map(String.init) ?? []
      return lines.count >= 2
    })
    return Array(lines.prefix(2))
  }

  /// EWM3. `:%s/zephyr/QUUX` covers every point of the grid with a fixed slot inside the range's
  /// slot, a row of which holds `QUUX`, Neovim's preview; `<Esc>` brings `scrollY` back to its
  /// value before the line, with no fixed slot and the units rendered again, and leaves line 89
  /// holding `zephyr` in a buffer not modified.
  func testTypingASubstituteOverTheDocumentShowsTheWindowWholeAndEscapeReturns() {
    guard let fixture = presented() else { return }
    defer { fixture.shutdown() }
    var raw = ""
    guard let r0 = whole(fixture, raw: &raw), r0.fixed == nil, r0.hitsUnit() else {
      XCTFail(
        "premise: before the line the page must stand with no fixed slot and a rendered unit"
          + " down the content column; it read \(raw)")
      return
    }
    print("EditInPlaceWholeTests readings: before \(Self.over), \(raw)")

    fixture.type(Self.over)
    let r1 = whole(fixture, raw: &raw) { $0.covered == 25 && $0.replacedRow != nil }
    print("EditInPlaceWholeTests readings: after \(Self.over), \(raw)")
    XCTAssertEqual(
      r1.map { [$0.covered, $0.points.count] }, [25, 25],
      "while \(Self.over) is typed, every one of the 25 grid points must lie in the fixed slot;"
        + " left is how many do and how many were read, nil for no answer, of \(raw). Zero is a"
        + " page still showing its rendered units")
    XCTAssertEqual(
      r1?.fixed?.inSlot, true,
      "while \(Self.over) is typed, the fixed slot's parent must lie in the range's slot; left is"
        + " whether it does, nil for no fixed slot, of \(raw)")
    XCTAssertNotNil(
      r1?.replacedRow,
      "while \(Self.over) is typed, a row of the fixed slot must hold \(Self.replacement),"
        + " Neovim's preview of line \(Self.zephyrLine); the reading is \(raw)")

    fixture.pressEscape()
    let r2 = whole(fixture, raw: &raw) { $0.fixed == nil }
    print("EditInPlaceWholeTests readings: after <Esc>, \(raw)")
    XCTAssertEqual(
      r2.map { abs($0.scrollY - r0.scrollY) <= Fixture.tolerance }, true,
      "after \(Self.over) and <Esc>, scrollY must be the \(r0.scrollY) it was before the line;"
        + " left is whether it is, nil for no answer, of \(raw)")
    XCTAssertEqual(
      r2.map { $0.fixed == nil && $0.hitsUnit() }, true,
      "after <Esc>, no fixed slot may stand and a rendered unit must show down the content"
        + " column; left is whether both hold, nil for no answer, of \(raw)")
    let lines = buffer(fixture)
    print(
      "EditInPlaceWholeTests readings: after <Esc>, line \(Self.zephyrLine) and &modified \(lines)")
    XCTAssertTrue(
      lines.count == 2 && lines[0].contains(Self.word) && lines[1] == "0",
      "after \(Self.over) and <Esc>, line \(Self.zephyrLine) must hold \(Self.word) and"
        + " &modified read 0, the buffer as the line found it; they read \(lines). A line holding"
        + " \(Self.replacement) or a 1 is a substitute that ran")
  }

  // MARK: - EWM4

  /// EWM4. `:s/Paragraph/QUUX` on line 1 leaves the page with no fixed slot, the unit 1-2 alone
  /// hidden behind the range's slot, a rendered unit below it, and a row of the range holding
  /// `QUUX`, Neovim's preview of the cursor's line.
  func testASubstituteOnTheCursorsLinePreviewsInTheRangesRows() {
    guard let fixture = presented() else { return }
    defer { fixture.shutdown() }
    var raw = ""

    fixture.type(Self.onLine)
    let r3 = whole(fixture, raw: &raw) { $0.rangeReplaced }
    print("EditInPlaceWholeTests readings: after \(Self.onLine), \(raw)")
    XCTAssertEqual(
      r3?.rangeReplaced, true,
      "while \(Self.onLine) is typed on line 1, a row of the range must hold"
        + " \(Self.replacement), Neovim's preview of the cursor's line; left is whether one does,"
        + " nil for no answer, of \(raw)")
    let below = r3?.range.map { edges in r3?.hitsUnit { $0 > edges.bottom } ?? false }
    XCTAssertEqual(
      r3.map { $0.fixed == nil && $0.hidden == [Self.firstUnit] }, true,
      "while \(Self.onLine) is typed on line 1, no fixed slot may stand and the range's slot must"
        + " hide \(Self.firstUnit), the cursor's unit, alone; left is whether both hold, nil for"
        + " no answer, of \(raw)")
    XCTAssertEqual(
      below, true,
      "while \(Self.onLine) is typed on line 1, the content column must hit a rendered unit below"
        + " the range's slot; left is whether it does, nil for no slot, of \(raw)")
    fixture.pressEscape()
  }
}

// An edit-in-place page brought a later body by core's patch, in a real web view.

import AppKit
import WebKit
import XCTest

@testable import WolfMacOS

/// An edit pane that edits in place brings a later body into its page by core's patch from the
/// body the page holds, so a block the edit leaves stays the same node; a body core answers no
/// patch for comes by a swap; a patch the page refuses is followed by a swap; and a substitute's
/// body comes by a patch and the page lands as it does after a swap
/// (`specs/edit-in-place.md#presenting-frames`,
/// `specs/edit-in-place-page.md#the-patch`).
///
/// Each test builds an `EditInPlaceViewFixture` over a document of a head and 150 one-line
/// paragraphs, each with a blank line after it but the last, so paragraph `k` is line `2k + 3`.
/// A test sets `__wolfKept` on the first block, past its position markers, of a part, and a later
/// reading reads whether the block at that part's place still carries it, so a mark that stands
/// is a node the page kept: `evaluateInPage` runs each script in `PaneContainerView.previewWorld`,
/// the page logic's world, where an expando one script sets is read by the next. The first body a
/// framed page takes after its load comes by a swap, since the container keeps no body to patch
/// from until then, so each test edits once before it marks a block.
///
/// | ID | Test |
/// | --- | --- |
/// | PF1 | `testTypingPatchesThePageAndKeepsItsFarBlocks` |
/// | PF2 | `testTypingAfterAnOpenDivSwapsThePage` |
/// | PF3 | `testASubstituteBringsItsBodyByAPatchAndLands` |
/// | PF4 | `testAPatchThePageRefusesBringsTheBodyByASwap` |
/// | PF5 | `testAFullLoadDropsTheBodyThePageKept` |
@MainActor
final class EditInPlacePatchTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// How many paragraphs a document holds after its head.
  private static let paragraphs = 150

  /// The head of PF1's and PF3's documents: a title and a section heading.
  private static let head = "# Patch title\n\n## Patch part\n\n"

  /// The head of PF2's document: a title, then a `<div>` that nothing closes, so the part it opens
  /// holds every block after it.
  private static let openHead = "# Patch title\n\n<div>\n\n"

  /// The tail of PF4's document after `document(head:)` with `head`: the document's own end tag of
  /// a part, so in the page the blocks after it stand among the body's children and the page
  /// refuses every patch (specs/markdown-stylesheet.md#a-documents-own-markup).
  private static let endTagTail = "\n</wolf-part>\n\nPast the end tag.\n"

  /// The paragraph PF1, PF2 and PF4 edit, the middle one.
  private static let edited = 75

  /// The column of the edited paragraph's line, 1-based, before which the tests type: the start
  /// of its word `holds`.
  private static let editColumn = 15

  /// The text the edited paragraph holds after both edits, `x` then `q`, which no other
  /// paragraph holds.
  private static let typed = "xq"

  /// The paragraphs of PF3's document that hold `word`, the last the one its cursor stands on, so
  /// the substitute leaves the cursor where it stood as the line opened.
  private static let wordParagraphs = [20, 40, 60, 80, 100]

  /// The word PF3's substitute replaces.
  private static let word = "zeta"

  /// What PF3's substitute writes in place of `word`, which no line of its document holds.
  nonisolated private static let replacement = "ZETA"

  /// A document of `head`, then `paragraphs` one-line paragraphs, paragraph `k` holding `word(k)`.
  private static func document(head: String, word: (Int) -> String = { _ in "plain" }) -> String {
    head
      + (1...paragraphs).map { k in
        "Paragraph \(String(format: "%03d", k)) holds \(word(k)) words."
      }.joined(separator: "\n\n") + "\n"
  }

  /// The line of paragraph `k`.
  private static func line(_ k: Int) -> Int { 2 * k + 3 }

  /// The unit, `F-L`, of paragraph `k`, which is not the last.
  private static func unit(_ k: Int) -> String { "\(line(k))-\(line(k) + 1)" }

  /// The script that first, with `mark`, sets `__wolfKept` on the first block, past its position
  /// markers, of each part `parts` names by index, a negative one from the end, and answers as
  /// JSON the count of parts, each named part's block as its tag and unit, whether it carries
  /// `__wolfKept`, the text of each unit `units` names, the hidden units, the units laid out
  /// outside them, the fixed slot's rows' texts, the range's slot's cursor's viewport top, the
  /// cell's height while no fixed slot stands, `scrollY`, `innerHeight` and the root's
  /// `scrollHeight`. An element is tagged when its `data-wolf-unit` carries the key the body's
  /// first node declares (specs/preview.md#the-key).
  private static func marksScript(mark: Bool, parts: [Int], units: [String] = []) -> String {
    let named = "[" + units.map { "'\($0)'" }.joined(separator: ", ") + "]"
    let indices = "[" + parts.map(String.init).joined(separator: ", ") + "]"
    return """
      const logic = window.__wolfInPlace;
      const first = document.body.firstChild;
      const key = first && first.nodeType === Node.ELEMENT_NODE
        ? first.getAttribute('data-wolf-key') : null;
      const unitOf = (e) => {
        const m = /^(\\d+-\\d+) (\\S+)$/.exec(e.getAttribute('data-wolf-unit') || '');
        return m && m[2] === key ? m[1] : null;
      };
      const parts = Array.from(document.body.children).filter(
        (c) => c.localName === 'wolf-part' && c.getAttribute('data-wolf-part') === key);
      const blockOf = (i) => {
        const part = parts[i < 0 ? parts.length + i : i];
        return part ? Array.from(part.children).find((e) => !e.classList.contains('wolf-src'))
          || null : null;
      };
      const blocks = \(indices).map(blockOf);
      if (\(mark)) {
        blocks.forEach((e) => { if (e) { e.__wolfKept = true; } });
      }
      const tagged = Array.from(document.querySelectorAll('[data-wolf-unit]'))
        .filter((e) => unitOf(e) !== null);
      const hidden = tagged.filter((e) => getComputedStyle(e).display === 'none').map(unitOf);
      const texts = {};
      for (const u of \(named)) { texts[u] = ''; }
      for (const e of tagged) {
        if (Object.hasOwn(texts, unitOf(e))) { texts[unitOf(e)] += e.textContent; }
      }
      const laidOut = [...new Set(tagged.filter((e) => e.tagName !== 'SPAN'
        && e.getClientRects().length > 0).map(unitOf))].sort();
      const slots = Array.from(document.querySelectorAll('.wolf-slot'));
      const fixed = slots.find((s) => getComputedStyle(s).position === 'fixed') || null;
      const range = slots.find((s) => getComputedStyle(s).position !== 'fixed') || null;
      let cur = range ? range.querySelector('.wolf-cursor') : null;
      if (cur && fixed && fixed.contains(cur)) { cur = null; }
      const m = fixed === null && logic ? logic.metrics() : null;
      return JSON.stringify({
        parts: parts.length,
        blocks: blocks.map((e) => e ? e.localName + ' ' + (unitOf(e) || '') : null),
        kept: blocks.map((e) => !!(e && e.__wolfKept === true)),
        texts, hidden, laidOut,
        fixedRows: fixed ? Array.from(fixed.querySelectorAll('.wolf-row'), (r) => r.textContent)
          : null,
        cursor: cur ? cur.getBoundingClientRect().top : null,
        cell: m ? m.height : null,
        scrollY, innerHeight, scrollHeight: document.documentElement.scrollHeight,
      });
      """
  }

  /// One answer of `marksScript`.
  private struct Marks: Decodable {
    let parts: Int
    let blocks: [String?]
    let kept: [Bool]
    let texts: [String: String]
    let hidden: [String]
    let laidOut: [String]
    let fixedRows: [String]?
    let cursor: Double?
    let cell: Double?
    let scrollY: Double
    let innerHeight: Double
    let scrollHeight: Double

    /// Whether a block stands at each named part and each carries the mark.
    var allKept: Bool { !kept.isEmpty && blocks.allSatisfy { $0 != nil } && kept.allSatisfy { $0 } }

    /// Whether a block stands at each named part and none carries the mark.
    var noneKept: Bool {
      !kept.isEmpty && blocks.allSatisfy { $0 != nil } && kept.allSatisfy { !$0 }
    }

    /// Whether a row of the fixed slot holds the replacement.
    var showsReplacement: Bool {
      fixedRows?.contains { $0.contains(EditInPlacePatchTests.replacement) } ?? false
    }
  }

  // MARK: - Helpers

  /// Runs render wakes until `marksScript(mark:parts:units:)`'s answer satisfies `done` or the
  /// page's timeout passes, settles, then runs it once more and answers that answer, `nil` when
  /// it does not decode; `raw` holds its text. With `mark`, only the last run marks.
  private func marks(
    _ fixture: Fixture, raw: inout String, mark: Bool = false, parts: [Int],
    units: [String] = [], until done: (Marks) -> Bool = { _ in true }
  ) -> Marks? {
    let decode = { (text: String) in
      try? JSONDecoder().decode(Marks.self, from: Data(text.utf8))
    }
    let reading = Self.marksScript(mark: false, parts: parts, units: units)
    _ = fixture.answer(reading) { decode($0).map(done) ?? false }
    fixture.settle()
    let script = Self.marksScript(mark: mark, parts: parts, units: units)
    raw = fixture.evaluateInPage(script) ?? "(no answer)"
    return decode(raw)
  }

  /// A fixture over `source` whose page has loaded, with the cursor on `line` at `column` and its
  /// unit `unit` presented, settled; `nil`, with the test failed as a premise, when any of it does
  /// not happen.
  private func presented(
    _ source: String, line: Int, column: Int, unit: String, file: StaticString = #filePath,
    at callLine: UInt = #line
  ) -> Fixture? {
    guard let fixture = Fixture.loaded(source: source, file: file, line: callLine) else {
      return nil
    }
    fixture.base.typeEx("call cursor(\(line), \(column))")
    let read = fixture.read { $0.hidden == [unit] && $0.slots == 1 }
    guard fixture.waitForCursorLine(UInt32(line), file: file, line: callLine),
      read.reading?.hidden == [unit]
    else {
      XCTFail(
        "premise: with the cursor on line \(line), the page must hide exactly \(unit) behind one"
          + " slot; the reading is \(read.summary)", file: file, line: callLine)
      fixture.shutdown()
      return nil
    }
    fixture.settle()
    return fixture
  }

  /// The buffer's lines, through a typed `writefile`; empty when Neovim never writes them.
  private func bufferLines(_ fixture: Fixture) -> [String] {
    let path = (fixture.probePath as NSString).deletingLastPathComponent + "/patch-buffer.txt"
    try? FileManager.default.removeItem(atPath: path)
    fixture.base.typeEx("call writefile(getline(1, '$') + ['END'], '\(path)')")
    var lines: [String] = []
    _ = fixture.base.wake(until: {
      lines =
        (try? String(contentsOfFile: path, encoding: .utf8))?
        .split(separator: "\n", omittingEmptySubsequences: false).map(String.init) ?? []
      return lines.contains("END")
    })
    return Array(lines.prefix { $0 != "END" })
  }

  /// The units of `lines`, a document of headings and one-line paragraphs separated by blank
  /// lines, as `unit_table` makes them: each block from its first line to the line before the next
  /// block's, and the last to the buffer's end, sorted as the page's are.
  private static func units(of lines: [String]) -> [String] {
    var starts: [Int] = []
    for (i, text) in lines.enumerated() where !text.isEmpty && (i == 0 || lines[i - 1].isEmpty) {
      starts.append(i + 1)
    }
    return starts.enumerated().map { n, start in
      let end = n + 1 < starts.count ? starts[n + 1] - 1 : lines.count
      return "\(start)-\(end)"
    }.sorted()
  }

  // MARK: - PF1

  /// PF1. After a first edit, typing in the middle paragraph brings the new text into the page by
  /// a patch, which keeps the blocks of the part after the title's and of the last part the same
  /// nodes; a split of the paragraph with two Returns does too; and the units the page then lays
  /// out are those of the buffer's text, less the active range's.
  func testTypingPatchesThePageAndKeepsItsFarBlocks() {
    let unit = Self.unit(Self.edited)
    guard
      let fixture = presented(
        Self.document(head: Self.head), line: Self.line(Self.edited), column: Self.editColumn,
        unit: unit)
    else { return }
    defer { fixture.shutdown() }
    var raw = ""
    fixture.type("ix")
    guard
      let primed = marks(
        fixture, raw: &raw, mark: true, parts: [1, -1], units: [unit],
        until: { $0.texts[unit]?.contains("xholds") == true }),
      primed.allKept
    else {
      XCTFail(
        "premise: after the first edit the page must hold it in \(unit), and a block must stand"
          + " at the part after the title's and at the last part, both marked; it read \(raw)")
      return
    }

    fixture.type("q")
    let typed = marks(
      fixture, raw: &raw, parts: [1, -1], units: [unit],
      until: { $0.texts[unit]?.contains(Self.typed) == true })
    print("EditInPlacePatchTests readings: after q, \(raw)")
    XCTAssertEqual(
      typed?.texts[unit]?.contains(Self.typed), true,
      "after q the page must hold \(Self.typed) in \(unit), the edited paragraph's unit; left is"
        + " whether it does, nil for no reading, of \(raw)")
    XCTAssertEqual(
      typed?.allKept, true,
      "after q the blocks at both marked parts' places must still carry their marks, the same"
        + " nodes, which a patch keeps and a swap replaces; left is whether they do, of \(raw)")

    fixture.pressReturn()
    fixture.pressReturn()
    let after = Self.unit(Self.edited + 1)
    let split = marks(fixture, raw: &raw, parts: [1, -1], until: { $0.hidden == [after] })
    print("EditInPlacePatchTests readings: after the split, \(raw)")
    XCTAssertEqual(
      split?.allKept, true,
      "after two Returns split the paragraph, the blocks at both marked parts' places must still"
        + " carry their marks; left is whether they do, of \(raw)")

    fixture.pressEscape()
    fixture.settle()
    let lines = bufferLines(fixture)
    let read = marks(fixture, raw: &raw, parts: [1, -1])
    let want = Self.units(of: lines).filter { !(read?.hidden ?? []).contains($0) }
    let laid = read?.laidOut ?? []
    print(
      "EditInPlacePatchTests readings: after Escape, \(lines.count) line(s), units \(laid)")
    XCTAssertTrue(
      !want.isEmpty && laid == want,
      "after the split the units the page lays out must be those of the buffer's \(lines.count)"
        + " line(s), less its hidden ones: only in the page \(laid.filter { !want.contains($0) }),"
        + " only in the buffer \(want.filter { !laid.contains($0) }). A unit a line off is a part"
        + " whose lines did not move")
  }

  // MARK: - PF2

  /// PF2. After a first edit, typing in a paragraph past a `<div>` that nothing closes brings the
  /// new text into the page by a swap, since the part the `<div>` opens holds most of the body and
  /// core answers no patch, so neither the first block nor the last part's stays the same node.
  func testTypingAfterAnOpenDivSwapsThePage() {
    let unit = Self.unit(Self.edited)
    guard
      let fixture = presented(
        Self.document(head: Self.openHead), line: Self.line(Self.edited),
        column: Self.editColumn, unit: unit)
    else { return }
    defer { fixture.shutdown() }
    var raw = ""
    fixture.type("ix")
    guard
      let primed = marks(
        fixture, raw: &raw, mark: true, parts: [0, -1], units: [unit],
        until: { $0.texts[unit]?.contains("xholds") == true }),
      primed.allKept, primed.parts == 2
    else {
      XCTFail(
        "premise: after the first edit the page must hold it in \(unit), and two parts must stand,"
          + " the title's and the one the <div> opens, each with a block, both marked; it read"
          + " \(raw)")
      return
    }

    fixture.type("q")
    let typed = marks(
      fixture, raw: &raw, parts: [0, -1], units: [unit],
      until: { $0.texts[unit]?.contains(Self.typed) == true })
    print("EditInPlacePatchTests readings: after q past the <div>, \(raw)")
    XCTAssertEqual(
      typed?.texts[unit]?.contains(Self.typed), true,
      "after q past the open <div> the page must hold \(Self.typed) in \(unit); left is whether it"
        + " does, nil for no reading, of \(raw)")
    XCTAssertEqual(
      typed?.noneKept, true,
      "after q past the open <div>, the blocks at both marked parts' places must be other nodes,"
        + " carrying no mark, since the body came by a swap; left is whether they are, of \(raw)."
        + " A title that kept its mark is a patch core should not answer")
    fixture.pressEscape()
  }

  // MARK: - PF4

  /// PF4. After a first edit, typing in the middle paragraph of a document whose own end tag of a
  /// part leaves blocks among the body's children brings the new text into the page by the swap
  /// that follows the page's refusal of the patch, so neither the block of the part after the
  /// title's nor that of paragraph 150's part, the last but one, stays the same node. The page's
  /// last keyed part holds no block past its markers.
  func testAPatchThePageRefusesBringsTheBodyByASwap() {
    let unit = Self.unit(Self.edited)
    guard
      let fixture = presented(
        Self.document(head: Self.head) + Self.endTagTail, line: Self.line(Self.edited),
        column: Self.editColumn, unit: unit)
    else { return }
    defer { fixture.shutdown() }
    var raw = ""
    fixture.type("ix")
    guard
      let primed = marks(
        fixture, raw: &raw, mark: true, parts: [1, -2], units: [unit],
        until: { $0.texts[unit]?.contains("xholds") == true }),
      primed.allKept
    else {
      XCTFail(
        "premise: after the first edit the page must hold it in \(unit), and a block must stand"
          + " at the part after the title's and at the last part but one, both marked; it read"
          + " \(raw)")
      return
    }
    let loose = fixture.evaluateInPage(
      """
      const first = document.body.firstChild;
      const key = first && first.nodeType === Node.ELEMENT_NODE
        ? first.getAttribute('data-wolf-key') : null;
      return String(Array.from(document.body.children).slice(1).some(
        (c) => !(c.localName === 'wolf-part' && c.getAttribute('data-wolf-part') === key)));
      """)
    guard loose == "true" else {
      XCTFail(
        "premise: a child of the body after its first node must be no wolf-part carrying the key"
          + " the first node declares, so the page refuses every patch; the page answered"
          + " \(loose ?? "nothing")")
      return
    }

    fixture.type("q")
    let typed = marks(
      fixture, raw: &raw, parts: [1, -2], units: [unit],
      until: { $0.texts[unit]?.contains(Self.typed) == true })
    print("EditInPlacePatchTests readings: after q past the end tag, \(raw)")
    XCTAssertEqual(
      typed?.texts[unit]?.contains(Self.typed), true,
      "after q the page must hold \(Self.typed) in \(unit), brought by the swap after the page"
        + " refused the patch; left is whether it does, nil for no reading, of \(raw)")
    XCTAssertEqual(
      typed?.noneKept, true,
      "after q, the blocks at both marked parts' places must be other nodes, carrying no mark,"
        + " since the body came by a swap; left is whether they are, of \(raw)")
    fixture.pressEscape()
  }

  // MARK: - PF5

  /// PF5. After a first edit, which leaves the container keeping the body it swapped in, a full
  /// load of the page, forced as a failed in-place update forces one, drops that body, so the
  /// fresh page takes its first body by a swap and no patch from a body it never held
  /// (`specs/edit-in-place.md#presenting-frames`).
  func testAFullLoadDropsTheBodyThePageKept() {
    let unit = Self.unit(Self.edited)
    guard
      let fixture = presented(
        Self.document(head: Self.head), line: Self.line(Self.edited), column: Self.editColumn,
        unit: unit)
    else { return }
    defer { fixture.shutdown() }
    var raw = ""
    fixture.type("ix")
    let container = fixture.container
    let win = fixture.win
    guard
      marks(
        fixture, raw: &raw, parts: [1, -1], units: [unit],
        until: { $0.texts[unit]?.contains("xholds") == true })?.texts[unit]?.contains("xholds")
        == true,
      container.pageBodies[win] != nil
    else {
      XCTFail(
        "premise: after the first edit the page must hold it in \(unit) and the container must"
          + " keep the body it brought in; it keeps"
          + " \(container.pageBodies[win] == nil ? "none" : "one"), and the page read \(raw)")
      return
    }

    container.previewLiveDocuments[win] = nil
    container.previewForcedReloads.insert(win)
    container.reloadDirtyPreviews()
    let issued = container.previewNavigations[win] != nil
    let kept = container.pageBodies[win] != nil
    _ = LiveCore.spin(timeout: PreviewViewFixture.pageTimeout) {
      container.previewNavigations[win] == nil
    }
    guard issued else {
      XCTFail(
        "premise: with no live document and the window forced, reloadDirtyPreviews must issue a"
          + " full load of the page, but no navigation is in flight for it, so nothing tells a"
          + " dropped body from one a load never reached")
      return
    }
    XCTAssertFalse(
      kept,
      "the full load the container issued must drop the body it kept for the page, or the fresh"
        + " page's first body comes by a patch from a body it does not hold; it still keeps one")
  }

  // MARK: - PF3

  /// PF3. After a first edit, `:%s/zeta/ZETA` typed with `'inccommand'` set and run with Return
  /// brings the changed paragraphs into the page by a patch, which keeps the blocks of the part
  /// after the title's and of the last part the same nodes, and the page lands on the position it
  /// recorded as the window turned whole, as after a swap: the last changed line is the cursor's
  /// own, so the landing names no row (`specs/edit-in-place.md#where-the-line-lands`).
  func testASubstituteBringsItsBodyByAPatchAndLands() {
    let source = Self.document(head: Self.head) { k in
      Self.wordParagraphs.contains(k) ? Self.word : "plain"
    }
    let cursorParagraph = Self.wordParagraphs[Self.wordParagraphs.count - 1]
    let line = Self.line(cursorParagraph)
    let unit = Self.unit(cursorParagraph)
    guard let fixture = presented(source, line: line, column: 1, unit: unit) else { return }
    defer { fixture.shutdown() }
    var raw = ""
    fixture.type("Ay")
    fixture.pressEscape()
    _ = marks(
      fixture, raw: &raw, parts: [1, -1], units: [unit],
      until: { $0.texts[unit]?.hasSuffix("words.y") == true })
    fixture.base.typeEx("call cursor(\(line), 1)")
    guard
      let primed = marks(fixture, raw: &raw, mark: true, parts: [1, -1], units: [unit]),
      primed.allKept, primed.texts[unit]?.hasSuffix("words.y") == true,
      primed.scrollY > 1, primed.scrollY < primed.scrollHeight - primed.innerHeight - 1
    else {
      XCTFail(
        "premise: after the first edit the page must hold it in \(unit), a block must stand at"
          + " the part after the title's and at the last part, both marked, and the page must"
          + " stand more than a pixel above 0 and below the scrollHeight less the innerHeight, so"
          + " a landing anywhere else reads apart from it; it read \(raw)")
      return
    }

    fixture.base.typeEx("set inccommand=nosplit")
    fixture.settle()
    fixture.type(":%s/\(Self.word)/\(Self.replacement)")
    guard marks(fixture, raw: &raw, parts: [1, -1], until: { $0.showsReplacement }) != nil,
      raw.contains(Self.replacement)
    else {
      XCTFail(
        "premise: while the substitute is typed the page must show the window whole with a row"
          + " holding \(Self.replacement); it read \(raw)")
      return
    }
    print("EditInPlacePatchTests readings: while the substitute is typed, \(raw)")

    fixture.pressReturn()
    let others = Self.wordParagraphs.dropLast().map(Self.unit)
    let ran = marks(
      fixture, raw: &raw, parts: [1, -1], units: [unit] + others,
      until: { $0.fixedRows == nil && $0.hidden == [unit] })
    print("EditInPlacePatchTests readings: after Return, \(raw)")
    guard let ran else {
      XCTFail("after Return the page must answer a reading; it answered \(raw)")
      return
    }
    let changed = ([unit] + others).filter { unit in
      ran.texts[unit].map { !$0.contains(Self.replacement) || $0.contains(Self.word) } ?? true
    }
    XCTAssertTrue(
      ran.hidden == [unit] && changed.isEmpty,
      "after Return the page must hide \(unit), the cursor's paragraph's unit, alone, and hold"
        + " \(Self.replacement) and not \(Self.word) in each changed paragraph; these do not:"
        + " \(changed), of \(raw)")
    XCTAssertTrue(
      ran.fixedRows == nil && abs(ran.scrollY - primed.scrollY) <= Fixture.tolerance,
      "after Return the page must stand with no fixed slot at scrollY \(primed.scrollY), the"
        + " position it recorded as the window turned whole, to which a landing that names no row"
        + " scrolls back; it stands at \(ran.scrollY), of \(raw)")
    XCTAssertTrue(
      ran.allKept,
      "after Return the blocks at both marked parts' places must still carry their marks, the"
        + " same nodes, which a patch keeps and a swap replaces; of \(raw)")
  }
}

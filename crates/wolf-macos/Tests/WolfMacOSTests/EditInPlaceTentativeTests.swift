// The tentative match an edit-in-place page scrolls to, in a real web view over a core.

import AppKit
import WebKit
import XCTest

@testable import WolfMacOS

/// The tentative match the page of an edit pane that edits in place shows while a search pattern
/// is typed (`specs/edit-in-place.md#the-tentative-match`,
/// `specs/edit-in-place-page.md#painting`, `specs/edit-in-place-page.md#page-rules`): typing `/`
/// and a prefix of a word far below scrolls the page by the least whole number of pixels that
/// shows the current match, painted in `wolf-cur-search`, with the active unit raw where it was;
/// `<Esc>` scrolls the page back; and Return turns the match's unit raw in view.
///
/// Each test builds an `EditInPlaceViewFixture` over `source`, sixty one-line paragraphs, each
/// with a blank line after it but the last, far taller than the viewport, whose only `zephyr`
/// stands in paragraph 30, the unit 59-60, thirty paragraphs above the last. It waits for the
/// cursor on line 1 and the page presenting the unit 1-2. "The current registry" is
/// `CSS.highlights.get('wolf-cur-search')`, read as each range's unit, the `F-L` of its start's
/// closest tagged element, its `toString()` and its client rect's top and bottom.
///
/// | ID | Test |
/// | --- | --- |
/// | TE1 | `testTypingASearchScrollsToTheMatchAndEscapeScrollsBack` |
/// | TE2 | `testReturnTurnsTheMatchsUnitRawInView` |
@MainActor
final class EditInPlaceTentativeTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The fixture's source: sixty paragraphs, the thirtieth holding `zephyr`.
  private static let source =
    (1...60).map { k in
      "Paragraph \(k < 10 ? "0" : "")\(k) holds \(k == 30 ? "zephyr" : "plain") words."
    }.joined(separator: "\n\n") + "\n"

  /// The unit of line 1, where the cursor stands until Return.
  private static let firstUnit = "1-2"

  /// The unit of the paragraph that holds `zephyr`.
  private static let zephyrUnit = "59-60"

  /// What the tests type after `/`: a prefix of `zephyr`, so the page paints the prefix alone.
  private static let typed = "zeph"

  /// How far the current range's bottom may sit above the viewport's after the least whole-pixel
  /// scroll that shows it: the scroll rounds up to a whole pixel.
  private static let bottomSlack = 1.0

  /// The script that answers, as JSON, the current registry and the page's `scrollY`,
  /// `innerHeight` and root `scrollHeight`. It reads an element as tagged only when its
  /// `data-wolf-unit` carries the key the body's first node declares
  /// (specs/markdown-stylesheet.md#the-key).
  private static let currentScript = """
    const first = document.body.firstChild;
    const key = first && first.nodeType === Node.ELEMENT_NODE
      ? first.getAttribute('data-wolf-key') : null;
    const unitOf = (e) => {
      const m = /^(\\d+-\\d+) (\\S+)$/.exec(e.getAttribute('data-wolf-unit') || '');
      return m && m[2] === key ? m[1] : null;
    };
    const rangeUnit = (r) => {
      const n = r.startContainer;
      const e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
      const tagged = e ? e.closest('[data-wolf-unit]') : null;
      return (tagged && unitOf(tagged)) || '?';
    };
    const h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-cur-search') : undefined;
    const current = h ? Array.from(h, (r) => {
      const b = r.getBoundingClientRect();
      return { unit: rangeUnit(r), text: r.toString(), top: b.top, bottom: b.bottom };
    }) : [];
    return JSON.stringify({
      current,
      scrollY: window.scrollY,
      innerHeight: window.innerHeight,
      scrollHeight: document.documentElement.scrollHeight,
    });
    """

  /// One answer of `currentScript`.
  private struct Current: Decodable {
    /// A `wolf-cur-search` range: its unit, its text, and its client rect's top and bottom.
    struct Range: Decodable {
      let unit: String
      let text: String
      let top: Double
      let bottom: Double
    }
    let current: [Range]
    let scrollY: Double
    let innerHeight: Double
    let scrollHeight: Double

    /// The registry as `[unit, text]` pairs.
    var pairs: [[String]] { current.map { [$0.unit, $0.text] } }
  }

  // MARK: - Helpers

  /// A fixture over `source` whose page has loaded and presents the unit 1-2 with the cursor on
  /// line 1, settled; `nil`, with the test failed as a premise, when any of it does not happen.
  private func presented(file: StaticString = #filePath, line: UInt = #line) -> Fixture? {
    guard let fixture = Fixture.loaded(source: Self.source, file: file, line: line) else {
      return nil
    }
    guard fixture.waitForCursorLine(1, file: file, line: line),
      awaitHidden(fixture, [Self.firstUnit], "with the cursor on line 1", file: file, line: line)
    else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// Runs render wakes until the pane's page hides exactly `units` behind one slot, then settles;
  /// fails the test as a premise and answers `false` when it never does.
  private func awaitHidden(
    _ fixture: Fixture, _ units: [String], _ step: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    let read = fixture.read { $0.hidden == units && $0.slots == 1 }
    guard read.reading?.hidden == units, read.reading?.slots == 1 else {
      XCTFail(
        "premise: \(step), the page must hide exactly \(units) behind one slot; the reading is"
          + " \(read.summary)", file: file, line: line)
      return false
    }
    fixture.settle()
    return true
  }

  /// Runs render wakes until `currentScript`'s answer satisfies `done` or the page's timeout
  /// passes, then settles and answers the answer after the settle, `nil` when it does not decode;
  /// `raw` holds its text.
  private func current(
    _ fixture: Fixture, raw: inout String, until done: (Current) -> Bool
  ) -> Current? {
    let decode = { (text: String) in
      try? JSONDecoder().decode(Current.self, from: Data(text.utf8))
    }
    _ = fixture.answer(Self.currentScript) { decode($0).map(done) ?? false }
    fixture.settle()
    raw = fixture.evaluateInPage(Self.currentScript) ?? "(no answer)"
    return decode(raw)
  }

  // MARK: - TE1

  /// TE1. `/zeph` scrolls the page so the current registry, the `zephyr` unit's `zeph` alone,
  /// lies in the viewport with its bottom within a pixel of the viewport's, while the slot hides
  /// 1-2 at its top before; `<Esc>` brings `scrollY` back and empties the registry.
  func testTypingASearchScrollsToTheMatchAndEscapeScrollsBack() {
    guard let fixture = presented() else { return }
    defer { fixture.shutdown() }
    let before = fixture.readOnce()
    guard let r1 = before.reading, let slot1 = r1.slot else {
      XCTFail("premise: the presented page must answer a reading with a slot; \(before.summary)")
      return
    }
    var raw = ""
    let height = current(fixture, raw: &raw) { _ in true }?.scrollHeight
    let zephyrTop = r1.units[Self.zephyrUnit].map { $0.top + r1.scroll }
    print(
      "EditInPlaceTentativeTests readings: before the search, scroll \(r1.scroll), viewport"
        + " \(r1.viewport), scrollHeight \(String(describing: height)), slot top \(slot1.top),"
        + " \(Self.zephyrUnit) top \(String(describing: zephyrTop))")
    guard let height, let zephyrTop, zephyrTop > r1.viewport, zephyrTop < height - r1.viewport
    else {
      XCTFail(
        "premise: the \(Self.zephyrUnit) unit's document top, \(String(describing: zephyrTop)),"
          + " must lie below the \(r1.viewport)px first viewport and above the scrollHeight"
          + " \(String(describing: height)) less it, so the page must scroll to show it and no"
          + " clamp to the page's end reaches that scroll")
      return
    }

    fixture.type("/" + Self.typed)
    let want = [[Self.zephyrUnit, Self.typed]]
    let typed = current(fixture, raw: &raw) { $0.pairs == want }
    print("EditInPlaceTentativeTests readings: after /\(Self.typed), \(raw)")
    XCTAssertEqual(
      typed?.pairs, want,
      "after /\(Self.typed), the current registry must hold the typed prefix in the zephyr unit"
        + " alone; left is it as [unit, text], nil for no answer, of \(raw)")
    let range = typed?.current.first
    let inView = range.map { r in
      r.top >= 0 && r.bottom <= r1.viewport && r1.viewport - r.bottom < Self.bottomSlack
    }
    XCTAssertEqual(
      inView, true,
      "after /\(Self.typed), the current range must lie inside the \(r1.viewport)px viewport"
        + " with its bottom within \(Self.bottomSlack)px of the viewport's, the least scroll that"
        + " shows it; left is whether it does, nil for no range, of \(raw)")
    let during = fixture.readOnce()
    XCTAssertTrue(
      during.reading?.hidden == [Self.firstUnit]
        && during.reading?.slot.map { abs($0.top - slot1.top) <= Fixture.tolerance } == true,
      "after /\(Self.typed), the slot must still hide \(Self.firstUnit) at its document top"
        + " \(slot1.top), since the cursor and the active range stay until Return; the reading is"
        + " \(during.summary)")

    fixture.pressEscape()
    let back = current(fixture, raw: &raw) { abs($0.scrollY - r1.scroll) < Fixture.tolerance }
    XCTAssertEqual(
      back.map { [$0.scrollY] }, [r1.scroll],
      "after <Esc>, scrollY must be the \(r1.scroll) it was before the search; left is it, nil"
        + " for no answer, of \(raw)")
    XCTAssertEqual(
      back?.pairs, [],
      "after <Esc>, the current registry must be empty; left is it as [unit, text], of \(raw)")
  }

  // MARK: - TE2

  /// TE2. `/zeph` and Return move the cursor into the `zephyr` unit, which the page then shows
  /// raw, with the slot inside the viewport.
  func testReturnTurnsTheMatchsUnitRawInView() {
    guard let fixture = presented() else { return }
    defer { fixture.shutdown() }
    fixture.type("/" + Self.typed)
    var raw = ""
    let want = [[Self.zephyrUnit, Self.typed]]
    guard current(fixture, raw: &raw, until: { $0.pairs == want })?.pairs == want else {
      XCTFail("premise: /\(Self.typed) must paint the current registry \(want); it read \(raw)")
      return
    }

    fixture.pressReturn()
    guard awaitHidden(fixture, [Self.zephyrUnit], "after /\(Self.typed) and Return") else {
      return
    }
    let read = fixture.readOnce()
    let inView = read.reading.flatMap { r in
      r.slot.map {
        $0.top >= r.scroll - Fixture.tolerance
          && $0.top + $0.height <= r.scroll + r.viewport + Fixture.tolerance
      }
    }
    XCTAssertEqual(
      inView, true,
      "after /\(Self.typed) and Return, the slot of \(Self.zephyrUnit) must lie inside the"
        + " viewport; left is whether it does, nil for no slot, of \(read.summary)")
  }
}

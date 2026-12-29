// Search in a preview's page, over a live core.

import AppKit
import WebKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// Search in a preview (`specs/preview-navigation.md#search`): the page paints its scratch's
/// matches in `wolf-search` and the one at the cursor in `wolf-cur-search`, `n` scrolls to a far
/// match and centres it, a pattern typed alone scrolls the page to the match its line would land
/// on, and the page stands exactly where it stood when the line opened once the typed text
/// matches nothing and after `<Esc>`; a view the page answered under the line moves no cursor
/// after it closes; and a preview beside an editor pane paints a pattern typed there and scrolls
/// nothing.
///
/// Each test builds a `PreviewViewFixture` over `source`, 120 one-line paragraphs, so paragraph
/// `k` is source lines `2k − 1` to `2k`, the unit `[data-wolf-unit^="2k−1-"]`, and line `k` of
/// the scratch. Paragraphs 2 and 100 alone hold `quokka`, so the document's only `q`s, and
/// paragraphs 3 and 5 alone hold `alpha`. A reading answers `scrollY`, `innerHeight`,
/// `scrollHeight`, the cell, each paragraph's place, the box of its first character in the
/// document's coordinates, and the registries of `wolf-search` and `wolf-cur-search`, each range
/// as its unit and its text, sorted. A test sends its keys to core as a front-end does, and
/// sends a key it types alone only once the command line shows the one before it, since Neovim's
/// incremental search moves the cursor only at a key that comes with no other pending
/// (`notes/preview-navigation-measurements-search.md#the-cursor-while-a-pattern-is-typed`).
/// Every expected scroll is worked out from a reading by the follow rule of
/// `specs/preview-navigation.md#the-cursor-and-the-page`.
///
/// ## Premises about the components
///
/// - Those of `PreviewPagerTests`.
/// - A character's box in a one-line paragraph runs from the top to the bottom of the line's
///   first character's, so a match's place is its paragraph's.
///
/// | ID | Test |
/// | --- | --- |
/// | QM1 | `testASearchPaintsItsMatchesAndTheCurrentOne` |
/// | QM2 | `testNScrollsToAFarMatchAndCentresIt` |
/// | QM3 | `testATypedPatternScrollsToItsLandingMatchAndEscapeReturnsExactly` |
/// | QM4 | `testATypedTextThatComesToMatchNothingReturnsExactly` |
/// | QM5 | `testAPreviewBesideAnEditorPanePaintsATypedPatternAndStays` |
/// | QM6 | `testAViewTakenUnderASearchLineMovesNoCursorAfterEscape` |
@MainActor
final class PreviewSearchTests: XCTestCase {
  /// How many paragraphs `source` holds.
  static let paragraphs = 120

  /// The paragraphs that hold `quokka`: one in the first viewport, one far below it.
  static let quokkas = [2, 100]

  /// The paragraphs that hold `alpha`, both in the first viewport.
  static let alphas = [3, 5]

  /// The cells QM3 and QM4 scroll down with `j` before their typed lines, so the page stands off
  /// its top and the view moves the cursor onto the first paragraph in view, below `quokkas[0]`.
  static let down = 20

  /// The text of paragraph `k`.
  static func paragraph(_ k: Int) -> String {
    if quokkas.contains(k) { return "Paragraph \(k) holds a quokka." }
    if alphas.contains(k) { return "Paragraph \(k) holds alpha." }
    return "Paragraph \(k) is one line of the search document."
  }

  /// One-line paragraphs, each followed by a blank line, and no other block.
  static let source = (1...paragraphs).map { "\(paragraph($0))\n\n" }.joined()

  /// Paragraph `k`'s unit as a registry names it.
  static func unit(_ k: Int) -> String { "\(2 * k - 1)-\(2 * k)" }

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
    const unitOf = (r) => {
      const n = r.startContainer;
      const e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
      const tagged = e ? e.closest('[data-wolf-unit]') : null;
      const m = tagged ? /^(\\d+-\\d+) /.exec(tagged.getAttribute('data-wolf-unit')) : null;
      return m ? m[1] : '?';
    };
    const reader = document.createRange();
    const textOf = (r) => {
      reader.setStart(r.startContainer, r.startOffset);
      reader.setEnd(r.endContainer, r.endOffset);
      return reader.toString();
    };
    const registry = (name) => {
      const h = window.CSS && CSS.highlights ? CSS.highlights.get(name) : undefined;
      return h ? Array.from(h, (r) => [unitOf(r), textOf(r)]).sort() : [];
    };
    return JSON.stringify({
      scrollY: window.scrollY, inner: window.innerHeight,
      scrollHeight: document.documentElement.scrollHeight, cell, boxes,
      search: registry('wolf-search'), cur: registry('wolf-cur-search'),
    });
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
    /// The `wolf-search` registry as `[unit, text]`, sorted.
    let search: [[String]]
    /// The `wolf-cur-search` registry as `[unit, text]`, sorted.
    let cur: [[String]]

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

    /// The cells paragraph `k`'s place's bottom lies below the viewport.
    func cellsBelow(_ k: Int) -> Int {
      Int(((bottom(k) - (scrollY + inner)) / cell).rounded(.up))
    }

    /// `y` clamped to the scrolls the page can make.
    func clamp(_ y: Double) -> Double { min(max(0, y), scrollMax) }

    /// The reading without its boxes, for a failure message.
    var summary: String {
      "{scrollY \(scrollY), innerHeight \(inner), scrollHeight \(scrollHeight), cell \(cell),"
        + " n \(cells), wolf-search \(search), wolf-cur-search \(cur)}"
    }
  }

  /// The script that answers what `window.__wolfPager.view()` answers, as `view:` and the view,
  /// or `null` for none.
  private static let viewScript = """
    const view = window.__wolfPager ? window.__wolfPager.view() : null;
    return view === null ? 'null' : 'view:' + view;
    """

  // MARK: - Helpers

  /// A lone preview of `source`, the active pane, whose page has loaded; `nil`, with the test
  /// failed as a premise, when any of it does not happen.
  private func searchable(file: StaticString = #filePath, line: UInt = #line)
    -> PreviewViewFixture?
  {
    guard
      let fixture = PreviewViewFixture(split: false, source: Self.source, file: file, line: line)
    else { return nil }
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// One reading of `fixture`'s page; `nil`, with the test failed as a premise, when the script
  /// fails or a paragraph has no text.
  private func read(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Reading? {
    guard
      let answer = evaluateInLoadedPage(
        Self.readingScript, in: fixture.web, arguments: ["count": Self.paragraphs], file: file,
        line: line)
    else { return nil }
    guard let reading = try? JSONDecoder().decode(Reading.self, from: Data(answer.utf8)) else {
      XCTFail("premise: the page answered no reading: \(answer)", file: file, line: line)
      return nil
    }
    return reading
  }

  /// Runs render wakes until `done` holds of a reading of `fixture`'s page or the fixture's
  /// timeout passes, and answers the last reading.
  private func readUntil(_ fixture: PreviewViewFixture, _ done: (Reading) -> Bool) -> Reading? {
    var last: Reading?
    _ = fixture.base.wake(until: {
      guard
        case .success(let answer) = runInPage(
          Self.readingScript, in: fixture.web, arguments: ["count": Self.paragraphs])
      else { return false }
      last = try? JSONDecoder().decode(Reading.self, from: Data(answer.utf8))
      return last.map(done) ?? false
    })
    return last
  }

  /// Runs render wakes for `EditInPlaceViewFixture.settle`.
  private func settle(_ fixture: PreviewViewFixture) {
    _ = fixture.base.live.waitFor(timeout: EditInPlaceViewFixture.settle) {
      fixture.container.onRenderWake()
      return false
    }
  }

  /// Sends a key of `kind`, carrying the character `ch` for a character key, to core as a
  /// front-end sends a key press.
  private func send(_ fixture: PreviewViewFixture, _ kind: KeyKind, _ ch: UInt32 = 0) {
    fixture.handle.send_key(
      FfiKeyEvent(
        kind: kind.rawValue, ch: ch, fnum: 0, ctrl: false, shift: false, alt: false, meta: false))
  }

  /// Sends each character of `text`.
  private func type(_ fixture: PreviewViewFixture, _ text: String) {
    for scalar in text.unicodeScalars {
      send(fixture, .char, scalar.value)
    }
  }

  /// Runs render wakes until Neovim's command line shows a `/` line reading `text`, and answers
  /// whether it did; when it did not, it fails the test as a premise.
  @discardableResult
  private func lineReads(
    _ fixture: PreviewViewFixture, _ text: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    var seen = (active: false, firstc: "", text: "")
    let shown = fixture.base.wake(until: {
      let cmdline = fixture.handle.cmdline()
      seen = (cmdline.active(), cmdline.firstc().toString(), cmdline.text().toString())
      return seen == (true, "/", text)
    })
    if !shown {
      XCTFail(
        "premise: the command line must show a / line reading \(text.debugDescription); it"
          + " shows active \(seen.active), firstc \(seen.firstc.debugDescription), text"
          + " \(seen.text.debugDescription)", file: file, line: line)
    }
    return shown
  }

  /// Opens a `/` line with a key sent alone and types each of `keys` alone, each once the line
  /// shows the one before it; `false`, with the test failed as a premise, when a key never
  /// shows.
  private func typeAlone(
    _ fixture: PreviewViewFixture, _ keys: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    type(fixture, "/")
    guard lineReads(fixture, "", file: file, line: line) else { return false }
    var typed = ""
    for key in keys {
      typed.append(key)
      type(fixture, String(key))
      guard lineReads(fixture, typed, file: file, line: line) else { return false }
    }
    return true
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

  /// Scrolls the page `down` cells with `j` and waits for the view to move the cursor onto the
  /// first paragraph wholly in view, which must lie below `quokkas[0]` with paragraph
  /// `quokkas[1]`'s place more than `ceil(n / 2)` cells below the viewport; answers the reading
  /// there, `nil` with the test failed as a premise when any of it does not happen.
  private func scrolledDown(_ fixture: PreviewViewFixture) -> Reading? {
    guard let r0 = read(fixture), r0.scrollY == 0 else {
      XCTFail("premise: the page stands at its top")
      return nil
    }
    let y0 = r0.clamp((Double(Self.down) * r0.cell).rounded())
    type(fixture, "\(Self.down)j")
    guard let down = readUntil(fixture, { $0.scrollY == y0 }), down.scrollY == y0,
      let first = down.firstInView, first > Self.quokkas[0]
    else {
      XCTFail("premise: `\(Self.down)j` scrolls the page to \(y0), past paragraph 2's place")
      return nil
    }
    var placed: Int?
    _ = fixture.base.wake(until: {
      placed = placedParagraph(fixture.handle.preview_pager(fixture.previewWin).toString())
      return placed == first
    })
    let far = down.cellsBelow(Self.quokkas[1])
    guard placed == first, Double(far) > (Double(down.cells) / 2).rounded(.up) else {
      XCTFail(
        "premise: the view moves the cursor onto paragraph \(first), the first wholly in view at"
          + " \(y0), and paragraph \(Self.quokkas[1]) lies \(far) cells below the viewport, past"
          + " ceil(n / 2); the presentation places the cursor on \(String(describing: placed)).")
      return nil
    }
    settle(fixture)
    return down
  }

  // MARK: - QM1

  /// QM1. From the top, after `/alpha` and Return, `wolf-search` holds both `alpha`s and
  /// `wolf-cur-search` paragraph 3's, where the cursor lands; after `n`, paragraph 5's.
  func testASearchPaintsItsMatchesAndTheCurrentOne() {
    guard let fixture = searchable() else { return }
    defer { fixture.shutdown() }
    let both = Self.alphas.map { [Self.unit($0), "alpha"] }
    type(fixture, "/alpha")
    send(fixture, .enter)
    let landed = readUntil(fixture) { $0.search == both && $0.cur == [both[0]] }
    XCTAssertTrue(
      landed?.search == both && landed?.cur == [both[0]],
      "after /alpha and Return from the top, the page must paint \(both) in wolf-search and"
        + " \([both[0]]), the match the cursor lands on, in wolf-cur-search; the reading is"
        + " \(landed?.summary ?? "none"). Empty registries mean the page was handed no match"
        + " string, or painted one for another body")
    type(fixture, "n")
    let next = readUntil(fixture) { $0.cur == [both[1]] }
    XCTAssertTrue(
      next?.search == both && next?.cur == [both[1]],
      "after `n`, the page must paint \(both) in wolf-search and \([both[1]]) in wolf-cur-search;"
        + " the reading is \(next?.summary ?? "none")")
  }

  // MARK: - QM2

  /// QM2. From the top, `/quokka` and Return lands on paragraph 2's match, in view, and scrolls
  /// nothing; `n` then moves to paragraph 100's, far below, and the page puts its place's middle
  /// at the viewport's middle.
  func testNScrollsToAFarMatchAndCentresIt() {
    guard let fixture = searchable() else { return }
    defer { fixture.shutdown() }
    guard let r = read(fixture), r.scrollY == 0 else {
      XCTFail("premise: the page stands at its top")
      return
    }
    let far = Self.quokkas[1]
    guard Double(r.cellsBelow(far)) > (Double(r.cells) / 2).rounded(.up) else {
      XCTFail("premise: paragraph \(far) lies past ceil(n / 2) cells below the viewport")
      return
    }
    type(fixture, "/quokka")
    send(fixture, .enter)
    var placed: Int?
    _ = fixture.base.wake(until: {
      placed = placedParagraph(fixture.handle.preview_pager(fixture.previewWin).toString())
      return placed == Self.quokkas[0]
    })
    settle(fixture)
    let landed = read(fixture)
    XCTAssertTrue(
      placed == Self.quokkas[0] && landed?.scrollY == 0,
      "/quokka and Return from the top must land on paragraph \(Self.quokkas[0]), in view, and"
        + " scroll nothing; the presentation places the cursor on \(String(describing: placed))"
        + " and the reading is \(landed?.summary ?? "none")")
    let want = r.centred(far)
    type(fixture, "n")
    let centred = readUntil(fixture) { $0.scrollY == want }
    XCTAssertEqual(
      centred?.scrollY, want,
      "`n` to paragraph \(far)'s quokka, far below, must centre its place, scrolling to \(want);"
        + " left is scrollY after it. \(r.summary)")
  }

  // MARK: - QM3

  /// QM3. With the page `down` cells off its top, `/` then `q`, each alone, scroll the page to
  /// paragraph 100's match, far below, centring its place; `<Esc>` puts the page back exactly
  /// where it stood as the line opened.
  func testATypedPatternScrollsToItsLandingMatchAndEscapeReturnsExactly() {
    guard let fixture = searchable() else { return }
    defer { fixture.shutdown() }
    guard let down = scrolledDown(fixture) else { return }
    let y0 = down.scrollY
    let want = down.centred(Self.quokkas[1])
    guard typeAlone(fixture, "q") else { return }
    let typed = readUntil(fixture) { $0.scrollY == want }
    XCTAssertEqual(
      typed?.scrollY, want,
      "a typed `q`, whose line would land on paragraph \(Self.quokkas[1])'s quokka, far below,"
        + " must centre its place, scrolling from \(y0) to \(want); left is scrollY after it."
        + " \(down.summary)")
    send(fixture, .esc)
    let back = readUntil(fixture) { $0.scrollY == y0 }
    settle(fixture)
    XCTAssertEqual(
      read(fixture)?.scrollY, y0,
      "<Esc> must put the page back exactly where it stood as the line opened, \(y0); left is"
        + " scrollY a settle after it, the first reading at \(y0) being"
        + " \(back?.summary ?? "none")")
  }

  // MARK: - QM4

  /// QM4. With the page `down` cells off its top, `/`, `q` and then `x`, each alone, leave `qx`
  /// matching nothing, and the page stands exactly where it stood as the line opened; `<Esc>`
  /// leaves it there.
  func testATypedTextThatComesToMatchNothingReturnsExactly() {
    guard let fixture = searchable() else { return }
    defer { fixture.shutdown() }
    guard let down = scrolledDown(fixture) else { return }
    let y0 = down.scrollY
    let want = down.centred(Self.quokkas[1])
    guard typeAlone(fixture, "q") else { return }
    guard readUntil(fixture, { $0.scrollY == want })?.scrollY == want else {
      XCTFail(
        "premise: a typed `q` scrolls the page to \(want), centring paragraph"
          + " \(Self.quokkas[1]), so the next key's return is a scroll")
      return
    }
    type(fixture, "x")
    guard lineReads(fixture, "qx") else { return }
    let back = readUntil(fixture) { $0.scrollY == y0 }
    settle(fixture)
    XCTAssertEqual(
      read(fixture)?.scrollY, y0,
      "`x`, which leaves `qx` matching nothing, must put the page back exactly where it stood as"
        + " the line opened, \(y0); left is scrollY a settle after it, the first reading at \(y0)"
        + " being \(back?.summary ?? "none")")
    send(fixture, .esc)
    settle(fixture)
    XCTAssertEqual(
      read(fixture)?.scrollY, y0,
      "<Esc> after `qx` must leave the page at \(y0); left is scrollY a settle after it")
  }

  // MARK: - QM5

  /// QM5. With an editor pane on `source` and its preview beside it, `/`, `a`, `l` and `p`
  /// typed alone in the editor pane leave the preview's `wolf-search` holding the `alp` of
  /// paragraphs 3 and 5, its `wolf-cur-search` empty, and its `scrollY` where it stood before the
  /// line.
  func testAPreviewBesideAnEditorPanePaintsATypedPatternAndStays() {
    guard let fixture = PreviewViewFixture(inOtherPane: true, source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage() else { return }
    guard let before = read(fixture) else { return }
    guard fixture.handle.active_win() != fixture.previewWin else {
      XCTFail("premise: the editor's window, not the preview's, is Neovim's current window")
      return
    }
    guard typeAlone(fixture, "alp") else { return }
    let want = Self.alphas.map { [Self.unit($0), "alp"] }
    let typed = readUntil(fixture) { $0.search == want }
    XCTAssertTrue(
      typed?.search == want && typed?.cur == [] && typed?.scrollY == before.scrollY,
      "with /alp typed alone in the editor pane, the preview beside it must paint \(want) in"
        + " wolf-search and nothing in wolf-cur-search, and stand at \(before.scrollY), where it"
        + " stood before the line; the reading is \(typed?.summary ?? "none"). An empty"
        + " wolf-search means the scratch took no typed list")
    send(fixture, .esc)
  }

  // MARK: - QM6

  /// QM6. With the page `down` cells off its top, `/` then `q`, each alone, scroll the page to
  /// paragraph 100's match, far below; the view the page answers then, under the open line, is
  /// handed to core through `page_view` once `<Esc>` has closed the line and settled, when it is
  /// one, and the scratch's cursor stays on the line it stood on before the line opened.
  func testAViewTakenUnderASearchLineMovesNoCursorAfterEscape() {
    guard let fixture = searchable() else { return }
    defer { fixture.shutdown() }
    guard let down = scrolledDown(fixture) else { return }
    let win = fixture.previewWin
    let cursorLine = "vim.api.nvim_win_get_cursor(\(win))[1]"
    guard let before = fixture.readback([cursorLine]) else { return }
    let want = down.centred(Self.quokkas[1])
    guard typeAlone(fixture, "q") else { return }
    guard readUntil(fixture, { $0.scrollY == want })?.scrollY == want else {
      XCTFail(
        "premise: a typed `q` scrolls the page to \(want), centring paragraph"
          + " \(Self.quokkas[1]), so a view taken there names that paragraph's place")
      return
    }
    guard fixture.handle.cmdline().active(),
      let view = evaluateInLoadedPage(
        Self.viewScript, in: fixture.web, file: #filePath, line: #line)
    else {
      XCTFail("premise: the / line is still open when the page's view is taken")
      return
    }
    send(fixture, .esc)
    let closed = fixture.base.wake(until: { !fixture.handle.cmdline().active() })
    settle(fixture)
    let forwarded = view.hasPrefix("view:")
    if forwarded {
      fixture.handle.page_view(win, String(view.dropFirst("view:".count)))
    }
    settle(fixture)
    let after = fixture.readback([cursorLine])
    XCTAssertEqual(
      after, before,
      "a view the page answered under the open line, \(view), handed to core after <Esc>"
        + " \(closed ? "closed" : "did not close") the line, must leave the scratch's cursor on"
        + " line \(before), where it stood before the line; left is its line a settle later, the"
        + " view \(forwarded ? "handed" : "not handed, since it was none"). Paragraph"
        + " \(Self.quokkas[1])'s line means the view taken under the line moved it")
  }
}

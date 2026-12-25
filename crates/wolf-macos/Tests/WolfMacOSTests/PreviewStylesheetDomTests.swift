// The preview stylesheet's rules hold in a preview's loaded page, as WebKit lays it out.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The preview stylesheet's DOM tests (specs/markdown-stylesheet.md): each previews a fixture of
/// wolf-core's `tests/testdata/stylesheet/` alone in a pane, through the app's own path from the
/// source buffer to the preview's `WKWebView`, and waits for the page. It then runs wolf-core's
/// `MEASURE_SCRIPT` in `PaneContainerView.previewWorld`, with page script off as the app sets
/// it, and asserts that `wolf_ffi_dom_check` answers no line for the reading. The page is
/// measured with the active range's page logic, `ACTIVE_RANGE_SCRIPT`, installed and nothing
/// active, so the rules hold on a page that can edit in place before any unit is active.
///
/// A loaded page also shows that WebKit asked about the container's `loadHTMLString` as `.other`
/// at its base URL, since `PreviewNavigationDelegate` cancels every other navigation.
///
/// The check judges each coloured element against the custom property the container's root
/// style carries for it, or against the theme's palette for the page's colour scheme when the
/// root carries none. D7 to D10 set up each case on the `colours` fixture, which holds every
/// coloured element.
///
/// D11 runs wolf-core's swap check in the page instead, which times the page logic's `swap()` of
/// two bodies, and asserts that `wolf_ffi_swap_check` answers no line for what it read. D12 to D14
/// run wolf-core's parts checks there (specs/markdown-stylesheet.md#parts), each the script
/// `wolf_ffi_parts_script` gives, and assert that `wolf_ffi_parts_check` answers no line.
///
/// D15 and D16 run wolf-core's call checks (specs/edit-in-place-page.md#active-range), each the
/// script `wolf_ffi_calls_script` gives, and assert that `wolf_ffi_calls_check` answers no line:
/// D15 times each call of the page logic in the long document against a tenth of it, and D16 a
/// `swap()` after the calls that could leave a live range against one before them. D17 reads the
/// cell across a `present()` and a root style, and D18 measures every fixture with the cell's
/// probe in place.
///
/// D19 to D25 run wolf-core's patch checks (specs/edit-in-place-page.md#the-patch) through the
/// same bridge, as `patch-<group>` and `patch-cost`: D19 to D24 each play a group of cases by
/// `patch()` and by `swap()` of the same newer body and judge that the patch left the page as the
/// swap did, or that the page refused a patch it cannot apply and changed nothing, and D25 times
/// a patch against a swap in the long document. No test here reads a painted range's pixels
/// (notes/crates-wolf-core-src-markdown-decisions-projection.md#the-pages-ranges).
///
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | D1 | `testEveryFixtureHoldsInThePreview` | each `wolf_ffi_dom_fixture_names()` gives |
/// | D7 | `testThePageTakesNeovimsColours` | `colours` |
/// | D8 | `testThePageKeepsThePaletteWithoutNeovimsColours` | `colours` |
/// | D9 | `testALinkWithoutAColourIsUnderlined` | `colours` |
/// | D10 | `testThePageKeepsTheDarkPaletteWithoutNeovimsColours` | `colours` |
/// | D11 | `testASwapCostsInProportionToItsBody` | `paragraphs` |
/// | D12 | `testABodysPartsNestItsMarkupAsNoneDo` | `paragraphs` |
/// | D13 | `testTheLongDocumentLaysOutWithPartsAsWithNone` | `paragraphs` |
/// | D14 | `testAChangeNearTheTopCostsAFractionOfALayout` | `paragraphs` |
/// | D15 | `testPageCallsCostAlikeInALongDocument` | `paragraphs` |
/// | D16 | `testASwapAfterTheCallsCostsWhatOneBeforeDoes` | `paragraphs` |
/// | D17 | `testTheCellHoldsAcrossAPresentAndFollowsTheRootStyle` | `paragraphs` |
/// | D18 | `testEveryFixtureHoldsWithTheCellsProbe` | each `wolf_ffi_dom_fixture_names()` gives |
/// | D19 | `testAPatchLeavesThePageAsASwapDoes` | `paragraphs` |
/// | D20 | `testAPatchKeepsTheNodesOfThePartsItKeeps` | `paragraphs` |
/// | D21 | `testAPageRefusesAPatchForAnotherBody` | `paragraphs` |
/// | D22 | `testAPatchAtEitherEndKeepsTheEdgeMargins` | `paragraphs` |
/// | D23 | `testAPatchedRunParsesAsTheWholeBodyDoes` | `paragraphs` |
/// | D24 | `testAPatchedPagePaintsAsASwappedOne` | `paragraphs` |
/// | D25 | `testAPatchCostsAFractionOfASwap` | `paragraphs` |
@MainActor
final class PreviewStylesheetDomTests: XCTestCase {

  /// Every fixture the bridge names, each previewed alone in a pane of its own, keeps the
  /// stylesheet's rules, its top-level blocks included, so a new fixture is loaded with no test
  /// written for it. XCTest goes on past a failing fixture, so each failure names its own.
  func testEveryFixtureHoldsInThePreview() {
    let names = wolf_ffi_dom_fixture_names().map { $0.as_str().toString() }
    guard !names.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture_names() named no fixture, so this test would load none")
      return
    }
    for name in names {
      assertFixtureHolds(name)
    }
  }

  /// D18. Every fixture the bridge names keeps the stylesheet's rules with the cell's probe in
  /// place in the key's span after `metrics()`, and its body is as tall as before the probe: the
  /// probe lays out nothing, and its `pre`, the page's first, takes the colours the sheets give
  /// every `pre` (specs/edit-in-place-page.md#the-cell).
  func testEveryFixtureHoldsWithTheCellsProbe() {
    let names = wolf_ffi_dom_fixture_names().map { $0.as_str().toString() }
    guard !names.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture_names() named no fixture, so this test would load none")
      return
    }
    for name in names {
      assertFixtureHolds(name, prefix: Self.probePrefix)
    }
  }

  /// D7's colours: each group a chain reads first, with `Normal`, the attributes the test sets on
  /// it, and the root-style declarations they give. Every colour is distinct from every other
  /// and from both palettes', so an element that ignores its property shows another colour.
  private static let neovimColours: [(group: String, attributes: String, declarations: [String])] =
    [
      (
        "Normal", "fg = 0xe1e3eb, bg = 0x15171c",
        ["--wolf-normal-fg:#e1e3eb", "--wolf-normal-bg:#15171c"]
      ),
      ("@markup.heading.1.markdown", "fg = 0xf10101", ["--wolf-h1:#f10101"]),
      ("@markup.heading.2.markdown", "fg = 0xf20202", ["--wolf-h2:#f20202"]),
      ("@markup.heading.3.markdown", "fg = 0xf30303", ["--wolf-h3:#f30303"]),
      ("@markup.heading.4.markdown", "fg = 0xf40404", ["--wolf-h4:#f40404"]),
      ("@markup.heading.5.markdown", "fg = 0xf50505", ["--wolf-h5:#f50505"]),
      ("@markup.heading.6.markdown", "fg = 0xf60606", ["--wolf-h6:#f60606"]),
      (
        "@markup.link.label.markdown_inline", "fg = 0x4a7001",
        ["--wolf-link:#4a7001", "--wolf-link-decoration:none"]
      ),
      (
        "@markup.raw.markdown_inline", "fg = 0x6dce01, bg = 0x2d2e01",
        ["--wolf-code-fg:#6dce01", "--wolf-code-bg:#2d2e01"]
      ),
      ("OrlandoCodeBlock", "bg = 0x252501", ["--wolf-pre-bg:#252501"]),
      ("@markup.quote.markdown", "fg = 0xffde01", ["--wolf-quote:#ffde01"]),
      ("WinSeparator", "fg = 0x7f7f8c", ["--wolf-rule:#7f7f8c"]),
      ("StatusLine", "bg = 0xc2bfa5", ["--wolf-th-bg:#c2bfa5"]),
      (
        "Search", "fg = 0x5a5a03, bg = 0x1a1a03",
        ["--wolf-search-fg:#5a5a03", "--wolf-search-bg:#1a1a03"]
      ),
    ]

  /// With a colour set on `Normal` and on each chain's first group, the container's root style
  /// carries each under its property, and every coloured element of the page takes it.
  func testThePageTakesNeovimsColours() {
    guard let fixture = loadedFixture("colours") else { return }
    defer { fixture.shutdown() }
    let script = (fixture.probePath as NSString).deletingLastPathComponent + "/colours.lua"
    let lua = Self.neovimColours.map {
      "vim.api.nvim_set_hl(0, \"\($0.group)\", { \($0.attributes) })"
    }
    do {
      try lua.joined(separator: "\n").write(toFile: script, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(script): \(error)")
      return
    }
    fixture.base.typeEx("luafile \(script)")
    fixture.base.typeEx("doautocmd ColorScheme")
    let wanted = Self.neovimColours.flatMap(\.declarations)
    var style = ""
    let carried = fixture.base.wake(until: {
      style = fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? ""
      return Self.missing(wanted, from: style).isEmpty
    })
    XCTAssertTrue(
      carried,
      "the preview's root style must carry each colour set in Neovim under its property, as"
        + " wolf-core writes them; it lacks \(Self.missing(wanted, from: style)) in"
        + " \(style.debugDescription). All of them missing means the container sends no colours")
    guard carried, let measured = measure(fixture) else { return }
    let root = (measured.reading["root"] as? [String: Any])?["style"] as? String ?? ""
    XCTAssertTrue(
      Self.missing(wanted, from: root).isEmpty,
      "premise: the measured page's root must carry the colours the container sent, or the check"
        + " judges it against others; it lacks \(Self.missing(wanted, from: root)) in"
        + " \(root.debugDescription)")
    assertNoLine("colours", measured.metrics)
  }

  /// With every colour property taken off the page's root, as before Neovim reports any, every
  /// coloured element takes the theme's palette for the page's colour scheme.
  func testThePageKeepsThePaletteWithoutNeovimsColours() {
    guard let fixture = loadedFixture("colours") else { return }
    defer { fixture.shutdown() }
    guard takeColoursOff(fixture), let measured = measure(fixture) else { return }
    assertNoLine("colours", measured.metrics)
  }

  /// With every colour property taken off the page's root and the hosting window in Dark Aqua,
  /// every coloured element takes the theme's dark palette.
  func testThePageKeepsTheDarkPaletteWithoutNeovimsColours() {
    guard let fixture = loadedFixture("colours") else { return }
    defer { fixture.shutdown() }
    guard takeColoursOff(fixture) else { return }
    fixture.window.appearance = NSAppearance(named: .darkAqua)
    guard let measured = measure(fixture) else { return }
    let scheme = measured.reading["scheme"] as? String
    guard scheme == "dark" else {
      XCTFail(
        "premise: with the hosting window in Dark Aqua the page must render in its dark colour"
          + " scheme, but the reading's scheme is \(scheme.map { "'\($0)'" } ?? "missing"), so"
          + " the check would judge the light palette again")
      return
    }
    assertNoLine("colours", measured.metrics)
  }

  /// Under a colorscheme whose link groups set no foreground, a link takes `Normal`'s and is
  /// underlined.
  func testALinkWithoutAColourIsUnderlined() {
    guard let fixture = loadedFixture("colours") else { return }
    defer { fixture.shutdown() }
    let underline = "--wolf-link-decoration:underline"
    var style = ""
    guard
      fixture.base.wake(until: {
        style = fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? ""
        return style.split(separator: ";").contains { $0 == underline }
      })
    else {
      XCTFail(
        "premise: under the test Neovim's colorscheme no link group sets a foreground, so the"
          + " root style must carry \(underline); it reads \(style.debugDescription)")
      return
    }
    guard let measured = measure(fixture) else { return }
    assertNoLine("colours", measured.metrics)
  }

  /// D11. A swap of a body four times another's size takes at most `RATIO_BOUND` times as long in
  /// WebKit, every sheet core embeds loaded: no rule of them makes a change to the body's
  /// children cost time in proportion to their count.
  func testASwapCostsInProportionToItsBody() {
    guard let fixture = loadedFixture("paragraphs") else { return }
    defer { fixture.shutdown() }
    guard let reading = fixture.evaluateInPage(wolf_ffi_swap_script().toString()) else { return }
    let lines = wolf_ffi_swap_check(reading).map { $0.as_str().toString() }
    print("PreviewStylesheetDomTests swap readings: \(reading)")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's swaps break the swap check, specs/markdown-stylesheet.md#selector-cost. Each line"
        + " gives each body's least swap time against the bound, or why no ratio reads:\n"
        + lines.joined(separator: "\n"))
  }

  /// D12. The body of every stylesheet, active-range and parts fixture, parsed in WebKit with each
  /// part replaced by its children, is the tree of the same body with no part, and its parts
  /// stand among the body's children alone.
  func testABodysPartsNestItsMarkupAsNoneDo() {
    assertPartsCheck("tree")
  }

  /// D13. The long document's page is as tall with its parts as with each part replaced by its
  /// children, and every element that carries a `data-wolf-unit` keeps its box.
  func testTheLongDocumentLaysOutWithPartsAsWithNone() {
    assertPartsCheck("layout")
  }

  /// D14. A spacer near the long document's top that loses a row, a paragraph there hidden, and
  /// the body's child that holds it replaced by a parse of itself each cost at most `FRACTION` of
  /// a layout of the whole body.
  func testAChangeNearTheTopCostsAFractionOfALayout() {
    assertPartsCheck("cost")
  }

  /// D15. Each call `call_metrics::BOUNDS` names takes at most its bound times as long in the
  /// long document as in the long document of a tenth of its lines: no call but `swap()` does
  /// work in proportion to the document's length.
  func testPageCallsCostAlikeInALongDocument() {
    assertCallCheck("cost")
  }

  /// D16. A `swap()` of the long document's body after a hundred `view()` calls, after a `hit()`
  /// and after a paint of thousands of ranges takes at most `SWAP_BOUND` times one before them:
  /// no call leaves a live range behind it.
  func testASwapAfterTheCallsCostsWhatOneBeforeDoes() {
    assertCallCheck("swap")
  }

  /// D19. Each edit of wolf-core's `equal` group, with the range in a part the patch replaces,
  /// keeps or moves, or none, and with the window shown whole, leaves the page by `patch()` and
  /// its present as `swap()` of the newer body and the same present leave it.
  func testAPatchLeavesThePageAsASwapDoes() {
    assertCallCheck("patch-equal")
  }

  /// D20. A node marked in a part a patch keeps, or keeps and moves, is the same node after the
  /// patch, and another after the swap of the same body.
  func testAPatchKeepsTheNodesOfThePartsItKeeps() {
    assertCallCheck("patch-kept")
  }

  /// D21. The page refuses, and leaves its body as it was, a patch from another version, one
  /// applied twice, one for another count of parts, one to a body whose markup nests a part, and
  /// one to a body of which a part carries another key.
  func testAPageRefusesAPatchForAnotherBody() {
    assertCallCheck("patch-refused")
  }

  /// D22. A block added after the last, one added before the first, the last deleted, and an edit
  /// inside a last part the markup leaves open each leave the page by a patch as a swap does, the
  /// edge blocks' margins included.
  func testAPatchAtEitherEndKeepsTheEdgeMargins() {
    assertCallCheck("patch-edges")
  }

  /// D23. A run of parts whose raw markup holds a `<frameset>`, a `</body>` or an
  /// `<html lang="x">` patches the page as a swap of the whole body parses it.
  func testAPatchedRunParsesAsTheWholeBodyDoes() {
    assertCallCheck("patch-parser")
  }

  /// D24. The ranges `paint()` registers after a patch and its present, in a part the patch
  /// replaced, kept or moved, are those it registers after a swap of the same body, read from
  /// `CSS.highlights`.
  func testAPatchedPagePaintsAsASwappedOne() {
    assertCallCheck("patch-painted")
  }

  /// D25. The page takes `patch()` of one paragraph near the long document's top with its present
  /// and a layout, the same with the lines of every later part moved, and the first with a string
  /// of thousands of ranges painted again, and each takes at most `patch_metrics::FRACTION` of
  /// `swap()` of the same newer body with the same present, paint and layout.
  func testAPatchCostsAFractionOfASwap() {
    assertCallCheck("patch-cost")
  }

  /// D17. `metrics()` answers the same cell before and after a `present()`, a cell 2 px wider
  /// under a root `letter-spacing` of 2px, and the first cell again once it is gone, and a
  /// presentation drawn whole under it draws with the wider cell: the page measures the cell at
  /// each call and keeps none (specs/edit-in-place-page.md#the-cell).
  func testTheCellHoldsAcrossAPresentAndFollowsTheRootStyle() {
    guard let fixture = loadedFixture("paragraphs") else { return }
    defer { fixture.shutdown() }
    let script = wolf_ffi_active_range_script().toString() + "\n" + Self.cellScript
    guard let reading = fixture.evaluateInPage(script) else { return }
    print("PreviewStylesheetDomTests cell readings: \(reading)")
    guard
      let cells = (try? JSONSerialization.jsonObject(with: Data(reading.utf8))) as? [String: Any]
    else {
      XCTFail("premise: the script's answer is no JSON object: \(reading)")
      return
    }
    let cell = { (key: String) in cells[key] as? [String: Any] }
    let width = { (key: String) in (cell(key)?["width"] as? Double) ?? .nan }
    let w1 = width("m1")
    guard w1 > 0 else {
      XCTFail(
        "premise: metrics() must answer a cell of some width once the faces have loaded: m1"
          + " reads \(String(describing: cells["m1"]))")
      return
    }
    XCTAssertEqual(
      cell("m2").map { NSDictionary(dictionary: $0) },
      cell("m1").map { NSDictionary(dictionary: $0) },
      "metrics() after a present() must answer the cell it answered before, first m2 after it,"
        + " second m1 before it: a cell that differs is a measurement the present() changed")
    let w3 = width("m3")
    XCTAssertEqual(
      w3, w1 + 2, accuracy: 0.01,
      "metrics() under a root letter-spacing of 2px must answer a cell 2 px wider than \(w1), the"
        + " cell before it: it reads \(w3). \(w1) again is a cell the page kept and did not measure"
        + " again; NaN is no cell")
    let drawn = width("whole")
    XCTAssertEqual(
      drawn, w3, accuracy: 0.01,
      "a presentation drawn whole under the root letter-spacing must draw with \(w3), the cell"
        + " metrics() answers under it: cell(0, 0) reads \(drawn) wide. \(w1) is the cell of the"
        + " presentation before the turn; NaN is no cell drawn")
    XCTAssertEqual(
      cell("m4").map { NSDictionary(dictionary: $0) },
      cell("m1").map { NSDictionary(dictionary: $0) },
      "metrics() once the root letter-spacing is gone must answer the first cell again, first m4,"
        + " second m1")
  }

  // MARK: - Helpers

  /// Runs the script of wolf-core's call check `name` on the `paragraphs` fixture's loaded page,
  /// prints its reading, and asserts that `wolf_ffi_calls_check` answers no line for it.
  private func assertCallCheck(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    let script = wolf_ffi_calls_script(name).toString()
    guard !script.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_calls_script(\"\(name)\") answered nothing, so no call check is named"
          + " so", file: file, line: line)
      return
    }
    guard let fixture = loadedFixture("paragraphs", file: file, line: line) else { return }
    defer { fixture.shutdown() }
    guard let reading = fixture.evaluateInPage(script, file: file, line: line) else { return }
    let lines = wolf_ffi_calls_check(name, reading).map { $0.as_str().toString() }
    print("PreviewStylesheetDomTests calls \(name) readings: \(reading)")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page logic breaks the call check \(name), specs/edit-in-place-page.md#active-range"
        + " or #the-patch. Each line names a call, a swap or a patch past its bound, a case the"
        + " patch left otherwise than the swap, or why the check judged nothing:\n"
        + lines.joined(separator: "\n"), file: file, line: line)
  }

  /// What D17 runs after `ACTIVE_RANGE_SCRIPT`, as wolf-gnome's DG9 runs it: `metrics()` once the
  /// faces have loaded, after a `present()` of the first paragraph with no cursor, under a root
  /// `letter-spacing` of 2px, the cell of a presentation of the same range drawn whole under it,
  /// and `metrics()` once the property is gone.
  private static let cellScript = """
    const W = window.__wolfInPlace;
    W.metrics();
    await document.fonts.ready;
    const m1 = W.metrics();
    const [first, last] = document.querySelector('p[data-wolf-unit]').getAttribute('data-wolf-unit')
      .split(' ')[0].split('-').map(Number);
    const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
      bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
    const presentation = (rows, whole) => ({
      frame: { version: 1, first, last, rows, anchor: 0, act: 1,
        scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole,
        land: { seq: 0, row: null } },
      lines: Array.from({ length: rows }, (_, k) => [run('row ' + k)]),
      cursor: null,
      focused: true,
    });
    W.present(presentation(2, false), window.scrollY);
    const m2 = W.metrics();
    document.documentElement.style.setProperty('letter-spacing', '2px');
    const m3 = W.metrics();
    W.present(presentation(12, true), window.scrollY);
    const whole = W.cell(0, 0);
    document.documentElement.style.removeProperty('letter-spacing');
    const m4 = W.metrics();
    return JSON.stringify({ m1, m2, m3, whole, m4 });
    """

  /// What D18 runs between `ACTIVE_RANGE_SCRIPT` and `MEASURE_SCRIPT`, as wolf-gnome's DG10 runs
  /// it: `metrics()` once, and in place of the metrics `{"probePremise": why}` when no
  /// `pre > code` stands in the key's span after it, or when the body's height changed across it.
  private static let probePrefix = """
    const probeHeightBefore = document.body.getBoundingClientRect().height;
    window.__wolfInPlace.metrics();
    await document.fonts.ready;
    const probeHeightAfter = document.body.getBoundingClientRect().height;
    if (document.body.firstChild.querySelector('pre > code') === null) {
      return JSON.stringify({ probePremise: "no `pre > code` stands in the key's span after " +
        "metrics(), so the cell's probe is not in place" });
    }
    if (probeHeightAfter !== probeHeightBefore) {
      return JSON.stringify({ probePremise: 'the body is ' + probeHeightAfter + ' px tall with ' +
        "the cell's probe in place, against " + probeHeightBefore + ' px before metrics()' });
    }

    """

  /// Runs the script of wolf-core's parts check `name` on the `paragraphs` fixture's loaded page,
  /// prints its reading, and asserts that `wolf_ffi_parts_check` answers no line for it.
  private func assertPartsCheck(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    let script = wolf_ffi_parts_script(name).toString()
    guard !script.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_parts_script(\"\(name)\") answered nothing, so no parts check is"
          + " named so", file: file, line: line)
      return
    }
    guard let fixture = loadedFixture("paragraphs", file: file, line: line) else { return }
    defer { fixture.shutdown() }
    guard let reading = fixture.evaluateInPage(script, file: file, line: line) else { return }
    let lines = wolf_ffi_parts_check(name, reading).map { $0.as_str().toString() }
    print("PreviewStylesheetDomTests parts \(name) readings: \(reading.prefix(2000))")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page breaks the parts' \(name) check, specs/markdown-stylesheet.md#parts. Each"
        + " line names a source whose tree differs, a box or a height that moved, or a cost past"
        + " its fraction, or why the check judged nothing:\n" + lines.joined(separator: "\n"),
      file: file, line: line)
  }

  /// The script `measure(_:)` runs on a page: wolf-core's `ACTIVE_RANGE_SCRIPT`, which
  /// installs the active range's page logic and activates nothing, then `MEASURE_SCRIPT`.
  private static var measureScript: String {
    wolf_ffi_active_range_script().toString() + "\n" + wolf_ffi_dom_measure_script().toString()
  }

  /// Previews the stylesheet fixture `name` alone in a pane and waits for its page; `nil`, with
  /// the test failed, when either does not happen. The caller shuts the fixture down.
  private func loadedFixture(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
  ) -> PreviewViewFixture? {
    let source = wolf_ffi_dom_fixture(name).toString()
    guard !source.isEmpty,
      let fixture = PreviewViewFixture(split: false, source: source, file: file, line: line)
    else {
      if source.isEmpty {
        XCTFail(
          "premise: wolf_ffi_dom_fixture(\"\(name)\") answered nothing", file: file, line: line)
      }
      return nil
    }
    guard fixture.waitForPage(file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// `MEASURE_SCRIPT`'s reading of `fixture`'s loaded page, as the script answered it and
  /// decoded; `nil`, with the test failed, when the script does not answer JSON.
  private func measure(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> (metrics: String, reading: [String: Any])? {
    guard
      let metrics = fixture.evaluateInPage(
        Self.measureScript, file: file, line: line)
    else { return nil }
    guard
      let reading = (try? JSONSerialization.jsonObject(with: Data(metrics.utf8)))
        as? [String: Any]
    else {
      XCTFail(
        "premise: the reading is no JSON object: \(metrics.prefix(500))", file: file, line: line)
      return nil
    }
    return (metrics, reading)
  }

  /// Waits for the container to put a `--wolf-` colour property on `fixture`'s page root, then
  /// takes every one off, as the page is before Neovim reports a colour; false, with the test
  /// failed, when there is none to take off.
  private func takeColoursOff(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    guard
      fixture.base.wake(until: {
        (fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? "")
          .contains("--wolf-")
      })
    else {
      XCTFail(
        "premise: the preview's root style never carried a colour property to take off, so this"
          + " reading would be the page the container loaded", file: file, line: line)
      return false
    }
    guard
      let removed = fixture.evaluateInPage(
        """
        const root = document.documentElement;
        const declarations = (root.getAttribute('style') ?? '').split(';');
        const kept = declarations.filter((d) => !d.trim().startsWith('--wolf-'));
        root.setAttribute('style', kept.join(';'));
        return String(declarations.length - kept.length);
        """, file: file, line: line)
    else { return false }
    guard (Int(removed) ?? 0) > 0 else {
      XCTFail(
        "premise: the page's root carried no --wolf- declaration to take off (\(removed)), so"
          + " this reading would be the page the container loaded", file: file, line: line)
      return false
    }
    return true
  }

  /// Asserts that `wolf_ffi_dom_check` answers no line for the fixture `name` and `metrics`.
  private func assertNoLine(
    _ name: String, _ metrics: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    let lines = wolf_ffi_dom_check(name, metrics).map { $0.as_str().toString() }
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page of \(name).markdown breaks the stylesheet's rules. Each line is a rule's"
        + " anchor, the element or block and what it read against what the rule wants, or why the"
        + " check judged nothing:\n\(lines.joined(separator: "\n"))", file: file, line: line)
  }

  /// The declarations of `wanted` that `style`, `;`-separated, does not hold.
  private static func missing(_ wanted: [String], from style: String) -> [String] {
    let declared = Set(style.split(separator: ";").map(String.init))
    return wanted.filter { !declared.contains($0) }
  }

  /// Previews the stylesheet fixture `name` alone in a pane, measures its loaded page and
  /// asserts that the check answers no line. `prefix` runs between `ACTIVE_RANGE_SCRIPT` and
  /// `MEASURE_SCRIPT`; when it answers `{"probePremise": why}` in place of the metrics, that `why`
  /// fails the fixture.
  private func assertFixtureHolds(
    _ name: String, prefix: String = "", file: StaticString = #filePath, line: UInt = #line
  ) {
    let source = wolf_ffi_dom_fixture(name).toString()
    guard !source.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture(\"\(name)\") answered nothing, so the bridge compiles in"
          + " no stylesheet fixture by that name", file: file, line: line)
      return
    }
    guard let fixture = PreviewViewFixture(split: false, source: source, file: file, line: line)
    else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage(file: file, line: line),
      let metrics = fixture.evaluateInPage(
        wolf_ffi_active_range_script().toString() + "\n" + prefix
          + wolf_ffi_dom_measure_script().toString(), file: file, line: line)
    else { return }

    let reading =
      (try? JSONSerialization.jsonObject(with: Data(metrics.utf8))) as? [String: Any] ?? [:]
    if let why = reading["probePremise"] as? String {
      XCTFail("\(name).markdown: premise: \(why)", file: file, line: line)
      return
    }
    let blocks = reading["blocks"] as? [[String: Any]] ?? []

    let lines = wolf_ffi_dom_check(name, metrics).map { $0.as_str().toString() }
    let body = reading["body"] as? [String: Any] ?? [:]
    let used = (reading["used"] as? [[String: Any]] ?? []).map {
      "\($0["family"] as? String ?? "?") \($0["style"] as? String ?? "?")"
    }
    print(
      "PreviewStylesheetDomTests \(name) readings: \(blocks.count) block(s); body background"
        + " \(body["background"] ?? "?"), colour \(body["color"] ?? "?"); used faces \(used);"
        + " \(lines.count) line(s)")
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's layout of \(name).markdown in the preview breaks the stylesheet's rules. Each"
        + " line is a rule's anchor, the block and what it read against what the rule wants, or"
        + " why the check judged nothing:\n\(lines.joined(separator: "\n"))", file: file,
      line: line)
  }
}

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

  // MARK: - Helpers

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

  /// The script every test measures its page with: wolf-core's `ACTIVE_RANGE_SCRIPT`, which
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
  /// asserts that the check answers no line.
  private func assertFixtureHolds(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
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
        Self.measureScript, file: file, line: line)
    else { return }

    let reading =
      (try? JSONSerialization.jsonObject(with: Data(metrics.utf8))) as? [String: Any] ?? [:]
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

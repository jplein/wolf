// The preview stylesheet's rules hold in a preview's loaded page, as WebKit lays it out.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The preview stylesheet's DOM tests (specs/markdown-stylesheet.md): each previews one fixture
/// of wolf-core's `tests/testdata/stylesheet/` alone in a pane, through the app's own path from
/// the source buffer to the preview's `WKWebView`, and waits for the page. It then runs wolf-core's
/// `MEASURE_SCRIPT` in `PaneContainerView.previewWorld`, with page script off as the app sets
/// it, and asserts that `wolf_ffi_dom_check` answers no line for the reading.
///
/// A loaded page also shows that WebKit asked about the container's `loadHTMLString` as `.other`
/// at its base URL, since `PreviewNavigationDelegate` cancels every other navigation.
///
/// The check judges each coloured element against the custom property the container's root
/// style carries for it, or against the theme's palette for the page's colour scheme when the
/// root carries none. D7 to D9 set up each case on the `colours` fixture, which holds every
/// coloured element.
///
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | D1 | `testTheHeadingsFixtureHoldsInThePreview` | `headings` |
/// | D2 | `testTheParagraphsFixtureHoldsInThePreview` | `paragraphs` |
/// | D3 | `testTheScenesFixtureHoldsInThePreview` | `scenes` |
/// | D4 | `testTheInlineCodeFixtureHoldsInThePreview` | `inline-code` |
/// | D5 | `testTheBordersFixtureHoldsInThePreview` | `borders` |
/// | D6 | `testTheFacesFixtureHoldsInThePreview` | `faces` |
/// | D7 | `testThePageTakesNeovimsColours` | `colours` |
/// | D8 | `testThePageKeepsThePaletteWithoutNeovimsColours` | `colours` |
/// | D9 | `testALinkWithoutAColourIsUnderlined` | `colours` |
@MainActor
final class PreviewStylesheetDomTests: XCTestCase {

  /// Every heading level after a paragraph and after another heading, one line below the block
  /// before it, on the grid and in its face.
  func testTheHeadingsFixtureHoldsInThePreview() {
    assertFixtureHolds("headings")
  }

  /// The paragraph rule: indents, closed gaps and kept space after every other block kind,
  /// inside a quote and a list item, and across a comment.
  func testTheParagraphsFixtureHoldsInThePreview() {
    assertFixtureHolds("paragraphs")
  }

  /// Scene markers centred on one line, and scene ends closing their gaps across comments.
  func testTheScenesFixtureHoldsInThePreview() {
    assertFixtureHolds("scenes")
  }

  /// Inline code in paragraphs, headings and a list item grows no line box.
  func testTheInlineCodeFixtureHoldsInThePreview() {
    assertFixtureHolds("inline-code")
  }

  /// Tables and rules keep the grid below them through their compensation.
  func testTheBordersFixtureHoldsInThePreview() {
    assertFixtureHolds("borders")
  }

  /// Every bundled face, upright and italic, is used and loaded from its inlined file.
  func testTheFacesFixtureHoldsInThePreview() {
    assertFixtureHolds("faces")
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
    guard
      fixture.base.wake(until: {
        (fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? "")
          .contains("--wolf-")
      })
    else {
      XCTFail(
        "premise: the preview's root style never carried a colour property to take off, so this"
          + " reading would be the page the container loaded")
      return
    }
    guard
      let removed = fixture.evaluateInPage(
        """
        const root = document.documentElement;
        const declarations = (root.getAttribute('style') ?? '').split(';');
        const kept = declarations.filter((d) => !d.trim().startsWith('--wolf-'));
        root.setAttribute('style', kept.join(';'));
        return String(declarations.length - kept.length);
        """)
    else { return }
    guard (Int(removed) ?? 0) > 0 else {
      XCTFail(
        "premise: the page's root carried no --wolf- declaration to take off (\(removed)), so"
          + " this reading would be the page the container loaded")
      return
    }
    guard let measured = measure(fixture) else { return }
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

  // MARK: - Helpers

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
        wolf_ffi_dom_measure_script().toString(), file: file, line: line)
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
  ///
  /// The first block's label must be the fixture's opening word, so a page other than the
  /// fixture's fails as a premise: an empty body breaks no rule of some fixtures.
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
        wolf_ffi_dom_measure_script().toString(), file: file, line: line)
    else { return }

    let opening =
      source.split(whereSeparator: \.isWhitespace).first { $0.allSatisfy(\.isLetter) }
      .map(String.init) ?? ""
    let reading =
      (try? JSONSerialization.jsonObject(with: Data(metrics.utf8))) as? [String: Any] ?? [:]
    let blocks = reading["blocks"] as? [[String: Any]] ?? []
    let firstLabel = blocks.first?["label"] as? String
    guard !opening.isEmpty, firstLabel == opening else {
      XCTFail(
        "premise: the page's first block must carry \(name)'s opening word '\(opening)', but"
          + " it reads \(firstLabel.map { "'\($0)'" } ?? "no block"): the preview loaded a page"
          + " other than the fixture's. Metrics: \(metrics.prefix(500))", file: file, line: line)
      return
    }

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

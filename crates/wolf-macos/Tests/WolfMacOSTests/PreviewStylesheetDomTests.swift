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
/// it, and asserts that `wolf_ffi_dom_check` answers no line for the reading.
///
/// A loaded page also shows that WebKit asked about the container's `loadHTMLString` as `.other`
/// at its base URL, since `PreviewNavigationDelegate` cancels every other navigation.
///
/// The app's path renders a test's preview in its pane's theme, Traditional while nothing stores
/// another default, and a page of another theme differs from it in its head's style alone. So
/// before it measures a fixture's page, a test puts the style of the head of the fixture's theme,
/// as `wolf_ffi_dom_fixture_style` answers it, into the page the app loaded, and waits for that
/// style's faces.
///
/// The check judges each coloured element against the custom property the container's root
/// style carries for it, or against the theme's palette for the page's colour scheme when the
/// root carries none. D7 to D10 set up each case on the `colours` fixture, which holds every
/// coloured element. D11 puts the editor's cells on the Manuscript fixture's root.
///
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | D1 | `testEveryFixtureHoldsInThePreview` | each `wolf_ffi_dom_fixture_names()` gives |
/// | D7 | `testThePageTakesNeovimsColours` | `colours` |
/// | D8 | `testThePageKeepsThePaletteWithoutNeovimsColours` | `colours` |
/// | D9 | `testALinkWithoutAColourIsUnderlined` | `colours` |
/// | D10 | `testThePageKeepsTheDarkPaletteWithoutNeovimsColours` | `colours` |
/// | D11 | `testManuscriptTakesTheEditorsCells` | `manuscript` |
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

  /// D11's root-style declarations: the editor's font size and cell height, off Manuscript's
  /// defaults, so a page that ignores the root's cells shows the defaults' lines.
  private static let editorCells = [
    "--wolf-editor-font-size:13px", "--wolf-editor-cell-height:21px",
  ]

  /// With the editor's cells on the root of the Manuscript fixture's page, every element is set
  /// at their font size on lines of their cell height, which the check reads from the root.
  func testManuscriptTakesTheEditorsCells() {
    guard let fixture = loadedFixture("manuscript") else { return }
    defer { fixture.shutdown() }
    guard putFixtureStyle("manuscript", in: fixture) else { return }
    guard
      fixture.base.wake(until: {
        (fixture.container.previewRootStyle(forWin: fixture.previewWin) ?? "")
          .contains("--wolf-")
      })
    else {
      XCTFail(
        "premise: the preview's root style never carried the container's colours, so the"
          + " container could still replace the root's style after the cells are put on it")
      return
    }
    guard
      fixture.evaluateInPage(
        """
        const root = document.documentElement;
        root.setAttribute('style', (root.getAttribute('style') ?? '') + cells);
        return root.getAttribute('style') ?? '';
        """, arguments: ["cells": ";" + Self.editorCells.joined(separator: ";")]) != nil,
      let measured = measure(fixture)
    else { return }
    let root = (measured.reading["root"] as? [String: Any])?["style"] as? String ?? ""
    XCTAssertTrue(
      Self.missing(Self.editorCells, from: root).isEmpty,
      "premise: the measured page's root must carry the editor's cells put on it, or the check"
        + " judges it against Manuscript's defaults; it lacks"
        + " \(Self.missing(Self.editorCells, from: root)) in \(root.debugDescription)")
    assertNoLine("manuscript", measured.metrics)
  }

  // MARK: - Helpers

  /// Puts the style of the head of the theme the stylesheet fixture `name` names, as
  /// `wolf_ffi_dom_fixture_style` answers it, into `fixture`'s loaded page in place of the style
  /// the app's path gave it, and waits for the faces that style declares; false, with the test
  /// failed, when the bridge answers no style or the page's style is not it afterwards.
  private func putFixtureStyle(
    _ name: String, in fixture: PreviewViewFixture, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    let css = wolf_ffi_dom_fixture_style(name).toString()
    guard !css.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture_style(\"\(name)\") answered nothing, so the bridge has no"
          + " fixture by that name or does not parse it", file: file, line: line)
      return false
    }
    guard
      let answer = fixture.evaluateInPage(
        """
        const style = document.head.querySelector('style');
        if (!style) {
          return 'the page has no style element in its head';
        }
        if (style.textContent !== css) {
          style.textContent = css;
        }
        document.body.getBoundingClientRect();
        await document.fonts.ready;
        return style.textContent === css ? 'equal' : 'the style reads another text';
        """, arguments: ["css": css], file: file, line: line)
    else { return false }
    guard answer == "equal" else {
      XCTFail(
        "premise: the page's style must be the \(css.utf8.count) bytes of \(name)'s theme after"
          + " the test puts it in, but \(answer), so the reading would be of another theme's page",
        file: file, line: line)
      return false
    }
    return true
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
      putFixtureStyle(name, in: fixture, file: file, line: line),
      let metrics = fixture.evaluateInPage(
        wolf_ffi_dom_measure_script().toString(), file: file, line: line)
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

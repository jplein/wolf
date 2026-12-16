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
/// D7 and D8 read the body's background in the same reading: `Normal`'s, which the container's
/// root style carries, and the theme's own for the page's colour scheme once the root carries
/// none.
///
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | D1 | `testTheHeadingsFixtureHoldsInThePreview` | `headings` |
/// | D2 | `testTheParagraphsFixtureHoldsInThePreview` | `paragraphs` |
/// | D3 | `testTheScenesFixtureHoldsInThePreview` | `scenes` |
/// | D4 | `testTheInlineCodeFixtureHoldsInThePreview` | `inline-code` |
/// | D5 | `testTheBordersFixtureHoldsInThePreview` | `borders` |
/// | D6 | `testTheFacesFixtureHoldsInThePreview` | `faces` |
/// | D7 | `testThePageTakesNormalsBackground` | `headings` |
/// | D8 | `testThePageKeepsTheThemeBackgroundWithoutNormal` | `headings` |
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

  /// The body takes the `Normal` background the container's root style carries.
  func testThePageTakesNormalsBackground() {
    guard let fixture = loadedFixture("headings") else { return }
    defer { fixture.shutdown() }
    let normal = fixture.handle.default_bg()
    guard normal.set else {
      XCTFail("premise: Neovim reported no Normal background, so the page has none to take")
      return
    }
    guard let reading = measure(fixture) else { return }
    let want = Self.computed(normal.rgb)
    XCTAssertEqual(
      Self.bodyBackground(reading), want,
      "the body's background must be Normal's, \(want), which the container's root style carries"
        + " as --wolf-normal-bg. The theme's own colour means the style carries no background or"
        + " the theme's body does not read it")
  }

  /// With the property gone from the root, the body takes the theme's own background for the
  /// page's colour scheme.
  func testThePageKeepsTheThemeBackgroundWithoutNormal() {
    guard let fixture = loadedFixture("headings") else { return }
    defer { fixture.shutdown() }
    guard
      let removed = fixture.evaluateInPage(
        "return document.documentElement.style.removeProperty('--wolf-normal-bg');")
    else { return }
    guard !removed.isEmpty else {
      XCTFail(
        "premise: the page's root carried no --wolf-normal-bg to remove, so this reading would be"
          + " the page the container loaded")
      return
    }
    guard let reading = measure(fixture) else { return }
    let scheme = reading["scheme"] as? String
    let themes = ["dark": "rgb(27, 27, 27)", "light": "rgb(244, 244, 244)"]
    guard let want = scheme.flatMap({ themes[$0] }) else {
      XCTFail(
        "premise: the reading names the colour scheme \(scheme ?? "nil"), neither dark nor light,"
          + " so MEASURE_SCRIPT reports no scheme to choose the theme's colour by")
      return
    }
    XCTAssertEqual(
      Self.bodyBackground(reading), want,
      "with no Normal background on the root the body must take the theme's own \(want) for its"
        + " \(scheme ?? "") scheme. rgba(0, 0, 0, 0) means the theme's background has no fallback")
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

  /// `MEASURE_SCRIPT`'s reading of `fixture`'s loaded page, decoded; `nil`, with the test failed,
  /// when the script does not answer JSON.
  private func measure(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> [String: Any]? {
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
    return reading
  }

  /// The body's computed background in `reading`.
  private static func bodyBackground(_ reading: [String: Any]) -> String? {
    (reading["body"] as? [String: Any])?["background"] as? String
  }

  /// The packed `0x00RRGGBB` `rgb` as WebKit computes an opaque colour: `rgb(r, g, b)`.
  private static func computed(_ rgb: UInt32) -> String {
    "rgb(\((rgb >> 16) & 0xFF), \((rgb >> 8) & 0xFF), \(rgb & 0xFF))"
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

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
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | D1 | `testTheHeadingsFixtureHoldsInThePreview` | `headings` |
/// | D2 | `testTheParagraphsFixtureHoldsInThePreview` | `paragraphs` |
/// | D3 | `testTheScenesFixtureHoldsInThePreview` | `scenes` |
/// | D4 | `testTheInlineCodeFixtureHoldsInThePreview` | `inline-code` |
/// | D5 | `testTheBordersFixtureHoldsInThePreview` | `borders` |
/// | D6 | `testTheFacesFixtureHoldsInThePreview` | `faces` |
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

  // MARK: - Helpers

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

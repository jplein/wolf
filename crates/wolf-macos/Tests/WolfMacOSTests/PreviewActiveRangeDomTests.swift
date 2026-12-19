// The active range's page logic keeps its rules in a preview's loaded page, as WebKit lays it out.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The active range's page tests (specs/markdown-stylesheet.md#active-range): each previews a
/// fixture of wolf-core's `tests/testdata/active-range/` alone in a pane, through the app's own
/// path from the source buffer to the preview's `WKWebView`, and waits for the page. It then runs
/// the fixture's scenario, `wolf_ffi_active_range_scenario`, in `PaneContainerView.previewWorld`,
/// which installs wolf-core's `ACTIVE_RANGE_SCRIPT`, runs the fixture's steps and reads the page
/// before the first and after each, and asserts that `wolf_ffi_active_range_check` answers no
/// line for the readings.
///
/// The check judges each step's premise against the viewport too, so a preview pane too short or
/// too tall to set up a step's case fails rather than passing it unjudged.
///
/// A lone preview's root is capped narrower than its pane, as `PreviewMarginTests` premises, so
/// its auto side margins put the content column right of the root's padding, and `slot()`'s left
/// edge is judged in the document's coordinates rather than the root's. A page whose content
/// column starts within the root's padding fails as a premise.
///
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | AM1 | `testEveryActiveRangeFixtureHoldsInThePreview` | each the bridge names |
@MainActor
final class PreviewActiveRangeDomTests: XCTestCase {

  /// Every fixture the bridge names, each previewed alone in a pane of its own, keeps the active
  /// range's rules at every step, so a new fixture is run with no test written for it. XCTest
  /// goes on past a failing fixture, so each failure names its own.
  func testEveryActiveRangeFixtureHoldsInThePreview() {
    let names = wolf_ffi_active_range_fixture_names().map { $0.as_str().toString() }
    guard !names.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_active_range_fixture_names() named no fixture, so this test would run"
          + " none")
      return
    }
    for name in names {
      assertFixtureHolds(name)
    }
  }

  // MARK: - Helpers

  /// Previews the active-range fixture `name` alone in a pane, runs its scenario in the loaded
  /// page and asserts that the check answers no line for the readings.
  private func assertFixtureHolds(
    _ name: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    let source = wolf_ffi_active_range_fixture(name).toString()
    let scenario = wolf_ffi_active_range_scenario(name).toString()
    guard !source.isEmpty, !scenario.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_active_range_fixture(\"\(name)\") answered \(source.count)"
          + " character(s) and wolf_ffi_active_range_scenario \(scenario.count): empty means the"
          + " bridge compiles in no active-range fixture by that name, or core does not parse it",
        file: file, line: line)
      return
    }
    guard let fixture = PreviewViewFixture(split: false, source: source, file: file, line: line)
    else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage(file: file, line: line),
      let readings = fixture.evaluateInPage(scenario, file: file, line: line)
    else { return }

    let parsed =
      (try? JSONSerialization.jsonObject(with: Data(readings.utf8))) as? [String: Any] ?? [:]
    let before = parsed["before"] as? [String: Any] ?? [:]
    let steps = parsed["steps"] as? [[String: Any]] ?? []
    let scrolls = steps.map { "\(($0["reading"] as? [String: Any])?["scrollY"] ?? "?")" }
    let columnLeft = (before["column"] as? [String: Any])?["left"] as? Double
    let column = columnLeft.map { "\($0)" } ?? "?"

    let lines = wolf_ffi_active_range_check(name, readings).map { $0.as_str().toString() }
    print(
      "PreviewActiveRangeDomTests \(name) readings: viewport \(before["innerHeight"] ?? "?") tall;"
        + " column left \(column); scrollY before \(before["scrollY"] ?? "?") and after each step"
        + " \(scrolls); \(lines.count) line(s)")
    XCTAssertGreaterThanOrEqual(
      columnLeft ?? -1, EditorInset.padding + 1,
      "premise: \(name).markdown's content column's left edge reads \(column) in the document,"
        + " within the root's \(EditorInset.padding)-pt padding and 1 pt, so the preview's capped"
        + " root carries no left margin and the page cannot tell a document coordinate from one"
        + " read against the root", file: file, line: line)
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page of \(name).markdown in the preview breaks the active range's rules. Each"
        + " line is a rule's anchor, the step and what it read against what the rule wants, or"
        + " why the check judged nothing:\n\(lines.joined(separator: "\n"))", file: file,
      line: line)
  }
}

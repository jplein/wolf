// The active range's page logic keeps its rules in a preview's loaded page, as WebKit lays it out.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The active range's page tests (specs/edit-in-place-page.md#active-range): each previews a
/// fixture of wolf-core's `tests/testdata/active-range/` alone in a pane, through the app's own
/// path from the source buffer to the preview's `WKWebView`, and waits for the page and for the
/// body core holds (`PreviewViewFixture.waitForSettledBody()`). It then runs the fixture's
/// scenario, `wolf_ffi_active_range_scenario`, in `PaneContainerView.previewWorld`, which
/// installs wolf-core's `ACTIVE_RANGE_SCRIPT`, runs the fixture's steps and reads the page before
/// the first and after each, and asserts that `wolf_ffi_active_range_check` answers no line for
/// the readings.
///
/// The check judges each step's premise against the viewport too, so a preview pane too short or
/// too tall to set up a step's case fails rather than passing it unjudged.
///
/// A lone preview's root is capped narrower than its pane, as `PreviewMarginTests` premises, so
/// its auto side margins put the content column right of the root's padding, and `slot()`'s left
/// edge is judged in the document's coordinates rather than the root's. A page whose content
/// column starts within the root's padding fails as a premise.
///
/// The `cell` fixture also runs on a full-width preview, whose content column starts at the
/// root's padding, so the cell's columns are judged against the widest column. There a content
/// column that starts past the root's padding and 1 pt fails as a premise.
///
/// AM3 runs what AM1 and AM2 run on a page in Modern's style and AM4 on one in Manuscript's,
/// each putting that style into the page the app loaded, as the stylesheet's DOM tests put in
/// the `modern` and `manuscript` fixtures' theme.
///
/// | ID | Test | Fixture |
/// | --- | --- | --- |
/// | AM1 | `testEveryActiveRangeFixtureHoldsInThePreview` | each the bridge names |
/// | AM2 | `testTheCellFixtureHoldsOnAFullWidthPreview` | `cell`, full width |
/// | AM3 | `testEveryActiveRangeFixtureHoldsInModern` | AM1's and AM2's, in Modern |
/// | AM4 | `testEveryActiveRangeFixtureHoldsInManuscript` | AM1's and AM2's, in Manuscript |
/// | AM5 | `testTheGridAskAnswersOnceAFailedCodeFaceSettles` | `cell`, its code face failing |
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

  /// AM2. The `cell` fixture, previewed alone on a full-width root, keeps the active range's
  /// rules at every step, the cell's among them, so the columns `metrics()` answers are judged on
  /// a content column that starts at the root's padding as well as on AM1's capped one.
  func testTheCellFixtureHoldsOnAFullWidthPreview() {
    assertFixtureHolds("cell", fullWidth: true)
  }

  /// AM3. Every fixture the bridge names, and the `cell` fixture on a full-width root, keeps the
  /// active range's rules at every step on a page in Modern's style.
  func testEveryActiveRangeFixtureHoldsInModern() {
    assertEveryFixtureHolds(theme: "modern")
  }

  /// AM4. Every fixture the bridge names, and the `cell` fixture on a full-width root, keeps the
  /// active range's rules at every step on a page in Manuscript's style, whose rows are set in
  /// its own face and size and whose cell is its own line tall.
  func testEveryActiveRangeFixtureHoldsInManuscript() {
    assertEveryFixtureHolds(theme: "manuscript")
  }

  /// AM5. On the `cell` fixture's preview, once a style gives code a face whose load fails, the
  /// grid ask `PagePresentationSeam.metricsJS` reads `null` in the task that starts that load and
  /// answers the columns and rows `metrics()` answers once that load has settled, so a pane
  /// learns the cell then (specs/edit-in-place-page.md#the-cell).
  func testTheGridAskAnswersOnceAFailedCodeFaceSettles() {
    let source = wolf_ffi_active_range_fixture("cell").toString()
    guard let fixture = PreviewViewFixture(split: false, source: source) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage() else { return }
    let script = """
      const logic = window.__wolfInPlace;
      logic.metrics();
      await document.fonts.ready;
      const style = document.createElement('style');
      style.textContent = failFace;
      document.head.appendChild(style);
      const first = logic.metrics();
      const grid = await (async () => {
      \(PagePresentationSeam.metricsJS)
      })();
      const asked = performance.now();
      let m = logic.metrics();
      while (m === null && performance.now() - asked < \(Self.settledCeilingMs)) {
        await new Promise((resolve) => setTimeout(resolve, 10));
        m = logic.metrics();
      }
      return JSON.stringify({ first, grid, after: m && [m.columns, m.rows] });
      """
    guard let answer = fixture.evaluateInPage(script, arguments: ["failFace": Self.failFaceCSS])
    else { return }
    let read = (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [String: Any]
    XCTAssertTrue(
      read?["first"] is NSNull,
      "premise: metrics() asked in the task that starts the failing face's load must read null,"
        + " so the ask waits for that load; it read \(answer)")
    let grid = read?["grid"] as? [Int]
    let after = read?["after"] as? [Int]
    XCTAssertNotNil(
      after, "premise: metrics() must answer a cell once the failed load settled; read \(answer)")
    XCTAssertEqual(
      grid, after,
      "the grid ask must answer the columns and rows the page measures once the failed code"
        + " face's load settles, asking again as the page sends wolfcell; it read \(answer)")
  }

  /// How long AM5 asks `metrics()` again after the grid ask answers, in milliseconds, until it
  /// answers a cell: far past the few milliseconds a failed code face's load took to settle.
  private static let settledCeilingMs = 5000

  /// A style giving code a face whose `data:` URL holds no font, so its load ends in `error`, as
  /// the `cell` fixture's `fail-face` step gives it.
  private static let failFaceCSS = """
    @font-face {
      font-family: 'Wolf Unloadable';
      font-display: swap;
      src: url(data:font/ttf;base64,AAAA);
    }
    body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }
    """

  // MARK: - Helpers

  /// Every fixture the bridge names on a capped preview, and the `cell` fixture on a full-width
  /// one, each previewed alone in a pane of its own with the style of the stylesheet fixture
  /// `theme` names put in, through `assertFixtureHolds`.
  private func assertEveryFixtureHolds(theme: String) {
    let names = wolf_ffi_active_range_fixture_names().map { $0.as_str().toString() }
    guard !names.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_active_range_fixture_names() named no fixture, so this test would run"
          + " none")
      return
    }
    for name in names {
      assertFixtureHolds(name, theme: theme)
    }
    assertFixtureHolds("cell", fullWidth: true, theme: theme)
  }

  /// Previews the active-range fixture `name` alone in a pane, capped or with `fullWidth` full
  /// width, puts the style of the stylesheet fixture `theme` names into the loaded page when
  /// `theme` is not `nil`, runs its scenario there and asserts that the check answers no line for
  /// the readings.
  private func assertFixtureHolds(
    _ name: String, fullWidth: Bool = false, theme: String? = nil,
    file: StaticString = #filePath, line: UInt = #line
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
    if fullWidth {
      fixture.handle.toggle_full_width()
      guard fixture.base.wake(until: { sourceFullWidth(fixture) }) else {
        XCTFail(
          "premise: toggle_full_width() must make \(name).markdown's preview source full width",
          file: file, line: line)
        return
      }
      // The wake that saw the flag may have synced before it landed.
      fixture.container.onRenderWake()
    }
    guard fixture.waitForPage(file: file, line: line) else { return }
    guard let body = fixture.waitForSettledBody(file: file, line: line) else { return }
    if let theme {
      guard fixture.putFixtureStyle(theme, file: file, line: line) else { return }
    }
    guard let readings = fixture.evaluateInPage(scenario, file: file, line: line) else { return }
    let taken = fixture.appliedLoad?.bodyVersion ?? 0
    XCTAssertEqual(
      taken, body,
      "premise: the page of \(name).markdown must take no body while its scenario runs, so the"
        + " readings are of one body; it held version \(body) and took \(taken)", file: file,
      line: line)

    let parsed =
      (try? JSONSerialization.jsonObject(with: Data(readings.utf8))) as? [String: Any] ?? [:]
    let before = parsed["before"] as? [String: Any] ?? [:]
    let steps = parsed["steps"] as? [[String: Any]] ?? []
    let scrolls = steps.map { "\(($0["reading"] as? [String: Any])?["scrollY"] ?? "?")" }
    let columnLeft = (before["column"] as? [String: Any])?["left"] as? Double
    let column = columnLeft.map { "\($0)" } ?? "?"

    let lines = wolf_ffi_active_range_check(name, readings).map { $0.as_str().toString() }
    print(
      "PreviewActiveRangeDomTests \(name) readings in \(theme ?? "traditional"), full width"
        + " \(fullWidth): viewport"
        + " \(before["innerHeight"] ?? "?") tall; column left \(column); scrollY before"
        + " \(before["scrollY"] ?? "?") and after each step \(scrolls); \(lines.count) line(s)")
    if fullWidth {
      XCTAssertLessThan(
        columnLeft ?? .infinity, EditorInset.padding + 1,
        "premise: \(name).markdown's content column's left edge reads \(column) in the document"
          + " on a full-width preview, wants it within the root's \(EditorInset.padding)-pt"
          + " padding and 1 pt", file: file, line: line)
    } else {
      XCTAssertGreaterThanOrEqual(
        columnLeft ?? -1, EditorInset.padding + 1,
        "premise: \(name).markdown's content column's left edge reads \(column) in the document,"
          + " within the root's \(EditorInset.padding)-pt padding and 1 pt, so the preview's"
          + " capped root carries no left margin and the page cannot tell a document coordinate"
          + " from one read against the root", file: file, line: line)
    }
    XCTAssertTrue(
      lines.isEmpty,
      "WebKit's page of \(name).markdown in the preview, in \(theme ?? "traditional")'s style,"
        + " breaks the active range's rules. Each"
        + " line is a rule's anchor, the step and what it read against what the rule wants, or"
        + " why the check judged nothing:\n\(lines.joined(separator: "\n"))", file: file,
      line: line)
  }

  /// Whether the preview's source buffer is full width, from core's `previews()`.
  private func sourceFullWidth(_ fixture: PreviewViewFixture) -> Bool {
    var full = false
    for preview in fixture.handle.previews() where preview.win() == fixture.previewWin {
      full = preview.source_full_width()
    }
    return full
  }
}

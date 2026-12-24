// A Preview Theme command reloads a preview's page in its theme, at its place, over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A Preview Theme command on the active preview pane (specs/pane-model.md#preview-themes),
/// through the container's production `applyPreviewTheme(_:)`: core sets the pane's theme, and
/// the container reloads the page in that theme with the full load, keeping the place the page
/// was scrolled to.
///
/// The preview is the lone pane, so no editor shows its source and the page follows no cursor;
/// its place is then the scroll offset alone, which a reload must carry. Before the command the
/// test sets `window.__wolfThemeProbe` in `PaneContainerView.previewWorld`: a navigation gives
/// the page a new `window` in every world, so a probe that is gone shows a new document.
///
/// A page in an offscreen window runs no `requestAnimationFrame` callback, so the test scrolls
/// it with the page's own `__wolfScrollFraction`, which reports the scroll at once.
///
/// The target's tests share one state directory, and with it the stored default, so the test
/// sets its pane back to Traditional before it ends, which every other preview test expects.
///
/// | ID | Test |
/// | --- | --- |
/// | M1 | `testAThemeCommandReloadsThePageInItsThemeAndKeepsItsScroll` |
@MainActor
final class PreviewThemeTests: XCTestCase {
  /// A source many viewports tall: numbered paragraphs, each a line of its own.
  private static let source =
    "# Theme probe\n\n"
    + (1...120).map { "Paragraph \($0) of the theme probe, one line of plain prose." }
    .joined(separator: "\n\n") + "\n"

  /// How far down the page the test scrolls it, in CSS pixels.
  private static let scrolledY: Double = 1200

  /// M1.
  func testAThemeCommandReloadsThePageInItsThemeAndKeepsItsScroll() {
    guard let fixture = PreviewViewFixture(split: false, source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.previewWin
    defer { container.applyPreviewTheme(.previewThemeTraditional) }
    guard fixture.waitForPage() else { return }

    let scroll = """
      const m = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
      window.__wolfScrollFraction(y / m);
      return String(window.scrollY);
      """
    guard let scrolled = fixture.evaluateInPage(scroll, arguments: ["y": Self.scrolledY]),
      let y = Double(scrolled), abs(y - Self.scrolledY) <= 1
    else {
      XCTFail("premise: the page must scroll to \(Self.scrolledY) px, a page that tall")
      return
    }
    guard
      fixture.base.live.waitFor(
        timeout: PreviewViewFixture.pageTimeout,
        {
          abs((container.previewScrollStates[win]?.scrollY ?? 0) - Self.scrolledY) <= 1
        })
    else {
      XCTFail(
        "premise: the page must report its scroll of \(Self.scrolledY) px to the container,"
          + " which reports \(String(describing: container.previewScrollStates[win]))")
      return
    }
    guard fixture.evaluateInPage("window.__wolfThemeProbe = 1; return 'set';") == "set" else {
      return
    }

    container.applyPreviewTheme(.previewThemeManuscript)
    let reloaded = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return fixture.appliedLoad?.theme == "manuscript"
        && container.previewLiveDocuments[win]?.theme == "manuscript"
        && container.pendingPreviewRestores[win] == nil
    }
    guard reloaded else {
      XCTFail(
        "Preview Theme: Manuscript must reload the page in Manuscript: the container last loaded"
          + " \(String(describing: fixture.appliedLoad)) and its page is"
          + " \(String(describing: container.previewLiveDocuments[win])), with a restore"
          + " pending \(container.pendingPreviewRestores[win] != nil)")
      return
    }

    let read = """
      return JSON.stringify({
        probe: window.__wolfThemeProbe === undefined ? 'gone' : 'kept',
        font: getComputedStyle(document.body).fontFamily,
        y: window.scrollY,
      });
      """
    guard let answer = fixture.evaluateInPage(read),
      let data = answer.data(using: .utf8),
      let page = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
      let probe = page["probe"] as? String, let font = page["font"] as? String,
      let after = page["y"] as? Double
    else {
      XCTFail("premise: the reloaded page answers its probe, font and scroll")
      return
    }
    print("PreviewThemeTests M1 readings: probe \(probe), font \(font), scrollY \(after)")
    XCTAssertEqual(
      probe, "gone",
      "premise: the page in Manuscript is a new document, so the probe set in the old one is"
        + " gone; kept, the theme reached the page by no reload")
    XCTAssertTrue(
      font.contains("iA Writer Mono S"),
      "the page reloaded for Manuscript must set its body in iA Writer Mono S, Manuscript's"
        + " face, but its body's font family is \(font)")
    XCTAssertGreaterThan(
      after, 0,
      "the page reloaded for Manuscript must keep its place, \(Self.scrolledY) px down before"
        + " the command, but it is at \(after) px")
  }
}

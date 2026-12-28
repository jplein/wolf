// A preview's page in its pane's theme, its reload at its place and Manuscript's cells, live.

import AppKit
import CoreText
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A Preview Theme command on the active preview pane (specs/pane-model.md#preview-themes),
/// through the container's production `applyPreviewTheme(_:)`: core sets the pane's theme, and
/// the container reloads the page in that theme with the full load. M1 checks that the reload
/// keeps the place the page was scrolled to, and M2 that a Manuscript page sets its text on the
/// editor's cells (specs/markdown-stylesheet.md#manuscript), following a font change at once.
///
/// Every core here is `LiveCore`'s, which `wolf_ffi_start_served` makes a client of a session
/// server inside the test process, as `TabCore.start` makes an empty tab's in the app. So M1's
/// command reaches core's pane model, and the layout the page reloads from comes back, through
/// that server, as in core's `_through_server` tests.
///
/// The preview is the lone pane, so no editor shows its source and the page follows no source
/// cursor; its place is then the scroll offset alone, which a reload must carry. Before the
/// command M1 sets `window.__wolfThemeProbe` in `PaneContainerView.previewWorld`: a navigation
/// gives the page a new `window` in every world, so a probe that is gone shows a new document.
///
/// Under the test config the editor's cells are Manuscript's own defaults, so M2 changes the
/// font before it reads the page, which tells a page that reads the root from one that does not.
///
/// A page in an offscreen window runs no `requestAnimationFrame` callback, so the test scrolls
/// it with the page's own `__wolfScrollFraction`, which reports the scroll at once.
///
/// The target's tests share one state directory, and with it the stored default, so each test
/// sets its pane back to Traditional before it ends, which every other preview test expects.
///
/// | ID | Test |
/// | --- | --- |
/// | M1 | `testAThemeCommandReloadsThePageInItsThemeAndKeepsItsScroll` |
/// | M2 | `testAManuscriptPageSetsItsLinesOnTheEditorsCells` |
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

  /// How many points M2 grows the editor's font by.
  private static let fontStep: CGFloat = 4
  /// The tolerance of a length the page computes, which it may round.
  private static let pxAccuracy = 0.01

  /// The number of px `value` is, or `nil` when it is no px length.
  private func px(_ value: String) -> Double? {
    value.hasSuffix("px") ? Double(value.dropLast(2)) : nil
  }

  /// The value `style` declares for `name` as a number of px, or `nil` when it declares none.
  private func declaredPx(_ name: String, in style: String) -> Double? {
    for part in style.split(separator: ";") {
      let pair = part.split(separator: ":", maxSplits: 1).map(String.init)
      if pair.count == 2, pair[0] == name { return px(pair[1]) }
    }
    return nil
  }

  /// Runs render wakes until the preview's page has loaded in Manuscript, as M1 waits.
  private func waitForManuscript(_ fixture: PreviewViewFixture) -> Bool {
    let container = fixture.container
    let win = fixture.previewWin
    return fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return fixture.appliedLoad?.theme == "manuscript"
        && container.previewLiveDocuments[win]?.theme == "manuscript"
        && container.pendingPreviewRestores[win] == nil
    }
  }

  /// M2.
  func testAManuscriptPageSetsItsLinesOnTheEditorsCells() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.previewWin
    defer { container.applyPreviewTheme(.previewThemeTraditional) }
    guard fixture.waitForPage() else { return }

    container.applyPreviewTheme(.previewThemeManuscript)
    guard waitForManuscript(fixture) else {
      XCTFail(
        "premise: Preview Theme: Manuscript reloads the page in Manuscript: the container last"
          + " loaded \(String(describing: fixture.appliedLoad)) and its page is"
          + " \(String(describing: container.previewLiveDocuments[win]))")
      return
    }

    let before = container.metrics
    let style = container.previewRootStyle(forWin: win) ?? ""
    let cellHeight = Double(before.cellHeight)
    let fontSize = Double(CTFontGetSize(before.font))
    XCTAssertEqual(
      declaredPx("--wolf-editor-cell-height", in: style) ?? .nan, cellHeight,
      accuracy: Self.pxAccuracy,
      "a Manuscript page's root style must declare the editor's cell height, \(cellHeight) px;"
        + " the style is \(style.debugDescription), and nan means it declares none")
    XCTAssertEqual(
      declaredPx("--wolf-editor-font-size", in: style) ?? .nan, fontSize,
      accuracy: Self.pxAccuracy,
      "a Manuscript page's root style must declare the editor's font size, \(fontSize) px;"
        + " the style is \(style.debugDescription), and nan means it declares none")

    let after = CellMetrics.measured(
      config: wolf_ffi_load_config(), pointSize: CTFontGetSize(before.font) + Self.fontStep)
    guard after.cellHeight != before.cellHeight else {
      XCTFail(
        "premise: a font \(Self.fontStep) pt larger has another cell height than"
          + " \(before.cellHeight); it measures \(after.cellHeight)")
      return
    }
    container.applyMetrics(after)
    let newHeight = Double(after.cellHeight)
    let newSize = Double(CTFontGetSize(after.font))
    let sent = container.previewRootStyle(forWin: win) ?? ""
    XCTAssertEqual(
      declaredPx("--wolf-editor-cell-height", in: sent) ?? .nan, newHeight,
      accuracy: Self.pxAccuracy,
      "applyMetrics must send the page the new cell height, \(newHeight) px, with no wake;"
        + " the style is \(sent.debugDescription), and the cell height before was \(cellHeight)"
        + " px")
    XCTAssertEqual(
      declaredPx("--wolf-editor-font-size", in: sent) ?? .nan, newSize,
      accuracy: Self.pxAccuracy,
      "applyMetrics must send the page the new font size, \(newSize) px, with no wake; the style"
        + " is \(sent.debugDescription)")

    let read = """
      const p = document.querySelector('body.wolf-markdown p');
      if (!p) { return 'none'; }
      const computed = getComputedStyle(p);
      return JSON.stringify({ line: computed.lineHeight, size: computed.fontSize });
      """
    guard let answer = fixture.evaluateInPage(read), answer != "none",
      let data = answer.data(using: .utf8),
      let page = try? JSONSerialization.jsonObject(with: data) as? [String: String],
      let line = page["line"], let size = page["size"]
    else {
      XCTFail("premise: the Manuscript page has a paragraph whose line height and size it answers")
      return
    }
    print("PreviewThemeTests M2 readings: line-height \(line), font-size \(size)")
    XCTAssertEqual(
      px(line) ?? .nan, newHeight,
      accuracy: Self.pxAccuracy,
      "the Manuscript page's paragraph must sit on lines of the editor's new cell height,"
        + " \(newHeight) px, but its computed line-height is \(line), where the cell height"
        + " before the font change was \(cellHeight) px")
    XCTAssertEqual(
      px(size) ?? .nan, newSize,
      accuracy: Self.pxAccuracy,
      "the Manuscript page's paragraph must be in the editor's new font size, \(newSize) px, but"
        + " its computed font-size is \(size), where the size before was \(fontSize) px")
  }
}

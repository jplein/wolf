// The text of a raw-markup block, read by a page and searched, over a live core.

import AppKit
import WebKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// The text a page reads of a raw-markup block, which its front-end carries to core and back
/// (`specs/raw-markup-text.md#front-ends`): a preview's scratch takes the block's line, and a
/// search there paints the block's text (`specs/raw-markup-text.md#a-previews-lines`); and a
/// page that edits in place paints a match on the block's text, lined up with its source, with
/// no marker (`specs/raw-markup-text.md#lining-up`).
///
/// Each test builds its fixture over `source`, whose units are 1-2, the block 3-4 and 5-5. "The
/// registry" is `CSS.highlights.get('wolf-search')`, read as each range's text and whether its
/// start lies between the block's opening and closing comments, since no tagged element holds a
/// raw-markup block's text; a reading also counts the page's `.wolf-mark`s.
///
/// | ID | Test |
/// | --- | --- |
/// | RW1 | `testAPreviewFindsAndPaintsARawBlocksText` |
/// | RW2 | `testAnEditInPlacePagePaintsARawBlocksMatchWithNoMarker` |
@MainActor
final class RawMarkupTextTests: XCTestCase {
  /// A paragraph, the raw-markup block `<div>foxtrot</div>` and a paragraph.
  static let source = "Alpha paragraph.\n\n<div>foxtrot</div>\n\nBravo paragraph.\n"

  /// The block's unit, as its comments name it.
  static let block = "3-4"

  /// The scratch's line of the block's text.
  static let blockLine = 2

  /// The line RW2's cursor stands on, `Alpha paragraph.`'s, so its active range is 1-2 and a
  /// point of the block's match, which stands at the start of 5-5 while the block has no rendered
  /// text, is drawn as a marker, as GNOME's raw-markup smoke reads while core holds no text of it.
  static let cursorLine: UInt32 = 1

  /// The script that answers a `Reading` as JSON, with `unit` bound to the block's unit.
  private static let readingScript = """
    const keyed = document.querySelector('[data-wolf-key]');
    const key = keyed ? keyed.getAttribute('data-wolf-key') : '';
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT);
    let open = null;
    let close = null;
    for (let c = walker.nextNode(); c; c = walker.nextNode()) {
      if (c.data === 'wolf-unit ' + unit + ' ' + key) { open = c; }
      if (c.data === '/wolf-unit ' + unit + ' ' + key) { close = c; }
    }
    const inside = (n) => open !== null && close !== null
      && (open.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0
      && (close.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_PRECEDING) !== 0;
    const reader = document.createRange();
    const textOf = (r) => {
      reader.setStart(r.startContainer, r.startOffset);
      reader.setEnd(r.endContainer, r.endOffset);
      return reader.toString();
    };
    const h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-search') : undefined;
    return JSON.stringify({
      comments: [open !== null, close !== null],
      search: h ? Array.from(h, (r) => [textOf(r), inside(r.startContainer) ? 'in' : 'out']) : [],
      marks: document.querySelectorAll('.wolf-mark').length,
    });
    """

  /// One reading of a page.
  struct Reading: Decodable {
    /// Whether the page holds the block's opening and its closing comment.
    let comments: [Bool]
    /// The registry as `[text, "in" or "out" of the block's comments]`.
    let search: [[String]]
    /// How many `.wolf-mark`s stand.
    let marks: Int

    /// The reading, for a failure message.
    var summary: String {
      "{comments \(comments), wolf-search \(search), markers \(marks)}"
    }
  }

  /// The registry a test wants: `foxtrot`, once, between the block's comments.
  private let painted = [["foxtrot", "in"]]

  /// One reading of `web`'s page, or `nil` when it cannot be read.
  private func read(_ web: WKWebView) -> Reading? {
    guard
      case .success(let answer) = runInPage(
        Self.readingScript, in: web, arguments: ["unit": Self.block])
    else { return nil }
    return try? JSONDecoder().decode(Reading.self, from: Data(answer.utf8))
  }

  /// Runs render wakes of `base` until a reading of `web` satisfies `done` or
  /// `PreviewViewFixture.pageTimeout` passes, and answers the last reading.
  private func readUntil(
    _ base: TerminalViewFixture, web: () -> WKWebView?, until done: (Reading) -> Bool
  ) -> Reading? {
    var last: Reading?
    _ = base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      base.container.onRenderWake()
      guard let web = web() else { return false }
      last = read(web)
      return last.map(done) ?? false
    }
    return last
  }

  // MARK: - RW1

  /// RW1. A preview of `source` takes the block's line into its scratch once its page answers
  /// core's question, and after `/foxtrot` and Return typed there the registry holds the block's
  /// `foxtrot`.
  func testAPreviewFindsAndPaintsARawBlocksText() {
    guard let fixture = PreviewViewFixture(split: false, source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage() else { return }
    let win = fixture.previewWin
    let lineOf =
      "(vim.api.nvim_buf_get_lines(vim.api.nvim_win_get_buf(\(win)), \(Self.blockLine - 1),"
      + " \(Self.blockLine), false)[1] or '')"
    var held: [String]?
    let taken = fixture.base.wake(until: {
      held = fixture.readback([lineOf])
      return held == ["foxtrot"]
    })
    XCTAssertTrue(
      taken,
      "the preview's scratch must take the block's line, foxtrot, at line \(Self.blockLine) once"
        + " its page answers core's question; the line reads \(String(describing: held)). The"
        + " paragraph after it there means no answer reached core")
    guard taken else { return }
    for scalar in "/foxtrot".unicodeScalars {
      fixture.handle.send_key(
        FfiKeyEvent(
          kind: KeyKind.char.rawValue, ch: scalar.value, fnum: 0, ctrl: false, shift: false,
          alt: false, meta: false))
    }
    fixture.handle.send_key(
      FfiKeyEvent(
        kind: KeyKind.enter.rawValue, ch: 0, fnum: 0, ctrl: false, shift: false, alt: false,
        meta: false))
    let found = readUntil(fixture.base, web: { fixture.web }, until: { $0.search == self.painted })
    XCTAssertEqual(
      found?.search, painted,
      "after /foxtrot and Return in the preview, the registry must hold the block's foxtrot once,"
        + " between its comments; the reading is \(found?.summary ?? "none"). An empty registry"
        + " means the page was handed no match, and \"out\" a range on other text")
  }

  // MARK: - RW2

  /// RW2. A page that edits `source` in place, its cursor on `Alpha paragraph.`, paints the
  /// match of `:let @/ = 'foxtrot'` on the block's text, and no marker stands.
  func testAnEditInPlacePagePaintsARawBlocksMatchWithNoMarker() {
    guard let fixture = EditInPlaceViewFixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForCursorLine(Self.cursorLine) else { return }
    fixture.base.typeEx("let @/ = 'foxtrot'")
    let found = readUntil(
      fixture.base, web: { fixture.web }, until: { $0.search == self.painted && $0.marks == 0 })
    fixture.settle()
    let settled = fixture.web.flatMap { read($0) }
    XCTAssertTrue(
      settled?.search == painted && settled?.marks == 0,
      "with the cursor on line \(Self.cursorLine), the page must paint the block's foxtrot once,"
        + " between its comments, with no marker; the reading a settle after the wait is"
        + " \(settled?.summary ?? "none"), and the wait's last \(found?.summary ?? "none"). A"
        + " marker and an empty registry mean the block's text never lined up with its source")
  }
}

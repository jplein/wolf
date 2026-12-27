// An edit patches a preview's loaded page, keeping the nodes it left alone, over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The typing path of a preview's loaded page, through the container's production
/// `callAsyncJavaScript` in `PaneContainerView.previewWorld`: an edit to the source patches the
/// page's body, so every top-level node the edit left alone stays the same node, with its images,
/// and the patched body equals core's new body.
///
/// Each test previews a source in the default split, writes `dot.png` beside it before the
/// page's first load (`PreviewBackgroundTests` P1), waits for the page and its images, and makes
/// the source window current. It edits from there because Neovim fires no `TextChanged` for a
/// buffer changed from another window, so core would render nothing (measured with
/// `tools/nvim-probe.sh`; the measurement is in `notes/preview-typing-path.md`).
///
/// Before each edit a test sets `window.__wolfPatchProbe` in the world, and its first assertion
/// after the edit is that the probe survived: a navigation gives the page a new `window` in every
/// world, so a lost probe means the edit took the full-load path. A script `evaluateInPage` runs
/// after `PreviewViewFixture.waitForBody(after:)` runs after the update that body started, since
/// a web view runs its scripts in order.
///
/// "Equal to core's body" compares `document.body.innerHTML` with the `innerHTML` of a
/// `DOMParser` parse of `pushed_body`'s html, read while core's body version is the one the
/// container gave the page. The page's is read without the cell's probe, which the page logic
/// keeps in the key's span (specs/edit-in-place-page.md#the-cell) and core's body does not hold.
///
/// The body's children are the key's span and the parts (specs/markdown-stylesheet.md#parts), so
/// a block's top-level node is the part that holds it.
///
/// A window that is never shown runs no `requestAnimationFrame` callback, so the selection
/// script's `selectionchange` push never comes here; PP9's selection reaches the container only
/// through the push the update itself makes.
///
/// | ID | Test | Kind |
/// | --- | --- | --- |
/// | PP1 | `testAnEditToOneParagraphKeepsEveryOtherNode` | node identity |
/// | PP2 | `testAnInsertionKeepsTheNodesAfterItAndMatchesCoresBody` | node identity |
/// | PP3 | `testADeletionMatchesCoresBody` | equality |
/// | PP4 | `testAJoinOfTwoParagraphsMatchesCoresBody` | equality |
/// | PP5 | `testAnEditOfTheFirstLineMatchesCoresBody` | equality |
/// | PP6 | `testAnAppendAtTheEndMatchesCoresBody` | equality |
/// | PP7 | `testAnEditAboveTheViewportKeepsTheCursorAnchorWhereItWas` | scroll |
/// | PP8 | `testTheTypingPathPatchesAfterTwoLoadsStraddleOneAnother` | straddled loads |
/// | PP9 | `testThePatchKeepsAndPostsTheSelection` | selection |
@MainActor
final class PreviewPatchTests: XCTestCase {
  /// The source PP1 to PP6, PP8 and PP9 preview. Lines 7 and 21 run past the marker stride, so
  /// each holds an inline column marker, and every paragraph is a plain one, so no edit below
  /// changes a neighbour's paragraph classes.
  private static let source = #"""
    # Patch probe

    The opening paragraph sits above everything else.

    ![dot](dot.png)

    A long paragraph whose single line runs on well past one hundred characters, so that core marks a column in it too.

    The second plain paragraph, which one test edits.

    The third plain paragraph, which another test selects.

    ![dot](dot.png)

    $$e^{i\pi}+1=0$$

    ```rust
    fn main() {}
    ```

    The closing paragraph ends the document, and its line too runs on past one hundred characters, for a column marker.

    """#

  /// The line of `source`'s second plain paragraph, the one PP1, PP8 and PP9 edit.
  private static let editedLine = 9
  /// Text of the paragraph on `editedLine` before the edit.
  private static let editedBefore = "The second plain paragraph"
  /// What the edit puts on `editedLine`, in no other line of `source`.
  private static let editedAfter = "An edited second paragraph."
  /// Text of the third plain paragraph, on line 11, the one PP9 selects.
  private static let selectedText = "The third plain paragraph"

  /// How many paragraphs PP7's source holds after its heading, paragraph `i` on line `2i + 1`.
  private static let longParagraphs = 60
  /// The line PP7's cursor sits on: paragraph 40's.
  private static let cursorLine: UInt32 = 81
  /// The line PP7 makes taller: paragraph 3's, near the top.
  private static let tallLine = 7

  /// PP7's source: a heading, then `longParagraphs` one-line paragraphs, enough that the page
  /// scrolls well past one viewport.
  private static let longSource: String = {
    var lines = ["# Long probe"]
    for index in 1...longParagraphs {
      lines += ["", "Paragraph \(index) of the long probe, one line of plain prose."]
    }
    return lines.joined(separator: "\n") + "\n"
  }()

  // MARK: - PP1: an edit to one paragraph keeps every other node

  /// PP1. The edit keeps the paragraph's line count and stays under the marker stride. Every
  /// index listed as changed but the edited paragraph's means that node was rebuilt; all of them
  /// listed means the whole body was.
  func testAnEditToOneParagraphKeepsEveryOtherNode() {
    guard let fixture = loadedFixture(source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard
      let before = reading(
        fixture,
        """
        const kids = Array.prototype.slice.call(document.body.children);
        window.__wolfPatchChildren = kids;
        window.__wolfPatchImages = Array.prototype.slice.call(document.images);
        const edited = kids.findIndex((e) =>
          Array.prototype.some.call(e.querySelectorAll('p'), (p) => p.textContent.includes(old)));
        window.__wolfPatchEdited = edited;
        return JSON.stringify({ count: kids.length, edited: edited });
        """, arguments: ["old": Self.editedBefore]),
      let count = before["count"] as? Int, let edited = before["edited"] as? Int, edited >= 0
    else {
      XCTFail("premise: the page holds no paragraph reading '\(Self.editedBefore)' to edit")
      return
    }
    guard setProbe(fixture),
      edit(fixture, "call setline(\(Self.editedLine), '\(Self.editedAfter)')"),
      assertPatchedInPlace(fixture),
      let after = reading(
        fixture,
        """
        const was = window.__wolfPatchChildren;
        const now = document.body.children;
        const changed = [];
        for (let i = 0; i < Math.min(was.length, now.length); i++) {
          if (now[i] !== was[i]) { changed.push(i); }
        }
        const k = window.__wolfPatchEdited;
        const images = window.__wolfPatchImages.map((img, i) => ({
          same: document.images[i] === img, complete: img.complete, width: img.naturalWidth,
        }));
        return JSON.stringify({
          count: now.length, changed: changed, text: now[k] ? now[k].textContent : '',
          images: images,
        });
        """)
    else { return }

    let nowCount = after["count"] as? Int ?? -1
    XCTAssertEqual(
      nowCount, count,
      "the body must hold as many top-level elements after an edit that keeps the paragraph's"
        + " line count: \(count) before, \(nowCount) after")
    let changed = (after["changed"] as? [Int] ?? []).filter { $0 != edited }
    XCTAssertEqual(
      changed, [],
      "every top-level element but the edited paragraph, at index \(edited) of \(count), must"
        + " be the node it was before the edit; these indices are new nodes: \(changed)")
    let text = after["text"] as? String ?? ""
    XCTAssertTrue(
      text.contains(Self.editedAfter) && !text.contains(Self.editedBefore),
      "the element at the edited paragraph's index \(edited) must read the new text"
        + " '\(Self.editedAfter)' and not the old '\(Self.editedBefore)'; it reads '\(text)'")
    let images = after["images"] as? [[String: Any]] ?? []
    XCTAssertEqual(images.count, 2, "premise: the source holds two images: \(images)")
    for (index, image) in images.enumerated() {
      XCTAssertTrue(
        image["same"] as? Bool == true && image["complete"] as? Bool == true
          && (image["width"] as? Int ?? 0) > 0,
        "image \(index), in a block the edit left alone, must be the node it was, still"
          + " complete with a non-zero natural width: \(image)")
    }
  }

  // MARK: - PP2: an insertion keeps the nodes after it

  /// PP2. The insertion goes between the second and third plain paragraphs, with an image, math,
  /// code and a paragraph holding a column marker after it, so every node after it differs from
  /// its new counterpart only in its markers' line numbers.
  func testAnInsertionKeepsTheNodesAfterItAndMatchesCoresBody() {
    guard let fixture = loadedFixture(source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard
      fixture.evaluateInPage(
        "window.__wolfPatchChildren = Array.prototype.slice.call(document.body.children);"
          + " return 'recorded';") == "recorded",
      setProbe(fixture),
      edit(fixture, "call append(\(Self.editedLine), ['', 'An inserted paragraph.'])"),
      assertPatchedInPlace(fixture),
      let after = reading(
        fixture,
        """
        const was = window.__wolfPatchChildren;
        const gone = [];
        was.forEach((node, i) => { if (node.parentNode !== document.body) { gone.push(i); } });
        return JSON.stringify({ count: was.length, gone: gone });
        """)
    else { return }
    let gone = after["gone"] as? [Int] ?? []
    XCTAssertEqual(
      gone, [],
      "every one of the \(after["count"] ?? "?") top-level elements recorded before the insertion"
        + " must still be a child of the body; these recorded indices are not: \(gone)")
    assertMatchesCoresBody(fixture)
  }

  // MARK: - PP3 to PP6: edits that leave the body equal to core's

  /// PP3. Deletes the second plain paragraph and the blank line after it.
  func testADeletionMatchesCoresBody() {
    assertEditMatchesCoresBody("\(Self.editedLine),\(Self.editedLine + 1)delete")
  }

  /// PP4. Deletes the blank line between the second and third plain paragraphs, which become
  /// one paragraph.
  func testAJoinOfTwoParagraphsMatchesCoresBody() {
    assertEditMatchesCoresBody("\(Self.editedLine + 1)delete")
  }

  /// PP5.
  func testAnEditOfTheFirstLineMatchesCoresBody() {
    assertEditMatchesCoresBody("call setline(1, '# Renamed probe')")
  }

  /// PP6.
  func testAnAppendAtTheEndMatchesCoresBody() {
    assertEditMatchesCoresBody("call append('$', ['', 'A last paragraph.'])")
  }

  // MARK: - PP7: an edit above the viewport keeps the cursor's anchor where it was

  /// PP7. The cursor's line is followed into view, then a paragraph wholly above the viewport is
  /// made taller, keeping the line count and the cursor's line. The anchor must stay at its
  /// viewport offset.
  ///
  /// The added height is read from the taller paragraph's own height, which no scroll changes. It
  /// is kept small enough that, unanchored, the anchor would still sit inside the follow's
  /// comfort band, so the follow could not move it back and hide a missing re-anchor; a premise
  /// checks that from the reading.
  func testAnEditAboveTheViewportKeepsTheCursorAnchorWhereItWas() {
    guard let fixture = loadedFixture(source: Self.longSource) else { return }
    defer { fixture.shutdown() }
    let win = fixture.previewWin
    let cursor = PreviewScrollSeam.CursorPos(line: Self.cursorLine, col: 0)
    fixture.base.typeEx("normal! \(Self.cursorLine)G")
    guard fixture.base.wake(until: { fixture.container.lastPreviewCursors[win] == cursor })
    else {
      XCTFail(
        "premise: the preview never followed the cursor to line \(Self.cursorLine): it last"
          + " followed \(String(describing: fixture.container.lastPreviewCursors[win]))")
      return
    }
    let measure = """
      const anchor = document.getElementById('wl-\(Self.cursorLine)-0');
      const tall = document.getElementById('wl-\(Self.tallLine)-0');
      const block = tall ? tall.nextElementSibling : null;
      return JSON.stringify({
        top: anchor ? anchor.getBoundingClientRect().top : null,
        tallBottom: block ? block.getBoundingClientRect().bottom : null,
        tallHeight: block ? block.getBoundingClientRect().height : null,
        scrollY: window.scrollY, height: window.innerHeight,
      });
      """
    guard let before = reading(fixture, measure),
      let topBefore = before["top"] as? Double, let height = before["height"] as? Double,
      let scrollBefore = before["scrollY"] as? Double,
      let tallBottom = before["tallBottom"] as? Double,
      let tallBefore = before["tallHeight"] as? Double
    else {
      XCTFail("premise: the page holds no wl-\(Self.cursorLine)-0 or wl-\(Self.tallLine)-0 marker")
      return
    }
    guard topBefore >= 0, topBefore <= height, tallBottom < 0 else {
      XCTFail(
        "premise: the cursor's anchor must be in view, at \(topBefore) in a viewport of"
          + " \(height), and line \(Self.tallLine)'s paragraph wholly above it, its bottom at"
          + " \(tallBottom) < 0, at scrollY \(scrollBefore)")
      return
    }

    guard setProbe(fixture),
      edit(fixture, "call setline(\(Self.tallLine), repeat('taller ', 30))"),
      assertPatchedInPlace(fixture),
      let after = reading(fixture, measure)
    else { return }
    guard let topAfter = after["top"] as? Double, let scrollAfter = after["scrollY"] as? Double,
      let tallAfter = after["tallHeight"] as? Double
    else {
      XCTFail(
        "after the edit the page must still hold the cursor's anchor wl-\(Self.cursorLine)-0 and"
          + " line \(Self.tallLine)'s paragraph after wl-\(Self.tallLine)-0; it reads \(after)")
      return
    }
    let added = tallAfter - tallBefore
    let band = PreviewScrollSeam.edgeThreshold(viewportHeight: height)
    print(
      "PreviewPatchTests PP7 readings: viewport \(height), band \(band); anchor \(topBefore) at"
        + " scrollY \(scrollBefore) before, \(topAfter) at scrollY \(scrollAfter) after; line"
        + " \(Self.tallLine)'s paragraph \(tallBefore) px tall before and \(tallAfter) after,"
        + " its bottom \(tallBottom) before")
    XCTAssertTrue(
      added > 0 && topBefore + added < height - band,
      "premise: the edit must grow the content above the viewport by less than would carry an"
        + " unanchored anchor past the comfort band: line \(Self.tallLine)'s paragraph went from"
        + " \(tallBefore) to \(tallAfter) px tall, so \(added) px was added, and the anchor at"
        + " \(topBefore) would sit at \(topBefore + added) against the band's lower edge at"
        + " \(height - band)")
    XCTAssertLessThanOrEqual(
      abs(topAfter - topBefore), 1,
      "the cursor's anchor must keep its viewport offset across an edit above the viewport: it"
        + " was at \(topBefore) and is at \(topAfter), with \(added) px added above it")
  }

  // MARK: - PP8: the typing path patches after two loads straddle one another

  /// PP8. Two full loads are issued back to back, with no run-loop turn between, as
  /// `previewInPlaceUpdateFailed` issues one, so the first is superseded before WebKit starts it.
  /// Once the second commits, the page must be live again and an edit must patch it.
  func testTheTypingPathPatchesAfterTwoLoadsStraddleOneAnother() {
    guard let fixture = loadedFixture(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.previewWin
    container.previewLiveDocuments[win] = nil
    container.previewForcedReloads.insert(win)
    container.reloadDirtyPreviews()
    let firstIssued = !container.previewForcedReloads.contains(win)
    container.previewForcedReloads.insert(win)
    container.reloadDirtyPreviews()
    let secondIssued = !container.previewForcedReloads.contains(win)
    guard firstIssued, secondIssued else {
      XCTFail(
        "premise: each forced pass must take the window and issue its load: first \(firstIssued),"
          + " second \(secondIssued)")
      return
    }
    let settled = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return container.previewLiveDocuments[win] != nil
    }
    guard settled else {
      XCTFail(
        "the window must have a live document once the later of two straddling loads finishes;"
          + " it has none \(PreviewViewFixture.pageTimeout) s after they were issued, so every"
          + " later body takes a full load")
      return
    }

    guard setProbe(fixture),
      edit(fixture, "call setline(\(Self.editedLine), '\(Self.editedAfter)')"),
      assertPatchedInPlace(fixture),
      let text = fixture.evaluateInPage("return document.body.textContent;")
    else { return }
    XCTAssertTrue(
      text.contains(Self.editedAfter) && !text.contains(Self.editedBefore),
      "the page must read the edit's '\(Self.editedAfter)' in place of '\(Self.editedBefore)';"
        + " it reads: \(text.prefix(600))")
  }

  // MARK: - PP9: the patch keeps the page's selection and posts it

  /// PP9. The third plain paragraph is selected, then the second is edited. The container
  /// clears its selection cache before the update, so the cache holds the selection again only
  /// when the patch kept it and posted it.
  func testThePatchKeepsAndPostsTheSelection() {
    guard let fixture = loadedFixture(source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard
      let expected = fixture.evaluateInPage(
        """
        const p = Array.prototype.slice.call(document.querySelectorAll('p'))
          .find((e) => e.textContent.includes(wanted));
        if (!p) { return ''; }
        const range = document.createRange();
        range.selectNodeContents(p);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        return selection.toString();
        """, arguments: ["wanted": Self.selectedText])
    else { return }
    guard expected.contains(Self.selectedText) else {
      XCTFail(
        "premise: selecting the paragraph reading '\(Self.selectedText)' must select its text;"
          + " the page's selection reads '\(expected)'")
      return
    }

    guard setProbe(fixture),
      edit(fixture, "call setline(\(Self.editedLine), '\(Self.editedAfter)')"),
      assertPatchedInPlace(fixture)
    else { return }
    let win = fixture.previewWin
    let posted = LiveCore.spin(timeout: TerminalViewFixture.timeout) {
      fixture.container.previewSelections[win]?.text == expected
    }
    if !posted {
      let page = fixture.evaluateInPage("return window.getSelection().toString();") ?? "?"
      XCTFail(
        "after an edit elsewhere the container's selection must be the page's kept selection"
          + " '\(expected)'; within \(TerminalViewFixture.timeout) s it holds"
          + " \(String(describing: fixture.container.previewSelections[win]?.text)), and the"
          + " page's selection reads '\(page)'")
    }
  }

  // MARK: - Helpers

  /// Previews `source` in the default split, writes `dot.png` beside it before the page's first
  /// load, waits for the page and for each of the source's images to load, and makes the source
  /// window current; `nil`, with the test failed, when any step does not happen. The caller
  /// shuts the fixture down.
  private func loadedFixture(
    source: String, file: StaticString = #filePath, line: UInt = #line
  ) -> PreviewViewFixture? {
    guard let fixture = PreviewViewFixture(source: source, file: file, line: line) else {
      return nil
    }
    let dot = ((fixture.probePath as NSString).deletingLastPathComponent as NSString)
      .appendingPathComponent("dot.png")
    guard Self.writeDot(to: dot, file: file, line: line),
      fixture.waitForPage(file: file, line: line)
    else {
      fixture.shutdown()
      return nil
    }
    let images = source.components(separatedBy: "![").count - 1
    var loaded = ""
    let ready = LiveCore.spin(timeout: PreviewViewFixture.pageTimeout) {
      loaded =
        fixture.evaluateInPage(
          "return JSON.stringify(Array.prototype.slice.call(document.images)"
            + ".map((i) => i.complete && i.naturalWidth > 0));", file: file, line: line) ?? ""
      return loaded == "[" + Array(repeating: "true", count: images).joined(separator: ",") + "]"
    }
    guard ready else {
      XCTFail(
        "premise: each of the source's \(images) image(s) must load, complete with a natural"
          + " width; the page's images read \(loaded)", file: file, line: line)
      fixture.shutdown()
      return nil
    }
    fixture.base.typeEx("wincmd p")
    let previewWin = fixture.previewWin
    guard
      fixture.base.wake(until: {
        let active = fixture.handle.active_win()
        return active != 0 && active != previewWin
          && fixture.handle.current_file().toString() == fixture.probePath
      })
    else {
      XCTFail(
        "premise: :wincmd p must make the source window current: the active window is"
          + " \(fixture.handle.active_win()), the preview's \(previewWin), the current file"
          + " \(fixture.handle.current_file().toString())", file: file, line: line)
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// Writes a 40 by 30 red PNG to `path`; `false`, with the test failed, when it cannot.
  private static func writeDot(
    to path: String, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    guard
      let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: 40, pixelsHigh: 30, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0),
      let context = NSGraphicsContext(bitmapImageRep: rep)
    else {
      XCTFail("premise: could not make a bitmap for \(path)", file: file, line: line)
      return false
    }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context
    NSColor.red.setFill()
    NSRect(x: 0, y: 0, width: 40, height: 30).fill()
    NSGraphicsContext.restoreGraphicsState()
    guard let png = rep.representation(using: .png, properties: [:]),
      FileManager.default.createFile(atPath: path, contents: png)
    else {
      XCTFail("premise: could not write a PNG to \(path)", file: file, line: line)
      return false
    }
    return true
  }

  /// PP3 to PP6: previews `source`, runs the Ex `command` from the source window, and asserts the
  /// in-place probe and then that the body equals core's.
  private func assertEditMatchesCoresBody(
    _ command: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    guard let fixture = loadedFixture(source: Self.source, file: file, line: line) else { return }
    defer { fixture.shutdown() }
    guard setProbe(fixture, file: file, line: line),
      edit(fixture, command, file: file, line: line),
      assertPatchedInPlace(fixture, file: file, line: line)
    else { return }
    assertMatchesCoresBody(fixture, file: file, line: line)
  }

  /// Sets the in-place probe in the page; `false`, with the test failed, when it cannot.
  private func setProbe(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    fixture.evaluateInPage("window.__wolfPatchProbe = 1; return 'set';", file: file, line: line)
      == "set"
  }

  /// Types `:command` into Neovim and waits for the page to be given the body it renders;
  /// `false`, with the test failed, when it is not.
  private func edit(
    _ fixture: PreviewViewFixture, _ command: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    let version = fixture.appliedLoad?.bodyVersion ?? 0
    fixture.base.typeEx(command)
    return fixture.waitForBody(after: version, file: file, line: line)
  }

  /// Asserts that the in-place probe survived the edit, once no navigation is loading, and
  /// returns whether it did.
  private func assertPatchedInPlace(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let web = fixture.web
    LiveCore.spin(timeout: PreviewViewFixture.pageTimeout) { !web.isLoading }
    let probe = fixture.evaluateInPage(
      "return String(window.__wolfPatchProbe ?? 'gone');", file: file, line: line)
    guard probe == "1" else {
      XCTFail(
        "the edit must update the loaded page in place, but the probe set in the page before it"
          + " reads \(probe ?? "nothing"), so a navigation replaced the document: the edit took"
          + " the full-load path", file: file, line: line)
      return false
    }
    return true
  }

  /// Asserts that the page's body, without the cell's probe, equals a parse of core's body for the
  /// preview, read while core's body version is the one the container gave the page.
  private func assertMatchesCoresBody(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) {
    guard let load = fixture.appliedLoad else {
      XCTFail("premise: the container gave the page no load", file: file, line: line)
      return
    }
    let body = fixture.handle.pushed_body(load.sourceBufnr).html().toString()
    let core = fixture.coreBodyVersion
    guard core == load.bodyVersion else {
      XCTFail(
        "premise: core's body is at version \(core) and the page was given \(load.bodyVersion),"
          + " so the body read is not the page's", file: file, line: line)
      return
    }
    guard
      let compared = reading(
        fixture,
        """
        const next = new DOMParser().parseFromString(h, 'text/html').body.innerHTML;
        const mine = document.body.cloneNode(true);
        const head = mine.firstElementChild;
        if (head && head === mine.firstChild && head.hasAttribute('data-wolf-key')) {
          for (const c of Array.from(head.children)) {
            if (c.querySelector('pre > code')) { head.removeChild(c); }
          }
        }
        const live = mine.innerHTML;
        let at = 0;
        while (at < live.length && at < next.length && live[at] === next[at]) { at++; }
        return JSON.stringify({
          equal: live === next, live: live.length, core: next.length, at: at,
          liveNear: live.slice(Math.max(0, at - 80), at + 80),
          coreNear: next.slice(Math.max(0, at - 80), at + 80),
        });
        """, arguments: ["h": body], file: file, line: line)
    else { return }
    XCTAssertEqual(
      compared["equal"] as? Bool, true,
      "the patched body must equal core's body at version \(core): the page's is"
        + " \(compared["live"] ?? "?") characters and core's \(compared["core"] ?? "?"), first"
        + " differing at \(compared["at"] ?? "?"), where the page reads"
        + " \(compared["liveNear"] ?? "?") and core \(compared["coreNear"] ?? "?")",
      file: file, line: line)
  }

  /// What `script` answers, decoded as a JSON object; `nil`, with the test failed, when it
  /// answers anything else.
  private func reading(
    _ fixture: PreviewViewFixture, _ script: String, arguments: [String: Any] = [:],
    file: StaticString = #filePath, line: UInt = #line
  ) -> [String: Any]? {
    guard let answer = fixture.evaluateInPage(script, arguments: arguments, file: file, line: line)
    else { return nil }
    guard
      let object = (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [String: Any]
    else {
      XCTFail("premise: the page's reading is no JSON object: \(answer)", file: file, line: line)
      return nil
    }
    return object
  }
}

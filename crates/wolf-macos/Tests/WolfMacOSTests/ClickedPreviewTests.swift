// Keys and a link over a Markdown preview that a click made the active pane.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A preview clicked as AppKit clicks a view, then typed into through the window's own
/// `sendEvent(_:)`, over a live core and a real `WKWebView` with a loaded page.
///
/// Every key typed in a preview pane reaches Neovim as an editor pane's does, whether a click
/// or a chord made it active, and none reaches the page; a click on a link still follows it, and
/// the preview's web view stays under the pointer, where AppKit sends a wheel.
///
/// Offscreen, the window drops a mouse event and `NSApp` routes no event at all, so a click is
/// the fixture's model of AppKit's and a key goes through the fixture's model of
/// `NSApp.sendEvent(_:)`; `PreviewViewFixture` documents both. A failure prefixed `premise:`
/// is the environment or the fixture, not the behaviour under test.
@MainActor
final class ClickedPreviewTests: XCTestCase {
  /// 80 paragraphs of plain prose with no link under `# Keys`, so the page runs taller than the
  /// pane and a click on a paragraph is a click on text, then `## End`, which core gives the
  /// id `end`, and one line.
  private static let longSource =
    "# Keys\n\n"
    + (1...80).map { "Paragraph \($0) is some plain prose that wraps across the pane." }
    .joined(separator: "\n\n") + "\n\n## End\n\nThe last line.\n"

  /// `longSource` under an empty first line, which the keys typed in its editor pane fill.
  private static let longBody = "\n" + longSource

  /// The `:lua` line that gives the current buffer, the preview's scratch, three lines, so a
  /// Right on its first has a column to move to. It holds no `|`, which would end the `:lua`
  /// command.
  private static let threeLines =
    "lua local b = vim.api.nvim_get_current_buf(); vim.bo[b].modifiable = true;"
    + " vim.api.nvim_buf_set_lines(b, 0, -1, false, {'one', 'two', 'three'});"
    + " vim.bo[b].modifiable = false"

  /// The paragraph a test clicks, near the page's top so it lies inside the pane unscrolled.
  private static let clickedParagraph = 2

  /// In a clicked preview, `:e ` reaches Neovim's command line, `<Right>`, a key that keeps
  /// Neovim's own meaning in a preview, moves Neovim's cursor and scrolls nothing, and the page
  /// records no key. The click never moves first responder off the container that holds it, read
  /// through the window's key-value observation.
  ///
  /// Offscreen, WebKit scrolls no page on a key it takes, so the scroll check reads a change of
  /// `scrollY` by any cause: a key the container acts on, as much as one the page acts on.
  func testKeysTypedInAClickedPreviewReachNeovim() {
    guard let fixture = PreviewViewFixture(split: false, source: Self.longSource) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage(),
      fixture.layoutTypes([.colon, .e, .space, .escape, .right])
    else { return }
    let handle = fixture.handle
    let window = fixture.window

    fixture.base.typeEx(Self.threeLines)
    guard let lines = fixture.readback(["vim.fn.line('$')", "vim.fn.line('.')"]) else { return }
    guard lines == ["3", "1"] else {
      XCTFail(
        "premise: the preview's scratch must hold three lines with the cursor on the first, so"
          + " a Right can move it: line('$') and line('.') read \(lines)")
      return
    }

    guard fixture.installKeyRecorder(), let heights = fixture.pageHeights(),
      let scrollBefore = fixture.scrollY()
    else { return }
    guard heights.scroll > heights.inner else {
      XCTFail(
        "premise: the page must run taller than its pane, so a scroll can move it:"
          + " scrollHeight \(heights.scroll), innerHeight \(heights.inner)")
      return
    }

    guard fixture.focusContainer(),
      let point = fixture.pagePoint(of: "p", index: Self.clickedParagraph)
    else { return }
    var responders: [String] = []
    let observation = window.observe(\.firstResponder, options: [.new]) { observed, _ in
      responders.append(String(describing: observed.firstResponder))
    }
    let clicked = fixture.click(at: point)
    observation.invalidate()
    guard clicked else { return }
    XCTAssertFalse(
      window.firstResponder === fixture.web,
      "the click left the preview's web view first responder, so every key typed next goes to"
        + " the page before Neovim. The container was first responder before the click")
    XCTAssertEqual(
      responders, [],
      "the click must never move first responder off the container that held it, as a resign"
        + " resets its dead-key composer; the window's first responder became \(responders)")

    fixture.typeKeys([.colon, .e, .space])
    var cmdline = (active: false, firstc: "", text: "")
    let typed = fixture.base.wake {
      let line = handle.cmdline()
      cmdline = (line.active(), line.firstc().toString(), line.text().toString())
      return cmdline == (true, ":", "e ")
    }
    XCTAssertTrue(
      typed,
      "`:e ` typed in the clicked preview must leave Neovim's command line reading `:e `; it"
        + " reads active \(cmdline.active), firstc \(cmdline.firstc.debugDescription), text"
        + " \(cmdline.text.debugDescription). Text `e` means the space went elsewhere; inactive"
        + " means the colon did")

    fixture.typeKeys([.escape])
    if fixture.base.wake(until: { !handle.cmdline().active() }) {
      fixture.typeKeys([.right])
      let cursor = fixture.readback(["vim.fn.col('.')"])
      XCTAssertEqual(
        cursor, ["2"],
        "Right typed in the clicked preview must move Neovim's cursor from column 1 to column 2"
          + " of the scratch's first line; col('.') reads \(String(describing: cursor))")
    } else {
      XCTFail(
        "premise: Esc typed in the clicked preview must close the command line before Right is"
          + " typed: it is still active, so the Right check is skipped")
    }

    guard let recorded = fixture.recordedKeys() else {
      XCTFail("premise: the page's key recorder is gone, so the page reloaded during the test")
      return
    }
    XCTAssertEqual(
      recorded, [],
      "the page must record no key from a clicked preview; it recorded \(recorded)")
    let scrollAfter = fixture.scrollY()
    XCTAssertEqual(
      scrollAfter, scrollBefore,
      "the page's scrollY must stay where it was before the click and the keys: it was"
        + " \(scrollBefore) and is \(String(describing: scrollAfter))")
  }

  /// A click in a preview takes the keys from another view in the window that holds them, as
  /// the sidebar's search field does after ⇧⌘F, so `:e ` typed next reaches Neovim's command
  /// line and not that view. A plain `NSTextField` stands in for that field, which is one.
  ///
  /// The first responder is read straight after the click, before any wake lets the page's
  /// click-focus message run, so keys moved only on that message fail it.
  func testAClickInAPreviewTakesTheKeysFromAnotherView() {
    guard let fixture = PreviewViewFixture(split: false, source: Self.longSource) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage(), fixture.layoutTypes([.colon, .e, .space]) else { return }
    let handle = fixture.handle
    let window = fixture.window
    let container = fixture.container

    let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 120, height: 22))
    container.addSubview(field)
    guard window.makeFirstResponder(field), let editor = field.currentEditor(),
      window.firstResponder === editor
    else {
      XCTFail(
        "premise: the text field must hold the keys before the click, as the sidebar's search"
          + " field does: first responder is \(String(describing: window.firstResponder))")
      return
    }

    guard let point = fixture.pagePoint(of: "p", index: Self.clickedParagraph),
      fixture.click(at: point)
    else { return }
    XCTAssertTrue(
      window.firstResponder === container,
      "a click in the preview must make the container first responder, as a click in an editor"
        + " pane does: it is \(String(describing: window.firstResponder))")

    fixture.typeKeys([.colon, .e, .space])
    var cmdline = (active: false, firstc: "", text: "")
    let typed = fixture.base.wake {
      let line = handle.cmdline()
      cmdline = (line.active(), line.firstc().toString(), line.text().toString())
      return cmdline == (true, ":", "e ")
    }
    XCTAssertTrue(
      typed,
      "`:e ` typed after the click must leave Neovim's command line reading `:e `; it reads"
        + " active \(cmdline.active), firstc \(cmdline.firstc.debugDescription), text"
        + " \(cmdline.text.debugDescription), and the text field holds"
        + " \(field.stringValue.debugDescription)")
  }

  /// With an editor pane beside a preview, a click makes the preview the active pane and leaves
  /// its web view under the pointer, where AppKit sends a wheel; `<C-w>h` typed there moves to
  /// the editor, and `i`, `a b c` and Esc then type `a b c` into the editor's buffer, while the
  /// page records no key.
  ///
  /// No test here scrolls a page by the wheel.
  /// See notes/crates-wolf-macos-Tests-decisions.md#testing-posture
  func testKeysFollowTheActivePaneOutOfAClickedPreview() {
    guard let fixture = PreviewViewFixture(inOtherPane: true, source: Self.longBody) else {
      return
    }
    defer { fixture.shutdown() }
    let typing: [PreviewViewFixture.Key] = [.i, .a, .space, .b, .space, .c, .escape]
    guard fixture.waitForPage(), fixture.layoutTypes([.controlW, .h] + typing) else { return }
    let handle = fixture.handle
    let container = fixture.container
    let previewWin = fixture.previewWin

    let sourceWin = handle.windows().map { $0.win() }.first { $0 != previewWin } ?? 0
    let rects = Dictionary(
      container.paneRects().compactMap { pane in container.panes[pane.0].map { ($0.win, pane.1) } },
      uniquingKeysWith: { first, _ in first })
    guard let previewRect = rects[previewWin], let sourceRect = rects[sourceWin],
      previewRect.minX > sourceRect.midX
    else {
      XCTFail(
        "premise: the preview's pane must lie right of its source's, so <C-w>h moves to the"
          + " source: preview window \(previewWin), source window \(sourceWin), pane rects"
          + " \(rects)")
      return
    }
    guard container.activeWin == sourceWin, handle.active_win() == sourceWin else {
      XCTFail(
        "premise: Preview in Another Pane must leave the source window \(sourceWin) active: the"
          + " view's active window is \(container.activeWin) and Neovim's \(handle.active_win())")
      return
    }

    guard fixture.installKeyRecorder(), fixture.focusContainer(),
      let point = fixture.pagePoint(of: "p", index: Self.clickedParagraph),
      fixture.click(at: point)
    else { return }
    var active = (view: Int64(0), neovim: Int64(0))
    let clicked = fixture.base.wake {
      active = (container.activeWin, handle.active_win())
      return active == (previewWin, previewWin)
    }
    guard clicked else {
      XCTFail(
        "the click must make the preview window \(previewWin) the active pane, in the view and"
          + " in Neovim: the view's active window is \(active.view) and Neovim's"
          + " \(active.neovim), the source's is \(sourceWin)")
      return
    }
    let hit = fixture.hitView(at: point)
    XCTAssertTrue(
      hit.map { $0 === fixture.web || $0.isDescendant(of: fixture.web) } ?? false,
      "after the click, the window's hit test at the click point must still give the preview's"
        + " web view, where AppKit sends a wheel: it gives \(String(describing: hit))")

    fixture.typeKeys([.controlW, .h])
    let moved = fixture.base.wake {
      active = (container.activeWin, handle.active_win())
      return active == (sourceWin, sourceWin)
    }
    guard moved else {
      XCTFail(
        "<C-w>h typed in the clicked preview must make the source window \(sourceWin) active,"
          + " in the view and in Neovim: the view's active window is \(active.view) and"
          + " Neovim's \(active.neovim), the preview's is \(previewWin)")
      return
    }

    fixture.typeKeys(typing)
    let line = fixture.readback(["vim.fn.getline(1)"])
    XCTAssertEqual(
      line, ["a b c"],
      "`i`, `a b c` and Esc typed after <C-w>h must type `a b c` into the source's empty first"
        + " line; it reads \(String(describing: line)). `abc` means the spaces went elsewhere")

    guard let recorded = fixture.recordedKeys() else {
      XCTFail("premise: the page's key recorder is gone, so the page reloaded during the test")
      return
    }
    XCTAssertEqual(
      recorded, [],
      "the page must record no key, in the clicked preview or after <C-w>h; it recorded"
        + " \(recorded)")
  }

  /// A click on a link to another Markdown file in a preview repoints the preview at that file.
  func testAClickOnALinkInAPreviewFollowsIt() {
    guard
      let fixture = PreviewViewFixture(split: false, source: "# Links\n\n[Other](other.md)\n")
    else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let previewWin = fixture.previewWin
    let other = ((fixture.probePath as NSString).deletingLastPathComponent as NSString)
      .appendingPathComponent("other.md")
    do {
      try "# Other\n\nThe other document.\n".write(toFile: other, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(other): \(error)")
      return
    }
    guard fixture.waitForPage() else { return }

    func sourceName() -> String {
      var name = ""
      for preview in handle.previews() where preview.win() == previewWin {
        name = preview.source_name().toString()
      }
      return name
    }
    let before = sourceName()
    guard before == "probe.md" else {
      XCTFail("premise: the preview must show probe.md before the click: it shows \(before)")
      return
    }

    guard fixture.focusContainer(), let point = fixture.pagePoint(of: "a"),
      fixture.click(at: point)
    else { return }
    var shown = before
    let followed = fixture.base.wake {
      shown = sourceName()
      return shown == "other.md"
    }
    XCTAssertTrue(
      followed,
      "a click on the link to other.md must repoint the preview at other.md: it shows \(shown)")
  }
}

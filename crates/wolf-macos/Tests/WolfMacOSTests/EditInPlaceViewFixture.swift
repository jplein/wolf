// An edit pane that edits in place on a Markdown file, as the active pane, over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A `TerminalViewFixture` whose lone pane is an edit pane that edits in place on `probe.md`, a
/// Markdown file, so core publishes its window's page.
///
/// Every core of the process reads the edit-in-place setting from one `wolf.sqlite`, and a toggle
/// over an edit pane sets it to the pane's mode, so `init` turns the pane in place only when it
/// is not, and `shutdown()` puts back the setting it found. `init` waits for core's entry for the
/// window, never for a web view or a page; only a test that calls `waitForPage()` may depend on
/// the page. Every step that does not happen fails the calling test with a `premise:` message and
/// makes `init` return `nil`.
@MainActor
final class EditInPlaceViewFixture {
  /// The fixture the container, window and core come from.
  let base: TerminalViewFixture
  /// The pane's window handle.
  let win: Int64
  /// The absolute path of `probe.md`, the pane's file.
  let probePath: String
  /// Whether the pane edited in place before `init` turned it, which is the setting it found.
  private let settingBefore: Bool

  var container: PaneContainerView { base.container }
  var handle: WolfCoreHandle { base.handle }
  var window: OffscreenWindow { base.renderer.window }
  /// The web view hosting the pane's page, while there is one.
  var web: WKWebView? { container.previewWebViews[win] }

  /// Writes `source`, a Markdown source, to `probe.md`, edits it in the lone pane, turns the pane
  /// in place unless it already is, and runs render wakes until core publishes the page's entry
  /// for the pane's window.
  init?(
    source: String = PreviewViewFixture.probeSource, file: StaticString = #filePath,
    line: UInt = #line
  ) {
    guard let base = TerminalViewFixture(file: file, line: line) else { return nil }
    let handle = base.handle
    let container = base.container
    var cwd = ""
    guard
      base.live.waitFor(
        timeout: TerminalViewFixture.timeout,
        {
          cwd = handle.cwd().toString()
          return !cwd.isEmpty
        })
    else {
      XCTFail("premise: Neovim never reported its working directory", file: file, line: line)
      base.shutdown()
      return nil
    }
    let probePath = (cwd as NSString).appendingPathComponent("probe.md")
    do {
      try source.write(toFile: probePath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(probePath): \(error)", file: file, line: line)
      base.shutdown()
      return nil
    }
    guard base.edit(probePath, file: file, line: line) else {
      base.shutdown()
      return nil
    }

    // An edit pane is active, so the checkmark is its mode, which took the setting.
    let settingBefore = handle.is_edit_in_place_active()
    if !settingBefore {
      container.toggleEditInPlace()
    }
    var win: Int64 = 0
    var rows: [String] = []
    let published = base.wake(until: {
      let active = container.activeWin
      // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalars out.
      rows = []
      win = 0
      for row in handle.in_place() {
        let path = row.source_path().toString()
        rows.append("window \(row.win()) on \(path)")
        if row.win() == active, path == probePath {
          win = active
        }
      }
      return win != 0
    })
    guard published else {
      XCTFail(
        "premise: the active pane, window \(container.activeWin), must edit in place on"
          + " \(probePath) once toggled, so core publishes its entry; in_place() holds \(rows),"
          + " the pane's mode reads \(handle.is_edit_in_place_active())", file: file,
        line: line)
      Self.restore(settingBefore, base: base)
      base.shutdown()
      return nil
    }

    self.base = base
    self.win = win
    self.probePath = probePath
    self.settingBefore = settingBefore
  }

  /// Runs render wakes until the pane's page has finished loading, and returns whether it did
  /// within `PreviewViewFixture.pageTimeout`; when it did not, it fails the calling test with a
  /// `premise:` message.
  @discardableResult
  func waitForPage(file: StaticString = #filePath, line: UInt = #line) -> Bool {
    waitForLoadedPage(of: win, in: container, live: base.live, file: file, line: line)
  }

  /// Runs `script` in the loaded page as the body of an async function, in
  /// `PaneContainerView.previewWorld`, and returns the string it answers; `nil`, with the
  /// calling test failed, when the pane hosts no web view, or the script throws, answers
  /// anything but a string, or does not settle within `PreviewViewFixture.pageTimeout`. No
  /// render wake runs meanwhile, so no reload replaces the page.
  func evaluateInPage(_ script: String, file: StaticString = #filePath, line: UInt = #line)
    -> String?
  {
    guard let web else {
      XCTFail("premise: window \(win) hosts no web view to run a script in", file: file, line: line)
      return nil
    }
    return evaluateInLoadedPage(script, in: web, file: file, line: line)
  }

  /// The `cursor_line()` of the pane's window's `in_place()` row, or `nil` when it has none.
  func cursorLine() -> UInt32? {
    // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalar out.
    for row in handle.in_place() where row.win() == win {
      return row.cursor_line()
    }
    return nil
  }

  /// Runs render wakes, running `script` in the page after each as `evaluateInPage` runs it, until
  /// its answer satisfies `done` or `PreviewViewFixture.pageTimeout` passes, and returns the last
  /// answer, or why the last run gave none.
  func answer(_ script: String, until done: (String) -> Bool) -> String {
    var last = ""
    _ = base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      guard let web else {
        last = "(no web view)"
        return false
      }
      switch runInPage(script, in: web) {
      case .success(let value):
        last = value
        return done(value)
      case .failure(let error):
        last = "(\(error))"
        return false
      }
    }
    return last
  }

  /// Puts back the setting `init` found, through a toggle over the active edit pane when its mode
  /// differs, which sets the setting to the mode after the flip.
  private static func restore(_ settingBefore: Bool, base: TerminalViewFixture) {
    if base.handle.is_edit_in_place_active() != settingBefore {
      base.container.toggleEditInPlace()
    }
  }

  /// Puts back the setting `init` found, then shuts the core down.
  func shutdown() {
    Self.restore(settingBefore, base: base)
    base.shutdown()
  }
}

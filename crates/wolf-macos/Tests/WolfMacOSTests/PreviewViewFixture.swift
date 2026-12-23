// A Markdown preview as the active pane, beside its source or alone, over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A `TerminalViewFixture` whose container shows a preview of a Markdown source as the active
/// pane, hosted in a real `WKWebView`: by default in a two-pane split, its source in the other
/// pane, or with `split: false` as the lone pane, which the preview replaces in place.
///
/// The page loads where the gate runs, under the worker's `seatbelt-webkit` Seatbelt profile,
/// but only a test that calls `waitForPage()` may depend on it. The web view is a real one, with
/// its real responder chain, configuration and scheme handler. Every step that does not happen
/// fails the calling test with a `premise:` message and makes `init` return `nil`.
@MainActor
final class PreviewViewFixture {
  /// The fixture the container, window and core come from.
  let base: TerminalViewFixture
  /// The preview's web view, the only `WKWebView` the container hosts.
  let web: WKWebView
  /// The preview's window handle.
  let previewWin: Int64
  /// The absolute path of `probe.md`, the previewed source.
  let probePath: String

  /// The source `init` previews when given none.
  nonisolated static let probeSource = "# Probe\n\nA short document to preview.\n"

  /// How long `waitForPage()` waits for the page, and `evaluateInPage(_:)` for a script's
  /// answer. Widen it, never tighten it, when a loaded host misses it.
  static let pageTimeout: TimeInterval = 30

  var container: PaneContainerView { base.container }
  var handle: WolfCoreHandle { base.handle }
  var window: OffscreenWindow { base.renderer.window }

  /// Writes `source`, a Markdown source, to `probe.md`, splits the editor unless `split` is
  /// `false`, and previews `probe.md` in the current pane, which becomes the active pane, over
  /// `initLua` when given.
  init?(
    initLua: String? = nil, split: Bool = true, source: String = probeSource,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    guard let base = TerminalViewFixture(initLua: initLua, file: file, line: line) else {
      return nil
    }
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
    guard base.wake(until: { handle.is_markdown_active() }) else {
      XCTFail(
        "premise: the probe \(probePath) is the current file, but Neovim never reported a"
          + " Markdown buffer active", file: file, line: line)
      base.shutdown()
      return nil
    }
    if split {
      base.neovimChord("v")
      guard base.wake(until: { container.paneCount == 2 }) else {
        XCTFail(
          "premise: <C-w>v must split the editor into two panes: \(container.paneCount)",
          file: file, line: line)
        base.shutdown()
        return nil
      }
    }
    let scratch = handle.open_preview()
    var webViews: [WKWebView] = []
    let previewed =
      scratch > 0
      && base.wake(until: {
        webViews = container.subviews.compactMap { $0 as? WKWebView }
        return webViews.count == 1 && container.activePaneIsPreview
      })
    guard previewed, let web = webViews.first else {
      XCTFail(
        "premise: open_preview() (scratch \(scratch)) must leave one hosted WKWebView and the"
          + " preview as the active pane: \(webViews.count) web view(s), preview active"
          + " \(container.activePaneIsPreview)", file: file, line: line)
      base.shutdown()
      return nil
    }

    // `previews()` yields borrowed refs valid only in the loop body, so copy the scalars out.
    var previewWin: Int64 = 0
    var previewCount = 0
    for preview in handle.previews() {
      previewWin = preview.win()
      previewCount += 1
    }
    let others = handle.windows().map { $0.win() }.filter { $0 != previewWin }
    let otherCount = split ? 1 : 0
    guard previewCount == 1, previewWin == container.activeWin, others.count == otherCount else {
      XCTFail(
        "premise: one preview, the active pane, beside \(otherCount) source window(s):"
          + " \(previewCount) preview(s), preview window \(previewWin), active window"
          + " \(container.activeWin), other windows \(others)", file: file, line: line)
      base.shutdown()
      return nil
    }

    self.base = base
    self.web = web
    self.previewWin = previewWin
    self.probePath = probePath
  }

  /// Runs render wakes until the preview's page has finished loading, and returns whether it
  /// did within `pageTimeout`; when it did not, it fails the calling test with a `premise:`
  /// message.
  @discardableResult
  func waitForPage(file: StaticString = #filePath, line: UInt = #line) -> Bool {
    waitForLoadedPage(of: previewWin, in: container, live: base.live, file: file, line: line)
  }

  /// Runs `script` in the loaded page as the body of an async function, in
  /// `PaneContainerView.previewWorld`, and returns the string it answers; `nil`, with the
  /// calling test failed, when it throws, answers anything but a string, or does not settle
  /// within `pageTimeout`. No render wake runs meanwhile, so no reload replaces the page.
  func evaluateInPage(_ script: String, file: StaticString = #filePath, line: UInt = #line)
    -> String?
  {
    evaluateInLoadedPage(script, in: web, file: file, line: line)
  }

  func shutdown() {
    base.shutdown()
  }
}

/// A `WKNavigationAction` whose type, URL and modifier flags the test chooses, so a page's
/// navigation delegate can be asked about a navigation no page produced.
///
/// Premise, measured on this worker: a subclass overriding `navigationType` and `request` builds
/// with `super.init()`, and its `targetFrame` is `nil`.
final class StubNavigationAction: WKNavigationAction {
  private let stubType: WKNavigationType
  private let stubURL: URL
  private let stubFlags: NSEvent.ModifierFlags

  init(_ type: WKNavigationType, _ url: URL, modifierFlags: NSEvent.ModifierFlags = []) {
    stubType = type
    stubURL = url
    stubFlags = modifierFlags
    super.init()
  }

  override var navigationType: WKNavigationType { stubType }
  override var request: URLRequest { URLRequest(url: stubURL) }
  override var modifierFlags: NSEvent.ModifierFlags { stubFlags }
}

/// Runs render wakes of `container` until window `win`'s page has finished loading, and returns
/// whether it did within `PreviewViewFixture.pageTimeout`; when it did not, it fails the calling
/// test with a `premise:` message.
@MainActor
@discardableResult
func waitForLoadedPage(
  of win: Int64, in container: PaneContainerView, live: LiveCore, file: StaticString, line: UInt
) -> Bool {
  let loaded = live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
    container.onRenderWake()
    return container.previewLoadedWins.contains(win)
  }
  if !loaded {
    let url = container.previewWebViews[win]?.url
    XCTFail(
      "premise: the page in window \(win) did not finish loading within"
        + " \(PreviewViewFixture.pageTimeout) s, at \(String(describing: url)): the navigation"
        + " failed or was cancelled, or WebKit's content process did not run, as under a Seatbelt"
        + " profile without seatbelt-webkit's grants", file: file, line: line)
  }
  return loaded
}

/// Why a script run by `runInPage(_:in:)` answered no string.
struct PageScriptError: Error, CustomStringConvertible {
  let description: String
}

/// Runs `script` in `web`'s loaded page as the body of an async function, in
/// `PaneContainerView.previewWorld`, and answers the string it returns, or why there is none:
/// it threw, answered anything but a string, or did not settle within
/// `PreviewViewFixture.pageTimeout`. No render wake runs meanwhile, so no reload replaces the
/// page.
@MainActor
func runInPage(_ script: String, in web: WKWebView) -> Result<String, PageScriptError> {
  var answer: Result<Any, Error>?
  web.callAsyncJavaScript(
    script, arguments: [:], in: nil, in: PaneContainerView.previewWorld
  ) { answer = $0 }
  LiveCore.spin(timeout: PreviewViewFixture.pageTimeout) { answer != nil }
  switch answer {
  case .success(let value as String):
    return .success(value)
  case .success(let value):
    return .failure(
      PageScriptError(
        description: "the script answered \(String(describing: value)), not a string"))
  case .failure(let error):
    return .failure(PageScriptError(description: "the script failed in the page: \(error)"))
  case nil:
    return .failure(
      PageScriptError(
        description: "the script did not settle within \(PreviewViewFixture.pageTimeout) s"))
  }
}

/// `runInPage(_:in:)`'s string, or `nil`, with the calling test failed with a `premise:`
/// message, when the script answered none.
@MainActor
func evaluateInLoadedPage(_ script: String, in web: WKWebView, file: StaticString, line: UInt)
  -> String?
{
  switch runInPage(script, in: web) {
  case .success(let value):
    return value
  case .failure(let error):
    XCTFail("premise: \(error)", file: file, line: line)
    return nil
  }
}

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
  /// The absolute path of the previewed source, `probe.md` unless `init` was given another name.
  let probePath: String

  /// The source `init` previews when given none.
  nonisolated static let probeSource = "# Probe\n\nA short document to preview.\n"

  /// How long `waitForPage()` waits for the page, `waitForBody(after:)` for a body, and
  /// `evaluateInPage(_:)` and `runInPage(_:in:)` for a script's answer when the test gives the
  /// script no bound of its own. Widen it, never tighten it, when a loaded host misses it.
  nonisolated static let pageTimeout: TimeInterval = 30

  /// The bound of the script of wolf-core's `patch_metrics::cost_script()`, which times the
  /// page's patch against a swap over the long document. Why it takes a bound of its own, and the
  /// times measured against it, are in
  /// notes/crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift.md#the-patch-cost-scripts-bound.
  nonisolated static let patchCostTimeout: TimeInterval = 90

  /// The bound of the scripts of wolf-core's `call_metrics`, `cost_script()` and `swap_script()`,
  /// which time the page's calls in the long document. Why they take a bound of their own, and
  /// the times measured against it, are in
  /// notes/crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift.md#the-call-metrics-scripts-bound.
  nonisolated static let callMetricsTimeout: TimeInterval = 90

  var container: PaneContainerView { base.container }
  var handle: WolfCoreHandle { base.handle }
  var window: OffscreenWindow { base.renderer.window }

  /// Writes `source`, a Markdown source, to the file `name` in Neovim's working directory,
  /// splits the editor unless `split` is `false`, and previews that file in the current pane,
  /// which becomes the active pane, over `initLua` when given.
  init?(
    initLua: String? = nil, split: Bool = true, source: String = probeSource,
    name: String = "probe.md", file: StaticString = #filePath, line: UInt = #line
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
    let probePath = (cwd as NSString).appendingPathComponent(name)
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

  /// The load the container last gave the page: the source buffer and the body version.
  var appliedLoad: PreviewSeam.PreviewLoad? { container.lastPreviewLoads[previewWin] }

  /// The version of the body core holds for the preview, or 0 when core reports none.
  var coreBodyVersion: UInt64 {
    var version: UInt64 = 0
    for preview in handle.previews() where preview.win() == previewWin {
      version = preview.body_version()
    }
    return version
  }

  /// Runs render wakes until the container has given the page a body past `version`, and core
  /// holds none later, and returns whether it did within `pageTimeout`; when it did not, it
  /// fails the calling test with a `premise:` message. A script `evaluateInPage(_:)` runs next
  /// runs after the update or the load that body started, since a web view runs its calls in
  /// order.
  @discardableResult
  func waitForBody(
    after version: UInt64, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    var applied: UInt64 = 0
    var core: UInt64 = 0
    let given = base.live.waitFor(timeout: Self.pageTimeout) {
      container.onRenderWake()
      applied = appliedLoad?.bodyVersion ?? 0
      core = coreBodyVersion
      return applied > version && applied == core
    }
    if !given {
      XCTFail(
        "premise: the page was never given a body past version \(version) that core still"
          + " holds: the container last gave it version \(applied) and core holds \(core)."
          + " The same two mean the edit never reached core's render, or Neovim never ran it",
        file: file, line: line)
    }
    return given
  }

  /// Runs `script` in the loaded page as `evaluateInLoadedPage(_:in:file:line:)` runs it, with
  /// each of `arguments` bound to its key, and returns the string it answers; `nil`, with the
  /// calling test failed, when it throws, answers anything but a string, or does not settle
  /// within `timeout`. No render wake runs meanwhile, so no reload replaces the page.
  func evaluateInPage(
    _ script: String, arguments: [String: Any] = [:],
    timeout: TimeInterval = PreviewViewFixture.pageTimeout, file: StaticString = #filePath,
    line: UInt = #line
  ) -> String? {
    evaluateInLoadedPage(
      script, in: web, arguments: arguments, timeout: timeout, file: file, line: line)
  }

  /// Puts the style of the head of the theme the stylesheet fixture `name` names, as
  /// `wolf_ffi_dom_fixture_style` answers it, into the loaded page in place of the style the
  /// app's path gave it, and waits for the faces that style declares; false, with the test
  /// failed, when the bridge answers no style or the page's style is not it afterwards.
  func putFixtureStyle(_ name: String, file: StaticString = #filePath, line: UInt = #line)
    -> Bool
  {
    let css = wolf_ffi_dom_fixture_style(name).toString()
    guard !css.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture_style(\"\(name)\") answered nothing, so the bridge has no"
          + " fixture by that name or does not parse it", file: file, line: line)
      return false
    }
    guard
      let answer = evaluateInPage(
        """
        const style = document.head.querySelector('style');
        if (!style) {
          return 'the page has no style element in its head';
        }
        if (style.textContent !== css) {
          style.textContent = css;
        }
        document.body.getBoundingClientRect();
        await document.fonts.ready;
        return style.textContent === css ? 'equal' : 'the style reads another text';
        """, arguments: ["css": css], file: file, line: line)
    else { return false }
    guard answer == "equal" else {
      XCTFail(
        "premise: the page's style must be the \(css.utf8.count) bytes of \(name)'s theme after"
          + " the test puts it in, but \(answer), so the reading would be of another theme's page",
        file: file, line: line)
      return false
    }
    return true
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
/// whether it did within `PreviewViewFixture.pageTimeout`. When it did not, it runs wakes for a
/// further `pageTimeout`, which tells a slow load from one that never finishes, and then fails
/// the calling test with a `premise:` message holding `pageLoadReport(of:in:now:)` at the
/// deadline and at the end of that further wait.
///
/// WebKit ends a page's content process under a Seatbelt profile without `seatbelt-webkit`'s
/// grants (notes/.claude-skills-regina-decisions.md#seatbelt-webkit).
@MainActor
@discardableResult
func waitForLoadedPage(
  of win: Int64, in container: PaneContainerView, live: LiveCore, file: StaticString, line: UInt
) -> Bool {
  let finished = {
    container.onRenderWake()
    return container.previewLoadedWins.contains(win)
  }
  if live.waitFor(timeout: PreviewViewFixture.pageTimeout, finished) { return true }
  let deadline = ProcessInfo.processInfo.systemUptime
  let atDeadline = pageLoadReport(of: win, in: container, now: deadline)
  let late = live.waitFor(timeout: PreviewViewFixture.pageTimeout, finished)
  let end = ProcessInfo.processInfo.systemUptime
  let after =
    late
    ? String(format: "It finished %.3f s after the deadline", end - deadline)
    : "It did not finish in a further \(PreviewViewFixture.pageTimeout) s either"
  XCTFail(
    "premise: the page in window \(win) did not finish loading within"
      + " \(PreviewViewFixture.pageTimeout) s. \(after). At the deadline, \(atDeadline). At the"
      + " end of the further wait, \(pageLoadReport(of: win, in: container, now: end))",
    file: file, line: line)
  return false
}

/// What window `win`'s page and `container` hold of its load at uptime `now`, for a failure
/// message: the app's load journal for the window, the app's record of the window's load, the
/// body and theme core holds for it, and the web view's own state and WebKit's processes.
@MainActor
func pageLoadReport(of win: Int64, in container: PaneContainerView, now: TimeInterval) -> String {
  let journal = container.previewLoadJournals[win]?.report(now: now) ?? "none"
  let app =
    "a load awaited \(container.previewNavigations[win] != nil), its last load"
    + " \(String(describing: container.lastPreviewLoads[win])), its loads not yet admitted"
    + " \(String(describing: container.previewAppLoads[win])), its live document"
    + " \(String(describing: container.previewLiveDocuments[win])), its pending document"
    + " \(String(describing: container.pendingPreviewDocuments[win])), a forced reload"
    + " \(container.previewForcedReloads.contains(win)) and its kind"
    + " \(String(describing: container.pageKinds[win]))"
  let document = container.hostedPages()[win]?.document
  let theme = container.paneForWin(win).flatMap { container.published.paneThemes[$0] }
  let core =
    "body version \(String(describing: document?.bodyVersion)) of buffer"
    + " \(String(describing: document?.sourceBufnr)) in theme \(String(describing: theme))"
  let view = container.previewWebViews[win].map(webViewReport(of:))
  return "its load journal: \(journal). The app holds \(app). Core holds \(core). Its web view:"
    + " \(view ?? "none")"
}

/// What `web` holds of its page, for a failure message: whether it is loading, its progress, its
/// URL, whether it is hidden and in a window, and WebKit's processes for it.
@MainActor
func webViewReport(of web: WKWebView) -> String {
  "loading \(web.isLoading), progress \(web.estimatedProgress), at \(String(describing: web.url)),"
    + " hidden \(web.isHidden), in a window \(web.window != nil), \(webKitProcesses(of: web))"
}

/// WebKit's processes for `web`: its content process, the one a provisional navigation runs in,
/// its GPU process and its networking process, each as `webKitProcess(_:of:)` reads it.
@MainActor
private func webKitProcesses(of web: WKWebView) -> String {
  [
    ("content", "_webProcessIdentifier"),
    ("provisional content", "_provisionalWebProcessIdentifier"),
    ("GPU", "_gpuProcessIdentifier"), ("networking", "_networkProcessIdentifier"),
  ].map { "its \($0.0) process \(webKitProcess($0.1, of: web))" }.joined(separator: ", ")
}

/// The process whose pid `web` answers for the WebKit SPI key `key`: the pid, how long ago it
/// started and the CPU time it has used, or `none`, `gone` or `unknown` when the web view
/// answers no pid, a pid of no process, or nothing for the key.
///
/// The key is read only when the web view answers it. `proc_pid_rusage` gives its times in Mach
/// time units, which `mach_timebase_info` converts.
@MainActor
private func webKitProcess(_ key: String, of web: WKWebView) -> String {
  guard web.responds(to: NSSelectorFromString(key)),
    let pid = (web.value(forKey: key) as? NSNumber)?.int32Value
  else { return "unknown" }
  guard pid > 0 else { return "none" }
  var usage = rusage_info_v2()
  let read = withUnsafeMutablePointer(to: &usage) {
    $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
      proc_pid_rusage(pid, RUSAGE_INFO_V2, $0)
    }
  }
  guard read == 0 else { return "\(pid), gone" }
  var timebase = mach_timebase_info_data_t()
  mach_timebase_info(&timebase)
  let seconds = { (ticks: UInt64) in
    Double(ticks) * Double(timebase.numer) / Double(timebase.denom) / 1e9
  }
  return String(
    format: "%d, started %.3f s ago, %.3f s of CPU", pid,
    seconds(mach_absolute_time() - usage.ri_proc_start_abstime),
    seconds(usage.ri_user_time + usage.ri_system_time))
}

/// Why a script run by `runInPage(_:in:)` answered no string.
struct PageScriptError: Error, CustomStringConvertible {
  let description: String
}

/// Runs `script` in `web`'s loaded page as the body of an async function, in
/// `PaneContainerView.previewWorld`, with each of `arguments` bound to its key, and answers the
/// string it returns, or why there is none: it threw, answered anything but a string, or did not
/// settle within `timeout`. A script that did not is waited on for a further `timeout`, and the
/// reason is then `PreviewSeam.ScriptWait.report`'s, with `webViewReport(of:)` read at the
/// bound and at the end of that wait. No render wake runs meanwhile, so no reload replaces the
/// page.
///
/// A script that settles past a third of `PreviewViewFixture.pageTimeout` writes its time to
/// standard error, among the lines XCTest writes for the test, so a passing run's log records how
/// near its bound it ran.
@MainActor
func runInPage(
  _ script: String, in web: WKWebView, arguments: [String: Any] = [:],
  timeout: TimeInterval = PreviewViewFixture.pageTimeout
) -> Result<String, PageScriptError> {
  var answer: Result<Any, Error>?
  let uptime = { ProcessInfo.processInfo.systemUptime }
  let start = uptime()
  web.callAsyncJavaScript(
    script, arguments: arguments, in: nil, in: PaneContainerView.previewWorld
  ) { answer = $0 }
  let settled = LiveCore.spin(timeout: timeout) { answer != nil }
  let took = uptime() - start
  if settled, took > PreviewViewFixture.pageTimeout / 3 {
    let line = String(
      format: "runInPage: a script settled in %.3f s, past a third of pageTimeout, within its"
        + " bound of %.1f s\n", took, timeout)
    FileHandle.standardError.write(Data(line.utf8))
  }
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
        description: PreviewSeam.ScriptWait.report(
          bound: timeout, start: start, now: uptime,
          wait: { LiveCore.spin(timeout: $0) { answer != nil } },
          read: { webViewReport(of: web) })))
  }
}

/// `runInPage(_:in:)`'s string, or `nil`, with the calling test failed with a `premise:`
/// message, when the script answered none.
@MainActor
func evaluateInLoadedPage(
  _ script: String, in web: WKWebView, arguments: [String: Any] = [:],
  timeout: TimeInterval = PreviewViewFixture.pageTimeout, file: StaticString, line: UInt
) -> String? {
  switch runInPage(script, in: web, arguments: arguments, timeout: timeout) {
  case .success(let value):
    return value
  case .failure(let error):
    XCTFail("premise: \(error)", file: file, line: line)
    return nil
  }
}

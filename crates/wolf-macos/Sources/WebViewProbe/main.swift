// The macOS program of tools/webview-probe.sh, which builds it and runs it as
// `webview_probe ANSWERS ERROR WIDTH HEIGHT KIND PAGE ROOT_STYLE THEME STEP...`.

import AppKit
import WebKit
import WolfKeyMap

/// How long the page's load, and then each step, may take before the run fails.
let stepTimeout: TimeInterval = 60

/// How a run ends short of every step answering: its exit status, `1` for the page or a step and
/// `2` for arguments or a file it cannot use, and the line it writes to `ERROR`.
struct ProbeFailure: Error {
  let status: Int32
  let line: String
}

/// Loads one page into a `WKWebView` in a window never shown, and runs each step's text in it, in
/// order, as the body of an async function in the preview's content world, as the app runs its
/// own scripts: page script off, and core's page logic its only user script.
@MainActor
final class Probe: NSObject, WKNavigationDelegate {
  /// Set when the main frame's load finishes or fails.
  private var loaded: ProbeFailure??
  /// The running step's outcome, set by its completion handler.
  private var answer: Result<Any, Error>?

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    loaded = loaded ?? .some(nil)
  }

  func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
    loadFailed(error)
  }

  func webView(
    _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
    withError error: Error
  ) {
    loadFailed(error)
  }

  private func loadFailed(_ error: Error) {
    let line = "the page did not load: \(error.localizedDescription)"
    loaded = loaded ?? .some(ProbeFailure(status: 1, line: line))
  }

  /// Runs the main run loop until `done` holds or `stepTimeout` passes, and returns `done()`.
  private func wait(until done: () -> Bool) -> Bool {
    let deadline = Date().addingTimeInterval(stepTimeout)
    while !done() && Date() < deadline {
      RunLoop.main.run(until: min(deadline, Date().addingTimeInterval(0.05)))
    }
    return done()
  }

  /// Runs the probe on `arguments`, the command line after the program's name, appending each
  /// step's answer to `ANSWERS` as it comes; returns how the run fell short, or `nil`.
  func run(_ arguments: [String]) -> ProbeFailure? {
    guard arguments.count >= 9, let width = Int(arguments[2]), width > 0,
      let height = Int(arguments[3]), height > 0, ["html", "markdown"].contains(arguments[4])
    else {
      return ProbeFailure(
        status: 2,
        line: "usage: webview_probe ANSWERS ERROR WIDTH HEIGHT KIND PAGE ROOT_STYLE THEME STEP...")
    }
    var texts: [String] = []
    for path in [arguments[5]] + arguments[8...] {
      guard let text = try? String(contentsOfFile: path, encoding: .utf8) else {
        return ProbeFailure(status: 2, line: "cannot read \(path)")
      }
      texts.append(text)
    }
    let source = texts.removeFirst()
    guard FileManager.default.createFile(atPath: arguments[0], contents: nil),
      let answers = FileHandle(forWritingAtPath: arguments[0])
    else {
      return ProbeFailure(status: 2, line: "cannot write \(arguments[0])")
    }
    let page =
      arguments[4] == "html"
      ? source : wolf_ffi_markdown_page(source, arguments[6], arguments[7]).toString()
    if page.isEmpty, arguments[4] == "markdown" {
      return ProbeFailure(status: 2, line: "no theme is named \"\(arguments[7])\"")
    }

    let world = WKContentWorld.world(name: PreviewSeam.contentWorldName)
    let config = WKWebViewConfiguration()
    config.defaultWebpagePreferences.allowsContentJavaScript = false
    config.websiteDataStore = .nonPersistent()
    config.userContentController.addUserScript(
      WKUserScript(
        source: wolf_ffi_active_range_script().toString(),
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: world))
    let frame = NSRect(x: 0, y: 0, width: width, height: height)
    let window = NSWindow(
      contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    let web = WKWebView(frame: frame, configuration: config)
    web.navigationDelegate = self
    window.contentView = web
    web.loadHTMLString(page, baseURL: nil)

    guard wait(until: { loaded != nil }) else {
      return ProbeFailure(
        status: 1, line: "the page did not finish loading within \(Int(stepTimeout)) s")
    }
    if let failure = loaded ?? nil {
      return failure
    }
    for (index, body) in texts.enumerated() {
      let step = index + 1
      answer = nil
      web.callAsyncJavaScript(body, arguments: [:], in: nil, in: world) { self.answer = $0 }
      guard wait(until: { answer != nil }) else {
        return ProbeFailure(
          status: 1, line: "step \(step) gave no answer within \(Int(stepTimeout)) s")
      }
      switch answer {
      case .success(let value as String):
        answers.write(Data((value + "\n").utf8))
      case .failure(let error):
        let message =
          (error as NSError).userInfo["WKJavaScriptExceptionMessage"] as? String
          ?? error.localizedDescription
        return ProbeFailure(status: 1, line: "step \(step): \(message)")
      default:
        return ProbeFailure(status: 1, line: "step \(step) answered no string")
      }
    }
    return nil
  }
}

let arguments = Array(CommandLine.arguments.dropFirst())
let failure = MainActor.assumeIsolated { () -> ProbeFailure? in
  _ = NSApplication.shared
  return Probe().run(arguments)
}
if let failure {
  if arguments.count > 1 {
    try? (failure.line + "\n").write(toFile: arguments[1], atomically: true, encoding: .utf8)
  }
  FileHandle.standardError.write(Data("webview_probe: \(failure.line)\n".utf8))
  exit(failure.status)
}

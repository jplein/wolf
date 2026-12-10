// A preview's images reach its web view through the `wolf-preview` scheme, under core's guard.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A `WKURLSchemeTask` that records what a scheme handler answers, so the handler can be asked
/// for a URL no page requested.
private final class RecordingSchemeTask: NSObject, WKURLSchemeTask {
  let request: URLRequest
  private(set) var response: URLResponse?
  private(set) var data = Data()
  private(set) var finished = false
  private(set) var failure: Error?

  init(_ url: URL) {
    request = URLRequest(url: url)
    super.init()
  }

  func didReceive(_ response: URLResponse) { self.response = response }
  func didReceive(_ data: Data) { self.data.append(data) }
  func didFinish() { finished = true }
  func didFailWithError(_ error: Error) { failure = error }

  /// What the task was answered, for a failure message.
  var summary: String {
    "response MIME \(response?.mimeType ?? "none"), \(data.count) bytes, finished \(finished),"
      + " failed \(failure.map { "\($0)" } ?? "no")"
  }
}

/// A preview's web view serves its document's images through `PreviewAssetHandler`, which asks
/// core for them, and sits below the container's overlays (specs/preview-trust.md).
///
/// No page loads where the gate runs (see `PreviewViewFixture`), so the handler is asked directly,
/// with a recording task, for the URL a page beside the source would request: the preview's base
/// URI with its last component replaced. That a loaded page's image request reaches the handler is
/// a person's check.
///
/// | ID | Test | Kind |
/// | --- | --- | --- |
/// | M1 | `testTheAssetHandlerServesAnImageBesideTheSource` | handler |
/// | M2 | `testTheAssetHandlerRefusesASymlinkOutOfTheRoot` | handler |
/// | M3 | `testThePreviewWebViewRegistersTheAssetScheme` | configuration |
/// | M4 | `testThePreviewWebViewSitsBelowTheOverlays` | z-order |
@MainActor
final class PreviewAssetHandlerTests: XCTestCase {

  /// Bytes standing in for an image; the handler serves by extension, not content.
  private let imageBytes = Data("\u{89}PNG beside the probe".utf8)

  // MARK: - Helpers

  /// The URL a page loaded at the preview's base asks for `name` beside the source, or `nil`,
  /// with the test failed, when the preview reports no base.
  private func siblingURL(_ fixture: PreviewViewFixture, _ name: String) -> URL? {
    var base = ""
    for preview in fixture.handle.previews() where preview.win() == fixture.previewWin {
      base = preview.base_uri().toString()
    }
    guard let slash = base.lastIndex(of: "/"), let url = URL(string: base[..<slash] + "/" + name)
    else {
      XCTFail(
        "premise: preview \(fixture.previewWin) reports a base URI, got \(base.debugDescription)")
      return nil
    }
    return url
  }

  /// Writes `data` to `path`, failing the test when it cannot.
  private func write(_ data: Data, _ path: String) -> Bool {
    do {
      try data.write(to: URL(fileURLWithPath: path))
      return true
    } catch {
      XCTFail("premise: could not write \(path): \(error)")
      return false
    }
  }

  /// Asks a handler for the preview's window to serve `url`, and returns the task once it finished
  /// or failed, or once the timeout passed.
  private func ask(_ fixture: PreviewViewFixture, _ url: URL) -> RecordingSchemeTask {
    let handler = PreviewAssetHandler(win: fixture.previewWin, container: fixture.container)
    let task = RecordingSchemeTask(url)
    handler.webView(fixture.web, start: task)
    _ = fixture.base.wake(until: { task.finished || task.failure != nil })
    return task
  }

  // MARK: - M1: an image beside the source is served

  /// M1.
  func testTheAssetHandlerServesAnImageBesideTheSource() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let cwd = (fixture.probePath as NSString).deletingLastPathComponent
    guard write(imageBytes, (cwd as NSString).appendingPathComponent("img.png")),
      let url = siblingURL(fixture, "img.png")
    else { return }

    let task = ask(fixture, url)
    XCTAssertTrue(
      task.finished && task.failure == nil && task.data == imageBytes
        && task.response?.mimeType == "image/png",
      "\(url), an image beside the previewed source, must be served whole as image/png and"
        + " finished; the task got \(task.summary), where img.png is \(imageBytes.count) bytes."
        + " A failure means core found no asset for the preview's window or the handler did not"
        + " ask it; no bytes with a finish means the bytes were dropped on the way")
  }

  // MARK: - M2: a symlink out of the root is refused

  /// M2. The project holds a `.git` directory, so it is the preview's root: the directories
  /// above `TEST_TMPDIR`, Bazel's exec root among them, can hold a `.git` of their own.
  func testTheAssetHandlerRefusesASymlinkOutOfTheRoot() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let cwd = (fixture.probePath as NSString).deletingLastPathComponent
    guard let outside = LiveCore.scratchDirectory() else { return }
    XCTAssertFalse(
      outside.hasPrefix(cwd + "/"), "premise: \(outside) lies outside the project \(cwd)")
    let secret = (outside as NSString).appendingPathComponent("secret.png")
    let link = (cwd as NSString).appendingPathComponent("link.png")
    guard write(imageBytes, secret) else { return }
    let git = (cwd as NSString).appendingPathComponent(".git")
    do {
      try FileManager.default.createDirectory(atPath: git, withIntermediateDirectories: false)
      try FileManager.default.createSymbolicLink(atPath: link, withDestinationPath: secret)
    } catch {
      XCTFail("premise: could not make \(git) and link \(link) to \(secret): \(error)")
      return
    }
    guard let url = siblingURL(fixture, "link.png") else { return }

    let task = ask(fixture, url)
    XCTAssertTrue(
      task.failure != nil && !task.finished && task.data.isEmpty,
      "\(url), a symlink in the project to a file outside it, must fail and send no bytes; the"
        + " task got \(task.summary). Its \(imageBytes.count) bytes mean the guard let the link"
        + " out; a finish with no bytes is a refusal the page reads as an empty image")
  }

  // MARK: - M3: the web view registers the scheme

  /// M3.
  func testThePreviewWebViewRegistersTheAssetScheme() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let scheme = wolf_ffi_preview_scheme().toString()
    let handler = fixture.web.configuration.urlSchemeHandler(forURLScheme: scheme)
    XCTAssertTrue(
      handler is PreviewAssetHandler,
      "the preview web view must register a PreviewAssetHandler for `\(scheme)`, but its"
        + " configuration holds \(handler.map { "\(type(of: $0))" } ?? "none"); with none, every"
        + " image a previewed document names fails to load")
  }

  // MARK: - M4: the web view sits below every overlay

  /// M4.
  func testThePreviewWebViewSitsBelowTheOverlays() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let subviews = fixture.container.subviews
    guard let webIndex = subviews.firstIndex(where: { $0 === fixture.web }) else {
      XCTFail("premise: the preview web view is a subview of the container")
      return
    }
    let overlays: [(String, (NSView) -> Bool)] = [
      ("ToastView", { $0 is ToastView }),
      ("CmdlineView", { $0 is CmdlineView }),
      ("CompletionPopupView", { $0 is CompletionPopupView }),
      ("NvimStatusOverlayView", { $0 is NvimStatusOverlayView }),
      ("NvimRestartedBannerView", { $0 is NvimRestartedBannerView }),
    ]
    for (name, isOverlay) in overlays {
      guard let overlayIndex = subviews.firstIndex(where: isOverlay) else {
        XCTFail("premise: the container holds a \(name)")
        continue
      }
      XCTAssertLessThan(
        webIndex, overlayIndex,
        "the preview web view is subview \(webIndex) and the \(name) subview \(overlayIndex) of"
          + " \(subviews.count): the web view must sit below it, or it covers the \(name)")
    }
  }
}

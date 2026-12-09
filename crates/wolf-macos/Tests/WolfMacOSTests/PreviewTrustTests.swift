// A preview runs no page script, and its delegate cancels what the container did not issue.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A `WKNavigationAction` whose type and URL the test chooses, so the preview's delegate can be
/// asked about a navigation no page produced.
///
/// Premise, measured on this worker: a subclass overriding `navigationType` and `request` builds
/// with `super.init()`, and its `targetFrame` is `nil`.
private final class StubNavigationAction: WKNavigationAction {
  private let stubType: WKNavigationType
  private let stubURL: URL

  init(_ type: WKNavigationType, _ url: URL) {
    stubType = type
    stubURL = url
    super.init()
  }

  override var navigationType: WKNavigationType { stubType }
  override var request: URLRequest { URLRequest(url: stubURL) }
}

/// A preview's `WKWebView` over a real core keeps a previewed document's script off and its pane
/// on the document the container loaded (specs/preview-trust.md).
///
/// No page loads where the gate runs (see `PreviewViewFixture`), so nothing here waits on one: the
/// tests read the web view's configuration and ask its navigation delegate directly, with a stub
/// action, reading the verdict it answers synchronously. The URLs sit under a directory nothing
/// else loads, so none of the fixture's own loads can answer them.
///
/// | ID | Test | Kind |
/// | --- | --- | --- |
/// | M1 | `testThePreviewWebViewRunsNoPageScript` | configuration |
/// | M2 | `testEveryPreviewUserScriptRunsInThePreviewWorld` | configuration |
/// | M3 | `testTheDelegateCancelsNavigationsTheContainerDidNotIssue` | policy |
/// | M4 | `testTheDelegateAdmitsALoadTheContainerIssuedOnce` | policy |
/// | M5 | `testAClickedTextFileCoreDeclinesOpensInTheClickedPane` | link |
/// | M6 | `testARefusedSchemeIsCancelledAndSaysSoInTheToast` | link |
///
/// M5 and M6 read what the delegate's link handling left in core, a window's buffer and the
/// toast, never the page.
@MainActor
final class PreviewTrustTests: XCTestCase {

  private let trustBase = URL(fileURLWithPath: "/wolf-preview-trust/doc.md")
  private let trustForeign = URL(fileURLWithPath: "/wolf-preview-trust/elsewhere.html")

  // MARK: - Helpers

  /// The verdict the preview's delegate answers for a `type` navigation to `url`, or `nil` if it
  /// answered nothing before returning.
  private func verdict(
    _ fixture: PreviewViewFixture, _ type: WKNavigationType, _ url: URL
  ) -> WKNavigationActionPolicy? {
    guard let delegate = fixture.container.previewNavDelegates[fixture.previewWin] else {
      XCTFail("premise: the preview window \(fixture.previewWin) has no navigation delegate")
      return nil
    }
    var answer: WKNavigationActionPolicy?
    delegate.webView(
      fixture.web, decidePolicyFor: StubNavigationAction(type, url),
      decisionHandler: { answer = $0 })
    return answer
  }

  /// A verdict as text for a failure message.
  private func describe(_ policy: WKNavigationActionPolicy?) -> String {
    switch policy {
    case .none: return "no answer before returning"
    case .some(.allow): return ".allow"
    case .some(.cancel): return ".cancel"
    case .some(let other): return "policy \(other.rawValue)"
    }
  }

  /// Core's toast lines, each its chunks' text, joined with newlines, as `TerminalToastTests`
  /// reads them.
  private func toastText(_ fixture: PreviewViewFixture) -> String {
    let lines = fixture.handle.toast().lines()
    return (0..<lines.len()).map { index in
      let chunks = lines[index].chunks()
      return (0..<chunks.len()).map { chunks[$0].text().toString() }.joined()
    }.joined(separator: "\n")
  }

  // MARK: - M1: page script is off

  /// M1.
  func testThePreviewWebViewRunsNoPageScript() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    XCTAssertFalse(
      fixture.web.configuration.defaultWebpagePreferences.allowsContentJavaScript,
      "the preview web view must be built with `allowsContentJavaScript` off: on, every inline"
        + " script and handler attribute a previewed document carries runs in the page")
  }

  // MARK: - M2: every app script runs in the preview world

  /// M2.
  func testEveryPreviewUserScriptRunsInThePreviewWorld() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let scripts = fixture.web.configuration.userContentController.userScripts
    XCTAssertFalse(
      scripts.isEmpty,
      "premise: the preview installs its click-to-focus, scroll and selection scripts, so the"
        + " controller cannot be empty; empty, there is no world to judge")
    let key = "_contentWorld"
    for (index, script) in scripts.enumerated() {
      guard script.responds(to: NSSelectorFromString(key)) else {
        XCTFail(
          "premise: a WKUserScript must answer `\(key)`, the world it was built in; this WebKit"
            + " no longer does, so this test can no longer read a script's world")
        return
      }
      let world = script.value(forKey: key) as? WKContentWorld
      XCTAssertEqual(
        world?.name, "wolf-preview",
        "user script \(index) of \(scripts.count) must run in the private `wolf-preview` world."
          + " A nil name is the page world, where page script is off, so the script never runs"
          + " and its behaviour, such as scroll sync or copy, is silently gone; another name is a"
          + " world the message handlers are not in. Source: \(script.source.prefix(80))")
    }
  }

  // MARK: - M3: what the container did not issue is cancelled

  /// M3.
  func testTheDelegateCancelsNavigationsTheContainerDidNotIssue() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let cases: [(String, WKNavigationType, URL)] = [
      ("an `.other` navigation to a foreign URL, as a meta refresh", .other, trustForeign),
      ("a reload of the base, as a meta refresh to the document itself", .reload, trustBase),
      ("a form submission to the base", .formSubmitted, trustBase),
      ("a history step to the base", .backForward, trustBase),
    ]
    for (name, type, url) in cases {
      let answer = verdict(fixture, type, url)
      XCTAssertEqual(
        answer, .cancel,
        "\(name) must be cancelled, but the delegate answered \(describe(answer)). `.allow`"
          + " lets the page replace itself; no answer means the decision is no longer"
          + " synchronous")
    }
  }

  // MARK: - M4: a load the container issued is admitted once

  /// M4.
  func testTheDelegateAdmitsALoadTheContainerIssuedOnce() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let before = verdict(fixture, .other, trustBase)
    XCTAssertEqual(
      before, .cancel,
      "before any load to \(trustBase.path) is issued, an `.other` navigation there must be"
        + " cancelled, but the delegate answered \(describe(before))")

    fixture.container.loadPreviewDocument(
      "<p>trust</p>", into: fixture.web, win: fixture.previewWin, baseURL: trustBase)
    let admitted = verdict(fixture, .other, trustBase)
    XCTAssertEqual(
      admitted, .allow,
      "the `.other` navigation answering the load `loadPreviewDocument` just issued must be"
        + " allowed, but the delegate answered \(describe(admitted)). `.cancel` means the load"
        + " was not recorded, so every document the container loads is refused")
    let again = verdict(fixture, .other, trustBase)
    XCTAssertEqual(
      again, .cancel,
      "a second `.other` navigation to the same base must be cancelled, but the delegate"
        + " answered \(describe(again)). `.allow` means one load admits any number of"
        + " navigations, so a page can reload itself to its own URL")
  }

  // MARK: - M5: a clicked text file core declines opens in the clicked pane

  /// M5. The source window is made active first, so a file opened without focusing the clicked
  /// preview lands in the source pane, which the last assertion tells apart.
  func testAClickedTextFileCoreDeclinesOpensInTheClickedPane() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let previewWin = fixture.previewWin
    let cwd = (fixture.probePath as NSString).deletingLastPathComponent
    let notesPath = (cwd as NSString).appendingPathComponent("notes.txt")
    do {
      try "Plain notes, not Markdown.\n".write(toFile: notesPath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(notesPath): \(error)")
      return
    }
    guard let sourceWin = handle.windows().map({ $0.win() }).first(where: { $0 != previewWin })
    else {
      XCTFail("premise: the split fixture must hold a source window beside preview \(previewWin)")
      return
    }
    handle.focus_win(sourceWin)
    guard fixture.base.wake(until: { fixture.container.activeWin == sourceWin }) else {
      XCTFail(
        "premise: focus_win(\(sourceWin)) must make the source window active; active is"
          + " \(fixture.container.activeWin)")
      return
    }

    let answer = verdict(fixture, .linkActivated, URL(fileURLWithPath: notesPath))
    XCTAssertEqual(
      answer, .cancel,
      "a clicked link must be cancelled and followed out of band, but the delegate answered"
        + " \(describe(answer))")
    var shown = ""
    let opened = fixture.base.wake(until: {
      shown = handle.win_buffer(previewWin).abs_path().toString()
      return shown == notesPath
    })
    XCTAssertTrue(
      opened,
      "a clicked .txt link core declines to preview must open as text in the clicked preview"
        + " window \(previewWin), but it shows \(shown.debugDescription). Premise: core's"
        + " `preview_file` answers 0 for a .txt file; if it previews one, this window shows a"
        + " preview scratch instead. Unchanged, the file was never opened, or it opened in the"
        + " source pane because the clicked pane was not focused first")
    let source = handle.win_buffer(sourceWin).abs_path().toString()
    XCTAssertEqual(
      source, fixture.probePath,
      "the source window \(sourceWin) must keep \(fixture.probePath); showing \(notesPath), the"
        + " declined file opened in whichever pane was active rather than in the clicked one")
  }

  // MARK: - M6: a refused scheme is cancelled and the toast says why

  /// M6.
  func testARefusedSchemeIsCancelledAndSaysSoInTheToast() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    let link = URL(string: "ssh://example.invalid/x")!
    let reason = wolf_ffi_classify_preview_link(link.absoluteString, fixture.probePath).reason()
      .toString()
    XCTAssertFalse(reason.isEmpty, "premise: core gives a refused `ssh:` link a reason")
    let expected = PreviewLinkSeam.refusalMessage(reason)
    let answer = verdict(fixture, .linkActivated, link)
    XCTAssertEqual(
      answer, .cancel,
      "a clicked `ssh:` link must be cancelled, but the delegate answered \(describe(answer))")
    let said = fixture.base.wake(until: { self.toastText(fixture).contains(expected) })
    XCTAssertTrue(
      said,
      "a clicked `ssh:` link must say why it was refused in the toast,"
        + " \(expected.debugDescription), core's reason for it, but core's toast reads"
        + " \(toastText(fixture).debugDescription). Empty means the refusal never reached core's"
        + " `echo_error`; the message with no reason after it means the reason was dropped on the"
        + " way; another reason means the link was refused for something other than its scheme")
  }
}

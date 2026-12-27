// The `WKNavigationDelegate` glue that routes a clicked preview link and cancels foreign loads.

import AppKit
import WebKit
import WolfKeyMap

/// Routes a preview web view's clicked links through `PreviewLinkSeam` back into
/// its `PaneContainerView`, and cancels every other navigation the container did not issue.
/// Each navigation callback, and the decision on a navigation that is not a link, goes in the
/// container's load journal for the window, a callback before the container acts on it, which
/// can stop awaiting its navigation.
final class PreviewNavigationDelegate: NSObject, WKNavigationDelegate {
  /// The preview WINDOW handle this delegate serves (identifies the pane in the
  /// container's per-window maps).
  let win: Int64
  /// The owning container, held WEAKLY (it retains this delegate — no cycle).
  weak var container: PaneContainerView?

  init(win: Int64, container: PaneContainerView) {
    self.win = win
    self.container = container
    super.init()
  }

  /// WebKit's navigation-policy gate. A USER-CLICKED link (`.linkActivated`) is
  /// classified by core through `PreviewLinkSeam`, `.cancel`led, and either followed out of band
  /// or refused with its reason in the message toast, under
  /// specs/preview-trust.md#4-following-a-clicked-link, unless the page's kind follows none
  /// clicked with Option held (`PageHostSeam.Kind.followsLink(option:)`), which is only
  /// `.cancel`led. Every other navigation is
  /// `.cancel`led unless it answers a load the container issued through
  /// `loadPreviewDocument`, as `admitPreviewNavigation` decides, so a meta refresh, a
  /// scripted location change or a form cannot replace the document (specs/preview-trust.md).
  /// Every decision is answered synchronously.
  func webView(
    _ webView: WKWebView,
    decidePolicyFor navigationAction: WKNavigationAction,
    decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
  ) {
    guard navigationAction.navigationType == .linkActivated,
      let url = navigationAction.request.url
    else {
      let admitted =
        container?.admitPreviewNavigation(
          win: win, url: navigationAction.request.url,
          isOther: navigationAction.navigationType == .other) ?? false
      decisionHandler(admitted ? .allow : .cancel)
      return
    }

    if let kind = container?.pageKinds[win],
      !kind.followsLink(option: navigationAction.modifierFlags.contains(.option))
    {
      decisionHandler(.cancel)
      return
    }
    let sourcePath = container?.previewSourcePath(forWin: win) ?? ""
    switch PreviewLinkSeam.classify(url: url, sourcePath: sourcePath) {
    case .openInBrowser(let browserURL):
      if !NSWorkspace.shared.open(browserURL) {
        container?.refuse(RefusalSeam.launchFailed(browserURL))
      }
      decisionHandler(.cancel)
    case .scrollToFragment(let fragment):
      decisionHandler(.cancel)
      container?.scrollPreview(win: win, toFragment: fragment)
    case .previewFile(let path, let fragment):
      decisionHandler(.cancel)
      container?.previewFile(win: win, path: path, fragment: fragment)
    case .refuse(let reason):
      decisionHandler(.cancel)
      container?.refusePreviewLink(reason: reason)
    }
  }

  /// A navigation started. Only journaled.
  func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
    record(navigation, PreviewSeam.LoadJournal.Event.started)
  }

  /// A navigation committed. Only journaled.
  func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
    record(navigation, PreviewSeam.LoadJournal.Event.committed)
  }

  /// A preview load finished: let the container run any pending post-load scroll
  /// (a cross-file `other.md#anchor` navigation).
  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    record(navigation, PreviewSeam.LoadJournal.Event.finished)
    container?.previewDidFinishLoad(win: win, navigation: navigation)
  }

  /// A COMMITTED preview load failed. Purely bookkeeping: when it is the window's latest
  /// navigation, the container stops waiting for it, so `PreviewScrollSeam.updateStrategy`
  /// rule 2 does not pin this window on the full-load path forever (a safe degradation,
  /// but a silent one). Only the latest is waited for, because two navigations can
  /// straddle one page load and WebKit can send the SUPERSEDED one no callback at all.
  func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error)
  {
    record(navigation) { .failed($0, PreviewSeam.LoadJournal.describe(error)) }
    container?.previewDidFailLoad(win: win, navigation: navigation)
  }

  /// A preview load failed BEFORE committing (the far likelier half — the
  /// provisional navigation never became the displayed document). Same bookkeeping;
  /// the web view keeps showing the previous document either way, which is why the
  /// container leaves its live-document descriptor alone on a failure. WebKit can also
  /// report a `.cancel`led policy decision here, a clicked link's or a foreign
  /// navigation's, so the container ignores a callback for any navigation but its latest.
  func webView(
    _ webView: WKWebView,
    didFailProvisionalNavigation navigation: WKNavigation!,
    withError error: any Error
  ) {
    record(navigation) { .failedProvisionally($0, PreviewSeam.LoadJournal.describe(error)) }
    container?.previewDidFailLoad(win: win, navigation: navigation)
  }

  /// WebKit's content process for the web view ended. Only journaled.
  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
    container?.recordPreviewLoad(.contentProcessEnded, win: win)
  }

  /// Journals the event `make` builds from which of the window's navigations `navigation` is.
  private func record(
    _ navigation: WKNavigation?,
    _ make: (PreviewSeam.LoadJournal.Navigation) -> PreviewSeam.LoadJournal.Event
  ) {
    guard let container else { return }
    container.recordPreviewLoad(
      make(container.previewNavigationKind(win: win, navigation)), win: win)
  }
}

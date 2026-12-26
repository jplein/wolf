// Pure Markdown-preview reload arithmetic, navigation admission and the click-to-focus script.

import Foundation

/// Pure Markdown-preview reload arithmetic.
public enum PreviewSeam {
  /// The `(sourceBufnr, bodyVersion, theme)` a preview WINDOW's web view was last loaded
  /// at: the source buffer, the version of the body core pushed for it, and its pane's theme. A
  /// struct (not a tuple) so `Optional<PreviewLoad>` inequality compiles, letting
  /// `winsNeedingReload` compare a window's live load against its last one.
  public struct PreviewLoad: Equatable {
    public let sourceBufnr: Int64
    public let bodyVersion: UInt64
    /// The name of the theme its pane's page loads in, as `FfiPaneLayout.pane_themes` gives it.
    public let theme: String
    public init(sourceBufnr: Int64, bodyVersion: UInt64, theme: String) {
      self.sourceBufnr = sourceBufnr
      self.bodyVersion = bodyVersion
      self.theme = theme
    }
  }

  /// The preview WINDOW handles whose bound source buffer, body version OR theme differs from
  /// what was last loaded: those in `current` (win → live `PreviewLoad`) whose entry is
  /// absent from — or unequal to — `loaded` (win → last-loaded `PreviewLoad`). A
  /// window is returned on:
  ///
  ///  - first bind (no `loaded` entry for the win),
  ///  - a changed `sourceBufnr` — a REUSED preview pane switching sources,
  ///  - a changed `bodyVersion` — core pushed a new body, for an edit or a colour change,
  ///  - a changed `theme`, its pane's theme chosen.
  ///
  /// A window whose live `PreviewLoad` equals its last one is NOT returned (no
  /// redundant load). Windows in `loaded` but absent from `current` (dropped previews)
  /// are never returned. Order is unspecified.
  ///
  /// A pure helper so the front-end's reload gate is headlessly testable; the AppKit
  /// `PaneContainerView` keeps the per-window `loaded` map and reads `pushed_body` of the source
  /// buffer of each returned window whose page takes the body.
  public static func winsNeedingReload(
    current: [Int64: PreviewLoad],
    loaded: [Int64: PreviewLoad]
  ) -> [Int64] {
    current
      .filter { win, load in loaded[win] != load }
      .map(\.key)
  }

  /// The `WKScriptMessageHandler` name a preview pane's click-to-focus user
  /// script posts to. The AppKit side registers a `PreviewClickFocusHandler`
  /// under this name on the web view's `WKUserContentController`; the injected
  /// script (see `clickFocusJS`) posts to
  /// `window.webkit.messageHandlers.<name>`.
  public static let clickFocusHandlerName = "wolfPaneFocus"

  /// The document-start JavaScript that makes a click ANYWHERE in a preview
  /// pane focus that pane. Because the hosting `WKWebView` swallows AppKit
  /// mouse events, the container's `mouseDown` never fires over the preview, so
  /// this self-invoking listener registers a CAPTURE-phase `mousedown` handler
  /// (the literal `true` third argument to `addEventListener`) that posts to
  /// `window.webkit.messageHandlers.<handlerName>` — routed to the pane's
  /// `PreviewClickFocusHandler`, which focuses the pane. Capture phase ensures
  /// the notification fires even when inner elements stop propagation.
  ///
  /// - Parameter handlerName: The message-handler name to post to; defaults to
  ///   `clickFocusHandlerName`.
  public static func clickFocusJS(handlerName: String = clickFocusHandlerName) -> String {
    """
    (function () {
      document.addEventListener('mousedown', function () {
        window.webkit.messageHandlers.\(handlerName).postMessage(1);
      }, true);
    })();
    """
  }

  /// The name of the private `WKContentWorld` the app's preview scripts and script message
  /// handlers live in, out of reach of any script a previewed document carries. See
  /// `specs/preview-trust.md`.
  public static let contentWorldName = "wolf-preview"

  /// The loads a container issued into one preview web view that WebKit has not yet asked
  /// about, by URL. A preview web view admits a navigation only when it answers one of them,
  /// so a meta refresh, a scripted location change or a form cannot replace the document.
  public struct AppLoads: Equatable {
    private var pending: [String] = []

    public init() {}

    /// Records a load issued with `baseURL`. A nil base is recorded as `about:blank`, the URL
    /// WebKit reports for a document loaded with none: measured on WebKitGTK, unmeasured on
    /// macOS.
    public mutating func issue(baseURL: URL?) {
      pending.append(baseURL?.absoluteString ?? "about:blank")
    }

    /// Whether a navigation to `url` answers a pending load: an `.other` navigation
    /// (`isOther`) to a pending base is admitted once, and that load is no longer pending.
    /// Anything else is refused and leaves every load pending.
    public mutating func admit(url: URL?, isOther: Bool) -> Bool {
      guard isOther, let url, let at = pending.firstIndex(of: url.absoluteString) else {
        return false
      }
      pending.remove(at: at)
      return true
    }
  }
}

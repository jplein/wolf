// Pure preview reload arithmetic, load admission and journals, the click-to-focus script, and
// what a page script's wait reports.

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

  /// What one page web view's loads did, oldest first: its making, each load the container
  /// issued, each decision `AppLoads` made on a navigation that is not a link, and each of the
  /// navigation delegate's callbacks, with when. Nothing in the app reads it: a test prints it
  /// when a page does not finish loading. It keeps at most `capacity` entries, since a window
  /// pinned on full loads would otherwise grow it on every keystroke.
  public struct LoadJournal: Equatable {
    /// Which of a window's navigations a callback is about: its latest, one a later load
    /// superseded, or one arriving while the window awaits none.
    public enum Navigation: String, Equatable {
      case latest
      case superseded
      case unawaited
    }

    /// The web view's making, a load issued, a policy decision, or a delegate callback.
    public enum Event: Equatable, CustomStringConvertible {
      case created
      /// A load issued with the base of this absolute string, `nil` for an unsaved buffer's.
      case issued(String?)
      /// A navigation to the URL of this absolute string that `AppLoads.admit(url:isOther:)`
      /// admitted or refused, as it compares URLs.
      case policy(admitted: Bool, url: String?, isOther: Bool)
      case started(Navigation)
      case committed(Navigation)
      case finished(Navigation)
      /// A committed navigation failed, with its error as `describe(_:)` gives it.
      case failed(Navigation, String)
      /// A navigation failed before it committed, with its error as `describe(_:)` gives it.
      case failedProvisionally(Navigation, String)
      /// WebKit's content process for the web view ended.
      case contentProcessEnded

      public var description: String {
        switch self {
        case .created:
          return "web view created"
        case .issued(let base):
          return "issued \(base ?? "with no base")"
        case .policy(let admitted, let url, let isOther):
          let type = isOther ? "" : " of a type other than .other"
          return "\(admitted ? "admitted" : "refused") \(url ?? "no URL")\(type)"
        case .started(let navigation):
          return "started (\(navigation.rawValue))"
        case .committed(let navigation):
          return "committed (\(navigation.rawValue))"
        case .finished(let navigation):
          return "finished (\(navigation.rawValue))"
        case .failed(let navigation, let error):
          return "failed (\(navigation.rawValue)): \(error)"
        case .failedProvisionally(let navigation, let error):
          return "failed provisionally (\(navigation.rawValue)): \(error)"
        case .contentProcessEnded:
          return "content process ended"
        }
      }
    }

    /// One event and the `ProcessInfo.systemUptime` it was recorded at.
    public struct Entry: Equatable {
      public let event: Event
      public let at: TimeInterval
    }

    /// The most entries a journal keeps.
    public static let capacity = 32

    /// The entries kept, oldest first.
    public private(set) var entries: [Entry] = []
    /// How many entries were dropped to keep `capacity`.
    public private(set) var dropped = 0

    public init() {}

    /// Appends `event`, recorded at uptime `at`, and drops the oldest entry past `capacity`.
    public mutating func record(_ event: Event, at: TimeInterval) {
      entries.append(Entry(event: event, at: at))
      if entries.count > Self.capacity {
        entries.removeFirst()
        dropped += 1
      }
    }

    /// The entries, oldest first, each with how long before uptime `now` it was recorded, as
    /// `finished (latest) 2.500 s ago`, after the count of those dropped when there are any.
    public func report(now: TimeInterval) -> String {
      let kept = entries.map { "\($0.event) \(String(format: "%.3f", now - $0.at)) s ago" }
      let all = (dropped > 0 ? ["\(dropped) earlier entries dropped"] : []) + kept
      return all.isEmpty ? "no entries" : all.joined(separator: "; ")
    }

    /// `error`'s domain, code and description, as `domain code: description`.
    public static func describe(_ error: any Error) -> String {
      let error = error as NSError
      return "\(error.domain) \(error.code): \(error.localizedDescription)"
    }
  }

  /// What a test reports of a page script whose answer did not come within its bound. Nothing in
  /// the app calls it: a test's helper that runs a script in a page does.
  public enum ScriptWait {
    /// Why a script called at uptime `start` gave no answer within `bound`, for a failure
    /// message. It reads `read` at once, which is the bound, then waits through `wait` for a
    /// further `bound`, which tells a slow script from one that never settles, and reads `read`
    /// again at the end of that wait. `wait` waits until the answer comes or the time it is given
    /// passes, and answers whether the answer came; `now` gives the uptime.
    ///
    /// The text says that the script did not settle within `bound`, then whether it settled in
    /// the further wait and how long after its call, and what `read` gave at both moments.
    public static func report(
      bound: TimeInterval, start: TimeInterval, now: () -> TimeInterval,
      wait: (TimeInterval) -> Bool, read: () -> String
    ) -> String {
      let atBound = read()
      let settled = wait(bound)
      let after =
        settled
        ? String(format: "It settled %.3f s after its call", now() - start)
        : "It did not settle in a further \(bound) s either"
      return "the script did not settle within \(bound) s. \(after). At the bound, \(atBound)."
        + " At the end of the further wait, \(read())"
    }
  }
}

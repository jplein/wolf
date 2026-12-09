// The `WKURLSchemeHandler` glue that serves a preview page's images from core.

import Foundation
import WebKit
import WolfFFI

/// Answers a preview web view's `wolf-preview:` requests, its document's relative images, with
/// the file core serves for its window under core's guard (specs/preview-trust.md §5).
final class PreviewAssetHandler: NSObject, WKURLSchemeHandler {
  /// The preview WINDOW handle this handler serves, whose source core serves images for.
  let win: Int64
  /// The owning container, held WEAKLY (its web view's configuration retains this handler —
  /// no cycle).
  weak var container: PaneContainerView?

  init(win: Int64, container: PaneContainerView) {
    self.win = win
    self.container = container
    super.init()
  }

  /// Serves the image core answers for the task's URL, or fails the task with
  /// `fileDoesNotExist` when core refuses it or the container is gone.
  func webView(_ webView: WKWebView, start urlSchemeTask: WKURLSchemeTask) {
    guard let url = urlSchemeTask.request.url, let container else {
      urlSchemeTask.didFailWithError(URLError(.fileDoesNotExist))
      return
    }
    let asset = container.handle.preview_asset(win, url.absoluteString)
    guard asset.found() else {
      urlSchemeTask.didFailWithError(URLError(.fileDoesNotExist))
      return
    }
    let bytes = asset.bytes()
    let data = withExtendedLifetime(bytes) {
      Data(UnsafeBufferPointer(start: bytes.as_ptr(), count: bytes.len()))
    }
    urlSchemeTask.didReceive(
      URLResponse(
        url: url, mimeType: asset.mime().toString(), expectedContentLength: data.count,
        textEncodingName: nil))
    urlSchemeTask.didReceive(data)
    urlSchemeTask.didFinish()
  }

  /// Nothing to stop: `webView(_:start:)` answers before it returns.
  func webView(_ webView: WKWebView, stop urlSchemeTask: WKURLSchemeTask) {}
}

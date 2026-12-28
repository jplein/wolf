// The `WKScriptMessageHandler` glue that tells the container a page scrolled.

import WebKit
import WolfKeyMap

/// Routes a page's scroll message, posted by `PagePresentationSeam.scrollScriptJS` under
/// `PagePresentationSeam.scrollHandlerName`, into its `PaneContainerView`, which asks the page,
/// an edit-in-place page or a preview's, its view (`PaneContainerView.askPageView(win:)`).
final class PageScrollHandler: NSObject, WKScriptMessageHandler {
  /// The window whose page this handler serves.
  let win: Int64
  /// The owning container, held weakly: its content controller retains this handler.
  weak var container: PaneContainerView?

  init(win: Int64, container: PaneContainerView) {
    self.win = win
    self.container = container
    super.init()
  }

  func userContentController(
    _ userContentController: WKUserContentController,
    didReceive message: WKScriptMessage
  ) {
    container?.askPageView(win: win)
  }
}

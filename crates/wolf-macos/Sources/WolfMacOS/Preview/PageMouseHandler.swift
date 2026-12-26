// The `WKScriptMessageHandler` glue that hands the container a press, drag or release on a page.

import WebKit
import WolfKeyMap

/// Routes a page's press, drag or release, posted by `PagePresentationSeam.mouseScriptJS` under
/// `PagePresentationSeam.mouseHandlerName`, into its `PaneContainerView`, which asks an
/// edit-in-place page what lies under it (`PaneContainerView.pageMouse(win:_:)`). A body the
/// script did not post is dropped.
final class PageMouseHandler: NSObject, WKScriptMessageHandler {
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
    guard let mouse = PagePresentationSeam.pageMouse(message.body) else { return }
    container?.pageMouse(win: win, mouse)
  }
}

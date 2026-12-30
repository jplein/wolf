// The `WKScriptMessageHandler` glue that hands the container the grid a page posted.

import WebKit
import WolfKeyMap

/// Routes a page's grid, posted by `PagePresentationSeam.gridScriptJS` under
/// `PagePresentationSeam.gridHandlerName` when the columns that fit its slot change, into its
/// `PaneContainerView`, which takes it as an asked answer (`PaneContainerView.pageGridPosted`).
final class PageGridHandler: NSObject, WKScriptMessageHandler {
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
    container?.pageGridPosted(win: win, answer: message.body)
  }
}

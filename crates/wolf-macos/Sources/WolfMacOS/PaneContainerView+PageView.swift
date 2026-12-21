// PaneContainerView's edit-in-place pages' views, asked of each page and forwarded to core.

import WebKit
import WolfKeyMap

extension PaneContainerView {
  /// Asks window `win`'s loaded edit-in-place page, with no full load in flight, its view
  /// (`PagePresentationSeam.viewJS`), unless an ask of it is out, and hands the answer to core
  /// unread through `page_view` unless `PagePresentationSeam.ViewAsks` drops it
  /// (`specs/edit-in-place.md#the-slice`). An ask wanted while one was out goes once it settles.
  func askPageView(win: Int64) {
    guard pageKinds[win] == .editInPlace, let web = previewWebViews[win],
      previewLoadedWins.contains(win), (previewLoadsInFlight[win] ?? 0) == 0,
      pageViews[win, default: PagePresentationSeam.ViewAsks()].want()
    else { return }
    web.callAsyncJavaScript(
      PagePresentationSeam.viewJS, arguments: [:], in: nil, in: Self.previewWorld
    ) { [weak self, weak web] result in
      // A record goes with its web view, so a late answer for one that went is dropped.
      guard let self, let web, self.previewWebViews[win] === web else { return }
      var answer: String?
      if case .success(let value) = result { answer = value as? String }
      guard let outcome = self.pageViews[win]?.answered(answer) else { return }
      if let view = outcome.forward, self.pageKinds[win] == .editInPlace {
        self.handle.page_view(win, view)
      }
      if outcome.again {
        self.askPageView(win: win)
      }
    }
  }
}

// PaneContainerView's pages' views, asked of each page and forwarded to core.

import WebKit
import WolfKeyMap

extension PaneContainerView {
  /// Asks window `win`'s loaded page, with no full load in flight, its view, unless an ask of it
  /// is out, and hands the answer to core unread through `page_view` unless
  /// `PagePresentationSeam.ViewAsks` drops it. An edit-in-place page is asked
  /// `PagePresentationSeam.viewJS` through `pageViews` (`specs/edit-in-place.md#the-slice`), and
  /// a preview's `PagePresentationSeam.pagerViewJS` through `pagerViews`
  /// (`specs/preview-navigation.md#the-view`). An ask wanted while one was out goes once it
  /// settles.
  func askPageView(win: Int64) {
    guard let kind = pageKinds[win], let web = previewWebViews[win],
      previewLoadedWins.contains(win), previewNavigations[win] == nil
    else { return }
    let preview = kind == .preview
    let wanted =
      preview
      ? pagerViews[win, default: PagePresentationSeam.ViewAsks()].want()
      : pageViews[win, default: PagePresentationSeam.ViewAsks()].want()
    guard wanted else { return }
    let script = preview ? PagePresentationSeam.pagerViewJS : PagePresentationSeam.viewJS
    web.callAsyncJavaScript(script, arguments: [:], in: nil, in: Self.previewWorld) {
      [weak self, weak web] result in
      // A record goes with its web view, so a late answer for one that went is dropped.
      guard let self, let web, self.previewWebViews[win] === web else { return }
      var answer: String?
      if case .success(let value) = result { answer = value as? String }
      let outcome =
        preview ? self.pagerViews[win]?.answered(answer) : self.pageViews[win]?.answered(answer)
      guard let outcome else { return }
      if let view = outcome.forward, self.pageKinds[win] == kind {
        self.handle.page_view(win, view)
      }
      if outcome.again {
        self.askPageView(win: win)
      }
    }
  }
}

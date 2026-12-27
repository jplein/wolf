// PaneContainerView's edit-in-place pages' presses, asked of each page and forwarded to core.

import WebKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// Takes `mouse`, a press, drag or release window `win`'s page posted, and asks an
  /// edit-in-place page what lies under it, at once unless an ask of it is out, which it then
  /// waits for (`PagePresentationSeam.HitAsks`). A preview's page asks nothing.
  func pageMouse(win: Int64, _ mouse: PagePresentationSeam.PageMouse) {
    guard pageKinds[win] == .editInPlace,
      let ask = pageHits[win, default: PagePresentationSeam.HitAsks()].add(mouse)
    else { return }
    askPageHit(win: win, ask)
  }

  /// Asks window `win`'s page `hit()` at `mouse`'s point (`PagePresentationSeam.hitJS`), hands
  /// core the answer unread through `page_mouse`, `"null"` for none, with `mouse`'s action, click
  /// count and modifiers (`specs/edit-in-place.md#clicks`), then asks about the event that waits
  /// next.
  private func askPageHit(win: Int64, _ mouse: PagePresentationSeam.PageMouse) {
    guard let web = previewWebViews[win] else {
      pageHits[win] = nil
      return
    }
    let arguments: [String: Any] = [
      PagePresentationSeam.xArgumentName: NSNumber(value: mouse.x),
      PagePresentationSeam.yArgumentName: NSNumber(value: mouse.y),
    ]
    web.callAsyncJavaScript(
      PagePresentationSeam.hitJS, arguments: arguments, in: nil, in: Self.previewWorld
    ) { [weak self, weak web] result in
      // A record goes with its web view, so a late answer for one that went is dropped.
      guard let self, let web, self.previewWebViews[win] === web else { return }
      var hit = "null"
      if case .success(let value) = result, let answer = value as? String {
        hit = answer
      }
      self.handle.page_mouse(
        win, hit,
        FfiPageMouse(
          button: MouseButton.left.rawValue, action: mouse.action.rawValue, clicks: mouse.clicks,
          ctrl: mouse.ctrl, shift: mouse.shift, alt: mouse.alt))
      if let next = self.pageHits[win]?.answered() {
        self.askPageHit(win: win, next)
      }
    }
  }
}

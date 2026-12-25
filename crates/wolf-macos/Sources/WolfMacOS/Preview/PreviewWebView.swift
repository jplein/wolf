// A preview pane's web view, which takes no key and hands its container a press that arms a drag.

import AppKit
import WebKit

/// A preview pane's `WKWebView`. A left press reaches the page unless it arms a pane drag in
/// `container`, which then takes the press, its motion and its release, so the page sees none
/// of them; a press the container finds to be a click comes back through
/// `replayClick(down:up:)`.
///
/// It never accepts first responder, so a click in it leaves `container` first responder, and a
/// key typed in its pane reaches Neovim as an editor pane's does.
final class PreviewWebView: WKWebView {
  /// The container hosting this view, held weakly: it holds this view as a subview.
  weak var container: PaneContainerView?
  /// Whether the container holds this view's press, so its motion and release go there too.
  private var handsOffPress = false

  /// `false`, so a click leaves the window's first responder where it was, as `<C-w>l` does. A
  /// first-responder `WKWebView` offers every key to its page first, which scrolls on space and
  /// the arrows, and claims every ⌘ and ⌃ chord before the menu sees it.
  /// See notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#keys-over-a-preview
  override var acceptsFirstResponder: Bool { false }

  override func mouseDown(with event: NSEvent) {
    if let container,
      container.holdPanePress(
        event, at: container.convert(event.locationInWindow, from: nil), from: self)
    {
      handsOffPress = true
      return
    }
    super.mouseDown(with: event)
  }

  override func mouseDragged(with event: NSEvent) {
    guard handsOffPress, let container else { return super.mouseDragged(with: event) }
    container.mouseDragged(with: event)
  }

  override func mouseUp(with event: NSEvent) {
    guard handsOffPress, let container else { return super.mouseUp(with: event) }
    handsOffPress = false
    container.mouseUp(with: event)
  }

  /// Delivers a press the container held, then its release, to the page, as the click they
  /// were.
  func replayClick(down: NSEvent, up: NSEvent) {
    super.mouseDown(with: down)
    super.mouseUp(with: up)
  }
}

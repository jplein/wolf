// A pane drag's ghost: a translucent copy of the dragged pane's title strip under the pointer.

import AppKit
import WolfKeyMap

/// A pane drag's ghost: the dragged pane's title strip as its container paints it, at
/// `PaneDragSeam.ghostOpacity`. It takes no click, and starts hidden.
final class PaneDragGhostView: NSView {
  /// The container whose pane the ghost copies, held weakly: it holds this view as a subview.
  private weak var container: PaneContainerView?
  /// The dragged pane.
  private var pane: PaneId?
  /// Where the strip's top-left corner lies in this view, left of or above its origin where the
  /// pane area clips the ghost.
  private var stripOrigin = CGPoint.zero

  override init(frame frameRect: NSRect) {
    super.init(frame: frameRect)
    wantsLayer = true
    isHidden = true
    alphaValue = CGFloat(PaneDragSeam.ghostOpacity)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("PaneDragGhostView is not constructed from a nib")
  }

  /// Top-left origin, as its container's, so the strip's text draws upright.
  override var isFlipped: Bool { true }

  override func hitTest(_ point: NSPoint) -> NSView? {
    nil
  }

  /// Shows `pane`'s strip, which `container` paints, with its top-left corner at `stripOrigin`
  /// in this view's coordinates.
  func show(pane: PaneId, of container: PaneContainerView, stripOrigin: CGPoint) {
    self.container = container
    self.pane = pane
    self.stripOrigin = stripOrigin
    needsDisplay = true
    isHidden = false
  }

  override func draw(_ dirtyRect: NSRect) {
    guard let ctx = NSGraphicsContext.current?.cgContext, let container, let pane else { return }
    container.paintStrip(of: pane, at: stripOrigin, ctx: ctx)
  }
}

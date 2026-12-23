// PaneContainerView's pane drag: the press it holds back, its target's fill, its ghost, the move.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// Arms a pane drag on left press `event` at `point`, through `web` when a preview's web view
  /// took it, and holds the press back; `false` when `PaneDragSeam` arms none.
  func holdPanePress(_ event: NSEvent, at point: CGPoint, from web: PreviewWebView? = nil)
    -> Bool
  {
    // A drag whose release never came, as from a web view closed under it, ends at this press.
    resetPaneDrag()
    let hit = paneRects().first { $0.1.contains(point) }
    let armed = paneDrag.press(
      pane: hit?.0,
      onTitleStrip: hit.map { statusbarRect(ofPane: $0.1).contains(point) } ?? false,
      command: event.modifierFlags.contains(.command),
      mayDrag: hit.map { handle.pane_may_drag($0.0) } ?? false,
      x: Double(point.x), y: Double(point.y))
    if armed {
      heldPanePress = (event, web, point)
    }
    return armed
  }

  /// Follows a held press or a drag to `point`, filling the drop target core gives there and
  /// moving the ghost; `false` when none is held, so the motion is not the drag's.
  func movePaneDrag(to point: CGPoint) -> Bool {
    guard paneDrag.isActive else { return false }
    guard let pane = paneDrag.move(x: Double(point.x), y: Double(point.y)) else { return true }
    paneDrag.retarget(dropTarget(of: pane, at: point))
    showDropTarget()
    showGhost(of: pane, at: point)
    return true
  }

  /// Ends a held press or a drag on release `event`: a click short of the threshold, a move
  /// onto the target, or nothing; `false` when none is held, so the release is not the drag's.
  func releasePaneDrag(_ event: NSEvent) -> Bool {
    let held = heldPanePress
    heldPanePress = nil
    switch paneDrag.release() {
    case .none:
      return false
    case .click:
      guard let held else { return true }
      if let web = held.web {
        web.replayClick(down: held.event, up: event)
      } else {
        pressPane(held.event)
        releasePane(event)
      }
    case .move(let pane, let target):
      hideDropTarget()
      hideGhost()
      handle.pane_move(pane, target.pane, target.edge.rawValue)
      applyLayout()
      onLayoutChanged?()
    case .cancel:
      hideDropTarget()
      hideGhost()
    }
    return true
  }

  /// Cancels a held press or a drag on Escape `event`, answering whether it did, so the key is
  /// taken.
  func cancelPaneDrag(on event: NSEvent) -> Bool {
    guard paneDrag.key(keyCode: event.keyCode) else { return false }
    heldPanePress = nil
    hideDropTarget()
    hideGhost()
    return true
  }

  /// Drops a held press or a drag with nothing sent, as a crash-restart and a new press do.
  func resetPaneDrag() {
    paneDrag = PaneDragSeam()
    heldPanePress = nil
    hideDropTarget()
    hideGhost()
  }

  /// Core's drop target of a drag of `pane` with the pointer at `point`, over the shown panes.
  private func dropTarget(of pane: PaneId, at point: CGPoint) -> PaneDragSeam.Target? {
    let ids = RustVec<UInt64>()
    let rects = RustVec<Double>()
    for (id, rect) in paneRects() {
      ids.push(value: id)
      for value in [rect.minX, rect.minY, rect.width, rect.height] {
        rects.push(value: Double(value))
      }
    }
    return PaneDragSeam.Target(
      ffi: handle.pane_drop_target(ids, rects, pane, Double(point.x), Double(point.y)))
  }

  /// Fills the drag's target directly below `overlayFloor`, above every terminal and preview
  /// view, or hides the fill when the drag is over none.
  private func showDropTarget() {
    guard let target = paneDrag.target else { return hideDropTarget() }
    addSubview(dropOverlay, positioned: .below, relativeTo: overlayFloor)
    dropOverlay.frame = CGRect(
      x: target.rect.x, y: target.rect.y, width: target.rect.w, height: target.rect.h)
    dropOverlay.isHidden = false
  }

  /// Hides the drop target's fill.
  private func hideDropTarget() {
    dropOverlay.isHidden = true
  }

  /// Shows the drag's ghost of `pane`'s title strip where `PaneDragSeam.ghost` places it for the
  /// pointer at `point`, directly below `overlayFloor` and so above the drop target's fill, or
  /// hides it where the seam places none.
  private func showGhost(of pane: PaneId, at point: CGPoint) {
    guard let press = heldPanePress?.point, let windowRect,
      let paneRect = paneRects().first(where: { $0.0 == pane })?.1,
      let ghost = PaneDragSeam.ghost(
        press: (x: Double(press.x), y: Double(press.y)),
        strip: rect(from: statusbarRect(ofPane: paneRect)),
        pointer: (x: Double(point.x), y: Double(point.y)),
        paneArea: Rect(x: 0, y: 0, w: Double(bounds.width), h: Double(paneAreaHeight)),
        window: windowRect)
    else { return hideGhost() }
    addSubview(dragGhost, positioned: .below, relativeTo: overlayFloor)
    dragGhost.frame = CGRect(
      x: ghost.visible.x, y: ghost.visible.y, width: ghost.visible.w, height: ghost.visible.h)
    dragGhost.show(
      pane: pane, of: self,
      stripOrigin: CGPoint(x: ghost.rect.x - ghost.visible.x, y: ghost.rect.y - ghost.visible.y))
  }

  /// Hides the drag's ghost.
  private func hideGhost() {
    dragGhost.isHidden = true
  }

  /// The window's frame, its titlebar included, in this view's coordinates; `nil` outside one.
  private var windowRect: Rect? {
    window.map { rect(from: convert(NSRect(origin: .zero, size: $0.frame.size), from: nil)) }
  }
}

/// The fill over a pane drag's drop target: `NSColor.systemBlue` at
/// `PaneDragSeam.overlayOpacity`. It takes no click, and starts hidden.
final class PaneDropOverlayView: NSView {
  override init(frame frameRect: NSRect) {
    super.init(frame: frameRect)
    wantsLayer = true
    isHidden = true
    applyFill()
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("PaneDropOverlayView is not constructed from a nib")
  }

  override func hitTest(_ point: NSPoint) -> NSView? {
    nil
  }

  /// Re-resolves the dynamic `systemBlue` when the appearance changes, since a layer's colour
  /// does not follow it.
  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    applyFill()
  }

  /// Sets the layer's fill, resolved against this view's own effective appearance.
  private func applyFill() {
    effectiveAppearance.performAsCurrentDrawingAppearance {
      layer?.backgroundColor =
        NSColor.systemBlue.withAlphaComponent(CGFloat(PaneDragSeam.overlayOpacity)).cgColor
    }
  }
}

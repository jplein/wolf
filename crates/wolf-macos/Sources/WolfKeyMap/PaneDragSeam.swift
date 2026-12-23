// A pane drag's decisions: which press arms one, when its motion starts it, its release and ghost.

import Foundation

/// An edge of a pane, which a drag drops another pane beside, mirroring `wolf-ffi`'s
/// `mod pane_edge`.
public enum PaneEdge: UInt8, BridgeDiscriminant {
  /// The left edge.
  case left = 0
  /// The right edge.
  case right = 1
  /// The top edge.
  case top = 2
  /// The bottom edge.
  case bottom = 3

  public static let bridgeTable = "pane_edge"

  /// Decodes a `pane_edge` discriminant; an unknown value is reported and is `nil`, so the
  /// drag has no target there and a drop moves nothing.
  public init?(ffi: UInt8) {
    guard let edge = Self.decoding(ffi) else { return nil }
    self = edge
  }
}

/// A pane drag, by `specs/pane-model.md#moving-a-pane`: a left press on a pane's title strip,
/// or anywhere in it with Command, that core's `may_drag_pane` allows, moved past `threshold`
/// along either axis. Core's `drop_target` gives the target under the pointer.
///
/// The view holds an armed press back, so no mouse event of a drag reaches Neovim or a
/// terminal, and delivers it, then its release, when the button comes up short of the
/// threshold, so a click does what it does with no drag.
public struct PaneDragSeam: Equatable {
  /// How far the pointer moves from the press along either axis, in points, before a held press
  /// becomes a drag. AppKit has no system drag threshold.
  public static let threshold: Double = 4

  /// The opacity of the `NSColor.systemBlue` fill over a drop target, at which the pane's text
  /// stays faintly visible through it.
  public static let overlayOpacity: Double = 0.6

  /// The opacity of a drag's ghost, the copy of the dragged pane's title strip under the pointer,
  /// at which the panes under it show through at half strength.
  public static let ghostOpacity: Double = 0.5

  /// Where a drag's ghost of the dragged pane's title strip lies, as `ghost` places it.
  public struct Ghost: Equatable {
    /// The whole copy, the strip's size, where the pointer puts it.
    public let rect: Rect
    /// The part of `rect` inside the pane area, which the view shows.
    public let visible: Rect

    /// Creates a ghost from its components.
    public init(rect: Rect, visible: Rect) {
      self.rect = rect
      self.visible = visible
    }
  }

  /// Where a drag drops its pane, as core's `drop_target` gives it.
  public struct Target: Equatable {
    /// The pane the drop splits.
    public let pane: PaneId
    /// The edge of `pane` the dragged pane goes to.
    public let edge: PaneEdge
    /// The half of `pane`'s rectangle on `edge`, which the dropped pane takes and the view fills.
    public let rect: Rect

    /// Creates a target from its components.
    public init(pane: PaneId, edge: PaneEdge, rect: Rect) {
      self.pane = pane
      self.edge = edge
      self.rect = rect
    }

    /// Decodes `WolfCoreHandle.pane_drop_target`'s answer: `nil` when it found no target, or
    /// for an edge no case of `PaneEdge` holds.
    public init?(ffi target: FfiDropTarget) {
      guard target.found, let edge = PaneEdge(ffi: target.edge) else { return nil }
      self.init(
        pane: target.pane, edge: edge,
        rect: Rect(x: target.x, y: target.y, w: target.w, h: target.h))
    }
  }

  /// Where a drag stands.
  public enum Phase: Equatable {
    /// No press is held and no pane is dragged.
    case idle
    /// A press on `pane` at `(x, y)` is held back, short of the threshold.
    case held(pane: PaneId, x: Double, y: Double)
    /// `pane` is dragged, over `target`, `nil` for none.
    case dragging(pane: PaneId, target: Target?)
  }

  /// What a release does.
  public enum Release: Equatable {
    /// The release is no drag's, and the view handles it as it would with no drag.
    case none
    /// A held press came up short of the threshold: the view delivers it, then the release.
    case click
    /// The drag ends over `target`, and the view sends core Move of `pane` there.
    case move(pane: PaneId, target: Target)
    /// The drag ends over no target, and nothing changes.
    case cancel
  }

  /// Where the drag stands.
  public private(set) var phase: Phase = .idle

  /// No drag.
  public init() {}

  /// Whether a press is held or a pane dragged, while the view sends Neovim and the terminals
  /// no mouse event.
  public var isActive: Bool { phase != .idle }

  /// The target a drag is over, which the view fills; `nil` for none.
  public var target: Target? {
    guard case .dragging(_, let target) = phase else { return nil }
    return target
  }

  /// A left press at `(x, y)` on `pane`, `nil` for none, `onTitleStrip` or with `command` held,
  /// where core's `may_drag_pane` answered `mayDrag`. Answers whether it arms a drag, which holds
  /// the press back.
  public mutating func press(
    pane: PaneId?, onTitleStrip: Bool, command: Bool, mayDrag: Bool, x: Double, y: Double
  ) -> Bool {
    guard let pane, onTitleStrip || command, mayDrag else { return false }
    phase = .held(pane: pane, x: x, y: y)
    return true
  }

  /// The pointer at `(x, y)` with the button down. A held press past `threshold` from where it
  /// was pressed, along either axis, starts the drag. Answers the pane dragged, `nil` while the
  /// press is short of the threshold or none is held.
  public mutating func move(x: Double, y: Double) -> PaneId? {
    switch phase {
    case .idle:
      return nil
    case .held(let pane, let fromX, let fromY):
      guard abs(x - fromX) > Self.threshold || abs(y - fromY) > Self.threshold else {
        return nil
      }
      phase = .dragging(pane: pane, target: nil)
      return pane
    case .dragging(let pane, _):
      return pane
    }
  }

  /// Records `target`, core's drop target under the pointer, `nil` for none, while a pane is
  /// dragged.
  public mutating func retarget(_ target: Target?) {
    guard case .dragging(let pane, _) = phase else { return }
    phase = .dragging(pane: pane, target: target)
  }

  /// The button came up: ends the drag, answering what the release does.
  public mutating func release() -> Release {
    defer { phase = .idle }
    switch phase {
    case .idle:
      return .none
    case .held:
      return .click
    case .dragging(let pane, let target):
      guard let target else { return .cancel }
      return .move(pane: pane, target: target)
    }
  }

  /// A key down of `keyCode`. Escape cancels a held press or a drag, answering `true`, so the
  /// view takes the key and the release that follows is no drag's.
  public mutating func key(keyCode: UInt16) -> Bool {
    guard keyCode == VK.escape, phase != .idle else { return false }
    phase = .idle
    return true
  }

  /// The ghost of a drag pressed at `press` on the pane whose title strip is `strip`, with the
  /// pointer at `pointer`, clipped to `paneArea`: `nil` while the pointer is outside `window`, or
  /// the ghost wholly outside the pane area. All of them share the view's flipped coordinates.
  ///
  /// A press on the strip keeps the point it grabbed under the pointer. A press elsewhere in the
  /// pane, which only Command arms, keeps its offset from the strip's left edge, and so the
  /// pointer's fraction of the pane's width, which the strip spans, and puts the pointer at the
  /// strip's vertical middle.
  public static func ghost(
    press: (x: Double, y: Double), strip: Rect, pointer: (x: Double, y: Double), paneArea: Rect,
    window: Rect
  ) -> Ghost? {
    guard holds(window, pointer) else { return nil }
    let grabY = holds(strip, press) ? press.y - strip.y : strip.h / 2
    let rect = Rect(
      x: pointer.x - (press.x - strip.x), y: pointer.y - grabY, w: strip.w, h: strip.h)
    let left = max(rect.x, paneArea.x)
    let top = max(rect.y, paneArea.y)
    let right = min(rect.x + rect.w, paneArea.x + paneArea.w)
    let bottom = min(rect.y + rect.h, paneArea.y + paneArea.h)
    guard left < right, top < bottom else { return nil }
    return Ghost(rect: rect, visible: Rect(x: left, y: top, w: right - left, h: bottom - top))
  }

  /// Whether `rect` holds `point`, its left and top edges included and its right and bottom ones
  /// not, as `CGRect.contains(_:)` decides the view's press on a title strip.
  private static func holds(_ rect: Rect, _ point: (x: Double, y: Double)) -> Bool {
    point.x >= rect.x && point.x < rect.x + rect.w && point.y >= rect.y
      && point.y < rect.y + rect.h
  }
}

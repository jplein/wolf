// The pane a click made active before Neovim's current window moved there.

import Foundation

/// A click's focus request, held until Neovim reports a window other than the one it was on
/// at the click. Ports `crates/wolf-gnome/src/pending_focus.rs`, keeping its rule.
///
/// `PaneContainerView` makes a clicked pane active at once, so keys typed before Neovim
/// applies the queued `focus_win` reach it, a terminal's session among them. A render wake
/// that reads Neovim's window from before the click would take the active pane back, so the
/// view asks `holds(activeWin:isBound:)` before it follows `active_win`.
public struct PendingFocus: Equatable {
  /// The pane the pending request made active, or `nil` when nothing is pending.
  public private(set) var pane: PaneId?
  /// Neovim's current window when the request was made, `0` when it was not known.
  private var from: Int64 = 0

  public init() {}

  /// Records a request to make `pane`, whose window is `win`, active while Neovim's current
  /// window is `current`, replacing any earlier request. With Neovim already on `win` nothing
  /// is pending, since no wake can read an older window.
  public mutating func request(pane: PaneId, win: Int64, current: Int64) {
    self.pane = current == win ? nil : pane
    from = current
  }

  /// Whether a wake that reads `activeWin` as Neovim's current window keeps the requested pane
  /// active rather than follow Neovim: while Neovim still reports the window it was on at the
  /// request and `isBound` holds for the pane. Any other window is a move Neovim reported
  /// since, so the request is dropped and the wake follows Neovim.
  public mutating func holds(activeWin: Int64, isBound: (PaneId) -> Bool) -> Bool {
    guard let pane else { return false }
    if activeWin == from, isBound(pane) { return true }
    self.pane = nil
    return false
  }
}

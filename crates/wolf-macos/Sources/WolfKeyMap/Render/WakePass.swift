// Pure, AppKit-free choice of what one core wake of a tab runs, and of the sessions it shows.

import Foundation

/// What one core wake of a tab runs, by the render contract's rule
/// (`specs/terminal-panes.md#the-render-contract`). A namespace for its two rules as well.
public enum WakePass: Equatable {
  /// The editor pass and every repaint after it.
  case full
  /// Only the terminal panes whose frame or status moved.
  case terminals
  /// Nothing: a background tab's wake that changed nothing the tab shows.
  case skip

  /// What a wake runs, from the snapshot's `generation`, the one the tab's last full pass read
  /// (`nil` before the first), whether the wake's sync changed the pane layout, and whether the
  /// tab's window is a tab its group does not show.
  public static func decide(
    generation: UInt64, painted: UInt64?, layoutChanged: Bool, backgroundTab: Bool
  ) -> WakePass {
    if painted != generation || layoutChanged { return .full }
    return backgroundTab ? .skip : .terminals
  }

  /// The sessions to mark shown: those `sessions` maps the `onScreen` panes to, and none in a
  /// background tab.
  public static func shownSessions(
    sessions: [PaneId: UInt64], onScreen: [PaneId], backgroundTab: Bool
  ) -> Set<UInt64> {
    if backgroundTab { return [] }
    return Set(onScreen.compactMap { sessions[$0] })
  }
}

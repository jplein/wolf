// A tab's close decisions, apart from its window controller so a test can drive them offscreen.

import AppKit
import WolfKeyMap

/// How one tab's window closes: Close Tab's check through `CloseTabSeam`, and a drained
/// `close_tab`'s confirmation. `WolfWindowController`'s `windowShouldClose(_:)`,
/// `closeTabChecked()` and command drain decide here.
final class TabCloseGate {
  /// Confirmed while a drained `close_tab`, Neovim's own verdict, closes the window, so
  /// `shouldClose` does not ask again. It lasts only for that close: AppKit declines
  /// `performClose(_:)` unasked while the close button is disabled, and the next close must ask.
  private let confirmation = CloseTabSeam.Confirmation()

  /// Set when the tab closes without its Neovim's check, so the controller's teardown kills its
  /// Neovim and its swap files survive; cleared by a drained `close_tab`.
  var closeUnchecked = false

  /// Runs `dispatch`, a drained `close_tab`'s Close Tab, confirmed, and clears `closeUnchecked`.
  func closeDrained(_ dispatch: () -> Void) {
    closeUnchecked = false
    confirmation.confirming(dispatch)
  }

  /// Whether `sender`, the tab's window, closes. A drained `close_tab` or a confirmed termination
  /// closes at once. A window of a tab group with several windows answers no and files the
  /// request with `coordinator`'s `CloseScopeSeam`, which tells the red button, sent to every
  /// window of the group, from one tab's close. A one-tab window takes Close Tab's check, which
  /// a tab that `detaches` from its session passes unasked.
  func shouldClose(
    _ sender: NSWindow, coordinator: AppDelegate?, liveness: () -> NvimLiveness,
    detaches: Bool = false, ask: () -> CloseTabAnswer
  ) -> Bool {
    if confirmation.isConfirmed || coordinator?.isTerminating == true {
      return true
    }
    let group = sender.tabGroup?.windows ?? [sender]
    if group.count > 1, let coordinator {
      coordinator.requestCloseScope(sender, group: group)
      return false
    }
    return check(coordinator: coordinator, liveness: liveness, detaches: detaches, ask: ask)
  }

  /// `CloseScopeSeam`'s `.tab` decision, one tab's own close in a group of several: Close Tab's
  /// check, and `window` closes, confirmed, when it lets the close through.
  func closeChecked(
    _ window: NSWindow, coordinator: AppDelegate?, liveness: () -> NvimLiveness,
    detaches: Bool = false, ask: () -> CloseTabAnswer
  ) {
    guard check(coordinator: coordinator, liveness: liveness, detaches: detaches, ask: ask)
    else { return }
    confirmation.confirming { window.close() }
  }

  /// What a `close-tab` command's Close Tab did.
  enum CommandClose {
    /// The window closed.
    case closed
    /// The tab's Neovim closes it, through a drained `close_tab`.
    case closing
    /// The tab stays open: its Neovim refused, or waits on the user.
    case kept
  }

  /// A `close-tab` command's Close Tab: `closeChecked`'s check and close, reporting which it did.
  func closeForCommand(
    _ window: NSWindow, coordinator: AppDelegate?, liveness: () -> NvimLiveness,
    detaches: Bool = false, ask: () -> CloseTabAnswer
  ) -> CommandClose {
    var answer: CloseTabAnswer?
    let closes = check(coordinator: coordinator, liveness: liveness, detaches: detaches) {
      let asked = ask()
      answer = asked
      return asked
    }
    guard closes else { return answer == .closing ? .closing : .kept }
    confirmation.confirming { window.close() }
    return .closed
  }

  /// Close Tab's check through `CloseTabSeam`: it stays open while the tab's Neovim refuses or
  /// waits on the user, and a close its Neovim did not check sets `closeUnchecked`. A tab that
  /// `detaches` closes unasked.
  private func check(
    coordinator: AppDelegate?, liveness: () -> NvimLiveness, detaches: Bool,
    ask: () -> CloseTabAnswer
  ) -> Bool {
    let decision = CloseTabSeam.decision(
      confirmed: confirmation.isConfirmed || coordinator?.isTerminating == true,
      liveness: liveness(), detaches: detaches, ask: ask)
    switch decision {
    case .close:
      return true
    case .closeUnchecked:
      closeUnchecked = true
      return true
    case .keep:
      return false
    }
  }
}

// Pure, AppKit-free decision of whether a tab's window may close now or must ask its Neovim.

import Foundation

/// What the tab's Neovim answers Close Tab's check, as `WolfCoreHandle.request_close_tab()`
/// reports it: the mirror of wolf-ffi's `mod close_tab_answer` (which mirrors
/// `wolf_core::CloseTabAnswer`).
public enum CloseTabAnswer: UInt8, BridgeDiscriminant {
  /// The ask failed or timed out, or the core is gone: the tab closes unchecked.
  case noAnswer = 0
  /// The tab has unsaved changes, and Neovim showed E37 or E162.
  case refused = 1
  /// Nothing is unsaved, and Neovim notified `close_tab`, whose drain closes the tab.
  case closing = 2
  /// Neovim waits on the user, on a half-typed command or at a prompt, so nothing was asked: the
  /// raised tab stays.
  case waiting = 3

  public static let bridgeTable = "close_tab_answer"

  /// Decodes `request_close_tab()`; an unknown value is reported and is `.refused`, which
  /// keeps the tab.
  public init(ffi: UInt8) {
    self = Self.decoding(ffi) ?? .refused
  }
}

/// Whether `windowShouldClose(_:)` lets a tab's window close. A namespace (`enum` with only
/// static members), mirroring the other seams.
public enum CloseTabSeam {
  /// What `windowShouldClose(_:)` does with the tab's window.
  public enum Decision: Equatable {
    /// Close the window; its Neovim quits with `qa!`, since its check passed or was forced.
    case close
    /// Close the window without its Neovim's check; the tab's teardown kills its Neovim, so its
    /// swap files survive.
    case closeUnchecked
    /// Leave the window open.
    case keep
  }

  /// Whether the window closes now, and whether its Neovim checked the close.
  ///
  /// A `confirmed` close, a drained `close_tab` or termination the user has confirmed, closes
  /// without asking. A tab that `detaches` from its session closes unasked too, since its close
  /// loses nothing and its teardown detaches. A Neovim that is not `.alive` closes unchecked, so
  /// a wedged tab stays closable. Otherwise `ask` runs once: `.refused` keeps the window,
  /// `.closing` keeps it too, since the drained `close_tab` closes it confirmed, `.waiting`
  /// keeps it, and `.noAnswer` closes it unchecked.
  public static func decision(
    confirmed: Bool, liveness: NvimLiveness, detaches: Bool = false,
    ask: () -> CloseTabAnswer
  ) -> Decision {
    if confirmed {
      return .close
    }
    if detaches { return .close }
    switch liveness {
    case .alive:
      break
    case .notResponding, .dead:
      return .closeUnchecked
    }
    switch ask() {
    case .refused, .closing:
      return .keep
    case .noAnswer:
      return .closeUnchecked
    case .waiting:
      return .keep
    }
  }

  /// A drained `close_tab`'s confirmation, which lasts for the one close it confirms.
  public final class Confirmation {
    /// Whether a confirmed close is running; `decision(confirmed:liveness:detaches:ask:)` takes
    /// it.
    public private(set) var isConfirmed = false

    public init() {}

    /// Runs `close` confirmed, then clears the confirmation whether or not the window closed,
    /// so a close AppKit declined leaves the tab's next close asking.
    public func confirming(_ close: () -> Void) {
      isConfirmed = true
      close()
      isConfirmed = false
    }
  }
}

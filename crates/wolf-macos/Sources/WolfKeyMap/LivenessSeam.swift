// Pure, AppKit-free crash/stall recovery decisions, ported from wolf-gnome's liveness_ui.

import Foundation

/// The captive Neovim's health as `WolfCoreHandle.liveness()` reports it: the mirror of
/// wolf-ffi's `mod liveness` (which mirrors `wolf_core::Liveness`).
public enum NvimLiveness: UInt8, BridgeDiscriminant {
  /// The captive Neovim answers its RPCs.
  case alive = 0
  /// A synchronous RPC or an input batch outlasted its budget: Neovim is wedged
  /// but may recover.
  case notResponding = 1
  /// The captive Neovim process died.
  case dead = 2

  public static let bridgeTable = "liveness"

  /// Decodes `liveness()`; an unknown value is reported and is `.alive`, so the tab's Neovim
  /// is still asked before a close and is not restarted.
  public init(ffi: UInt8) {
    self = Self.decoding(ffi) ?? .alive
  }
}

/// Maps a liveness reading and core's answer on an automatic restart to what the
/// front-end does with a wake. A namespace (`enum` with only static members).
public enum LivenessSeam {
  /// What the full-bleed crash/stall overlay shows.
  public enum Overlay: Equatable {
    /// No overlay: the editor is usable and paints normally.
    case hidden
    /// The captive Neovim died. `retrying` is core's answer, `may_auto_restart`:
    /// an automatic restart is permitted, not that one is running. Scheduling one
    /// counts nothing; core counts the restart when it runs.
    case crashed(retrying: Bool)
    /// The captive Neovim is wedged.
    case stalled
  }

  /// Everything one liveness reading decides.
  public struct Decision: Equatable {
    /// What the overlay shows.
    public let overlay: Overlay
    /// Whether to schedule an automatic restart.
    public let autoRestart: Bool
    /// Whether the tab runs its render wake. The opaque overlay hides
    /// a frozen frame, so repainting it is waste.
    public let render: Bool
    /// Whether to drain the core's queued user commands: true in every state.
    /// See `notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#commands-drain-in-every-liveness-state`.
    public let drain: Bool
    /// Whether the wake schedules a state commit. Only an alive core's maps are
    /// current; a stalled or dead core's would write stale or empty tabs.
    public let persist: Bool

    /// Builds a decision from its five fields.
    public init(overlay: Overlay, autoRestart: Bool, render: Bool, drain: Bool, persist: Bool) {
      self.overlay = overlay
      self.autoRestart = autoRestart
      self.render = render
      self.drain = drain
      self.persist = persist
    }
  }

  /// Decides what a wake does, given `liveness` and `mayAutoRestart`, core's
  /// answer to whether it restarts a dead Neovim by itself.
  ///
  /// | liveness | mayAutoRestart | overlay | autoRestart | render | drain | persist |
  /// | --- | --- | --- | --- | --- | --- | --- |
  /// | `alive` | any | `hidden` | false | true | true | true |
  /// | `notResponding` | any | `stalled` | false | false | true | false |
  /// | `dead` | `true` | `crashed(retrying: true)` | true | false | true | false |
  /// | `dead` | `false` | `crashed(retrying: false)` | false | false | true | false |
  ///
  /// The `switch` has no `default`, so a new `NvimLiveness` case fails to compile
  /// until it is classified. `notResponding` never auto-restarts: a restart
  /// force-kills Neovim, and anything not yet in a swap file is lost, so that is
  /// the user's call alone. `alive` and `notResponding` ignore core's answer, so a
  /// refusal never stops a live editor painting.
  public static func decision(liveness: NvimLiveness, mayAutoRestart: Bool) -> Decision {
    switch liveness {
    case .alive:
      return Decision(
        overlay: .hidden, autoRestart: false, render: true, drain: true, persist: true)
    case .notResponding:
      return Decision(
        overlay: .stalled, autoRestart: false, render: false, drain: true, persist: false)
    case .dead:
      return Decision(
        overlay: .crashed(retrying: mayAutoRestart), autoRestart: mayAutoRestart,
        render: false, drain: true, persist: false)
    }
  }
}

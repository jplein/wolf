// Pure, AppKit-free decode of the FFI appearance-mode discriminant.

import Foundation

/// The user's configured appearance mode, decoded from the FFI discriminant: the mirror of
/// `wolf-ffi`'s `mod appearance` (which mirrors `wolf_core::config::Appearance`).
public enum AppearanceMode: UInt8, BridgeDiscriminant {
  /// Follow the macOS system appearance, switching live when the OS changes.
  case auto = 0
  /// Force dark mode regardless of the OS setting.
  case dark = 1
  /// Force light mode regardless of the OS setting.
  case light = 2

  public static let bridgeTable = "appearance"

  /// Decodes `FfiConfig.appearance()`; an unknown value is reported and is `.auto`.
  public init(ffi: UInt8) {
    self = Self.decoding(ffi) ?? .auto
  }

  /// The appearance this mode forces on the whole app (`true` == dark), which
  /// every window and its title inherit; `nil` for `auto`, which follows the OS.
  ///
  /// The window title is drawn by AppKit in the title colours of this resolved
  /// appearance, not the OS's: an OS in light mode under `appearance: dark` must
  /// not draw the light-mode title, which is nearly invisible on Wolf's dark
  /// titlebar. The colorscheme never chooses it.
  public var forcedDark: Bool? {
    switch self {
    case .auto: return nil
    case .dark: return true
    case .light: return false
    }
  }

  /// The resolved appearance (`true` == dark) given the OS's: the forced one, or
  /// `systemDark` under `auto`. Defined as `forcedDark ?? systemDark`, so the
  /// appearance pushed to Neovim and the one every title draws in cannot diverge.
  public func resolvesDark(systemDark: Bool) -> Bool {
    forcedDark ?? systemDark
  }
}

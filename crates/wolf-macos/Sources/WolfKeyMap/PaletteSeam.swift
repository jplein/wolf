// Pure, AppKit-free decision seams for the command palette.
// `isPaletteTrigger` is dormant: the ⌘P menu key-equivalent preempts `keyDown`.

import Foundation

/// The pure decision functions backing the macOS command palette. A namespace
/// (`enum` with only static members) mirroring `PickerSeam`.
public enum PaletteSeam {
  /// The FFI palette-row-kind discriminant: the mirror of `wolf-ffi`'s
  /// `mod palette_row_kind`.
  public enum PaletteRowKind: UInt8, BridgeDiscriminant {
    /// A static registry command row (dispatched via the command channel).
    case staticCommand = 0
    /// A "Switch to Window" row (raises the window at its window index).
    case switchWindow = 1
    /// An "Open Recent Folder" row (opens its folder as `recentOpen(machine:path:)` gives).
    case openRecent = 2

    public static let bridgeTable = "palette_row_kind"

    /// Decodes `FfiCommandRow.row_kind()`; an unknown value is reported and is `nil`, so
    /// the row is skipped.
    public init?(ffi: UInt8) {
      guard let kind = Self.decoding(ffi) else { return nil }
      self = kind
    }
  }

  /// What choosing a recent folder runs, from the palette or File > Open Recent.
  public enum RecentOpen: Equatable {
    /// Open Folder on `path`, a folder of this machine.
    case folder(path: String)
    /// Open Remote Folder on `path` on `machine`, by the name given to `ssh`.
    case remoteFolder(machine: String, path: String)
  }

  /// The open that choosing the recent folder at `path` on `machine` runs: Open Folder for this
  /// machine's, `machine` `""`, else Open Remote Folder on that machine
  /// (`specs/application-state.md#6-opening-a-folder`). wolf-gnome's
  /// `palette::palette_action_for` keeps the same rule for its Open Recent rows.
  public static func recentOpen(machine: String, path: String) -> RecentOpen {
    machine.isEmpty ? .folder(path: path) : .remoteFolder(machine: machine, path: path)
  }

  /// Returns `true` iff the keypress is the palette trigger chord **Command+P**.
  ///
  /// The rule is `command && firstScalar.lowercased == "p"`, matching the letter
  /// case-insensitively — the palette sibling of `PickerSeam.isPickerTrigger`'s
  /// Command+O ("o" → "p"). `charactersIgnoringModifiers` is layout independent
  /// and, unlike when Ctrl is held, is NOT mangled into a control scalar when
  /// Command is held — so it still carries the plain `"p"`/`"P"`. Shift and other
  /// modifiers (ctrl/alt) are not part of the signature and so are neither
  /// required nor disqualifying. An empty string (no first scalar) is `false`.
  ///
  /// DORMANT: see the file header — ⌘P is a menu key-equivalent, so this is not
  /// called from `keyDown`.
  public static func isPaletteTrigger(
    charactersIgnoringModifiers: String,
    command: Bool
  ) -> Bool {
    guard command else { return false }
    guard let first = charactersIgnoringModifiers.unicodeScalars.first else {
      return false
    }
    return String(first).lowercased() == "p"
  }
}

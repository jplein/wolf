// Pure, AppKit-free key translation from `NSEvent` fields to `FfiKeyEvent`.
// The Shift contract: specs/architecture.md#input-events-front-end--core

import Foundation

/// `FfiKeyEvent.kind` discriminants, mirroring `wolf-ffi`'s `mod kind`, which
/// `key_event_from_ffi` decodes in the variant order of `wolf_core::input::Key`.
enum KeyKind: UInt8, BridgeDiscriminant {
  case char = 0
  case enter = 1
  case esc = 2
  case tab = 3
  case backspace = 4
  case delete = 5
  case left = 6
  case right = 7
  case up = 8
  case down = 9
  case home = 10
  case end = 11
  case pageUp = 12
  case pageDown = 13
  case function = 14
  case insert = 15

  static let bridgeTable = "kind"
}

/// Carbon `kVK_*` virtual key codes used for named-key recognition, and for `PaneDragSeam`'s
/// Escape. On macOS the BACKSPACE key is `kVK_Delete` (0x33) and FORWARD-DELETE is
/// `kVK_ForwardDelete` (0x75) — do not transpose them.
enum VK {
  static let returnKey: UInt16 = 0x24
  static let tab: UInt16 = 0x30
  static let backspace: UInt16 = 0x33  // kVK_Delete (the Backspace key)
  static let escape: UInt16 = 0x35
  static let forwardDelete: UInt16 = 0x75
  static let home: UInt16 = 0x73
  static let end: UInt16 = 0x77
  static let pageUp: UInt16 = 0x74
  static let pageDown: UInt16 = 0x79
  static let leftArrow: UInt16 = 0x7B
  static let rightArrow: UInt16 = 0x7C
  static let downArrow: UInt16 = 0x7D
  static let upArrow: UInt16 = 0x7E
  static let keypadEnter: UInt16 = 0x4C  // kVK_ANSI_KeypadEnter
  static let help: UInt16 = 0x72  // kVK_Help: a PC keyboard's Insert key
}

/// The DEL control scalar (`0x7F`), the upper bound of the C0 control range.
private let delScalar: UInt32 = 0x7F
/// One past the last C0 control scalar (`0x20` = space, the first printable).
private let firstPrintableScalar: UInt32 = 0x20

/// Pure key translation: AppKit `NSEvent` fields → a generated `FfiKeyEvent?`.
public enum WolfKeyMap {
  /// Translates the data an `NSView.keyDown(_:)` pulls off an `NSEvent` into an
  /// `FfiKeyEvent`, or `nil` when the press produces no input (a bare modifier
  /// key, or an unmodified control character that is not a recognized named
  /// key). See the file header for the Shift contract.
  public static func translate(
    keyCode: UInt16,
    characters: String,
    charactersIgnoringModifiers: String,
    ctrl: Bool,
    shift: Bool,
    alt: Bool,
    meta: Bool
  ) -> FfiKeyEvent? {
    // 1. Named keys first (keyCode is authoritative); shift is preserved.
    if let named = namedKey(keyCode: keyCode) {
      return FfiKeyEvent(
        kind: named.kind,
        ch: 0,
        fnum: named.fnum,
        ctrl: ctrl,
        shift: shift,
        alt: alt,
        meta: meta
      )
    }

    // 2. Printable fallback: with ctrl/alt/meta held the lowercased unmodified glyph wins;
    // otherwise the shifted glyph in `characters` carries the case and `shift` is dropped.
    let hasComboModifier = ctrl || alt || meta
    let source = hasComboModifier ? charactersIgnoringModifiers.lowercased() : characters

    guard let scalar = source.unicodeScalars.first else {
      return nil  // bare modifier key: no character produced.
    }
    if scalar.value < firstPrintableScalar || scalar.value == delScalar {
      return nil  // an unmodified/unhandled control character: not input.
    }

    return FfiKeyEvent(
      kind: KeyKind.char.rawValue,
      ch: scalar.value,
      fnum: 0,
      ctrl: ctrl,
      shift: false,  // never set shift on a Char (the glyph carries case).
      alt: alt,
      meta: meta
    )
  }

  /// Whether `keyCode` is a recognized NAMED key, one of the keys `namedKey` maps —
  /// the keys `translate` owns from the `keyCode` alone. A public wrapper over the private
  /// `namedKey` lookup so the `KeyComposition` routing gate can exclude them.
  public static func isNamedKey(keyCode: UInt16) -> Bool {
    namedKey(keyCode: keyCode) != nil
  }

  /// A recognized named key: its `FfiKeyEvent.kind` and (for F-keys) its number.
  private struct Named {
    let kind: UInt8
    let fnum: UInt8
  }

  /// Maps a virtual `keyCode` to a named key, or `nil` if it is not one (it may
  /// still be a printable character).
  private static func namedKey(keyCode: UInt16) -> Named? {
    switch keyCode {
    case VK.returnKey, VK.keypadEnter: return Named(kind: KeyKind.enter.rawValue, fnum: 0)
    case VK.escape: return Named(kind: KeyKind.esc.rawValue, fnum: 0)
    case VK.tab: return Named(kind: KeyKind.tab.rawValue, fnum: 0)
    case VK.backspace: return Named(kind: KeyKind.backspace.rawValue, fnum: 0)
    case VK.forwardDelete: return Named(kind: KeyKind.delete.rawValue, fnum: 0)
    case VK.leftArrow: return Named(kind: KeyKind.left.rawValue, fnum: 0)
    case VK.rightArrow: return Named(kind: KeyKind.right.rawValue, fnum: 0)
    case VK.upArrow: return Named(kind: KeyKind.up.rawValue, fnum: 0)
    case VK.downArrow: return Named(kind: KeyKind.down.rawValue, fnum: 0)
    case VK.home: return Named(kind: KeyKind.home.rawValue, fnum: 0)
    case VK.end: return Named(kind: KeyKind.end.rawValue, fnum: 0)
    case VK.pageUp: return Named(kind: KeyKind.pageUp.rawValue, fnum: 0)
    case VK.pageDown: return Named(kind: KeyKind.pageDown.rawValue, fnum: 0)
    case VK.help: return Named(kind: KeyKind.insert.rawValue, fnum: 0)
    default:
      if let n = functionKeyNumber(keyCode: keyCode) {
        return Named(kind: KeyKind.function.rawValue, fnum: n)
      }
      return nil
    }
  }

  /// Maps a function key's virtual key code to its function-key number, or `nil`.
  /// The Carbon `kVK_F*` codes are not contiguous, so this is a direct table.
  private static func functionKeyNumber(keyCode: UInt16) -> UInt8? {
    switch keyCode {
    case 0x7A: return 1  // kVK_F1
    case 0x78: return 2  // kVK_F2
    case 0x63: return 3  // kVK_F3
    case 0x76: return 4  // kVK_F4
    case 0x60: return 5  // kVK_F5
    case 0x61: return 6  // kVK_F6
    case 0x62: return 7  // kVK_F7
    case 0x64: return 8  // kVK_F8
    case 0x65: return 9  // kVK_F9
    case 0x6D: return 10  // kVK_F10
    case 0x67: return 11  // kVK_F11
    case 0x6F: return 12  // kVK_F12
    case 0x69: return 13  // kVK_F13
    case 0x6B: return 14  // kVK_F14
    case 0x71: return 15  // kVK_F15
    case 0x6A: return 16  // kVK_F16
    case 0x40: return 17  // kVK_F17
    case 0x4F: return 18  // kVK_F18
    case 0x50: return 19  // kVK_F19
    case 0x5A: return 20  // kVK_F20
    default: return nil
    }
  }
}

// The fail-closed decode every mirror of a wolf-ffi discriminant module shares, and the mirrors
// with no seam of their own.

import Foundation

/// A Swift mirror of one discriminant module of `crates/wolf-ffi/src/discriminants.rs`: one case
/// per constant, named its lowerCamelCase, whose raw value is the constant's value.
/// `BridgeDiscriminantTests` checks every mirror against its module over the bridge.
public protocol BridgeDiscriminant: CaseIterable, RawRepresentable
where RawValue: FixedWidthInteger {
  /// The module's name, as `close_tab_answer`.
  static var bridgeTable: String { get }
}

extension BridgeDiscriminant {
  /// The case `raw` names, or `nil` once `UnknownDiscriminant` has reported it. Each decoder
  /// turns `nil` into its own safe answer.
  static func decoding(_ raw: RawValue) -> Self? {
    if let value = Self(rawValue: raw) {
      return value
    }
    UnknownDiscriminant.report(UInt64(raw), table: bridgeTable)
    return nil
  }
}

/// Where a decoder reports a value no case of its mirror holds: a logged error.
enum UnknownDiscriminant {
  /// Where a report goes: `NSLog`, once per distinct line, so a decoder run per cell cannot
  /// flood the log. A test swaps it to read every report.
  static var sink: (String) -> Void = once { NSLog("wolf: %@", $0) }

  /// Reports `value`, which no case of the mirror of `table` holds.
  static func report(_ value: UInt64, table: String) {
    sink("no case of the \(table) mirror holds \(value); decoded as its safe answer")
  }

  /// Passes `log` each distinct line the first time only.
  static func once(_ log: @escaping (String) -> Void) -> (String) -> Void {
    let lock = NSLock()
    var seen: Set<String> = []
    return { line in
      lock.lock()
      let first = seen.insert(line).inserted
      lock.unlock()
      if first {
        log(line)
      }
    }
  }
}

/// The shape of an editor grid's cursor, `FfiGridCursor.shape`, mirroring `mod cursor_shape`.
public enum CursorShape: UInt8, BridgeDiscriminant {
  case block = 0
  case horizontal = 1
  case vertical = 2

  public static let bridgeTable = "cursor_shape"

  /// Decodes `FfiGridCursor.shape`; an unknown value is reported and paints a block.
  public init(ffi: UInt8) {
    self = Self.decoding(ffi) ?? .block
  }
}

/// A layout intent's kind, `FfiLayoutIntent.kind()`, mirroring `mod intent_kind`.
public enum IntentKind: UInt8, BridgeDiscriminant {
  case split = 0
  case focusDir = 1
  case drawerOpen = 2

  public static let bridgeTable = "intent_kind"

  /// Decodes `FfiLayoutIntent.kind()`; an unknown value is reported and is `nil`, so the
  /// intent is skipped.
  public init?(ffi: UInt8) {
    guard let kind = Self.decoding(ffi) else { return nil }
    self = kind
  }
}

/// The button of `FfiMouseEvent`, `FfiPageMouse` and `terminal_mouse`, as in `mod mouse_button`.
public enum MouseButton: UInt8, BridgeDiscriminant {
  case left = 0
  case right = 1
  case middle = 2
  /// Motion with no button held, for `terminal_mouse` only.
  case none = 3

  public static let bridgeTable = "mouse_button"
}

/// The action of `FfiMouseEvent` and `FfiPageMouse`, mirroring `mod mouse_action`.
public enum MouseAction: UInt8, BridgeDiscriminant {
  case press = 0
  case release = 1
  case drag = 2

  public static let bridgeTable = "mouse_action"
}

/// The direction of `FfiScrollEvent` and of `terminal_scroll`, mirroring `mod scroll_dir`.
public enum ScrollDir: UInt8, BridgeDiscriminant {
  /// Decreases the viewport's topline.
  case up = 0
  /// Increases the viewport's topline.
  case down = 1
  case left = 2
  case right = 3

  public static let bridgeTable = "scroll_dir"
}

/// The kind of `terminal_mouse`, mirroring `mod terminal_mouse_kind`.
public enum TerminalMouseKind: UInt8, BridgeDiscriminant {
  case press = 0
  case release = 1
  case motion = 2

  public static let bridgeTable = "terminal_mouse_kind"
}

/// The modifier bits of `terminal_mouse` and `terminal_scroll`, mirroring `mod terminal_mods`.
public enum TerminalMods: UInt8, BridgeDiscriminant {
  case shift = 1
  case ctrl = 2
  case alt = 4

  public static let bridgeTable = "terminal_mods"
}

/// The `target` of `open_terminal`, `bind_terminal` and `queue_bind_terminal`, mirroring
/// `mod terminal_target`.
public enum TerminalTarget: UInt8, BridgeDiscriminant {
  case window = 0
  case splitHorizontal = 1
  case splitVertical = 2

  public static let bridgeTable = "terminal_target"
}

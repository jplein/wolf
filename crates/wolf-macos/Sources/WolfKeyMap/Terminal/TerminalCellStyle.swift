// Pure resolution of a terminal cell's packed style into what the pane paints.

import Foundation

/// The cursor shapes of a terminal frame, mirroring `mod terminal_cursor_style` in
/// `crates/wolf-ffi/src/discriminants.rs`.
public enum TerminalCursorShape: UInt8, BridgeDiscriminant {
  case block = 0
  case bar = 1
  case underline = 2
  case hollow = 3

  public static let bridgeTable = "terminal_cursor_style"

  /// Decodes `FfiTerminalFrame.cursor_style()`; an unknown value is reported and paints a
  /// block.
  public init(ffi: UInt8) {
    self = Self.decoding(ffi) ?? .block
  }
}

/// What one terminal cell paints: packed `0x00RRGGBB` colours after the defaults, inverse
/// and the selection are applied, and the glyph's face and decorations.
public struct TerminalCellPaint: Equatable {
  public let background: UInt32
  public let foreground: UInt32
  /// The foreground's opacity: ``TerminalCellStyle/faintAlpha`` for faint text, else 1.
  public let foregroundAlpha: Double
  /// `false` for invisible text and for a wide character's spacer cells.
  public let drawsGlyph: Bool
  public let style: GlyphStyle
}

/// Resolves the style a terminal frame packs per cell into a ``TerminalCellPaint``.
public enum TerminalCellStyle {
  /// The `FfiTerminalCell.flags()` bits, mirroring `mod terminal_flag`.
  public enum Flag: UInt8, BridgeDiscriminant {
    case bold = 1
    case faint = 2
    case italic = 4
    case strikethrough = 8
    case inverse = 16
    case invisible = 32
    case blink = 64

    public static let bridgeTable = "terminal_flag"
  }

  /// The `FfiTerminalCell.underline()` values, mirroring `mod terminal_underline`.
  public enum Underline: UInt8, BridgeDiscriminant {
    case none = 0
    case single = 1
    case double = 2
    case curly = 3
    case dotted = 4
    case dashed = 5

    public static let bridgeTable = "terminal_underline"

    /// Decodes `FfiTerminalCell.underline()`; an unknown value is reported and is `.none`,
    /// so no underline is drawn.
    public init(ffi: UInt8) {
      self = Self.decoding(ffi) ?? .none
    }
  }

  /// The `FfiTerminalCell.width()` values, mirroring `mod terminal_cell_width`.
  public enum Width: UInt8, BridgeDiscriminant {
    case narrow = 0
    case wide = 1
    case spacerTail = 2
    case spacerHead = 3

    public static let bridgeTable = "terminal_cell_width"

    /// Decodes `FfiTerminalCell.width()`; an unknown value is reported and is `.narrow`.
    public init(ffi: UInt8) {
      self = Self.decoding(ffi) ?? .narrow
    }
  }

  /// The opacity faint text draws at.
  public static let faintAlpha: Double = 0.5

  /// Resolves one cell. An unset colour takes its default, and the colours swap when
  /// exactly one of `inverse` and `selected` holds, so selecting reverse video shows it
  /// plain. A curly underline is the wave and every other underline the straight line;
  /// blink is ignored, so text draws steady.
  public static func resolve(
    fg: FfiColor, bg: FfiColor, flags: UInt8, underline: UInt8, width: UInt8, selected: Bool,
    defaultFg: FfiColor, defaultBg: FfiColor
  ) -> TerminalCellPaint {
    var foreground = fg.set ? fg.rgb : defaultFg.rgb
    var background = bg.set ? bg.rgb : defaultBg.rgb
    if (flags & Flag.inverse.rawValue != 0) != selected {
      swap(&foreground, &background)
    }
    let cellWidth = Width(ffi: width)
    let drawsGlyph =
      flags & Flag.invisible.rawValue == 0 && cellWidth != .spacerTail && cellWidth != .spacerHead
    let bold = flags & Flag.bold.rawValue != 0
    let italic = flags & Flag.italic.rawValue != 0
    let face: GlyphFace =
      switch (bold, italic) {
      case (true, true): .boldItalic
      case (true, false): .bold
      case (false, true): .italic
      case (false, false): .regular
      }
    let line: GlyphUnderline? =
      switch Underline(ffi: underline) {
      case .none: nil
      case .curly: .wave
      case .single, .double, .dotted, .dashed: .straight
      }
    let decoration = FfiColor(rgb: foreground, set: true)
    return TerminalCellPaint(
      background: background,
      foreground: foreground,
      foregroundAlpha: flags & Flag.faint.rawValue != 0 ? faintAlpha : 1,
      drawsGlyph: drawsGlyph,
      style: GlyphStyle(
        face: face, underline: line, underlineColor: decoration,
        strikethrough: flags & Flag.strikethrough.rawValue != 0, strikethroughColor: decoration))
  }

  /// The cursor's fill, the cursor colour when set and else the default foreground, and
  /// the colour of the glyph a block cursor covers, the default background.
  public static func cursorColors(
    cursorColor: FfiColor, defaultFg: FfiColor, defaultBg: FfiColor
  ) -> (fill: UInt32, glyph: UInt32) {
    (cursorColor.set ? cursorColor.rgb : defaultFg.rgb, defaultBg.rgb)
  }

  /// The shape a pane paints its cursor in: the frame's `style` while the pane is focused,
  /// an unknown style as a block, and a hollow block in every other pane whatever the
  /// program set.
  public static func cursorShape(style: UInt8, focused: Bool) -> TerminalCursorShape {
    focused ? TerminalCursorShape(ffi: style) : .hollow
  }

  /// How many cells the cursor covers: both cells of a wide character, else one.
  public static func cursorSpan(width: UInt8) -> Int {
    Width(ffi: width) == .wide ? 2 : 1
  }
}

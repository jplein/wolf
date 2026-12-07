// Pure decoding of one editor grid row into the fills and glyphs its painter draws.

import Foundation

/// One editor grid row as its painter draws it over a row already filled with the editor's
/// default background: the cells that fill their own background, and the cells that draw.
public struct GridRowPaint: Equatable {
  /// The bits of a packed colour above its `0x00RRGGBB`, mirroring `mod packed_color`.
  enum PackedColor: UInt32, BridgeDiscriminant {
    /// Set on a colour that is set; an unset colour is `0`.
    case set = 0x0100_0000

    static let bridgeTable = "packed_color"
  }

  /// The is-set bit of a packed colour, `PackedColor.set`.
  public static let colorSet: UInt32 = PackedColor.set.rawValue
  /// The `0x00RRGGBB` part of a packed colour.
  private static let rgbMask: UInt32 = 0x00FF_FFFF

  /// One row's columns as `FfiGridRow` carries them: the cells' text joined, as UTF-8, each
  /// cell's end offset in it, and per cell its packed colours and its `mod flag` bits.
  public struct Columns {
    public let text: [UInt8]
    public let ends: [UInt32]
    public let fg: [UInt32]
    public let bg: [UInt32]
    public let special: [UInt32]
    public let flags: [UInt8]

    public init(
      text: [UInt8], ends: [UInt32], fg: [UInt32], bg: [UInt32], special: [UInt32],
      flags: [UInt8]
    ) {
      self.text = text
      self.ends = ends
      self.fg = fg
      self.bg = bg
      self.special = special
      self.flags = flags
    }
  }

  /// A cell that fills its own background, packed `0x00RRGGBB`.
  public struct Fill: Equatable {
    public let col: Int
    public let rgb: UInt32
  }

  /// A cell that draws: its text, or `nil` for a space, which inks nothing and only strokes
  /// its decorations, so it builds no `CTLine`.
  public struct Glyph: Equatable {
    public let col: Int
    public let text: String?
    public let fg: FfiColor
    public let style: GlyphStyle
  }

  /// The cells whose background differs from the row's, left to right.
  public let fills: [Fill]
  /// The cells that draw, left to right.
  public let glyphs: [Glyph]
  /// Each cell's text, empty for a wide character's placeholder.
  public let texts: [String]

  /// Decodes `columns`. A cell whose background, or `unsetBackground` when it has none, is
  /// `background` fills nothing; an empty cell, and a space with no decoration, draws
  /// nothing. Columns whose lengths or offsets disagree decode to nothing, because reading
  /// them would trap on an index and abort the app.
  public init(_ columns: Columns, background: UInt32, unsetBackground: UInt32) {
    let count = columns.ends.count
    let lengths = [columns.fg.count, columns.bg.count, columns.special.count, columns.flags.count]
    let ordered = zip([0] + columns.ends, columns.ends).allSatisfy { $0 <= $1 }
    let inText = Int(columns.ends.last ?? 0) <= columns.text.count
    guard lengths.allSatisfy({ $0 == count }), ordered, inText else {
      self.init(fills: [], glyphs: [], texts: [])
      return
    }
    var fills: [Fill] = []
    var glyphs: [Glyph] = []
    var texts: [String] = []
    var start = 0
    for col in 0..<count {
      let end = Int(columns.ends[col])
      let text = String(decoding: columns.text[start..<end], as: UTF8.self)
      start = end
      texts.append(text)
      let bg = Self.color(packed: columns.bg[col])
      let rgb = bg.set ? bg.rgb : unsetBackground
      if rgb != background { fills.append(Fill(col: col, rgb: rgb)) }
      guard !text.isEmpty else { continue }
      let fg = Self.color(packed: columns.fg[col])
      let style = GlyphStyleResolver.resolve(
        flags: columns.flags[col], fg: fg, special: Self.color(packed: columns.special[col]))
      if text != " " {
        glyphs.append(Glyph(col: col, text: text, fg: fg, style: style))
      } else if style.underline != nil || style.strikethrough {
        glyphs.append(Glyph(col: col, text: nil, fg: fg, style: style))
      }
    }
    self.init(fills: fills, glyphs: glyphs, texts: texts)
  }

  private init(fills: [Fill], glyphs: [Glyph], texts: [String]) {
    self.fills = fills
    self.glyphs = glyphs
    self.texts = texts
  }

  /// A packed colour as an `FfiColor`, unset when its is-set bit is clear.
  public static func color(packed: UInt32) -> FfiColor {
    FfiColor(rgb: packed & rgbMask, set: packed & colorSet != 0)
  }

  /// The text the cell at `col` inks, for the glyph a block cursor redraws: `nil` out of
  /// range, for an empty cell and for a space.
  public func inkedText(at col: Int) -> String? {
    guard texts.indices.contains(col) else { return nil }
    let text = texts[col]
    return text.isEmpty || text == " " ? nil : text
  }
}

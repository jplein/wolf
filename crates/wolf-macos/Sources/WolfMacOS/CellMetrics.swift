// Monospaced cell geometry measured from a CoreText font and the user config.

import CoreGraphics
import CoreText
import Foundation
import WolfKeyMap

/// Per-cell geometry plus the faces used to paint the grid. A monospace cell
/// is `cellWidth` wide and `cellHeight` tall; `baseline` is the text baseline
/// measured from the cell's TOP edge (the view is flipped). The geometry is measured
/// from the configured face alone, and every face falls back to the bundled symbols
/// face (`FontRegistration.symbolsFamily`) for icons it lacks. The macOS analog of
/// wolf-gnome's `render::CellMetrics`.
struct CellMetrics {
  /// Cell advance width, in points.
  let cellWidth: CGFloat
  /// Cell height (line-height-driven; see `CellMetricsMath.cellHeight`), in points.
  let cellHeight: CGFloat
  /// Baseline offset from the cell top, in points.
  let baseline: CGFloat
  /// The base (regular) CoreText font, carrying the symbols cascade list.
  /// Bold/italic/boldItalic variants are derived from its uncascaded face, each given
  /// the same cascade, and cached alongside; the renderer selects a face per cell
  /// via `font(for:)`. Per-cell text attributes (bold/italic/underline/
  /// undercurl/strikethrough) resolved and packed by wolf-ffi ARE now consumed in
  /// painting: `GlyphStyleResolver` maps a cell's flags to a `GlyphFace` (drawn
  /// with the matching cached font) plus underline/strikethrough strokes.
  let font: CTFont
  /// The bold face (falls back to `font` when CoreText resolves no distinct face).
  let boldFont: CTFont
  /// The italic face (falls back to `font` when CoreText resolves no distinct face).
  let italicFont: CTFont
  /// The bold+italic face (falls back to `font` when no distinct face resolves).
  let boldItalicFont: CTFont

  /// The regular face's underline thickness, in points, which sets the stroke weight of the
  /// characters `CellShapePainter` draws from code. Computed, so the memberwise initializer
  /// keeps its parameters.
  var underlineThickness: CGFloat { CTFontGetUnderlineThickness(font) }

  /// The regular face's strikethrough, from the baseline: its OS/2 `yStrikeoutPosition` and
  /// `yStrikeoutSize`, the fields Pango takes its strikethrough from on Linux, which CoreText has
  /// no accessor for. `StrikethroughMetrics` holds the fallbacks for a face without them.
  /// Computed, so the memberwise initializer keeps its parameters.
  var strikethrough: StrikethroughMetrics {
    var size: Int16 = 0
    var position: Int16 = 0
    if let os2 = CTFontCopyTable(font, CTFontTableTag(kCTFontTableOS2), []) as Data?,
      os2.count >= Self.os2StrikeoutPositionOffset + 2
    {
      size = Self.bigEndianInt16(os2, at: Self.os2StrikeoutSizeOffset)
      position = Self.bigEndianInt16(os2, at: Self.os2StrikeoutPositionOffset)
    }
    return StrikethroughMetrics(
      position: Double(position), size: Double(size),
      pointsPerUnit: Double(CTFontGetSize(font)) / Double(CTFontGetUnitsPerEm(font)),
      xHeight: Double(CTFontGetXHeight(font)), underlineThickness: Double(underlineThickness))
  }

  /// Fallback monospaced family when the configured family cannot be resolved.
  private static let fallbackFamily = "Menlo"
  /// The byte offset of the OS/2 table's `yStrikeoutSize`, a big-endian `Int16`.
  private static let os2StrikeoutSizeOffset = 26
  /// The byte offset of the OS/2 table's `yStrikeoutPosition`, a big-endian `Int16`.
  private static let os2StrikeoutPositionOffset = 28

  /// Returns the cached CoreText font for `face`. All faces share the regular
  /// face's advance width (the grid is fixed-cell), so they paint into the same
  /// slot; a variant that CoreText could not resolve falls back to the regular
  /// face.
  func font(for face: GlyphFace) -> CTFont {
    switch face {
    case .regular: return font
    case .bold: return boldFont
    case .italic: return italicFont
    case .boldItalic: return boldItalicFont
    }
  }

  /// Measures monospace cell metrics for the configured font family at the
  /// configured point size, with line-height-driven cell height + recentered
  /// baseline.
  ///
  /// The point size is the `WOLF_FONT_PT` override when set (a positive number),
  /// else `config.font_size`. The family is `config.font_family`, falling back to
  /// Menlo when CoreText cannot resolve it (compared case-insensitively). Cell
  /// height and baseline come from the pure `CellMetricsMath` seam using
  /// `config.line_height` (a percentage of the point size). Every face carries the
  /// symbols cascade, and the metrics come from the uncascaded regular face.
  static func measured(config: FfiConfig) -> CellMetrics {
    measured(config: config, pointSize: defaultPointSize(config: config))
  }

  /// Measures monospace cell metrics for the configured font family at an
  /// EXPLICIT `pointSize` (the per-window View-menu font-size relayout path),
  /// with line-height-driven cell height + recentered baseline.
  ///
  /// Identical to [`measured(config:)`](measured(config:)) except the point size
  /// is passed in rather than resolved from `WOLF_FONT_PT` / `config.font_size`,
  /// so `WolfWindowController` can re-measure at a stepped size while keeping the
  /// configured family + line-height. Forwards to
  /// `measured(family:pointSize:lineHeightPercent:symbolsFamily:)`, so the faces
  /// carry the symbols cascade at every size.
  static func measured(config: FfiConfig, pointSize: CGFloat) -> CellMetrics {
    measured(
      family: config.font_family().toString(), pointSize: pointSize,
      lineHeightPercent: config.line_height())
  }

  /// Measures monospace cell metrics for `family` (Menlo when CoreText cannot
  /// resolve it) at `pointSize`, with a `lineHeightPercent` cell height and a
  /// recentered baseline: the measure both config forms forward to.
  ///
  /// Every face carries a cascade list of the `symbolsFamily` face, then CoreText's
  /// default list for that face, so a glyph the face lacks paints from the icon
  /// font before the system fallback. The metrics come from the uncascaded regular
  /// face. When `symbolsFamily` does not resolve (no bundle, or a test naming a
  /// missing family), the faces stay uncascaded and a line is logged.
  static func measured(
    family: String, pointSize: CGFloat, lineHeightPercent: Double,
    symbolsFamily: String = FontRegistration.symbolsFamily
  ) -> CellMetrics {
    let size = pointSize
    let font = makeFont(family: family, size: size)
    let boldFont = makeVariant(base: font, size: size, addingTraits: .traitBold)
    let italicFont = makeVariant(base: font, size: size, addingTraits: .traitItalic)
    let boldItalicFont = makeVariant(
      base: font, size: size, addingTraits: [.traitBold, .traitItalic])

    let ascent = CTFontGetAscent(font)
    let descent = CTFontGetDescent(font)
    let leading = CTFontGetLeading(font)

    // Advance width of a representative monospace glyph ('M').
    let advance = monospaceAdvance(font)

    let cellHeight = CellMetricsMath.cellHeight(
      fontSize: Double(size),
      lineHeightPercent: lineHeightPercent,
      ascent: Double(ascent),
      descent: Double(descent),
      leading: Double(leading)
    )
    let baseline = CellMetricsMath.baseline(
      cellHeight: cellHeight,
      ascent: Double(ascent),
      descent: Double(descent)
    )

    let symbols = symbolsDescriptor(family: symbolsFamily, size: size)
    return CellMetrics(
      cellWidth: advance,
      cellHeight: CGFloat(cellHeight),
      baseline: CGFloat(baseline),
      font: cascading(font, behind: symbols),
      boldFont: cascading(boldFont, behind: symbols),
      italicFont: cascading(italicFont, behind: symbols),
      boldItalicFont: cascading(boldItalicFont, behind: symbols)
    )
  }

  /// Returns the descriptor of the `family` face at `size`, or nil (logged) when
  /// CoreText resolves a different family, as it does when the font is not registered.
  private static func symbolsDescriptor(family: String, size: CGFloat) -> CTFontDescriptor? {
    let probe = CTFontCreateWithName(family as CFString, size, nil)
    let actual = CTFontCopyFamilyName(probe) as String
    guard actual.caseInsensitiveCompare(family) == .orderedSame else {
      NSLog("wolf: \(family) does not resolve; grid faces keep the system fallback only")
      return nil
    }
    return CTFontCopyFontDescriptor(probe)
  }

  /// Returns a copy of `face` whose cascade list is `symbols`, then CoreText's default
  /// list for `face`; `face` itself when `symbols` is nil.
  private static func cascading(_ face: CTFont, behind symbols: CTFontDescriptor?) -> CTFont {
    guard let symbols else { return face }
    // Appended explicitly: a custom list may stand in for the system fallback, not precede it.
    let system = CTFontCopyDefaultCascadeListForLanguages(face, nil) as? [CTFontDescriptor] ?? []
    let attributes = [kCTFontCascadeListAttribute: [symbols] + system] as CFDictionary
    let descriptor = CTFontDescriptorCreateWithAttributes(attributes)
    return CTFontCreateCopyWithAttributes(face, 0, nil, descriptor)
  }

  /// Derives a variant of `base` with `addingTraits` (bold and/or italic)
  /// applied via CoreText symbolic traits. Returns the trait-matched font ONLY
  /// when CoreText resolves a DISTINCT face carrying the requested traits; if the
  /// copy fails or the resolved face does not actually carry the traits (no such
  /// face in the family), it falls back to `base` so the glyph still paints (as
  /// regular) rather than dropping.
  private static func makeVariant(
    base: CTFont, size: CGFloat, addingTraits: CTFontSymbolicTraits
  ) -> CTFont {
    guard
      let variant = CTFontCreateCopyWithSymbolicTraits(
        base, size, nil, addingTraits, addingTraits)
    else {
      return base
    }
    // Confirm CoreText actually applied the requested traits (a family with no
    // such face yields a copy WITHOUT them → treat as no distinct face).
    let resolved = CTFontGetSymbolicTraits(variant)
    guard resolved.intersection(addingTraits) == addingTraits else {
      return base
    }
    return variant
  }

  /// Reads `WOLF_FONT_PT` (a positive number) or returns the config's font size.
  ///
  /// The per-window font-size default (also the Reset target), so
  /// `WolfWindowController` seeds its `defaultPointSize` from the SAME resolution
  /// the shared launch metrics used.
  static func defaultPointSize(config: FfiConfig) -> CGFloat {
    if let raw = ProcessInfo.processInfo.environment["WOLF_FONT_PT"],
      let value = Double(raw), value > 0
    {
      return CGFloat(value)
    }
    return CGFloat(config.font_size())
  }

  /// Creates the base font for `family`, falling back to Menlo when CoreText
  /// resolves a DIFFERENT family (compared case-insensitively so e.g.
  /// "jetbrains mono" still matches "JetBrains Mono").
  private static func makeFont(family: String, size: CGFloat) -> CTFont {
    let preferred = CTFontCreateWithName(family as CFString, size, nil)
    let actual = CTFontCopyFamilyName(preferred) as String
    if actual.caseInsensitiveCompare(family) == .orderedSame {
      return preferred
    }
    return CTFontCreateWithName(fallbackFamily as CFString, size, nil)
  }

  /// Returns the advance width of the glyph for 'M' (exact for a monospace font).
  private static func monospaceAdvance(_ font: CTFont) -> CGFloat {
    var ch: UniChar = UnicodeScalar("M").value.toUInt16
    var glyph = CGGlyph(0)
    guard CTFontGetGlyphsForCharacters(font, &ch, &glyph, 1) else {
      return ceil(CTFontGetSize(font))
    }
    var advance = CGSize.zero
    _ = CTFontGetAdvancesForGlyphs(font, .horizontal, &glyph, &advance, 1)
    return ceil(advance.width)
  }

  /// The big-endian `Int16` at byte `offset` of `data`.
  private static func bigEndianInt16(_ data: Data, at offset: Int) -> Int16 {
    let i = data.startIndex + offset
    return Int16(bitPattern: UInt16(data[i]) << 8 | UInt16(data[i + 1]))
  }
}

extension UInt32 {
  /// Narrows a BMP scalar value to `UniChar`, for CoreText glyph lookups.
  fileprivate var toUInt16: UInt16 { UInt16(truncatingIfNeeded: self) }
}

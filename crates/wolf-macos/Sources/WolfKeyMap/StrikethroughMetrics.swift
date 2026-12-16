// Where a strikethrough lies and how thick it is, from a face's metrics, with no CoreText.

/// A strikethrough's place and thickness in points, from the values `CellMetrics` reads off
/// the regular face, so that the rule and its fallbacks are testable with no font.
public struct StrikethroughMetrics: Equatable {
  /// How far the stroke's top edge lies above the baseline.
  public let top: Double
  /// The stroke's thickness.
  public let thickness: Double

  /// The face's OS/2 `yStrikeoutPosition` and `yStrikeoutSize`, `position` and `size` in font
  /// units, scaled by `pointsPerUnit`. Each that is 0, as both are for a face with no OS/2
  /// table, falls back on its own: the thickness to `underlineThickness`, and the top to where
  /// the stroke centres on half of `xHeight`.
  public init(
    position: Double, size: Double, pointsPerUnit: Double, xHeight: Double,
    underlineThickness: Double
  ) {
    thickness = size != 0 ? size * pointsPerUnit : underlineThickness
    top = position != 0 ? position * pointsPerUnit : (xHeight + thickness) / 2
  }
}

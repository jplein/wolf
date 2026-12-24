// Pure layout and hit test of the theme label at the right end of a preview pane's title strip.

import Foundation

/// The theme label of a preview pane's title strip: the pane's theme name with a chevron after
/// it, right-aligned at the end of the strip's text span on the file name's line, and what a
/// click on the strip lands on.
///
/// The file name gives way first: it takes the span left of the label, less `nameGap`, down to
/// nothing. A span too narrow for the label, `chevronGap` and the chevron together shows
/// neither, and the file name takes the whole span; so does a non-finite input, or a label
/// width or font size that is not positive.
public struct PreviewThemeLabel: Equatable {
  /// The least space between the file name and the label, in points.
  public static let nameGap: Double = 12
  /// The space between the label and its chevron, in points.
  public static let chevronGap: Double = 4
  /// The chevron's width as a share of the strip's font size.
  public static let chevronScale: Double = 0.6

  /// What a click on the strip lands on.
  public enum Hit: Equatable {
    /// The label, or the gap between it and the chevron.
    case label
    /// The chevron.
    case chevron
    /// The rest of the strip, all of a strip that shows no label: a press there is the strip's.
    case strip
  }

  /// The width the file name may take from the span's left edge, in points; never negative.
  public let nameWidth: Double
  /// The label's box on the file name's line, or `nil` when the strip shows no label.
  public let label: Rect?
  /// The chevron's box on the same line, `nil` exactly when `label` is.
  public let chevron: Rect?

  /// Lays the label out over the text span from `spanLeft`, `spanWidth` wide, as
  /// `StatusbarTextSpan` gives it, on the file name's line from `lineTop`, `lineHeight` tall,
  /// for a label `labelWidth` wide in a font of `fontSize` points.
  public init(
    spanLeft: Double, spanWidth: Double, lineTop: Double, lineHeight: Double, labelWidth: Double,
    fontSize: Double
  ) {
    let inputs = [spanLeft, spanWidth, lineTop, lineHeight, labelWidth, fontSize]
    let span = spanWidth.isFinite ? max(0, spanWidth) : 0
    let chevronWidth = Self.chevronWidth(fontSize: fontSize)
    guard inputs.allSatisfy(\.isFinite), labelWidth > 0, fontSize > 0,
      span >= labelWidth + Self.chevronGap + chevronWidth
    else {
      nameWidth = span
      label = nil
      chevron = nil
      return
    }
    let chevronX = spanLeft + span - chevronWidth
    let labelX = chevronX - Self.chevronGap - labelWidth
    nameWidth = max(0, labelX - Self.nameGap - spanLeft)
    label = Rect(x: labelX, y: lineTop, w: labelWidth, h: lineHeight)
    chevron = Rect(x: chevronX, y: lineTop, w: chevronWidth, h: lineHeight)
  }

  /// The chevron's width for a strip font of `fontSize` points, rounded up to a whole point.
  public static func chevronWidth(fontSize: Double) -> Double {
    (fontSize * chevronScale).rounded(.up)
  }

  /// What a click at `x`, `y` lands on, in the coordinates of `spanLeft` and `lineTop`. The
  /// label's box reaches the chevron's, so the gap between them is the label's, and both span the
  /// file name's line alone.
  public func hit(x: Double, y: Double) -> Hit {
    guard let label, let chevron, y >= label.y, y < label.y + label.h else { return .strip }
    if x >= chevron.x, x < chevron.x + chevron.w { return .chevron }
    if x >= label.x, x < chevron.x { return .label }
    return .strip
  }
}

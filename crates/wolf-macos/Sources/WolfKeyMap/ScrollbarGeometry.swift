// Pure projection of a window's screen rows onto a pane's scrollbar, and the rows a press asks for.

import Foundation

/// The track and thumb rectangles of a pane's scrollbar, projected from its window's document in
/// screen rows (`specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll`),
/// and the row a press or a drag on it scrolls to.
///
/// - `inset + thickness` fits inside `EditorInset.padding`, so a track measured
///   from the pane's right edge lies wholly in the right padding gutter and covers
///   no glyph at any pane width. Measured from the grid rect, it would cover the
///   last text column of any pane narrower than the cap.
/// - The bar never enters grid sizing. A bar that took grid width would drop a
///   column whenever a buffer overflowed, so scrolling would reflow the text.
/// - The thumb is `height / total` of the track, so it keeps its size while soft-wrapped lines
///   scroll by, clamped to `minThumb` and to the track, so a pane shorter than `minThumb`
///   cannot draw a thumb over the pane below.
/// - The thumb's top travels the track less the thumb, `above / (total - height)` of the way,
///   which is `above / total` of the track while the thumb is `height / total` of it. A thumb
///   `minThumb` lengthens then still meets the track's end at the document's last screen, and
///   `row(thumbTop:)` inverts the same mapping, so a dragged thumb stays under the pointer.
/// - No `UInt64` subtraction underflows, on malformed rows too, since an underflow traps: the
///   projection widens the rows to `Double`, and a page clamps what it subtracts.
public struct ScrollbarGeometry: Equatable {
  /// The track and thumb width.
  public static let thickness: Double = 8
  /// The gap between the bar and the pane's right edge, and between the track and
  /// the grid's top and bottom.
  public static let inset: Double = 2
  /// The thumb's minimum height, so a tiny viewport fraction stays visible; the
  /// track height caps it.
  public static let minThumb: Double = 24

  /// The global default that holds the system's "Click in the scroll bar to" setting: `true`
  /// for "Jump to the spot that's clicked", absent or `false` for "Jump to the next page".
  /// AppKit has no API for the setting.
  public static let jumpsToSpotKey = "AppleScrollerPagingBehavior"

  /// The full scroll range, spanning the grid rect's height less `inset` at each end.
  public let track: Rect
  /// The visible part of the document, always inside `track`.
  public let thumb: Rect
  /// Where the pointer is over the bar, for a press or a hover: the track's height, from the
  /// track's left edge to the pane's right edge.
  public let strip: Rect
  /// The document's screen rows.
  public let total: UInt64
  /// The rows above the window's first visible row.
  public let above: UInt64
  /// The window's height in rows.
  public let height: UInt64

  /// What a left press on the strip does.
  public enum Press: Equatable {
    /// On the thumb: a drag that holds the pointer `grab` points below the thumb's top.
    case drag(grab: Double)
    /// On the track, under "Jump to the next page": one window height toward the press, to `row`.
    case page(row: UInt64)
    /// On the track, under "Jump to the spot that's clicked": the thumb's middle to the press,
    /// at `row`, and a drag that holds the pointer there, `grab` points below the thumb's top.
    case jump(row: UInt64, grab: Double)
  }

  /// Projects window rows `total`, `above` and `height`, as `Snapshot.scroll_rows` or a
  /// terminal's scrollbar give them, onto the bar of the pane at `paneRect`, whose inset grid
  /// rect is `gridRect`. Both rects share one coordinate space, and so does the result.
  ///
  /// `nil` when there is nothing to draw: a non-finite rect, a document or a window of no rows,
  /// a document that fits, a pane too narrow for the bar, or a grid too short for a track.
  public init?(paneRect: Rect, gridRect: Rect, total: UInt64, above: UInt64, height: UInt64) {
    let fields = [
      paneRect.x, paneRect.y, paneRect.w, paneRect.h,
      gridRect.x, gridRect.y, gridRect.w, gridRect.h,
    ]
    guard fields.allSatisfy({ $0.isFinite }) else { return nil }

    let rows = Double(total)
    let visible = Double(height)
    guard rows > 0, visible > 0, visible < rows else { return nil }

    let x = paneRect.x + paneRect.w - Self.inset - Self.thickness
    guard x >= paneRect.x else { return nil }

    let track = Rect(
      x: x, y: gridRect.y + Self.inset, w: Self.thickness, h: gridRect.h - 2 * Self.inset)
    guard track.h > 0 else { return nil }

    let thumbH = min(max(Self.minThumb, track.h * visible / rows), track.h)
    let travelled = min(1, Double(above) / (rows - visible))

    self.track = track
    self.thumb = Rect(
      x: track.x, y: track.y + travelled * (track.h - thumbH), w: Self.thickness, h: thumbH)
    self.strip = Rect(x: track.x, y: track.y, w: paneRect.x + paneRect.w - track.x, h: track.h)
    self.total = total
    self.above = above
    self.height = height
  }

  /// Whether `(x, y)` is on `strip`, its right and bottom edges excluded, as the next pane's.
  public func isOnStrip(x: Double, y: Double) -> Bool {
    x >= strip.x && x < strip.x + strip.w && y >= strip.y && y < strip.y + strip.h
  }

  /// The row whose scroll puts the thumb's top at `y`, clamped to the track: `0` at the
  /// track's top and `total - height` with the thumb at its bottom. `nil` for a non-finite `y`,
  /// or a thumb that fills the track and cannot move.
  public func row(thumbTop y: Double) -> UInt64? {
    let travel = track.h - thumb.h
    guard y.isFinite, travel > 0 else { return nil }
    let fraction = min(1, max(0, (y - track.y) / travel))
    return UInt64((fraction * (Double(total) - Double(height))).rounded())
  }

  /// What a left press at height `y` on the strip does, `jumpsToSpot` being the system's
  /// setting under `jumpsToSpotKey`; `nil` for a `y` off the track.
  ///
  /// A page stops at the document's first row and at its last screen, `total - height`.
  public func press(y: Double, jumpsToSpot: Bool) -> Press? {
    guard y.isFinite, y >= track.y, y < track.y + track.h else { return nil }
    if y >= thumb.y, y < thumb.y + thumb.h {
      return .drag(grab: y - thumb.y)
    }
    if jumpsToSpot {
      let grab = thumb.h / 2
      guard let row = row(thumbTop: y - grab) else { return nil }
      return .jump(row: row, grab: grab)
    }
    if y < thumb.y {
      return .page(row: above - min(above, height))
    }
    let from = min(above, total - height)
    return .page(row: from + min(height, total - height - from))
  }
}

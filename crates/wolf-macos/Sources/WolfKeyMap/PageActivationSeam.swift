// Pure rules of an edit-in-place page's active range and the JavaScript that applies them.

import Foundation

/// The active range of the page of an edit pane that edits in place: the unit that holds its
/// window's cursor line, behind a slot as tall as the unit's source lines in editor cells, and the
/// scripts that tell the page through `ACTIVE_RANGE_SCRIPT`'s `window.__wolfInPlace`
/// (`specs/markdown-stylesheet.md#active-range`).
///
/// Core finds the unit, over the unit table of the body the page shows, as
/// `FfiPushedBody.unit_at_line` answers it; this seam keeps no copy of that lookup.
public enum PageActivationSeam {
  /// An active range: the units that share a line with source lines `first` to `last`, behind a
  /// slot `height` CSS pixels tall.
  public struct Activation: Equatable {
    /// The first source line, 1-based.
    public let first: UInt32
    /// The last source line, 1-based and inclusive.
    public let last: UInt32
    /// The slot's height, in CSS pixels.
    public let height: Double

    public init(first: UInt32, last: UInt32, height: Double) {
      self.first = first
      self.last = last
      self.height = height
    }
  }

  /// The names of the values ``swapJS()``'s body resolves against its enclosing scope: the keys
  /// of the caller's `callAsyncJavaScript` arguments, the body's HTML and ``swapUnit(_:)``.
  public static let swapArgumentNames: (html: String, unit: String) = (html: "h", unit: "u")

  /// The activation of the unit core's lookup found, its first and last line as `FfiUnit` gives
  /// them, behind a slot of its count of source lines times `cellHeight`, the height of one
  /// editor cell. `nil` for no unit, which `FfiUnit` gives as a `first` of `0`, a `last` before
  /// `first`, and a `cellHeight` that is not a finite number above 0.
  public static func activation(first: UInt32, last: UInt32, cellHeight: Double) -> Activation? {
    guard first > 0, last >= first, cellHeight.isFinite, cellHeight > 0 else { return nil }
    return Activation(first: first, last: last, height: Double(last - first + 1) * cellHeight)
  }

  /// The script that makes `activation` the page's active range.
  public static func activateJS(_ activation: Activation) -> String {
    "window.__wolfInPlace&&window.__wolfInPlace.activate("
      + "\(activation.first),\(activation.last),\(activation.height));"
  }

  /// The script that releases the page's active range.
  public static let deactivateJS = "window.__wolfInPlace&&window.__wolfInPlace.deactivate();"

  /// The value ``swapJS()`` takes as its unit argument: `[first, last, height]`, or `[]` when the
  /// page has no unit to activate.
  public static func swapUnit(_ activation: Activation?) -> [Double] {
    guard let activation else { return [] }
    return [Double(activation.first), Double(activation.last), activation.height]
  }

  /// The `callAsyncJavaScript` function body of an edit-in-place page's body swap.
  ///
  /// It reads the scroll position, swaps the body through the page's own `__wolfUpdate` with the
  /// cursor-unknown sentinel, so that the swap follows no cursor, then calls `reapply` with that
  /// position and activates the unit argument, all in one JavaScript task. The position is read
  /// before the swap because a body without its slot can leave the page too short for it, and the
  /// engine clamps the scroll at its next read. It answers `1`, or the falsy `0` when either
  /// function is missing or the swap is refused, as `PreviewScrollSeam.inPlaceUpdateJS()` does.
  public static func swapJS() -> String {
    let html = swapArgumentNames.html
    let unit = swapArgumentNames.unit
    return "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
      + "var y = window.scrollY;\n"
      + "if (!window.__wolfUpdate(\(html), 0, 0)) { return 0; }\n"
      + "window.__wolfInPlace.reapply(y);\n"
      + "if (\(unit).length === 3) {\n"
      + "  window.__wolfInPlace.activate(\(unit)[0], \(unit)[1], \(unit)[2]);\n"
      + "}\n"
      + "return 1;"
  }
}

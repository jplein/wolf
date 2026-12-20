// Pure rules of an edit-in-place page's presented frames and its pane's grid, and their scripts.

import Foundation

/// How the page of an edit pane that edits in place shows its window's frames, and how the pane's
/// grid is sized in the page's cells while the pane shows its page
/// (`specs/markdown-stylesheet.md#active-range`, `specs/markdown-stylesheet.md#the-cell`).
///
/// Core builds each presentation, as `FfiInPlaceFrame.presentation()` answers it, and the page
/// logic, core's `ACTIVE_RANGE_SCRIPT`, draws it; this seam decides when a page is given one and
/// with which body, and reads no cell.
public enum PagePresentationSeam {
  /// A grid's size in cells.
  public struct GridSize: Equatable {
    /// The columns.
    public let cols: UInt16
    /// The rows.
    public let rows: UInt16

    public init(cols: UInt16, rows: UInt16) {
      self.cols = cols
      self.rows = rows
    }
  }

  /// What the grid a page answers depends on: its web view's size, in points, and the root style
  /// the page carries, which holds the column cap and the full-width flag.
  public struct PageShape: Equatable {
    /// The web view's width.
    public let width: Double
    /// The web view's height.
    public let height: Double
    /// The root style, as `PreviewWidthSeam.rootStyle` gives it.
    public let rootStyle: String

    public init(width: Double, height: Double, rootStyle: String) {
      self.width = width
      self.height = height
      self.rootStyle = rootStyle
    }
  }

  /// What a wake does to a page whose window's frame has a presentation.
  public enum Step: Equatable {
    /// Nothing: the page shows the presentation already.
    case none
    /// Present the frame on the body the page shows, which is the one the frame names.
    case present
    /// Swap the body the frame names in and present the frame, in one script.
    case swapAndPresent
  }

  /// The key of the `callAsyncJavaScript` argument holding a body's HTML: the one value
  /// ``swapAndPresentJS(_:)`` and ``swapJS`` resolve against their enclosing scope.
  public static let htmlArgumentName = "h"

  /// What a wake does for a page that shows body `shownVersion`, `nil` when none is recorded, and
  /// was last given `presented`, when its window's frame names body `namedVersion` with the
  /// presentation `presentation`: a swap whenever the page shows another body, and otherwise a
  /// present only when the presentation changed.
  public static func step(
    shownVersion: UInt64?, presented: String?, namedVersion: UInt64, presentation: String
  ) -> Step {
    if shownVersion != namedVersion { return .swapAndPresent }
    return presented == presentation ? .none : .present
  }

  /// Whether `pane` is focused for its presentation: it is `activePane`, its window's active pane,
  /// and the window is key, the test that hollows a terminal pane's cursor.
  public static func isFocused(windowIsKey: Bool, pane: PaneId?, activePane: PaneId?) -> Bool {
    windowIsKey && pane != nil && pane == activePane
  }

  /// Whether a page whose shape is `shape` is asked its grid, when it was last asked at `asked`,
  /// or at none since it loaded.
  public static func needsAsk(_ shape: PageShape, asked: PageShape?) -> Bool {
    shape != asked
  }

  /// The grid a page answered to ``metricsJS``, as `callAsyncJavaScript` hands it over: an array
  /// of two whole numbers from 1 to `UInt16.max`, its columns and its rows; `nil` for any other
  /// answer, such as the `NSNull` of a page that answered none.
  public static func gridSize(answer: Any?) -> GridSize? {
    guard let values = answer as? [Any], values.count == 2, let cols = cells(values[0]),
      let rows = cells(values[1])
    else { return nil }
    return GridSize(cols: cols, rows: rows)
  }

  /// `value` as a count of cells: a whole number from 1 to `UInt16.max`, else `nil`.
  private static func cells(_ value: Any) -> UInt16? {
    guard let number = value as? NSNumber else { return nil }
    let count = number.doubleValue
    guard count.isFinite, count == count.rounded(), count >= 1, count <= Double(UInt16.max)
    else { return nil }
    return UInt16(count)
  }

  /// The size to send a pane's grid once its page answered `answer`: `nil` when the page answered
  /// none, so the grid keeps the size it had, and when `answer` is `lastSent`, the size last sent.
  public static func resize(answer: GridSize?, lastSent: GridSize?) -> GridSize? {
    guard let answer, answer != lastSent else { return nil }
    return answer
  }

  /// The script that presents `presentation`, core's JSON, on a page that shows the body its
  /// frame names. The JSON is written in unchanged, as the JavaScript expression it is.
  public static func presentJS(_ presentation: String) -> String {
    "window.__wolfInPlace&&window.__wolfInPlace.present(\(presentation));"
  }

  /// The `callAsyncJavaScript` function body that swaps the body a frame names,
  /// ``htmlArgumentName``, into the page and presents `presentation`, in one JavaScript task.
  ///
  /// It reads the scroll position before the swap and passes it to `present`, since the body
  /// without its slot can leave the page too short for it, and the engine then clamps the scroll.
  /// It swaps through the page's own `__wolfUpdate` with the cursor-unknown line `0`, so the swap
  /// follows nothing. It answers `1`, or the falsy `0` when either function is missing or the
  /// swap is refused, as `PreviewScrollSeam.inPlaceUpdateJS()` does.
  public static func swapAndPresentJS(_ presentation: String) -> String {
    "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
      + "var y = window.scrollY;\n"
      + "if (!window.__wolfUpdate(\(htmlArgumentName), 0, 0)) { return 0; }\n"
      + "window.__wolfInPlace.present(\(presentation), y);\n"
      + "return 1;"
  }

  /// The `callAsyncJavaScript` function body that swaps a pushed body, ``htmlArgumentName``, into
  /// a page whose window has no frame, and reapplies the page's range with the scroll position it
  /// read before the swap. It answers as ``swapAndPresentJS(_:)`` does.
  public static let swapJS =
    "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
    + "var y = window.scrollY;\n"
    + "if (!window.__wolfUpdate(\(htmlArgumentName), 0, 0)) { return 0; }\n"
    + "window.__wolfInPlace.reapply(y);\n"
    + "return 1;"

  /// The script that releases the page's active range and drops its rows.
  public static let deactivateJS = "window.__wolfInPlace&&window.__wolfInPlace.deactivate();"

  /// The `callAsyncJavaScript` function body that answers the grid that fits the page, as
  /// `[columns, rows]`, or `null` while the page logic answers none. `metrics()` answers `null`
  /// while the code face loads, and asking starts the load, so it asks again once
  /// `document.fonts.ready` settles.
  public static let metricsJS =
    "if (!window.__wolfInPlace) { return null; }\n"
    + "var m = window.__wolfInPlace.metrics();\n"
    + "if (m === null) {\n"
    + "  await document.fonts.ready;\n"
    + "  m = window.__wolfInPlace.metrics();\n"
    + "}\n"
    + "return m === null ? null : [m.columns, m.rows];"
}

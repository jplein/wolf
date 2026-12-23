// Pure rules of an edit-in-place page's frames, its pane's grid and its view, and their scripts.

import Foundation

/// How the page of an edit pane that edits in place shows its window's frames, and how the pane's
/// grid is sized in the page's cells while the pane shows its page
/// (`specs/edit-in-place.md#presenting-frames`, `specs/edit-in-place.md#the-panes-grid`).
///
/// Core builds each presentation, as `FfiInPlaceFrame.presentation()` answers it, and the page
/// logic, core's `ACTIVE_RANGE_SCRIPT`, draws it; this seam decides when a page is given one and
/// with which body, and when it is handed core's match string, and reads no cell nor string
/// (`specs/edit-in-place.md#search-matches`). It also decides where a menu anchored to a cell of
/// the presented grid opens and which of the page's answers for that cell it holds, and which of
/// the page's answers for its view goes to core (`specs/edit-in-place.md#the-slice`).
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
  /// ``swapAndPresentJS(_:painting:)`` and ``swapJS`` resolve against their enclosing scope.
  public static let htmlArgumentName = "h"

  /// The key of the `callAsyncJavaScript` argument holding the match string ``paintJS`` and
  /// ``swapAndPresentJS(_:painting:)`` hand the page logic's `paint()`.
  public static let paintArgumentName = "s"

  /// The `callAsyncJavaScript` function body that hands the match string, ``paintArgumentName``,
  /// to the page logic's `paint()` unread.
  public static let paintJS = "window.__wolfInPlace&&window.__wolfInPlace.paint(s);"

  /// Whether a page last handed the match string `held`, `nil` for none since its kind changed or
  /// it loaded, is handed `answer`, core's string for it, `""` for none: when core answers one and
  /// it differs from `held`.
  public static func paintDue(held: String?, answer: String) -> Bool {
    !answer.isEmpty && answer != held
  }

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
  /// ``htmlArgumentName``, into the page and presents `presentation`, in one JavaScript task,
  /// then with `painting` hands the page's `paint()` the match string ``paintArgumentName``.
  ///
  /// It reads the scroll position before the swap and passes it to `present`, since the body
  /// without its slot can leave the page too short for it, and the engine then clamps the scroll.
  /// It swaps through the page's own `__wolfUpdate` with the cursor-unknown line `0`, so the swap
  /// follows nothing. It answers `1`, or the falsy `0` when either function is missing or the
  /// swap is refused, as `PreviewScrollSeam.inPlaceUpdateJS()` does.
  public static func swapAndPresentJS(_ presentation: String, painting: Bool = false) -> String {
    "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
      + "var y = window.scrollY;\n"
      + "if (!window.__wolfUpdate(\(htmlArgumentName), 0, 0)) { return 0; }\n"
      + "window.__wolfInPlace.present(\(presentation), y);\n"
      + (painting ? "window.__wolfInPlace.paint(\(paintArgumentName));\n" : "")
      + "return 1;"
  }

  /// The `callAsyncJavaScript` function body that swaps a pushed body, ``htmlArgumentName``, into
  /// a page whose window has no frame, and reapplies the page's range with the scroll position it
  /// read before the swap. It answers as ``swapAndPresentJS(_:painting:)`` does.
  public static let swapJS =
    "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
    + "var y = window.scrollY;\n"
    + "if (!window.__wolfUpdate(\(htmlArgumentName), 0, 0)) { return 0; }\n"
    + "window.__wolfInPlace.reapply(y);\n"
    + "return 1;"

  /// The script that releases the page's active range and drops its rows, and clears the ranges
  /// `paint()` painted, since `paint()` keeps its string across `deactivate()`.
  public static let deactivateJS =
    "window.__wolfInPlace&&window.__wolfInPlace.deactivate();"
    + "window.__wolfInPlace&&window.__wolfInPlace.paint('');"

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

  /// The key of the `callAsyncJavaScript` argument holding the row ``cellJS`` asks for.
  public static let rowArgumentName = "row"

  /// The key of the `callAsyncJavaScript` argument holding the column ``cellJS`` asks for.
  public static let colArgumentName = "col"

  /// The `callAsyncJavaScript` function body that answers the box of the cell at row
  /// ``rowArgumentName`` and column ``colArgumentName`` of the presented grid, as the JSON string
  /// `cell()` answers, or `"null"` without the page logic.
  public static let cellJS =
    "if (!window.__wolfInPlace) { return 'null'; }\n"
    + "return JSON.stringify(window.__wolfInPlace.cell(\(rowArgumentName), \(colArgumentName)));"

  /// The `WKScriptMessageHandler` name ``scrollScriptJS`` posts to. It differs from every other
  /// handler name on a page's content controller, where a duplicate replaces the other handler.
  public static let scrollHandlerName = "wolfPageScrolled"

  /// The document-start script that posts to ``scrollHandlerName`` at each `scroll` event of the
  /// page, at once rather than in an animation frame, which a window never shown never runs.
  public static let scrollScriptJS =
    "window.addEventListener('scroll', function () {\n"
    + "  var h = window.webkit && window.webkit.messageHandlers"
    + " && window.webkit.messageHandlers.\(scrollHandlerName);\n"
    + "  if (h) { h.postMessage(0); }\n"
    + "}, { passive: true });"

  /// The `callAsyncJavaScript` function body that answers the page's view, the string `view()`
  /// answers, or `null` without the page logic and while it answers none.
  public static let viewJS =
    "if (!window.__wolfInPlace) { return null; }\n"
    + "return window.__wolfInPlace.view();"

  /// The box of a cell of the presented grid, as the page's `cell()` answers it: CSS pixels in
  /// the page's viewport, which are its web view's points.
  public struct CellBox: Equatable {
    public let left: Double
    public let top: Double
    public let width: Double
    public let height: Double

    public init(left: Double, top: Double, width: Double, height: Double) {
      self.left = left
      self.top = top
      self.width = width
      self.height = height
    }
  }

  /// The box a page answered to ``cellJS``, as `callAsyncJavaScript` hands it over: a string
  /// holding a JSON object whose `left`, `top`, `width` and `height` are finite numbers, the last
  /// two above 0; `nil` for any other answer, such as the `"null"` of a row the page did not draw.
  public static func cellBox(answer: Any?) -> CellBox? {
    guard let text = answer as? String, let data = text.data(using: .utf8),
      let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    else { return nil }
    func number(_ key: String) -> Double? {
      guard let value = object[key] as? NSNumber, CFGetTypeID(value) != CFBooleanGetTypeID()
      else { return nil }
      let number = value.doubleValue
      return number.isFinite ? number : nil
    }
    guard let left = number("left"), let top = number("top"), let width = number("width"),
      let height = number("height"), width > 0, height > 0
    else { return nil }
    return CellBox(left: left, top: top, width: width, height: height)
  }

  /// Where a menu anchored to `cell` puts its top-left corner in a web view `viewHeight` tall:
  /// under the cell at its left edge, or under a cell at the view's nearest edge when `cell` lies
  /// above or below the view.
  public static func menuOrigin(cell: CellBox, viewHeight: Double) -> (x: Double, y: Double) {
    let top = Swift.min(Swift.max(cell.top, 0), Swift.max(viewHeight - cell.height, 0))
    return (cell.left, top + cell.height)
  }

  /// What a container's completion menu holds of its page's answers: the cell it is anchored to,
  /// as a window's grid row and column, the latest ask's token and the box answered to it.
  public struct CellAnchor {
    public private(set) var cell: (win: Int64, row: Int64, col: Int64)?
    public private(set) var held: CellBox?
    private var asked: UInt64 = 0

    public init() {}

    private init(asked: UInt64) {
      self.asked = asked
    }

    /// Anchors the menu to row `row` and column `col` of window `win`'s grid, answering the token
    /// of an ask to send when that cell differs from the one it was anchored to, whose box it
    /// drops.
    public mutating func place(win: Int64, row: Int64, col: Int64) -> UInt64? {
      if let cell, cell.win == win, cell.row == row, cell.col == col {
        return nil
      }
      cell = (win, row, col)
      held = nil
      asked += 1
      return asked
    }

    /// The token of another ask for the menu's cell, after window `win`'s page was presented a
    /// frame or scrolled: `nil` unless the menu is anchored to a cell of that window.
    public mutating func again(win: Int64) -> UInt64? {
      guard let cell, cell.win == win else { return nil }
      asked += 1
      return asked
    }

    /// Takes `answer` to the ask `token`, unless a later ask superseded it, and answers whether
    /// it took it.
    public mutating func answered(token: UInt64, answer: CellBox?) -> Bool {
      guard token == asked else { return false }
      held = answer
      return true
    }

    /// Anchors the menu nowhere, keeping the token count, so an answer to an earlier ask stays
    /// superseded.
    public mutating func clear() {
      self = CellAnchor(asked: asked)
    }
  }

  /// What a container holds of its asks for one edit-in-place page's view (``viewJS``): whether
  /// an ask is out, whether the page may answer otherwise since it went, and the answer last
  /// forwarded to core, with how many asks went and answers were forwarded, which a test counts.
  public struct ViewAsks: Equatable {
    public private(set) var asking = false
    public private(set) var stale = false
    public private(set) var forwarded: String?
    public private(set) var asks = 0
    public private(set) var forwards = 0

    public init() {}

    /// The page scrolled, was presented a frame or changed size: answers whether to send an ask
    /// now, which is when none is out.
    public mutating func want() -> Bool {
      guard !asking else {
        stale = true
        return false
      }
      asking = true
      asks += 1
      return true
    }

    /// Takes `answer` to the ask that was out, a view or `nil` for none: answers the view to
    /// forward, none for `nil` or for the answer last forwarded, and whether to ask again, since
    /// the page may answer otherwise.
    public mutating func answered(_ answer: String?) -> (forward: String?, again: Bool) {
      asking = false
      var forward: String?
      if let answer, answer != forwarded {
        forwarded = answer
        forwards += 1
        forward = answer
      }
      let again = stale
      stale = false
      return (forward, again)
    }
  }
}

// Pure rules of an edit-in-place page's frames, its pane's grid and its view, and their scripts.

import Foundation

/// How the page of an edit pane that edits in place shows its window's frames, and how the pane's
/// grid is sized in the page's cells while the pane shows its page
/// (`specs/edit-in-place.md#presenting-frames`, `specs/edit-in-place.md#the-panes-grid`).
///
/// Core builds each presentation, as `FfiInPlaceFrame.presentation()` answers it, and the page
/// logic, core's `ACTIVE_RANGE_SCRIPT`, draws it; this seam decides when a page is given one and
/// with which body, and when it is handed core's match string, and reads no cell nor string
/// (`specs/page-search.md#search-matches`). It also decides where a menu anchored to a cell of
/// the presented grid opens and which of the page's answers for that cell it holds, and which of
/// the page's answers for its view goes to core (`specs/edit-in-place.md#the-slice`), and which
/// press, drag or release the page posts asks its `hit()` next (`specs/edit-in-place.md#clicks`).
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
    /// Bring the body the frame names in, by a patch or a swap (``delivery(kept:patch:)``), and
    /// present the frame, in one script.
    case swapAndPresent
  }

  /// How a page is brought the body its window's frame names, when it shows another.
  public enum Delivery: Equatable {
    /// Hand the page core's patch, as `FfiInPlaceFrame.patch(_:)` answers it, from the body kept
    /// for the page.
    case patch(String)
    /// Swap the whole body in, with its version.
    case swap
  }

  /// How a page is brought a frame's body: by `patch`, core's patch from the body the container
  /// keeps for the page, `""` for none, when `kept` says it keeps one and core answers one, and by
  /// a swap otherwise (`specs/edit-in-place.md#presenting-frames`).
  public static func delivery(kept: Bool, patch: String) -> Delivery {
    kept && !patch.isEmpty ? .patch(patch) : .swap
  }

  /// The key of the `callAsyncJavaScript` argument holding a body's HTML: the one value
  /// ``swapAndPresentJS(_:painting:)`` and ``swapJS`` resolve against their enclosing scope.
  public static let htmlArgumentName = "h"

  /// The key of the `callAsyncJavaScript` argument holding the version of the body
  /// ``swapAndPresentJS(_:painting:)`` swaps in, which the page logic's `swap()` records.
  public static let versionArgumentName = "v"

  /// The key of the `callAsyncJavaScript` argument holding the patch, core's JSON, that
  /// ``patchAndPresentJS(_:painting:)`` hands the page logic's `patch()`.
  public static let patchArgumentName = "q"

  /// The key of the `callAsyncJavaScript` argument holding the match string ``paintJS`` and
  /// ``swapAndPresentJS(_:painting:)`` hand the page logic's `paint()`.
  public static let paintArgumentName = "s"

  /// The `callAsyncJavaScript` function body that hands the match string, ``paintArgumentName``,
  /// to the page logic's `paint()` unread.
  public static let paintJS = "window.__wolfInPlace&&window.__wolfInPlace.paint(s);"

  /// The `callAsyncJavaScript` function body that hands a preview's page the match string,
  /// ``paintArgumentName``, with the version of the body the page shows, ``versionArgumentName``,
  /// to `window.__wolfPager.paint` unread (`specs/preview-navigation.md#a-previews-page`).
  public static let pagerPaintJS = "window.__wolfPager&&window.__wolfPager.paint(s,v);"

  /// The key of the `callAsyncJavaScript` argument holding core's question about a page's
  /// raw-markup blocks, which ``readJS`` hands the page logic's `read()`.
  public static let questionArgumentName = "a"

  /// The `callAsyncJavaScript` function body that hands core's question, ``questionArgumentName``,
  /// with the version of the body the page shows, ``versionArgumentName``, to the page logic's
  /// `read()` unread, and answers what it answers: a string, or `null` when the page reads no
  /// block (`specs/raw-markup-text.md#front-ends`).
  public static let readJS = "return window.__wolfInPlace?window.__wolfInPlace.read(a,v):null;"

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
  /// follows nothing, and the body's version ``versionArgumentName``, which the page records. It
  /// answers `1`, or the falsy `0` when either function is missing or the swap is refused, as
  /// `PreviewScrollSeam.inPlaceUpdateJS()` does.
  public static func swapAndPresentJS(_ presentation: String, painting: Bool = false) -> String {
    "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
      + "var y = window.scrollY;\n"
      + "if (!window.__wolfUpdate(\(htmlArgumentName), 0, 0, \(versionArgumentName))) {"
      + " return 0; }\n"
      + "window.__wolfInPlace.present(\(presentation), y);\n"
      + (painting ? "window.__wolfInPlace.paint(\(paintArgumentName));\n" : "")
      + "return 1;"
  }

  /// The `callAsyncJavaScript` function body that patches the page to the body a frame names by
  /// the patch ``patchArgumentName`` and presents `presentation`, in one JavaScript task, with the
  /// scroll position read first, then with `painting` hands the page's `paint()` the match string
  /// ``paintArgumentName``, whether or not the page took the patch.
  ///
  /// It answers `1` when the page took the patch, `-1` when it refused it, which changes nothing,
  /// and the falsy `0` when the page logic is missing.
  public static func patchAndPresentJS(_ presentation: String, painting: Bool = false) -> String {
    "if (!window.__wolfInPlace) { return 0; }\n"
      + "var y = window.scrollY;\n"
      + "var patched = window.__wolfInPlace.patch(JSON.parse(\(patchArgumentName)));\n"
      + "if (patched) { window.__wolfInPlace.present(\(presentation), y); }\n"
      + (painting ? "window.__wolfInPlace.paint(\(paintArgumentName));\n" : "")
      + "return patched ? 1 : -1;"
  }

  /// The `callAsyncJavaScript` function body that swaps a pushed body, ``htmlArgumentName``, into
  /// a page whose window has no frame, and reapplies the page's range with the scroll position it
  /// read before the swap. It hands `__wolfUpdate` the version `null`, which swaps through the
  /// page logic and leaves the page holding no version, where an update with no version is a
  /// preview's patch. It answers as ``swapAndPresentJS(_:painting:)`` does.
  public static let swapJS =
    "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
    + "var y = window.scrollY;\n"
    + "if (!window.__wolfUpdate(\(htmlArgumentName), 0, 0, null)) { return 0; }\n"
    + "window.__wolfInPlace.reapply(y);\n"
    + "return 1;"

  /// The script that releases the page's active range and drops its rows, and clears the ranges
  /// `paint()` painted, since `paint()` keeps its string across `deactivate()`.
  public static let deactivateJS =
    "window.__wolfInPlace&&window.__wolfInPlace.deactivate();"
    + "window.__wolfInPlace&&window.__wolfInPlace.paint('');"

  /// The `callAsyncJavaScript` function body that answers the grid that fits the page's active
  /// range, or the range of a presentation the page holds back, or the content column with none
  /// (`specs/edit-in-place-page.md#the-cell`), as `[columns, rows]`, or `null` while the page
  /// logic answers none. `metrics()` answers `null` while the code face loads, and asking starts
  /// the load, so it asks again once the page sends `wolfcell`, as that load settles.
  public static let metricsJS =
    "if (!window.__wolfInPlace) { return null; }\n"
    + "var m = window.__wolfInPlace.metrics();\n"
    + "if (m === null) {\n"
    + "  await new Promise(function (settled) {\n"
    + "    window.addEventListener('wolfcell', settled, { once: true });\n"
    + "  });\n"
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

  /// The `WKScriptMessageHandler` name ``gridScriptJS`` posts to. It differs from every other
  /// handler name on a page's content controller, where a duplicate replaces the other handler.
  public static let gridHandlerName = "wolfPageGrid"

  /// The document-start script that posts to ``gridHandlerName`` the grid that fits the page's
  /// active range, `[columns, rows]` as ``metricsJS`` answers it, at each `wolfgrid` the page
  /// logic sends when the columns that fit its slot change
  /// (`specs/edit-in-place.md#the-panes-grid`).
  public static let gridScriptJS =
    "window.addEventListener('wolfgrid', function () {\n"
    + "  var logic = window.__wolfInPlace;\n"
    + "  var m = logic ? logic.metrics() : null;\n"
    + "  var h = window.webkit && window.webkit.messageHandlers"
    + " && window.webkit.messageHandlers.\(gridHandlerName);\n"
    + "  if (m && h) { h.postMessage([m.columns, m.rows]); }\n"
    + "});"

  /// The `callAsyncJavaScript` function body that answers the page's view, the string `view()`
  /// answers, or `null` without the page logic and while it answers none.
  public static let viewJS =
    "if (!window.__wolfInPlace) { return null; }\n"
    + "return window.__wolfInPlace.view();"

  /// The script that hands a preview's page `presentation`, core's JSON for its window's pager,
  /// which runs its keys and follows its scratch's cursor
  /// (`specs/preview-navigation.md#the-cursor-and-the-page`). The JSON is written in unchanged,
  /// as the JavaScript expression it is.
  public static func pagerJS(_ presentation: String) -> String {
    "window.__wolfPager&&window.__wolfPager.present(\(presentation));"
  }

  /// The `callAsyncJavaScript` function body that answers a preview page's view, the string
  /// `window.__wolfPager.view()` answers (`specs/preview-navigation.md#the-view`), or `null`
  /// without the page logic and while it answers none.
  public static let pagerViewJS =
    "if (!window.__wolfPager) { return null; }\n"
    + "return window.__wolfPager.view();"

  /// The box of a cell of the presented grid in its web view's points: the CSS pixels in the
  /// page's viewport that the page's `cell()` answers, times the web view's `pageZoom`.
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

  /// The box a page drawn at `zoom` answered to ``cellJS``, as `callAsyncJavaScript` hands it
  /// over: a string holding a JSON object whose `left`, `top`, `width` and `height` are finite
  /// numbers, the last two above 0, each times `zoom`; `nil` for any other answer, such as the
  /// `"null"` of a row the page did not draw. A `zoom` that is not finite and positive reads as 1.
  public static func cellBox(answer: Any?, zoom: Double = 1) -> CellBox? {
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
    let by = zoom.isFinite && zoom > 0 ? zoom : 1
    return CellBox(left: left * by, top: top * by, width: width * by, height: height * by)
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

  /// What a container holds of its asks for one page's view, an edit-in-place page's
  /// (``viewJS``) or a preview's (``pagerViewJS``): whether an ask is out, whether the page may
  /// answer otherwise since it went, and the answer last forwarded to core, with how many asks
  /// went and answers were forwarded, which a test counts.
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

  /// The `WKScriptMessageHandler` name ``mouseScriptJS`` posts to. It differs from every other
  /// handler name on a page's content controller, where a duplicate replaces the other handler.
  public static let mouseHandlerName = "wolfPageMouse"

  /// The document-start script that posts each press, drag and release of the primary button over
  /// the page to ``mouseHandlerName`` at once, in the capture phase, as ``pageMouse(_:)`` decodes
  /// it. A drag is a move with the button held after a press it posted, to a point other than the
  /// last it posted, and each event carries that press's click count
  /// (`specs/edit-in-place.md#clicks`).
  public static let mouseScriptJS =
    "(function () {\n"
    + "  var held = false;\n"
    + "  var clicks = 1;\n"
    + "  var at = null;\n"
    + "  var post = function (a, e) {\n"
    + "    at = [e.clientX, e.clientY];\n"
    + "    var h = window.webkit && window.webkit.messageHandlers"
    + " && window.webkit.messageHandlers.\(mouseHandlerName);\n"
    + "    if (h) {\n"
    + "      h.postMessage({ a: a, x: e.clientX, y: e.clientY, n: clicks, c: e.ctrlKey,"
    + " s: e.shiftKey, o: e.altKey });\n"
    + "    }\n"
    + "  };\n"
    + "  document.addEventListener('mousedown', function (e) {\n"
    + "    if (e.button !== 0) { return; }\n"
    + "    held = true;\n"
    + "    clicks = e.detail;\n"
    + "    post(\(MouseAction.press.rawValue), e);\n"
    + "  }, true);\n"
    + "  document.addEventListener('mousemove', function (e) {\n"
    + "    if (at && e.clientX === at[0] && e.clientY === at[1]) { return; }\n"
    + "    if (held && (e.buttons & 1)) { post(\(MouseAction.drag.rawValue), e); }\n"
    + "  }, true);\n"
    + "  document.addEventListener('mouseup', function (e) {\n"
    + "    if (e.button !== 0 || !held) { return; }\n"
    + "    held = false;\n"
    + "    post(\(MouseAction.release.rawValue), e);\n"
    + "  }, true);\n"
    + "})();"

  /// A press, a drag or a release of the primary button over a page, at a point in its viewport's
  /// coordinates, as ``mouseScriptJS`` posts it.
  public struct PageMouse: Equatable {
    /// Which of the three it is.
    public let action: MouseAction
    /// The point's left offset, in CSS pixels.
    public let x: Double
    /// The point's top offset, in CSS pixels.
    public let y: Double
    /// The click count of the press this event belongs to: `2` for a double click.
    public let clicks: UInt32
    /// Whether Control was held.
    public let ctrl: Bool
    /// Whether Shift was held.
    public let shift: Bool
    /// Whether Option was held.
    public let alt: Bool

    public init(
      action: MouseAction, x: Double, y: Double, clicks: UInt32, ctrl: Bool, shift: Bool,
      alt: Bool
    ) {
      self.action = action
      self.x = x
      self.y = y
      self.clicks = clicks
      self.ctrl = ctrl
      self.shift = shift
      self.alt = alt
    }
  }

  /// The event ``mouseScriptJS`` posted as `body`, a message's body, or `nil` for a body of any
  /// other shape, which asks nothing.
  public static func pageMouse(_ body: Any?) -> PageMouse? {
    guard let object = body as? [String: Any],
      let a = object["a"] as? NSNumber, let action = MouseAction(rawValue: a.uint8Value),
      let x = object["x"] as? NSNumber, let y = object["y"] as? NSNumber,
      let n = object["n"] as? NSNumber, let ctrl = object["c"] as? Bool,
      let shift = object["s"] as? Bool, let alt = object["o"] as? Bool
    else { return nil }
    return PageMouse(
      action: action, x: x.doubleValue, y: y.doubleValue, clicks: UInt32(clamping: n.intValue),
      ctrl: ctrl, shift: shift, alt: alt)
  }

  /// The key of the `callAsyncJavaScript` argument holding the left offset ``hitJS`` asks about.
  public static let xArgumentName = "x"

  /// The key of the `callAsyncJavaScript` argument holding the top offset ``hitJS`` asks about.
  public static let yArgumentName = "y"

  /// The `callAsyncJavaScript` function body that answers what the page draws at the point
  /// ``xArgumentName``, ``yArgumentName`` of its viewport, the string `hit()` answers, or `null`
  /// without the page logic and while it answers none.
  public static let hitJS =
    "if (!window.__wolfInPlace) { return null; }\n"
    + "return window.__wolfInPlace.hit(\(xArgumentName), \(yArgumentName));"

  /// What a container holds of its asks of one edit-in-place page's `hit()` (``hitJS``): whether
  /// an ask is out, and the events posted since, in order, which wait for it, with how many asks
  /// went, which a test counts.
  ///
  /// A drag posted while a drag waits last takes its place, since `hit()` on rendered text takes
  /// longer the longer the page; no press or release is dropped, since core's gesture needs both.
  /// See notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-press-on-the-page
  public struct HitAsks: Equatable {
    public private(set) var asking = false
    public private(set) var waiting: [PageMouse] = []
    public private(set) var asks = 0

    public init() {}

    /// The page posted `mouse`: answers it to ask about now, when no ask is out, and otherwise
    /// keeps it waiting.
    public mutating func add(_ mouse: PageMouse) -> PageMouse? {
      guard asking else {
        asking = true
        asks += 1
        return mouse
      }
      if mouse.action == .drag, waiting.last?.action == .drag {
        waiting[waiting.count - 1] = mouse
      } else {
        waiting.append(mouse)
      }
      return nil
    }

    /// The ask that was out is answered: answers the event that waits first, to ask about next,
    /// or `nil` when none waits.
    public mutating func answered() -> PageMouse? {
      guard !waiting.isEmpty else {
        asking = false
        return nil
      }
      asks += 1
      return waiting.removeFirst()
    }
  }
}

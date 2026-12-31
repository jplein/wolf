// When an edit-in-place page is presented a frame or asked its grid or its view, the scripts that
// do it, and where a menu anchored to a cell of the presented grid opens.

import Foundation
import XCTest

@testable import WolfKeyMap

/// `PagePresentationSeam`: the step a wake takes for a page whose window has a frame, the focus a
/// presentation carries, when a page is asked its grid and what is sent of its answer, the scripts
/// that tell the page, the box a page's answer for a cell decodes to, and where a menu anchored
/// to a cell of the presented grid opens and which of the page's answers it holds, and when a
/// page is asked its view and which answer goes to core, and which press, drag or release the
/// page posts asks its `hit()` next, and under which name the page posts its grid. Whether the
/// page draws what it is given is the question of `EditInPlaceFrameTests` in `WolfMacOSTests`,
/// and what core does with a view that of `EditInPlaceScrollTests`.
///
/// | ID | Test |
/// | --- | --- |
/// | PP1 | `testAPageShowingAnotherBodySwapsAndPresents` |
/// | PP2 | `testAPageShowingTheNamedBodyPresentsOnlyAChange` |
/// | PP3 | `testAPaneIsFocusedOnlyAsTheActivePaneOfAKeyWindow` |
/// | PP4 | `testAPageIsAskedItsGridWhenItsShapeChanged` |
/// | PP5 | `testAnAnswerDecodesToAGridOfWholeCells` |
/// | PP6 | `testAGridIsSentOnlyWhenTheAnswerDiffersFromTheLastSent` |
/// | PP7 | `testTheScriptsPresentSwapAndAskThroughThePageLogic` |
/// | PP8 | `testAMenuOpensUnderItsCellOrACellAtTheViewsNearestEdge` |
/// | PP9 | `testOnlyTheLatestAskForTheMenusCellIsTaken` |
/// | PP10 | `testACellAnswerDecodesOnlyToAFiniteBoxWithASize` |
/// | PP11 | `testAPageIsAskedItsViewOnceAtATime` |
/// | PP12 | `testAViewIsForwardedUnlessNoneOrTheLastForwarded` |
/// | PP13 | `testThePageScrollChannelPostsUnderAnUnsharedName` |
/// | PP14 | `testAPageIsHandedAMatchStringOnlyWhenOneDiffersFromTheOneItHolds` |
/// | PP15 | `testThePaintScriptsHandTheStringToThePageLogic` |
/// | PP16 | `testThePagePressChannelPostsUnderAnUnsharedName` |
/// | PP17 | `testAPostedPressDecodesAndAnyOtherBodyDecodesToNil` |
/// | PP18 | `testOneHitAskIsOutAndADragWaitingLastGivesWayToTheNext` |
/// | PP19 | `testThePageGridChannelPostsTheGridUnderAnUnsharedName` |
/// | PP20 | `testACellAnswerIsInTheViewsPointsAtItsZoom` |
/// | PK1 | `testAFramesBodyComesByAPatchOnlyFromAKeptBodyWithOne` |
/// | PK2 | `testThePatchScriptPatchesThenPresentsAndPaintsInOneBody` |
final class PagePresentationSeamTests: XCTestCase {

  /// The shape the grid cases start from.
  private let shape = PagePresentationSeam.PageShape(
    width: 480, height: 640, rootStyle: "--wolf-cap: 80ch")

  /// The window whose grid the menu cases anchor the menu to.
  private let win: Int64 = 1000

  /// Another window.
  private let otherWin: Int64 = 1001

  /// The height of the web view the menu cases place a menu in.
  private let viewHeight = 600.0

  /// A cell's box in the view, 20 tall, at `top`.
  private func cell(top: Double) -> PagePresentationSeam.CellBox {
    PagePresentationSeam.CellBox(left: 37.5, top: top, width: 8.5, height: 20)
  }

  // MARK: - PP1

  /// PP1. A page showing another body than the frame names, or one with no body recorded, is
  /// swapped to the named body and presented, whatever it was presented before.
  func testAPageShowingAnotherBodySwapsAndPresents() {
    XCTAssertEqual(
      PagePresentationSeam.step(
        shownVersion: 3, presented: "p", namedVersion: 4, presentation: "p"),
      .swapAndPresent,
      "a page showing body 3 while the frame names body 4 must swap and present, though the"
        + " presentation is the one it was given: .none leaves the old body under the new range,"
        + " .present draws the new range on it")
    XCTAssertEqual(
      PagePresentationSeam.step(
        shownVersion: nil, presented: "p", namedVersion: 4, presentation: "p"),
      .swapAndPresent,
      "a page with no body recorded must swap and present, since it may show any body")
  }

  // MARK: - PP2

  /// PP2. A page showing the named body is presented only when the presentation differs from
  /// the one it was given, or when it was given none.
  func testAPageShowingTheNamedBodyPresentsOnlyAChange() {
    let cases: [(presented: String?, presentation: String, want: PagePresentationSeam.Step)] = [
      ("a", "a", .none), ("a", "b", .present), (nil, "a", .present),
    ]
    for c in cases {
      XCTAssertEqual(
        PagePresentationSeam.step(
          shownVersion: 4, presented: c.presented, namedVersion: 4, presentation: c.presentation),
        c.want,
        "a page showing the named body 4, given \(String(describing: c.presented)) before and"
          + " \(c.presentation) now, must take \(c.want): a present of an unchanged presentation"
          + " redraws for nothing, and none for a changed one leaves the page stale")
    }
  }

  // MARK: - PP3

  /// PP3. A pane is focused for its presentation only as the active pane of a key window.
  func testAPaneIsFocusedOnlyAsTheActivePaneOfAKeyWindow() {
    let cases: [(key: Bool, pane: PaneId?, active: PaneId?, want: Bool)] = [
      (true, 1, 1, true), (false, 1, 1, false), (true, 1, 2, false), (true, nil, nil, false),
    ]
    for c in cases {
      XCTAssertEqual(
        PagePresentationSeam.isFocused(windowIsKey: c.key, pane: c.pane, activePane: c.active),
        c.want,
        "a window key \(c.key), pane \(String(describing: c.pane)) and active pane"
          + " \(String(describing: c.active)) must read focused \(c.want): focused needs a key"
          + " window, a pane, and that pane active")
    }
  }

  // MARK: - PP4

  /// PP4. A page is asked its grid when it was never asked since it loaded, or when its width,
  /// its height or its root style differs from the shape it was last asked at.
  func testAPageIsAskedItsGridWhenItsShapeChanged() {
    typealias Shape = PagePresentationSeam.PageShape
    let cases: [(asked: Shape?, what: String, want: Bool)] = [
      (nil, "never asked", true),
      (shape, "asked at the same shape", false),
      (Shape(width: 481, height: 640, rootStyle: shape.rootStyle), "asked at another width", true),
      (Shape(width: 480, height: 641, rootStyle: shape.rootStyle), "asked at another height", true),
      (
        Shape(width: 480, height: 640, rootStyle: "--wolf-cap: none"), "asked at another style",
        true
      ),
    ]
    for c in cases {
      XCTAssertEqual(
        PagePresentationSeam.needsAsk(shape, asked: c.asked), c.want,
        "a page \(c.what) must \(c.want ? "" : "not ")be asked its grid: an ask missed leaves the"
          + " grid at a size the page no longer answers, and an ask repeated reads the same")
    }
  }

  // MARK: - PP5

  /// PP5. An answer decodes to a grid only as two whole numbers from 1 to `UInt16.max`, as
  /// `callAsyncJavaScript` hands over a JavaScript array of numbers.
  func testAnAnswerDecodesToAGridOfWholeCells() {
    let number = { (value: Double) in NSNumber(value: value) }
    XCTAssertEqual(
      PagePresentationSeam.gridSize(answer: [number(80), number(40)] as NSArray),
      PagePresentationSeam.GridSize(cols: 80, rows: 40),
      "the answer [80, 40] must decode to 80 columns and 40 rows")
    let refused: [(answer: Any?, what: String)] = [
      ([number(80.5), number(40)] as NSArray, "a fraction of a cell"),
      ([number(0), number(40)] as NSArray, "no columns"),
      ([number(70000), number(40)] as NSArray, "more columns than a grid takes"),
      ([number(80)] as NSArray, "one number"),
      ([number(80), number(40), number(1)] as NSArray, "three numbers"),
      (["80" as NSString, number(40)] as NSArray, "a string"),
      (NSNull(), "a page's null"),
      (nil, "no answer"),
    ]
    for c in refused {
      XCTAssertNil(
        PagePresentationSeam.gridSize(answer: c.answer),
        "an answer of \(c.what), \(String(describing: c.answer)), must decode to no grid, so"
          + " the grid keeps its size")
    }
  }

  // MARK: - PP6

  /// PP6. A grid is sent only when the page answered one that differs from the size last sent,
  /// or when none was sent.
  func testAGridIsSentOnlyWhenTheAnswerDiffersFromTheLastSent() {
    typealias Size = PagePresentationSeam.GridSize
    let answer = Size(cols: 80, rows: 40)
    let cases: [(answer: Size?, lastSent: Size?, want: Size?)] = [
      (nil, answer, nil), (answer, answer, nil), (answer, nil, answer),
      (answer, Size(cols: 81, rows: 40), answer),
    ]
    for c in cases {
      XCTAssertEqual(
        PagePresentationSeam.resize(answer: c.answer, lastSent: c.lastSent), c.want,
        "an answer \(String(describing: c.answer)) after \(String(describing: c.lastSent)) was"
          + " last sent must send \(String(describing: c.want)), nil meaning nothing: a size"
          + " not sent leaves the grid in the native cells, and one sent again resizes for nothing")
    }
  }

  // MARK: - PP7

  /// PP7. The scripts present, swap and present, swap alone, release, and ask the grid and a
  /// cell's box through the page logic, and the swaps read the scroll position before the swap
  /// and pass it on.
  func testTheScriptsPresentSwapAndAskThroughThePageLogic() {
    XCTAssertEqual(
      PagePresentationSeam.htmlArgumentName, "h",
      "the swaps' HTML argument name is the key their caller's arguments use")
    XCTAssertEqual(
      PagePresentationSeam.versionArgumentName, "v",
      "the swap and present's version argument name is the key its caller's arguments use")
    XCTAssertEqual(
      PagePresentationSeam.presentJS("{\"a\":1}"),
      "window.__wolfInPlace&&window.__wolfInPlace.present({\"a\":1});",
      "the present script must pass core's JSON to the page logic's present unchanged, with no"
        + " position, so the page holds the scroll it has")
    XCTAssertEqual(
      PagePresentationSeam.swapAndPresentJS("P"),
      "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "if (!window.__wolfUpdate(h, 0, 0, v)) { return 0; }\n"
        + "window.__wolfInPlace.present(P, y);\n"
        + "return 1;",
      "the swap and present must read the scroll before the swap, swap through __wolfUpdate with"
        + " no cursor and the body's version and present with the position it read, in one body. A"
        + " present with no position holds the scroll a shorter page clamped, and a swap with no"
        + " version leaves the page holding no body a patch can lead from")
    XCTAssertEqual(
      PagePresentationSeam.swapJS,
      "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "if (!window.__wolfUpdate(h, 0, 0, null)) { return 0; }\n"
        + "window.__wolfInPlace.reapply(y);\n"
        + "return 1;",
      "the swap of a page with no frame must read the scroll before the swap, hand __wolfUpdate"
        + " the version null, which swaps through the page logic where an update with no version"
        + " is a preview's patch, and reapply with the scroll it read")
    XCTAssertEqual(
      PagePresentationSeam.deactivateJS,
      "window.__wolfInPlace&&window.__wolfInPlace.deactivate();"
        + "window.__wolfInPlace&&window.__wolfInPlace.paint('');",
      "the release script must call the page logic's deactivate, then its paint with the empty"
        + " string, which clears the ranges it painted: paint keeps its string across deactivate")
    XCTAssertEqual(
      PagePresentationSeam.metricsJS,
      "if (!window.__wolfInPlace) { return null; }\n"
        + "var m = window.__wolfInPlace.metrics();\n"
        + "if (m === null) {\n"
        + "  await new Promise(function (settled) {\n"
        + "    window.addEventListener('wolfcell', settled, { once: true });\n"
        + "  });\n"
        + "  m = window.__wolfInPlace.metrics();\n"
        + "}\n"
        + "return m === null ? null : [m.columns, m.rows];",
      "the ask must answer the page logic's columns and rows, asking again once the page sends"
        + " wolfcell when the first answer is null")
    XCTAssertEqual(
      [PagePresentationSeam.rowArgumentName, PagePresentationSeam.colArgumentName], ["row", "col"],
      "the cell ask's argument names are the keys its caller's arguments use")
    XCTAssertEqual(
      PagePresentationSeam.cellJS,
      "if (!window.__wolfInPlace) { return 'null'; }\n"
        + "return JSON.stringify(window.__wolfInPlace.cell(row, col));",
      "the cell ask must answer the page logic's cell(row, col) as a JSON string, and the string"
        + " null without the page logic, as cellBox(answer:) decodes it")
  }

  // MARK: - PP8

  /// PP8. A menu anchored to a cell opens under it at its left edge, and under a cell on the
  /// view's top or bottom row when the cell lies above or below the view.
  func testAMenuOpensUnderItsCellOrACellAtTheViewsNearestEdge() {
    let cases: [(top: Double, want: Double, place: String)] = [
      (100, 120, "inside the view, under the cell"),
      (-50, 20, "above the view, under a cell on the view's top row"),
      (590, viewHeight, "below the view, under a cell on the view's bottom row"),
    ]
    for c in cases {
      let box = cell(top: c.top)
      let origin = PagePresentationSeam.menuOrigin(cell: box, viewHeight: viewHeight)
      XCTAssertEqual(
        [origin.x, origin.y], [box.left, c.want],
        "a menu anchored to the cell \(box) in a view \(viewHeight) tall must open \(c.place), at"
          + " the cell's left edge; left is menuOrigin's [x, y], right the wanted one")
    }
  }

  // MARK: - PP9

  /// PP9. The menu asks when its cell changes and when its window's page is presented or
  /// scrolled, takes only the latest ask's answer, drops the box of a cell it left, and keeps an
  /// earlier ask superseded across a clear.
  func testOnlyTheLatestAskForTheMenusCellIsTaken() {
    let boxed = cell(top: 100)
    var anchor = PagePresentationSeam.CellAnchor()
    let first = anchor.place(win: win, row: 3, col: 4)
    XCTAssertNotNil(
      first,
      "anchoring the menu to a cell it was not anchored to must answer an ask's token; nil means"
        + " the menu never asks the page where its cell is")
    XCTAssertNil(
      anchor.place(win: win, row: 3, col: 4),
      "anchoring the menu to the cell it is anchored to must ask nothing; a token asks the page"
        + " again on every placement, each answer re-placing the menu")
    let second = anchor.again(win: win)
    XCTAssertTrue(
      second != nil && second != first,
      "a present or scroll of the anchored window's page must answer a fresh token; it answered"
        + " \(String(describing: second)) after \(String(describing: first))")
    XCTAssertFalse(
      anchor.answered(token: first ?? 0, answer: boxed),
      "the answer to the ask \(String(describing: first)), which the ask"
        + " \(String(describing: second)) superseded, must be refused; taking it places the menu"
        + " at a cell of a frame the page has since replaced")
    XCTAssertNil(
      anchor.held,
      "a refused answer must leave no box held; it holds \(String(describing: anchor.held))")
    XCTAssertTrue(
      anchor.answered(token: second ?? 0, answer: boxed),
      "the answer to the latest ask \(String(describing: second)) must be taken; refusing it"
        + " leaves the menu hidden")
    XCTAssertEqual(
      anchor.held, boxed,
      "the latest ask's answer must be held for the cell the menu is anchored to")
    XCTAssertTrue(
      anchor.cell.map { $0 == (win, 3, 4) } ?? false,
      "the menu must stay anchored to window \(win)'s row 3, col 4; it is anchored to"
        + " \(String(describing: anchor.cell))")
    XCTAssertNil(
      anchor.again(win: otherWin),
      "a present or scroll of window \(otherWin)'s page must ask nothing while the menu is"
        + " anchored in window \(win); a token supersedes the anchored window's ask with one of"
        + " another page")

    let third = anchor.place(win: win, row: 3, col: 5)
    XCTAssertTrue(
      third != nil && anchor.held == nil,
      "anchoring the menu to another cell must ask and drop the box held for the last; it"
        + " answered \(String(describing: third)) and holds \(String(describing: anchor.held)),"
        + " which places the menu at the old cell's box")
    let fourth = anchor.again(win: win)
    XCTAssertNotNil(fourth, "a present or scroll of the anchored window's page must ask again")
    XCTAssertFalse(
      anchor.answered(token: third ?? 0, answer: boxed),
      "the ask \(String(describing: fourth)) after the ask \(String(describing: third)) must"
        + " supersede it, so the earlier answer is refused")
    XCTAssertTrue(
      anchor.answered(token: fourth ?? 0, answer: boxed) && anchor.held == boxed,
      "the answer to the latest ask \(String(describing: fourth)) must be taken and held; held is"
        + " \(String(describing: anchor.held))")

    anchor.clear()
    XCTAssertTrue(
      anchor.cell == nil && anchor.held == nil,
      "a cleared anchor must hold no cell and no box; it holds \(String(describing: anchor.cell))"
        + " and \(String(describing: anchor.held))")
    XCTAssertNil(
      anchor.again(win: win),
      "a present or scroll must ask nothing while the menu is anchored nowhere")
    let fifth = anchor.place(win: win, row: 3, col: 4)
    let earlier = [first, second, third, fourth]
    XCTAssertTrue(
      fifth != nil && !earlier.contains(fifth),
      "after a clear, anchoring the menu must answer a token none of the earlier asks had; it"
        + " answered \(String(describing: fifth)) after \(earlier)")
    for token in earlier {
      XCTAssertFalse(
        anchor.answered(token: token ?? 0, answer: boxed) || anchor.held != nil,
        "after a clear and a new ask \(String(describing: fifth)), the answer to the earlier ask"
          + " \(String(describing: token)) must be refused; it was taken, or a box is held:"
          + " \(String(describing: anchor.held))")
    }
  }

  // MARK: - PP10

  /// PP10. A page's answer to `cellJS` decodes to a box only as a JSON object of four finite
  /// numbers whose width and height are above 0, as `callAsyncJavaScript` hands over the string
  /// it answers. The string `null`, no string, a field that is no number and a field that is not
  /// finite decode to none, and so does a box with no width or no height.
  ///
  /// `JSON.stringify` writes a non-finite number as `null`, so a page's answer reaches the
  /// finiteness check only through a number Foundation's parser reads as one; the test checks, as
  /// a premise, that it reads `-1e999` as minus infinity.
  func testACellAnswerDecodesOnlyToAFiniteBoxWithASize() {
    XCTAssertEqual(
      PagePresentationSeam.cellBox(
        answer: "{\"left\":37.5,\"top\":-12,\"width\":8.5,\"height\":20}"),
      PagePresentationSeam.CellBox(left: 37.5, top: -12, width: 8.5, height: 20),
      "the answer {left 37.5, top -12, width 8.5, height 20} must decode to that box, a top above"
        + " the view included")

    let overflow = "{\"left\":-1e999,\"top\":0,\"width\":8.5,\"height\":20}"
    let decoded = (try? JSONSerialization.jsonObject(with: Data(overflow.utf8))) as? [String: Any]
    guard let left = decoded?["left"] as? NSNumber, !left.doubleValue.isFinite else {
      XCTFail(
        "premise: JSONSerialization must read -1e999 as a number that is not finite, or no answer"
          + " reaches cellBox's finiteness check; it read \(String(describing: decoded))")
      return
    }

    let refused: [(answer: Any?, what: String)] = [
      ("null" as NSString, "the string null, a row the page did not draw"),
      (NSNull(), "a null, no string"),
      (nil, "no answer, a failed ask"),
      (
        "{\"left\":null,\"top\":0,\"width\":8.5,\"height\":20}" as NSString,
        "a left of null, as JSON.stringify writes a number that is not finite"
      ),
      (overflow as NSString, "a left that is minus infinity"),
      ("{\"left\":0,\"top\":0,\"width\":0,\"height\":20}" as NSString, "no width"),
      ("{\"left\":0,\"top\":0,\"width\":8.5,\"height\":0}" as NSString, "no height"),
    ]
    for c in refused {
      XCTAssertNil(
        PagePresentationSeam.cellBox(answer: c.answer),
        "an answer of \(c.what), \(String(describing: c.answer)), must decode to no box, which"
          + " hides the menu rather than placing it at a box the page never drew")
    }
  }

  // MARK: - PP11

  /// PP11. A page is asked its view only while no ask of it is out, and once that ask is
  /// answered it is asked again only when another was wanted meanwhile.
  func testAPageIsAskedItsViewOnceAtATime() {
    var asks = PagePresentationSeam.ViewAsks()
    XCTAssertTrue(
      asks.want(), "a page with no ask out must be asked; false means a scroll is never answered")
    XCTAssertFalse(
      asks.want(),
      "a page with an ask out must not be asked again; true sends an ask per scroll event, an"
        + " unbounded stream")
    XCTAssertTrue(
      asks.answered("a").again,
      "an answer after an ask was wanted meanwhile must ask again, since the page may answer"
        + " otherwise; false leaves core the view from before the last scroll")
    XCTAssertTrue(asks.want(), "premise: the ask that follows must go, none being out")
    XCTAssertFalse(
      asks.answered("a").again,
      "an answer with no ask wanted meanwhile must not ask again; true asks for ever")
    XCTAssertEqual(
      asks.asks, 2,
      "two asks went, the second want() refused; left is the asks counted")
  }

  // MARK: - PP12

  /// PP12. An answer is forwarded to core unless it is `nil` or the answer last forwarded.
  func testAViewIsForwardedUnlessNoneOrTheLastForwarded() {
    var asks = PagePresentationSeam.ViewAsks()
    let cases: [(answer: String?, forward: String?, what: String)] = [
      ("a", "a", "a first answer"),
      ("a", nil, "a repeat of the answer last forwarded"),
      ("b", "b", "another answer"),
      (nil, nil, "no answer"),
      ("b", nil, "the answer last forwarded, after no answer"),
    ]
    for c in cases {
      XCTAssertTrue(asks.want(), "premise: an ask must go before \(c.what), none being out")
      XCTAssertEqual(
        asks.answered(c.answer).forward, c.forward,
        "\(c.what), \(String(describing: c.answer)), must forward"
          + " \(String(describing: c.forward)), nil meaning nothing: a repeat forwarded sends"
          + " core a stream with no end, and a change dropped leaves the slice where it was")
    }
    XCTAssertEqual(
      asks.forwarded, "b",
      "no answer must leave the answer last forwarded as it was; left is the one held")
    XCTAssertEqual(asks.forwards, 2, "two answers were forwarded; left is the count")
  }

  // MARK: - PP13

  /// PP13. The page's scroll posts under a name of its own on the content controller every page
  /// handler shares, and the scripts post to it and ask the page logic's `view()`.
  func testThePageScrollChannelPostsUnderAnUnsharedName() {
    let name = PagePresentationSeam.scrollHandlerName
    for other in [
      PreviewSeam.clickFocusHandlerName, PreviewScrollSeam.stateHandlerName,
      PreviewCopySeam.selectionHandlerName,
    ] {
      XCTAssertNotEqual(
        name, other,
        "the page's scroll channel shares one WKUserContentController with \(other), where a"
          + " duplicate name replaces the other handler and kills a channel with no error")
    }
    XCTAssertTrue(
      PagePresentationSeam.scrollScriptJS.contains("window.webkit.messageHandlers.\(name)"),
      "the scroll script must post to window.webkit.messageHandlers.\(name); it reads"
        + " \(PagePresentationSeam.scrollScriptJS.debugDescription)")
    XCTAssertTrue(
      PagePresentationSeam.viewJS.contains("window.__wolfInPlace.view()"),
      "the view ask must answer the page logic's view(); it reads"
        + " \(PagePresentationSeam.viewJS.debugDescription)")
  }

  // MARK: - PP14

  /// PP14. A page is handed core's match string only when core answers one and it differs from
  /// the string the page was last handed.
  func testAPageIsHandedAMatchStringOnlyWhenOneDiffersFromTheOneItHolds() {
    let cases: [(held: String?, answer: String, due: Bool, what: String)] = [
      (nil, "", false, "no answer to a page handed none since it loaded"),
      ("A", "A", false, "the string the page holds"),
      ("A", "B", true, "another string than the page holds"),
      (nil, "A", true, "a string to a page handed none since it loaded"),
    ]
    for c in cases {
      XCTAssertEqual(
        PagePresentationSeam.paintDue(held: c.held, answer: c.answer), c.due,
        "\(c.what), held \(String(describing: c.held)) and answered \(c.answer.debugDescription),"
          + " must answer \(c.due): a string handed again repaints on every wake, and an empty"
          + " one handed over clears ranges core still holds")
    }
  }

  // MARK: - PP15

  /// PP15. The paint script hands its argument to the page logic's `paint`, and the swap that
  /// presents paints in the same body only when asked.
  func testThePaintScriptsHandTheStringToThePageLogic() {
    XCTAssertEqual(
      PagePresentationSeam.paintArgumentName, "s",
      "the paint scripts' string argument name is the key their caller's arguments use")
    XCTAssertEqual(
      PagePresentationSeam.paintJS, "window.__wolfInPlace&&window.__wolfInPlace.paint(s);",
      "the paint script must hand its argument, unread, to the page logic's paint")
    XCTAssertEqual(
      PagePresentationSeam.swapAndPresentJS("P", painting: true),
      "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "if (!window.__wolfUpdate(h, 0, 0, v)) { return 0; }\n"
        + "window.__wolfInPlace.present(P, y);\n"
        + "window.__wolfInPlace.paint(s);\n"
        + "return 1;",
      "the swap that presents and paints must paint after the present, in the same body, so no"
        + " frame shows the swapped body without its ranges")
    XCTAssertEqual(
      PagePresentationSeam.swapAndPresentJS("P"),
      "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "if (!window.__wolfUpdate(h, 0, 0, v)) { return 0; }\n"
        + "window.__wolfInPlace.present(P, y);\n"
        + "return 1;",
      "the swap that presents without painting must hold no paint call")
  }

  // MARK: - PP16

  /// PP16. The page's presses post under a name of their own on the content controller every
  /// page handler shares, and the ask of `hit()` passes its two arguments to the page logic.
  func testThePagePressChannelPostsUnderAnUnsharedName() {
    let name = PagePresentationSeam.mouseHandlerName
    for other in [
      PreviewSeam.clickFocusHandlerName, PreviewScrollSeam.stateHandlerName,
      PreviewCopySeam.selectionHandlerName, PagePresentationSeam.scrollHandlerName,
    ] {
      XCTAssertNotEqual(
        name, other,
        "the page's press channel shares one WKUserContentController with \(other), where a"
          + " duplicate name replaces the other handler and kills a channel with no error")
    }
    XCTAssertTrue(
      PagePresentationSeam.mouseScriptJS.contains("window.webkit.messageHandlers.\(name)"),
      "the press script must post to window.webkit.messageHandlers.\(name); it reads"
        + " \(PagePresentationSeam.mouseScriptJS.debugDescription)")
    XCTAssertEqual(
      [PagePresentationSeam.xArgumentName, PagePresentationSeam.yArgumentName], ["x", "y"],
      "the hit ask's argument names are the keys its caller's arguments use")
    XCTAssertEqual(
      PagePresentationSeam.hitJS,
      "if (!window.__wolfInPlace) { return null; }\n"
        + "return window.__wolfInPlace.hit(x, y);",
      "the hit ask must answer the page logic's hit(x, y) at its two arguments, and null without"
        + " the page logic, which core reads as a press on nothing")
  }

  // MARK: - PP17

  /// PP17. A body of the shape the press script posts decodes to its event, and a body of any
  /// other shape to `nil`, which asks nothing. The bodies are dictionaries of `NSNumber`s, as
  /// WebKit hands over a posted object.
  func testAPostedPressDecodesAndAnyOtherBodyDecodesToNil() {
    let posted: [String: Any] = [
      "a": NSNumber(value: 1), "x": NSNumber(value: 10.5), "y": NSNumber(value: 20),
      "n": NSNumber(value: 2), "c": NSNumber(value: false), "s": NSNumber(value: true),
      "o": NSNumber(value: false),
    ]
    XCTAssertEqual(
      PagePresentationSeam.pageMouse(posted as NSDictionary),
      PagePresentationSeam.PageMouse(
        action: .release, x: 10.5, y: 20, clicks: 2, ctrl: false, shift: true, alt: false),
      "the body \(posted) must decode to a release at (10.5, 20) of a double click with Shift"
        + " held; another action sends core another gesture step, and nil drops the release")

    var unknown = posted
    unknown["a"] = NSNumber(value: firstUnknownDiscriminant(MouseAction.bridgeTable))
    var noAlt = posted
    noAlt["o"] = nil
    var textX = posted
    textX["x"] = "10" as NSString
    let refused: [(body: Any?, what: String)] = [
      (unknown as NSDictionary, "an action past mod mouse_action's constants"),
      (noAlt as NSDictionary, "no Option key"),
      (textX as NSDictionary, "a left offset that is a string"),
      ("press" as NSString, "a string, no dictionary"),
      (nil, "no body"),
    ]
    for c in refused {
      XCTAssertNil(
        PagePresentationSeam.pageMouse(c.body),
        "a body of \(c.what), \(String(describing: c.body)), must decode to nil, asking nothing;"
          + " an event means the container asks the page about a press it never posted")
    }
  }

  // MARK: - PP18

  /// PP18. One ask of `hit()` is out at a time; what is posted meanwhile waits in order, a drag
  /// in the place of a drag that waits last, and a press or a release is never dropped.
  func testOneHitAskIsOutAndADragWaitingLastGivesWayToTheNext() {
    typealias Mouse = PagePresentationSeam.PageMouse
    let at = { (action: MouseAction, x: Double) in
      Mouse(action: action, x: x, y: 40, clicks: 1, ctrl: false, shift: false, alt: false)
    }
    let press = at(.press, 10)
    let d1 = at(.drag, 20)
    let d2 = at(.drag, 30)
    let release = at(.release, 30)
    let press2 = at(.press, 50)
    var asks = PagePresentationSeam.HitAsks()
    XCTAssertEqual(
      asks.add(press), press,
      "a press with no ask out must be asked about at once; nil means no press reaches core")
    for (mouse, what) in [(d1, "a drag"), (d2, "a second drag"), (release, "the release")] {
      XCTAssertNil(
        asks.add(mouse),
        "\(what), \(mouse), posted while an ask is out must wait; an event means two asks are"
          + " out, and their answers may reach core out of order")
    }
    let next = [asks.answered(), asks.answered(), asks.answered()]
    XCTAssertEqual(
      next, [d2, release, nil],
      "the answers must ask about the second drag, which took the first's place, then the"
        + " release, then nothing; left is what each answered() gave. The first drag means drags"
        + " queue without bound, and the release missing means a drag took its place")
    XCTAssertEqual(
      asks.add(press2), press2,
      "a press after the last answer, no ask being out, must be asked about at once; nil means"
        + " the asks stay marked out and the page's presses never reach core again")
    XCTAssertEqual(
      asks.asks, 4,
      "four asks went, for the press, the second drag, the release and the next press; left is"
        + " the asks counted")
  }

  // MARK: - PP19

  /// PP19. The page's grid posts under a name of its own on the content controller every page
  /// handler shares, and the script posts the page logic's columns and rows at each `wolfgrid`
  /// the page sends (specs/edit-in-place.md#the-panes-grid).
  func testThePageGridChannelPostsTheGridUnderAnUnsharedName() {
    let name = PagePresentationSeam.gridHandlerName
    for other in [
      PreviewSeam.clickFocusHandlerName, PreviewScrollSeam.stateHandlerName,
      PreviewCopySeam.selectionHandlerName, PagePresentationSeam.scrollHandlerName,
      PagePresentationSeam.mouseHandlerName,
    ] {
      XCTAssertNotEqual(
        name, other,
        "the page's grid channel shares one WKUserContentController with \(other), where a"
          + " duplicate name replaces the other handler and kills a channel with no error")
    }
    let script = PagePresentationSeam.gridScriptJS
    for (want, what) in [
      ("addEventListener('wolfgrid'", "listen for the page logic's `wolfgrid`"),
      ("window.webkit.messageHandlers.\(name)", "post to window.webkit.messageHandlers.\(name)"),
      ("m.columns, m.rows", "post the columns and rows of the page logic's metrics()"),
    ] {
      XCTAssertTrue(
        script.contains(want),
        "the grid script must \(what), holding \(want.debugDescription); it reads"
          + " \(script.debugDescription)")
    }
  }

  // MARK: - PP20

  /// PP20. A page drawn at a zoom answers its cell's box in CSS pixels, which its web view draws
  /// at that zoom, so the box decodes to the view's points as each length times the zoom; a zoom
  /// of 1, or one that is not finite and positive, leaves it as the page answered it.
  func testACellAnswerIsInTheViewsPointsAtItsZoom() {
    let answer = "{\"left\":40,\"top\":-12,\"width\":9.6,\"height\":24}"
    XCTAssertEqual(
      PagePresentationSeam.cellBox(answer: answer, zoom: 1.25),
      PagePresentationSeam.CellBox(left: 50, top: -15, width: 12, height: 30),
      "the answer {left 40, top -12, width 9.6, height 24} at zoom 1.25 must decode to each"
        + " length times 1.25; the CSS pixels as answered place the menu off the drawn cell")
    for zoom in [1.0, 0.0, -1.0, Double.nan, Double.infinity] {
      XCTAssertEqual(
        PagePresentationSeam.cellBox(answer: answer, zoom: zoom),
        PagePresentationSeam.CellBox(left: 40, top: -12, width: 9.6, height: 24),
        "the answer at zoom \(zoom) must decode to the box as the page answered it")
    }
  }

  // MARK: - PK1

  /// PK1. A frame's body comes by core's patch only when the container keeps the page's body and
  /// core answers a patch from it, and by a swap otherwise.
  func testAFramesBodyComesByAPatchOnlyFromAKeptBodyWithOne() {
    XCTAssertEqual(
      PagePresentationSeam.delivery(kept: true, patch: "P"), .patch("P"),
      "a container that keeps the page's body and has core's patch from it must hand the page"
        + " that patch; a swap there sends the whole body a patch would spare")
    XCTAssertEqual(
      PagePresentationSeam.delivery(kept: true, patch: ""), .swap,
      "a container that keeps the page's body but has no patch from core, the empty string, must"
        + " swap the body in; a patch of \"\" hands the page nothing it can apply")
    XCTAssertEqual(
      PagePresentationSeam.delivery(kept: false, patch: "P"), .swap,
      "a container that keeps no body for the page must swap, whatever patch it holds, since the"
        + " page may hold any body")
  }

  // MARK: - PK2

  /// PK2. The patch script reads the scroll position, hands the page logic's `patch()` the
  /// parsed patch, presents with the position only when the page took it, paints when asked
  /// whether or not it did, and answers what the page did, in one body.
  func testThePatchScriptPatchesThenPresentsAndPaintsInOneBody() {
    XCTAssertEqual(
      PagePresentationSeam.patchArgumentName, "q",
      "the patch script's argument name is the key its caller's arguments use")
    XCTAssertEqual(
      PagePresentationSeam.patchAndPresentJS("P", painting: true),
      "if (!window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "var patched = window.__wolfInPlace.patch(JSON.parse(q));\n"
        + "if (patched) { window.__wolfInPlace.present(P, y); }\n"
        + "window.__wolfInPlace.paint(s);\n"
        + "return patched ? 1 : -1;",
      "the patch script must read the scroll before the patch, present with the position only"
        + " when the page took the patch, then paint, and answer 1 or -1. A present after a"
        + " refusal draws the newer body's presentation on the older one")
    XCTAssertEqual(
      PagePresentationSeam.patchAndPresentJS("P", painting: false),
      "if (!window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "var patched = window.__wolfInPlace.patch(JSON.parse(q));\n"
        + "if (patched) { window.__wolfInPlace.present(P, y); }\n"
        + "return patched ? 1 : -1;",
      "the patch script with no match string must hold no paint call")
  }
}

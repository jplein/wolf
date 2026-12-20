// When an edit-in-place page is presented a frame or asked its grid, and the scripts that do it.

import Foundation
import XCTest

@testable import WolfKeyMap

/// `PagePresentationSeam`: the step a wake takes for a page whose window has a frame, the focus a
/// presentation carries, when a page is asked its grid and what is sent of its answer, and the
/// scripts that tell the page. Whether the page draws what it is given is the question of
/// `EditInPlaceFrameTests` in `WolfMacOSTests`.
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
final class PagePresentationSeamTests: XCTestCase {

  /// The shape the grid cases start from.
  private let shape = PagePresentationSeam.PageShape(
    width: 480, height: 640, rootStyle: "--wolf-cap: 80ch")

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

  /// PP7. The scripts present, swap and present, swap alone, release and ask through the page
  /// logic, and the swaps read the scroll position before the swap and pass it on.
  func testTheScriptsPresentSwapAndAskThroughThePageLogic() {
    XCTAssertEqual(
      PagePresentationSeam.htmlArgumentName, "h",
      "the swaps' HTML argument name is the key their caller's arguments use")
    XCTAssertEqual(
      PagePresentationSeam.presentJS("{\"a\":1}"),
      "window.__wolfInPlace&&window.__wolfInPlace.present({\"a\":1});",
      "the present script must pass core's JSON to the page logic's present unchanged, with no"
        + " position, so the page holds the scroll it has")
    XCTAssertEqual(
      PagePresentationSeam.swapAndPresentJS("P"),
      "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "if (!window.__wolfUpdate(h, 0, 0)) { return 0; }\n"
        + "window.__wolfInPlace.present(P, y);\n"
        + "return 1;",
      "the swap and present must read the scroll before the swap, swap through __wolfUpdate with"
        + " no cursor and present with the position it read, in one body. A present with no"
        + " position holds the scroll a shorter page clamped")
    XCTAssertEqual(
      PagePresentationSeam.swapJS,
      "if (!window.__wolfUpdate || !window.__wolfInPlace) { return 0; }\n"
        + "var y = window.scrollY;\n"
        + "if (!window.__wolfUpdate(h, 0, 0)) { return 0; }\n"
        + "window.__wolfInPlace.reapply(y);\n"
        + "return 1;",
      "the swap of a page with no frame must read the scroll before the swap and reapply with it")
    XCTAssertEqual(
      PagePresentationSeam.deactivateJS,
      "window.__wolfInPlace&&window.__wolfInPlace.deactivate();",
      "the release script must call the page logic's deactivate")
    XCTAssertEqual(
      PagePresentationSeam.metricsJS,
      "if (!window.__wolfInPlace) { return null; }\n"
        + "var m = window.__wolfInPlace.metrics();\n"
        + "if (m === null) {\n"
        + "  await document.fonts.ready;\n"
        + "  m = window.__wolfInPlace.metrics();\n"
        + "}\n"
        + "return m === null ? null : [m.columns, m.rows];",
      "the ask must answer the page logic's columns and rows, asking again once the fonts settle"
        + " when the first answer is null")
  }
}

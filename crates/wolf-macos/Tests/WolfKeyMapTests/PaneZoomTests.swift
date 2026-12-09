// PaneZoom's geometry: what a zoom freezes, and the panes a zoomed view shows.

import XCTest

@testable import WolfKeyMap

final class PaneZoomTests: XCTestCase {

  // MARK: - Fixtures: two tree panes side by side above a full-width drawer

  private let p1: PaneId = 1
  private let p2: PaneId = 2
  /// The drawer's pane id, kept apart from the tree's ids as the container's are.
  private let drawer: PaneId = 9
  /// A pane id absent from every fixture: a zoomed pane that is gone.
  private let absent: PaneId = 5

  private let r1 = Rect(x: 0, y: 0, w: 480, h: 427)
  private let r2 = Rect(x: 480, y: 0, w: 480, h: 427)
  private let r9 = Rect(x: 0, y: 427, w: 960, h: 213)
  /// The pane area at the live fixture's window size.
  private let bounds = Rect(x: 0, y: 0, w: 960, h: 640)
  /// A larger pane area, as after a window resize while zoomed.
  private let bounds2 = Rect(x: 0, y: 0, w: 1200, h: 760)

  private var rects: [(PaneId, Rect)] { [(p1, r1), (p2, r2), (drawer, r9)] }

  /// Asserts `got` holds exactly `want`, in order, comparing ids and rects apart, since a
  /// tuple is not `Equatable`.
  private func assertRects(
    _ got: [(PaneId, Rect)], _ want: [(PaneId, Rect)], _ message: String,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    XCTAssertEqual(
      got.map { $0.0 }, want.map { $0.0 }, "\(message): ids of \(got)", file: file, line: line)
    XCTAssertEqual(
      got.map { $0.1 }, want.map { $0.1 }, "\(message): rects of \(got)", file: file, line: line)
  }

  // MARK: - K6: what a zoom freezes

  /// K6: a zoomed view freezes the tree dividers and the drawer edge; an unzoomed one does not.
  func testAZoomedViewFreezesItsLayout() {
    XCTAssertTrue(
      PaneZoom.freezesLayout(zoomed: p2),
      "a zoomed view must freeze its dividers and drawer edge: false lets a drag act on panes"
        + " the user cannot see")
    XCTAssertFalse(
      PaneZoom.freezesLayout(zoomed: nil),
      "an unzoomed view must not freeze its layout: true disables every divider and edge drag")
  }

  // MARK: - K10: the visible rectangles

  /// K10: a zoomed view shows its pane alone over the whole area, at any area; an unzoomed one,
  /// and one zoomed on a pane that is gone, show every pane unchanged.
  func testAZoomedViewShowsOnlyItsPaneOverTheWholeArea() {
    assertRects(
      PaneZoom.visibleRects(zoomed: p2, rects: rects, bounds: bounds), [(p2, bounds)],
      "zoomed on 2, only pane 2 must show, over the whole area \(bounds). 2 at \(r2) means the"
        + " zoomed pane keeps its own rect; three panes mean the others are not hidden")
    assertRects(
      PaneZoom.visibleRects(zoomed: p2, rects: rects, bounds: bounds2), [(p2, bounds2)],
      "zoomed on 2 over a resized area, pane 2 must follow the area to \(bounds2)")
    assertRects(
      PaneZoom.visibleRects(zoomed: nil, rects: rects, bounds: bounds), rects,
      "unzoomed, every pane must show at its own rect")
    assertRects(
      PaneZoom.visibleRects(zoomed: absent, rects: rects, bounds: bounds), rects,
      "zoomed on pane 5, which is not among the rects, every pane must show rather than none;"
        + " an empty result blanks the view after a missed unzoom")
  }
}

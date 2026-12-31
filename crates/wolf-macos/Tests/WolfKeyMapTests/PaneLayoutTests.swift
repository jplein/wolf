// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

/// The published layout's decoders, from the columns `FfiPaneLayout` crosses the bridge in, and
/// the pixel geometry of a `PaneLayout`: its pane rects and its dividers.
final class PaneLayoutTests: XCTestCase {

  // MARK: - Pane ids (small, distinct)

  private let p1: PaneId = 1
  private let p2: PaneId = 2
  private let p3: PaneId = 3
  private let p4: PaneId = 4

  // MARK: - Bounds (non-square so width vs height math is distinguishable)

  private let w: Double = 100.0
  private let h: Double = 40.0
  private let halfW: Double = 50.0
  private let halfH: Double = 20.0

  /// Tolerance for `Double` comparisons.
  private let eps: Double = 1e-9

  // MARK: - Layouts

  /// `V[a, b]` at equal weights: side by side.
  private func row(_ a: PaneId, _ b: PaneId) -> PaneLayout {
    .split(orientation: .vertical, children: [.leaf(a), .leaf(b)], weights: [0.5, 0.5])
  }

  /// `H[a, b]` at equal weights: stacked.
  private func column(_ a: PaneId, _ b: PaneId) -> PaneLayout {
    .split(orientation: .horizontal, children: [.leaf(a), .leaf(b)], weights: [0.5, 0.5])
  }

  /// The 2x2 grid `V[H[p1, p3], H[p2, p4]]`, every split at equal weights.
  private var grid: PaneLayout {
    .split(
      orientation: .vertical, children: [column(p1, p3), column(p2, p4)], weights: [0.5, 0.5])
  }

  /// The flat row `V[p1, p3, p2]` at `weights`.
  private func flatRow(_ weights: [Double]) -> PaneLayout {
    .split(orientation: .vertical, children: [.leaf(p1), .leaf(p3), .leaf(p2)], weights: weights)
  }

  // MARK: - Helpers

  private func approx(_ a: Double, _ b: Double) -> Bool {
    abs(a - b) < eps
  }

  private func rectFor(
    _ rects: [(PaneId, Rect)], _ id: PaneId,
    file: StaticString = #filePath, line: UInt = #line
  ) -> Rect {
    guard let found = rects.first(where: { $0.0 == id }) else {
      XCTFail("pane \(id) not found in rects \(rects)", file: file, line: line)
      return Rect(x: 0, y: 0, w: 0, h: 0)
    }
    return found.1
  }

  private func assertRect(
    _ got: Rect, _ x: Double, _ y: Double, _ width: Double, _ height: Double,
    _ desc: String, file: StaticString = #filePath, line: UInt = #line
  ) {
    XCTAssertTrue(
      approx(got.x, x) && approx(got.y, y) && approx(got.w, width) && approx(got.h, height),
      "case \(desc): got \(got), want (x:\(x), y:\(y), w:\(width), h:\(height))",
      file: file, line: line)
  }

  /// Whether two rects overlap with strictly positive area (a shared edge does NOT count).
  private func rectsOverlap(_ a: Rect, _ b: Rect) -> Bool {
    let xOverlap = max(a.x, b.x) < min(a.x + a.w, b.x + b.w) - eps
    let yOverlap = max(a.y, b.y) < min(a.y + a.h, b.y + b.h) - eps
    return xOverlap && yOverlap
  }

  private func totalArea(_ rects: [(PaneId, Rect)]) -> Double {
    rects.reduce(0.0) { $0 + $1.1.w * $1.1.h }
  }

  /// The single divider matching `path` + `boundary`, or a failure.
  private func divider(
    _ dividers: [PaneLayout.Divider], path: [Int], boundary: Int,
    file: StaticString = #filePath, line: UInt = #line
  ) -> PaneLayout.Divider {
    let matches = dividers.filter { $0.path == path && $0.boundary == boundary }
    guard matches.count == 1, let d = matches.first else {
      XCTFail(
        "expected exactly one divider at path \(path) boundary \(boundary); got \(matches)",
        file: file, line: line)
      return dividers.first
        ?? PaneLayout.Divider(
          orientation: .vertical, path: [], boundary: 0,
          lineRect: Rect(x: 0, y: 0, w: 0, h: 0),
          pairStart: 0, pairSpan: 0, before: 0, after: 0, fraction: 0)
    }
    return d
  }

  // MARK: - S1: decoding the tree's pre-order columns

  func testALoneLeafDecodes() {
    XCTAssertEqual(
      PaneLayout.decode(panes: [p4], orientations: [0], children: [0], weights: [1]),
      .leaf(p4),
      "one leaf node must decode to that leaf")
  }

  func testANestedTreeDecodesWithItsWeights() {
    // V[p1, H[p2, p3]] in pre-order: the root split, p1, the inner split, p2, p3.
    let decoded = PaneLayout.decode(
      panes: [0, p1, 0, p2, p3], orientations: [1, 0, 0, 0, 0], children: [2, 0, 2, 0, 0],
      weights: [1, 0.4, 0.6, 0.25, 0.75])
    let want: PaneLayout = .split(
      orientation: .vertical,
      children: [
        .leaf(p1),
        .split(
          orientation: .horizontal, children: [.leaf(p2), .leaf(p3)], weights: [0.25, 0.75]),
      ],
      weights: [0.4, 0.6])
    XCTAssertEqual(
      decoded, want,
      "the columns of V[p1 0.4, H[p2 0.25, p3 0.75] 0.6] must decode to that tree; equal weights "
        + "mean the weight column was dropped, and H at the root that orientation 1 was read as "
        + "horizontal")
  }

  func testMalformedColumnsDecodeToNil() {
    let unknown = firstUnknownDiscriminant("orientation")
    let cases: [(String, [UInt64], [UInt8], [UInt32], [Double])] = [
      ("no node", [], [], [], []),
      ("columns of unequal length", [p1], [], [0], [1]),
      ("a leaf whose pane is 0", [0], [0], [0], [1]),
      ("a split with one child", [0, p1], [1, 0], [1, 0], [1, 1]),
      ("children past the end", [0, p1], [1, 0], [2, 0], [1, 0.5]),
      ("an unknown orientation", [0, p1, p2], [unknown, 0, 0], [2, 0, 0], [1, 0.5, 0.5]),
      ("a node left over after the root", [p1, p2], [0, 0], [0, 0], [1, 1]),
    ]
    for (desc, panes, orientations, children, weights) in cases {
      let decoded = PaneLayout.decode(
        panes: panes, orientations: orientations, children: children, weights: weights)
      XCTAssertNil(
        decoded,
        "\(desc) must decode to nil, so the view keeps no tree it cannot trust; got "
          + "\(String(describing: decoded))")
    }
  }

  // MARK: - S2: decoding the bound panes' columns

  func testBindingsDecodeZeroAsNone() {
    let bindings = PaneBinding.decode(
      ids: [p1, p2], wins: [1000, 1001], grids: [0, 5], terminals: [3, 0])
    XCTAssertEqual(
      bindings,
      [
        p1: PaneBinding(win: 1000, boundGrid: nil, terminal: 3),
        p2: PaneBinding(win: 1001, boundGrid: 5, terminal: nil),
      ],
      "a 0 grid or session must decode to nil and a nonzero one be kept, each on its pane")
  }

  func testUnequalBindingColumnsDecodeToNoBinding() {
    let bindings = PaneBinding.decode(
      ids: [p1, p2], wins: [1000], grids: [2, 3], terminals: [0, 0])
    XCTAssertEqual(
      bindings, [:], "columns of unequal length must decode to no binding; got \(bindings)")
  }

  // MARK: - S6: decoding each bound pane's preview theme

  func testThemesDecodeAnEmptyNameAsNone() {
    let themes = PublishedLayout.decodeThemes(ids: [p1, p2], themes: ["modern", ""])
    XCTAssertEqual(
      themes, [p1: "modern"],
      "a pane that has previewed must keep its theme's name, and one with the empty name, which"
        + " has never previewed, must have none; got \(themes)")
  }

  func testUnequalThemeColumnsDecodeToNoTheme() {
    let themes = PublishedLayout.decodeThemes(ids: [p1, p2], themes: ["modern"])
    XCTAssertEqual(
      themes, [:], "columns of unequal length must decode to no theme; got \(themes)")
  }

  // MARK: - MK2: decoding the bound panes that edit in place

  func testInPlaceDecodesTheTruePanes() {
    let inPlace = PublishedLayout.decodeInPlace(ids: [p1, p2], inPlace: [false, true])
    XCTAssertEqual(
      inPlace, [p2],
      "the pane whose entry is true must decode as in place and the one whose entry is false"
        + " must not; got \(inPlace)")
  }

  func testUnequalInPlaceColumnsDecodeToNone() {
    let inPlace = PublishedLayout.decodeInPlace(ids: [p1], inPlace: [true, true])
    XCTAssertEqual(
      inPlace, [], "columns of unequal length must decode to no pane in place; got \(inPlace)")
  }

  // MARK: - S7: decoding the themes a preview pane may take

  func testThemeChoicesDecodeInOrder() {
    let choices = PublishedLayout.decodeThemeChoices(
      names: ["traditional", "modern"], titles: ["Traditional", "Modern"])
    XCTAssertEqual(
      choices,
      [
        PreviewThemeChoice(name: "traditional", title: "Traditional"),
        PreviewThemeChoice(name: "modern", title: "Modern"),
      ],
      "each theme must decode in core's order with its own name and display name; a name and"
        + " title swapped, or the choices reordered, would offer a picker the wrong theme; got"
        + " \(choices)")
  }

  func testUnequalThemeChoiceColumnsDecodeToNone() {
    let choices = PublishedLayout.decodeThemeChoices(
      names: ["traditional", "modern"], titles: ["Traditional"])
    XCTAssertEqual(
      choices, [], "columns of unequal length must decode to no theme choice; got \(choices)")
  }

  // MARK: - S8: decoding the default theme

  func testTheDefaultThemeDecodesTheEmptyNameAsNone() {
    XCTAssertEqual(
      PublishedLayout.decodeDefaultTheme("modern"), "modern",
      "a default core has read must decode as its name")
    XCTAssertNil(
      PublishedLayout.decodeDefaultTheme(""),
      "the empty name, core's before it has read the default, must decode as none")
  }

  // MARK: - S4: pane rects

  func testSplitThenPaneRectsSideBySide() {
    // Vertical divides WIDTH: P1 LEFT, P2 RIGHT.
    let rects = row(p1, p2).paneRects(width: w, height: h)
    XCTAssertEqual(rects.count, 2, "two leaves -> two rects")
    assertRect(rectFor(rects, p1), 0.0, 0.0, halfW, h, "P1 left half")
    assertRect(rectFor(rects, p2), halfW, 0.0, halfW, h, "P2 right half")
  }

  func testSplitHorizontalStacked() {
    // Horizontal divides HEIGHT: P1 TOP, P2 BOTTOM.
    let rects = column(p1, p2).paneRects(width: w, height: h)
    XCTAssertEqual(rects.count, 2, "two leaves -> two rects")
    assertRect(rectFor(rects, p1), 0.0, 0.0, w, halfH, "P1 top half")
    assertRect(rectFor(rects, p2), 0.0, halfH, w, halfH, "P2 bottom half")
  }

  func testNestedSplitRects() {
    // V[H[P1, P3], P2]: the three rects tile the bounds with no overlap.
    let layout: PaneLayout = .split(
      orientation: .vertical, children: [column(p1, p3), .leaf(p2)], weights: [0.5, 0.5])
    let rects = layout.paneRects(width: w, height: h)
    XCTAssertEqual(rects.count, 3, "three leaves -> three rects")

    let r1 = rectFor(rects, p1)
    let r2 = rectFor(rects, p2)
    let r3 = rectFor(rects, p3)

    assertRect(r1, 0.0, 0.0, halfW, halfH, "P1 top-left")
    assertRect(r3, 0.0, halfH, halfW, halfH, "P3 bottom-left")
    assertRect(r2, halfW, 0.0, halfW, h, "P2 full-height right")

    XCTAssertFalse(rectsOverlap(r1, r2), "P1/P2 must not overlap")
    XCTAssertFalse(rectsOverlap(r1, r3), "P1/P3 must not overlap")
    XCTAssertFalse(rectsOverlap(r2, r3), "P2/P3 must not overlap")
    XCTAssertTrue(approx(totalArea(rects), w * h), "leaf areas must sum to the full bounds")
  }

  func testLeavesAndRectsOrderIsStable() {
    let layout = grid
    XCTAssertEqual(layout.leaves(), [p1, p3, p2, p4], "leaves() is depth-first")

    let first = layout.paneRects(width: w, height: h).map { $0.0 }
    let second = layout.paneRects(width: w, height: h).map { $0.0 }
    XCTAssertEqual(first, second, "paneRects() order is stable")
    XCTAssertEqual(first, layout.leaves(), "paneRects order matches leaves order")
  }

  // MARK: - S4: dividers, one per interior boundary

  func testDividersForTwoByTwoGrid() {
    let dividers = grid.dividers(width: w, height: h)
    XCTAssertEqual(dividers.count, 3, "a 2x2 grid has 3 interior dividers (1 root + 2 nested)")

    // Root vertical divider: full-height line at x = halfW; the pair spans the whole width.
    let root = divider(dividers, path: [], boundary: 0)
    XCTAssertEqual(root.orientation, .vertical, "the root split is vertical")
    XCTAssertTrue(approx(root.lineRect.x, halfW), "root divider at x = halfW")
    XCTAssertTrue(approx(root.lineRect.y, 0.0), "root divider line starts at y = 0")
    XCTAssertTrue(approx(root.lineRect.w, 0.0), "a vertical divider line is zero-width")
    XCTAssertTrue(approx(root.lineRect.h, h), "root divider spans the full height")
    XCTAssertTrue(approx(root.pairStart, 0.0), "root pair starts at x = 0")
    XCTAssertTrue(approx(root.pairSpan, w), "root pair spans the full width")
    XCTAssertTrue(approx(root.fraction, 0.5), "root divider is at the 0.5 fraction")

    // Left column horizontal divider: line at y = halfH over the LEFT half's x-range.
    let left = divider(dividers, path: [0], boundary: 0)
    XCTAssertEqual(left.orientation, .horizontal, "the left column split is horizontal")
    XCTAssertTrue(approx(left.lineRect.y, halfH), "left divider at y = halfH")
    XCTAssertTrue(approx(left.lineRect.x, 0.0), "left divider line starts at x = 0")
    XCTAssertTrue(approx(left.lineRect.h, 0.0), "a horizontal divider line is zero-height")
    XCTAssertTrue(approx(left.lineRect.w, halfW), "left divider spans the left column width")
    XCTAssertTrue(approx(left.pairStart, 0.0), "left pair starts at y = 0")
    XCTAssertTrue(approx(left.pairSpan, h), "left pair spans the full height")
    XCTAssertTrue(approx(left.fraction, 0.5), "left divider is at the 0.5 fraction")

    // Right column horizontal divider: line at y = halfH over the RIGHT half's x-range.
    let right = divider(dividers, path: [1], boundary: 0)
    XCTAssertEqual(right.orientation, .horizontal, "the right column split is horizontal")
    XCTAssertTrue(approx(right.lineRect.y, halfH), "right divider at y = halfH")
    XCTAssertTrue(approx(right.lineRect.x, halfW), "right divider line starts at x = halfW")
    XCTAssertTrue(approx(right.lineRect.w, halfW), "right divider spans the right column width")
  }

  func testDividersForFlatRow() {
    // Row [P1, P3, P2] at equal thirds.
    let third = w / 3.0
    let twoThirds = 2.0 * w / 3.0

    let dividers = flatRow([1.0 / 3, 1.0 / 3, 1.0 / 3]).dividers(width: w, height: h)
    XCTAssertEqual(dividers.count, 2, "a flat 3-way row has 2 interior dividers")

    // Boundary 0: between P1 (0..1/3) and P3 (1/3..2/3). Pair spans x 0..2/3.
    let d0 = divider(dividers, path: [], boundary: 0)
    XCTAssertEqual(d0.orientation, .vertical, "row dividers are vertical")
    XCTAssertTrue(approx(d0.lineRect.x, third), "divider 0 sits at the P1/P3 boundary x = w/3")
    XCTAssertTrue(approx(d0.pairStart, 0.0), "pair 0 starts at x = 0")
    XCTAssertTrue(approx(d0.pairSpan, twoThirds), "pair 0 spans P1+P3 = 2w/3")
    XCTAssertTrue(approx(d0.fraction, 0.5), "(1/3) / (1/3 + 1/3) = 0.5")
    XCTAssertEqual(d0.before, p1, "divider 0 is between leaf P1...")
    XCTAssertEqual(d0.after, p3, "...and leaf P3")

    // Boundary 1: between P3 (1/3..2/3) and P2 (2/3..1). Pair spans x 1/3..1.
    let d1 = divider(dividers, path: [], boundary: 1)
    XCTAssertTrue(approx(d1.lineRect.x, twoThirds), "divider 1 sits at the P3/P2 boundary x = 2w/3")
    XCTAssertTrue(approx(d1.pairStart, third), "pair 1 starts at x = w/3 (left edge of P3)")
    XCTAssertTrue(approx(d1.pairSpan, twoThirds), "pair 1 spans P3+P2 = 2w/3")
    XCTAssertTrue(approx(d1.fraction, 0.5), "(1/3) / (1/3 + 1/3) = 0.5")
    XCTAssertEqual(d1.before, p3, "divider 1 is between leaf P3...")
    XCTAssertEqual(d1.after, p2, "...and leaf P2")
  }

  func testDividerFractionReflectsUnequalWeights() {
    let layout: PaneLayout = .split(
      orientation: .vertical, children: [.leaf(p1), .leaf(p2)], weights: [0.7, 0.3])
    let d = divider(layout.dividers(width: w, height: h), path: [], boundary: 0)
    XCTAssertTrue(approx(d.fraction, 0.7), "the divider fraction is the left weight's 0.7")
    XCTAssertTrue(approx(d.lineRect.x, 0.7 * w), "the divider line is at x = 0.7 * width")
  }

  // MARK: - S4: every pairSpan agrees with the extents paneRects gives

  /// The node reached from `layout` by the child-index `path`, or `nil` off the tree.
  private func node(_ layout: PaneLayout, _ path: [Int]) -> PaneLayout? {
    guard let first = path.first else { return layout }
    guard case .split(_, let children, _) = layout, children.indices.contains(first) else {
      return nil
    }
    return node(children[first], Array(path.dropFirst()))
  }

  /// The bounding `(start, end)` of `ids`' pane rects along the axis `orientation` divides.
  private func extent(
    of ids: [PaneId], _ rects: [(PaneId, Rect)], _ orientation: Orientation
  ) -> (start: Double, end: Double) {
    let mine = rects.filter { ids.contains($0.0) }.map { $0.1 }
    switch orientation {
    case .vertical:
      return (mine.map { $0.x }.min() ?? .nan, mine.map { $0.x + $0.w }.max() ?? .nan)
    case .horizontal:
      return (mine.map { $0.y }.min() ?? .nan, mine.map { $0.y + $0.h }.max() ?? .nan)
    }
  }

  /// Checks every divider of `layout` at `width` x `height` against `paneRects`: `pairSpan` is
  /// the two children's summed extents, `pairStart` the first child's start, and children of
  /// equal weight get equal extents.
  ///
  /// The expectations come from `paneRects`, a separate recursion, and never from the formula
  /// `dividers` uses: wolf-gnome's divider round trip stayed green while both of its functions
  /// shared one wrong denominator. A nested child's extent is the bounding extent of its leaves,
  /// which tile it. `dividers` and `equalPairs` are asserted first, so a shape that yields no
  /// dividers, or no equal-weight pair, cannot pass vacuously.
  private func assertDividerSpansMatchPaneRects(
    _ layout: PaneLayout, dividers expectedCount: Int, equalPairs expectedEqual: Int,
    width: Double, height: Double, _ desc: String,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    let rects = layout.paneRects(width: width, height: height)
    let dividers = layout.dividers(width: width, height: height)
    let at = "\(desc) at \(width) x \(height)"
    XCTAssertEqual(
      dividers.count, expectedCount,
      "\(at): wrong divider count, so the property below checks the wrong set of boundaries",
      file: file, line: line)

    var equalChecked = 0
    for d in dividers {
      let tag = "\(at), divider path \(d.path) boundary \(d.boundary)"
      guard case .split(let orientation, let children, let weights)? = node(layout, d.path),
        d.boundary + 1 < children.count
      else {
        XCTFail(
          "\(tag): the path does not reach a split with that boundary", file: file, line: line)
        continue
      }
      XCTAssertEqual(
        orientation, d.orientation, "\(tag): orientation differs from its split's",
        file: file, line: line)
      let a = extent(of: children[d.boundary].leaves(), rects, orientation)
      let b = extent(of: children[d.boundary + 1].leaves(), rects, orientation)
      let sum = (a.end - a.start) + (b.end - b.start)
      XCTAssertTrue(
        approx(d.pairSpan, sum),
        "\(tag): pairSpan \(d.pairSpan) != the two children's paneRects extents summed "
          + "(\(sum)). A drag would then map the pointer over the wrong length, so the divider "
          + "drifts from the pointer.",
        file: file, line: line)
      XCTAssertTrue(
        approx(d.pairStart, a.start),
        "\(tag): pairStart \(d.pairStart) != the first child's start \(a.start) in paneRects",
        file: file, line: line)
      XCTAssertTrue(
        approx(d.pairStart + d.pairSpan, b.end),
        "\(tag): the pair ends at \(d.pairStart + d.pairSpan), the second child at \(b.end)",
        file: file, line: line)
      if approx(weights[d.boundary], weights[d.boundary + 1]) {
        equalChecked += 1
        XCTAssertTrue(
          approx(a.end - a.start, b.end - b.start),
          "\(tag): equal weights gave unequal extents \(a.end - a.start) and "
            + "\(b.end - b.start); paneRects scales a child by something other than its "
            + "weight's share of the split's width",
          file: file, line: line)
      }
    }
    XCTAssertEqual(
      equalChecked, expectedEqual,
      "\(at): wrong number of equal-weight pairs, so the equal-extent check ran over the "
        + "wrong boundaries",
      file: file, line: line)
  }

  /// Runs `assertDividerSpansMatchPaneRects` at the file's bounds and at non-integral ones.
  private func assertAtBothBounds(
    _ layout: PaneLayout, dividers: Int, equalPairs: Int, _ desc: String,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    for (width, height) in [(w, h), (1234.5, 677.25)] {
      assertDividerSpansMatchPaneRects(
        layout, dividers: dividers, equalPairs: equalPairs, width: width, height: height, desc,
        file: file, line: line)
    }
  }

  func testDividerSpanMatchesPaneRectsForTwoEqualColumns() {
    assertAtBothBounds(row(p1, p2), dividers: 1, equalPairs: 1, "V[p1, p2] equal")
  }

  func testDividerSpanMatchesPaneRectsForUnequalRows() {
    let layout: PaneLayout = .split(
      orientation: .horizontal, children: [.leaf(p1), .leaf(p2)], weights: [0.3, 0.7])
    assertAtBothBounds(layout, dividers: 1, equalPairs: 0, "H[p1, p2] at 0.3")
  }

  func testDividerSpanMatchesPaneRectsForFlatRowOfThree() {
    assertAtBothBounds(
      flatRow([1.0 / 3, 1.0 / 3, 1.0 / 3]), dividers: 2, equalPairs: 2,
      "flat row of three, equal")
    // Boundary 1 at 0.2 of its 2/3 pair.
    assertAtBothBounds(
      flatRow([1.0 / 3, 2.0 / 15, 8.0 / 15]), dividers: 2, equalPairs: 0,
      "flat row of three, boundary 1 at 0.2")
  }

  func testDividerSpanMatchesPaneRectsForTwoByTwoGrid() {
    // V[H[P1, P3] 0.65, H[P2 0.4, P4 0.6] 0.35]
    let layout: PaneLayout = .split(
      orientation: .vertical,
      children: [
        column(p1, p3),
        .split(orientation: .horizontal, children: [.leaf(p2), .leaf(p4)], weights: [0.4, 0.6]),
      ],
      weights: [0.65, 0.35])
    assertAtBothBounds(layout, dividers: 3, equalPairs: 1, "2x2, root 0.65, [1] 0.4")
  }

  func testDividerSpanMatchesPaneRectsForThreeLevelNesting() {
    // V[P1 0.4, H[P2 0.25, V[P3, P4] 0.75] 0.6]
    let layout: PaneLayout = .split(
      orientation: .vertical,
      children: [
        .leaf(p1),
        .split(
          orientation: .horizontal, children: [.leaf(p2), row(p3, p4)], weights: [0.25, 0.75]),
      ],
      weights: [0.4, 0.6])
    assertAtBothBounds(layout, dividers: 3, equalPairs: 1, "V[p1, H[p2, V[p3, p4]]]")
  }
}

// The active range of an edit-in-place page, hosted in a real web view over a live core.

import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The active range of the page of an edit pane that edits in place
/// (`specs/markdown-stylesheet.md#active-range`, `specs/edit-in-place.md#presenting-frames`): the
/// page presents the window's frame, its unit hidden behind a slot that holds the frame's rows,
/// retargets as the cursor moves between units, and a preview's page has none. Each test builds an
/// `EditInPlaceViewFixture` over `source`, waits for its page, and polls the page's
/// `EditInPlaceViewFixture.PageRead` with render wakes, which run the container's present pass.
/// `EditInPlaceFrameTests` holds the rest of what the page shows of a frame.
///
/// | ID | Test |
/// | --- | --- |
/// | IA2 | `testMovingTheCursorIntoAnotherUnitRetargets` |
/// | IA5 | `testAPreviewOfThePaneHasNothingActive` |
@MainActor
final class EditInPlaceActiveRangeTests: XCTestCase {

  /// The source every edit-in-place test edits, ending in a newline. Its units, written out by
  /// hand: `1-2`, `3-5`, `6-7`, `8-9`, a filler's `(8+2k)-(9+2k)` for k from 1 to 60, and
  /// `130-130`.
  static let source: String = {
    var lines = [
      "# Alpha heading", "", "Bravo paragraph one", "bravo paragraph two", "", "Charlie paragraph",
      "", "## Delta heading", "",
    ]
    for k in 1...60 {
      lines += [String(format: "Filler paragraph %02d.", k), ""]
    }
    lines.append("Zulu paragraph")
    return lines.joined(separator: "\n") + "\n"
  }()

  // MARK: - IA2

  /// IA2. On arrival the page presents the heading's unit; a move into another unit presents
  /// that one and shows the one left; a move to the end scrolls just enough to show the slot
  /// whole.
  func testMovingTheCursorIntoAnotherUnitRetargets() {
    guard let fixture = EditInPlaceViewFixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForCursorLine(1) else { return }
    let alpha = ["# Alpha heading", ""]
    let arrived = fixture.read {
      fixture.presents($0, unit: "1-2", rows: alpha)
    }
    XCTAssertNil(
      fixture.notPresented(arrived, unit: "1-2", rows: alpha),
      "on arrival, with the cursor on line 1, the page must present the unit 1-2 with its rows")

    guard fixture.moveCursor(to: 6) else { return }
    let charlie = ["Charlie paragraph", ""]
    let moved = fixture.read {
      fixture.presents($0, unit: "6-7", rows: charlie)
    }
    XCTAssertNil(
      fixture.notPresented(moved, unit: "6-7", rows: charlie),
      "after a move to line 6 the page must present the unit 6-7 with its rows; 1-2 still hidden"
        + " means the move was never presented")

    guard fixture.moveCursor(to: 130) else { return }
    let zulu = ["Zulu paragraph"]
    let tolerance = EditInPlaceViewFixture.tolerance
    let inView: (EditInPlaceViewFixture.PageReading) -> Bool = { reading in
      guard let slot = reading.slot else { return false }
      return reading.scroll <= slot.top + tolerance
        && slot.top + slot.height <= reading.scroll + reading.viewport + tolerance
    }
    let end = fixture.read {
      fixture.presents($0, unit: "130-130", rows: zulu)
        && inView($0)
    }
    XCTAssertNil(
      fixture.notPresented(end, unit: "130-130", rows: zulu),
      "after a move to line 130 the page must present the unit 130-130 with its row")
    XCTAssertTrue(
      end.reading.map(inView) ?? false,
      "after a move to line 130 the slot must be wholly in view, its top at or below the scroll"
        + " position and its bottom at or above the scroll position plus the viewport, within"
        + " \(tolerance) px; the reading is \(end.summary)")
  }

  // MARK: - IA5

  /// IA5. Preview over the pane keeps its page and releases the active range.
  func testAPreviewOfThePaneHasNothingActive() {
    guard let fixture = EditInPlaceViewFixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    guard fixture.waitForCursorLine(1) else { return }
    let alpha = ["# Alpha heading", ""]
    let arrival = fixture.read {
      fixture.presents($0, unit: "1-2", rows: alpha)
    }
    if let wrong = fixture.notPresented(arrival, unit: "1-2", rows: alpha) {
      XCTFail(
        "premise: the page must present the unit 1-2 before Preview, or a released reading"
          + " proves nothing; \(wrong)")
      return
    }
    _ = fixture.evaluateInPage("document.documentElement.dataset.iaKept = '1'; return '';")

    container.openPreview()
    guard fixture.base.wake(until: { container.pageKinds[win] == .preview }) else {
      XCTFail(
        "premise: Preview over the pane must make window \(win)'s page a preview's; its kind"
          + " reads \(String(describing: container.pageKinds[win]))")
      return
    }
    let released = fixture.read { $0.slots == 0 && $0.hidden.isEmpty && $0.slot == nil }
    XCTAssertEqual(
      released.reading?.hidden, [],
      "a preview's page must hide no unit; the reading is \(released.summary). 1-2 hidden means"
        + " the range was never released")
    XCTAssertEqual(
      released.reading?.slots, 0,
      "a preview's page must hold no slot; the reading is \(released.summary)")
    XCTAssertTrue(
      released.reading != nil && released.reading?.slot == nil,
      "a preview's page logic must answer no slot; the reading is \(released.summary)")
    let kept = fixture.evaluateInPage(
      "return document.documentElement.dataset.iaKept ?? '';")
    XCTAssertEqual(
      kept, "1",
      "premise: the page must not reload when the pane turns preview, or the assertions above"
        + " read a fresh page that never had a range; the mark reads"
        + " \(String(describing: kept))")
  }
}

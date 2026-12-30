// The frames an edit-in-place page presents and its pane's grid, in a real web view over a core.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// What the page of an edit pane that edits in place shows of its window's frames
/// (`specs/edit-in-place-page.md#active-range`, `specs/edit-in-place.md#presenting-frames`), and
/// the pane's grid sized in the page's cells while it shows the page
/// (`specs/edit-in-place.md#the-panes-grid`): the slot holds the frame's
/// rows, typing reaches them, a wrap grows the slot, a retarget moves nothing above, the grid
/// follows the page's answer and leaves it with the page, a table taken after an edit keeps the
/// slot, another window's page follows its own frame, the cursor hollows out of focus, on a wake
/// and on a key change, a preview is presented nothing, and a reload pass reads no body for a
/// framed page and keeps its selection. A selection across a unit's end shows both units raw
/// with the selection drawn, and its end renders the unit left. The grid follows the cursor's
/// block, a heading's columns and a paragraph's, and the cursor shows once it follows a move. No
/// presentation leaves a row past the slot's right edge while the grid follows.
///
/// Each test builds an `EditInPlaceViewFixture` over `EditInPlaceActiveRangeTests.source`, waits
/// for its page, and polls `EditInPlaceViewFixture.PageRead`s with render wakes, which run the
/// container's present pass. "Presented `F-L` with rows R" is `notPresented`'s rule: exactly
/// `F-L` hidden behind one slot, the slot's rows R, and its height the rows of the frame core
/// holds for the window times the page's cell height.
///
/// ## Premises about the components
///
/// - P4: the pinned Neovim's `guicursor` is its default, which `runtime/nvim/init.lua` never sets,
///   so Normal mode draws a block and Insert mode a vertical bar 25% of a cell wide (EF10).
///   `nix develop --command tools/nvim-probe.sh --eval '&guicursor'` printed
///   `"n-v-c-sm:block,i-ci-ve:ver25,r-cr-o:hor20,t:block-blinkon500-blinkoff500-TermCursor"`.
/// - P6: the grid the page answers differs from the one the native cells give the same pane,
///   which EF5 and EF7 need to tell the two sizes apart. Each checks it as a `premise:`, printing
///   both sizes.
/// - `runtime/nvim/init.lua` sets `linebreak`, so a wrapped line breaks at a space where it has
///   one; the long lines here are runs of `x`, which wrap at the window's width, and a heading of
///   marks, a space and a run too long to stand beside them breaks after the space (EF15, EF16).
///   `nix develop --command tools/nvim-probe.sh --ui 20x8 --wolf --only grid_line --ex 'edit
///   p.md' --ex 'call setline(1, ["# " . repeat("x", 20), "", "## " . repeat("x", 30), "",
///   "end"])'` drew the rows `#`, twenty `x`, an empty one, `##`, twenty `x` and ten `x`.
///
/// | ID | Test |
/// | --- | --- |
/// | EF1 | `testTheSlotHoldsTheParagraphsRowsAsTallAsTheFrame` |
/// | EF2 | `testATypedCharacterReachesTheRowWithTheSlotStanding` |
/// | EF3 | `testALineThatWrapsGrowsTheSlotByACellAndMovesTheBlockBelow` |
/// | EF4 | `testJFromAUnitsLastLineMovesTheSlotAndNothingAbove` |
/// | EF5 | `testTheGridIsSizedInThePagesCells` |
/// | EF6 | `testANarrowerPaneChangesTheColumnsAndTheSlotsRowsTogether` |
/// | EF7 | `testFlippingToPlainShowsTheNativeGridAndBackPresentsTheCursorsUnit` |
/// | EF8 | `testATableTakenAfterAnEditSwapsTheBodyAndKeepsTheSlot` |
/// | EF9 | `testTypingInOnePaneMovesTheOthersRangeAndScrollsNothingThere` |
/// | EF10 | `testAPaneNotFocusedShowsAHollowCursorAndAFocusedOneTheModesShape` |
/// | EF11 | `testAPreviewBesideThePaneIsPresentedNothingAndFollowsTheCursor` |
/// | EF12 | `testAReloadPassOverAFramedPageReadsNoBodyAndKeepsTheSelection` |
/// | EF13 | `testAKeyChangePresentsTheCursorHollowAndBackWithNoWake` |
/// | EF14 | `testVThenJAcrossAUnitsEndShowsBothUnitsRawAndEscRendersTheLeftOne` |
/// | EF15 | `testTheGridFollowsTheCursorFromAHeadingToAParagraphAndBack` |
/// | EF16 | `testAMoveToALongHeadingBelowShowsTheCursorOnceTheGridFollows` |
/// | EF17 | `testNoPresentationLeavesARowPastItsSlotsRightEdge` |
@MainActor
final class EditInPlaceFrameTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The rows of the unit `6-7` as the source writes it.
  private let charlie = ["Charlie paragraph", ""]

  /// The computed background of an element that paints none.
  private let transparent = Fixture.transparent

  // MARK: - Helpers

  /// A fixture over the shared source whose page has loaded; `nil`, with the test failed, when
  /// it does not.
  private func loadedFixture(file: StaticString = #filePath, line: UInt = #line) -> Fixture? {
    Fixture.loaded(source: EditInPlaceActiveRangeTests.source, file: file, line: line)
  }

  /// Runs render wakes until window `win`'s page presents `unit` with `rows`, and answers that
  /// read; `nil`, with the test failed as a premise naming `what`, when it never does.
  private func awaitPresented(
    _ fixture: Fixture, unit: String, rows: [String], win: Int64? = nil, _ what: String,
    file: StaticString = #filePath, line: UInt = #line
  ) -> Fixture.PageRead? {
    let read = fixture.read(win) { fixture.presents($0, unit: unit, rows: rows, win: win) }
    if let wrong = fixture.notPresented(read, unit: unit, rows: rows, win: win) {
      XCTFail(
        "premise: the page must present the unit \(unit) with its rows \(what); \(wrong)",
        file: file, line: line)
      return nil
    }
    return read
  }

  /// The grid window `win`'s page answers, once Neovim holds it for the pane's grid; `nil`, with
  /// the test failed as a premise, when the page answers none or the grid never takes it.
  private func awaitPageGrid(
    _ fixture: Fixture, win: Int64? = nil, file: StaticString = #filePath, line: UInt = #line
  ) -> Fixture.GridCells? {
    guard let page = fixture.pageGrid(win) else {
      XCTFail("premise: the page answered no grid through metrics()", file: file, line: line)
      return nil
    }
    var seen: Fixture.GridCells?
    guard
      fixture.base.wake(until: {
        seen = fixture.gridCells(win)
        return seen == page
      })
    else {
      XCTFail(
        "premise: the pane's grid must take the page's answer \(page); it reads"
          + " \(String(describing: seen)), the native cells giving"
          + " \(String(describing: fixture.nativeGrid(win)))", file: file, line: line)
      return nil
    }
    return page
  }

  /// The rows a line of `count` `x`s and the unit's blank line take at `cols` columns.
  private func wrapped(_ count: Int, at cols: Int) -> [String] {
    var rows = Array(repeating: String(repeating: "x", count: cols), count: count / cols)
    if count % cols > 0 {
      rows.append(String(repeating: "x", count: count % cols))
    }
    return rows + [""]
  }

  /// The rows a heading line of `marks`, a space and `count` `x`s, then the unit's blank line,
  /// take at `cols` columns: `linebreak` breaks the line after its space when the run does not
  /// fit beside the marks, and the run, which holds no space, wraps at the width.
  private func headingRows(_ marks: String, _ count: Int, at cols: Int) -> [String] {
    guard marks.count + 1 + count > cols else {
      return [marks + " " + String(repeating: "x", count: count), ""]
    }
    return [marks] + wrapped(count, at: cols)
  }

  /// Runs render wakes until the pane's grid is the grid its page answers, and answers that grid;
  /// `nil`, with the test failed naming `what`, when the page answers none or the pane's grid
  /// never takes it.
  private func awaitGridFollows(
    _ fixture: Fixture, _ what: String, file: StaticString = #filePath, line: UInt = #line
  ) -> Fixture.GridCells? {
    var page: Fixture.GridCells?
    var seen: Fixture.GridCells?
    let followed = fixture.base.wake(until: {
      page = fixture.pageGrid()
      seen = fixture.gridCells()
      return page != nil && seen == page
    })
    guard followed, let page else {
      XCTFail(
        "\(what), the pane's grid must become the grid the page answers,"
          + " \(String(describing: page)); it reads \(String(describing: seen)), the grid it"
          + " had before the step reading as a grid that was never resized",
        file: file, line: line)
      return nil
    }
    return page
  }

  /// Waits for the cursor on line 1 and the heading's unit `1-2` presented, then for the pane's
  /// grid to take the page's answer there, and answers that grid; `nil`, with the test failed,
  /// when any of them never holds. A test that reads another block's grid awaits this first, so
  /// that the move there resizes the grid, and not the ask after the page loads, which answers
  /// for whichever range stands when it runs.
  private func awaitHeadingGrid(
    _ fixture: Fixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Fixture.GridCells? {
    guard fixture.waitForCursorLine(1, file: file, line: line),
      awaitPresented(
        fixture, unit: "1-2", rows: ["# Alpha heading", ""], "on arrival", file: file, line: line)
        != nil
    else { return nil }
    return awaitGridFollows(fixture, "with the cursor on the heading", file: file, line: line)
  }

  /// Samples the grid of the fixture's pane at every wake of a settle, and answers each size
  /// that is not `want`, with when it was read.
  private func strays(from want: Fixture.GridCells, _ fixture: Fixture) -> [String] {
    var strays: [String] = []
    let start = Date()
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      fixture.container.onRenderWake()
      let now = fixture.gridCells()
      if now != want {
        strays.append(
          "\(String(describing: now)) at \(Date().timeIntervalSince(start)) s")
      }
      return false
    }
    return strays
  }

  /// Reads window `win`'s page, the pane's own when `nil`, with no render wake, until `done`
  /// holds of a reading or `PreviewViewFixture.pageTimeout` passes, and answers the last read.
  private func readWithNoWake(
    _ fixture: Fixture, _ win: Int64? = nil, until done: (Fixture.PageReading) -> Bool
  ) -> Fixture.PageRead {
    var last = Fixture.PageRead(reading: nil, raw: "(no read)")
    _ = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      last = fixture.readOnce(win)
      return last.reading.map(done) ?? false
    }
    return last
  }

  // MARK: - EF1

  /// EF1. With the cursor in a paragraph, the slot holds the paragraph's source lines as rows,
  /// and is as many cells tall as the frame's rows.
  func testTheSlotHoldsTheParagraphsRowsAsTallAsTheFrame() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 3) else { return }
    let bravo = ["Bravo paragraph one", "bravo paragraph two", ""]
    let read = fixture.read { fixture.presents($0, unit: "3-5", rows: bravo) }
    XCTAssertNil(
      fixture.notPresented(read, unit: "3-5", rows: bravo),
      "after a move to line 3 the page must present the unit 3-5: its slot holding the"
        + " paragraph's lines as rows, as tall as the rows of core's frame. No slot means nothing"
        + " was presented; an empty slot, rows never drawn")
  }

  // MARK: - EF2

  /// EF2. A character typed in Insert mode reaches the slot's row, and every reading from the
  /// keys through a settle after the edit lands has the unit's slot standing: none shows a body
  /// with nothing active.
  func testATypedCharacterReachesTheRowWithTheSlotStanding() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 6),
      awaitPresented(fixture, unit: "6-7", rows: charlie, "before the keys") != nil
    else { return }

    fixture.type("AX")
    var broken: [String] = []
    let check: (Fixture.PageRead) -> Void = { read in
      guard let reading = read.reading, reading.slots == 1, reading.hidden == ["6-7"] else {
        broken.append(read.summary)
        return
      }
    }
    let landed = fixture.watch(
      until: {
        $0.rows.first == "Charlie paragraphX"
          && ($0.units["6-7"]?.text.contains("Charlie paragraphX") ?? false)
      }, each: check)
    let last = fixture.readOnce()
    fixture.watch(for: Fixture.settle, each: check)
    fixture.pressEscape()

    XCTAssertTrue(
      landed,
      "after `AX` on line 6 the slot's first row must read `Charlie paragraphX` and the hidden"
        + " unit 6-7 hold it, the swapped body; the last reading is \(last.summary), and the"
        + " unit's text \(String(describing: last.reading?.units["6-7"]?.text)). An old first row"
        + " means the frame was never presented again; an old unit text, no body was swapped in")
    XCTAssertEqual(
      broken, [],
      "every reading from the keys through a \(Fixture.settle) s settle must hold one slot with"
        + " exactly 6-7 hidden; these do not. No slot and nothing hidden is a body shown with"
        + " nothing active")
  }

  // MARK: - EF3

  /// EF3. Typing until a line wraps grows the slot by one cell and moves the block below it down
  /// by one cell. The grid is the heading's before the cursor moves, and is read with the
  /// paragraph's slot standing, so its columns are those the paragraph fits.
  func testALineThatWrapsGrowsTheSlotByACellAndMovesTheBlockBelow() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard awaitHeadingGrid(fixture) != nil, fixture.moveCursor(to: 6),
      awaitPresented(fixture, unit: "6-7", rows: charlie, "on line 6") != nil,
      let grid = awaitPageGrid(fixture)
    else { return }
    let cols = grid.cols
    fixture.base.typeEx("call setline(6, repeat('x', \(cols - 1)))")
    let line = String(repeating: "x", count: cols - 1)
    guard
      let presented = awaitPresented(
        fixture, unit: "6-7", rows: [line, ""], "with line 6 one cell short of the width")
    else { return }
    guard let start = presented.reading, let slot = start.slot, let below = start.units["8-9"]
    else {
      XCTFail(
        "premise: the reading must hold the slot and the block 8-9 below it; it is"
          + " \(presented.summary)")
      return
    }
    let h0 = slot.height
    let t0 = below.top + start.scroll

    fixture.type("Ayy")
    let after = [line + "y", "y", ""]
    let grown = fixture.read { $0.rows == after }
    fixture.pressEscape()
    guard let reading = grown.reading, reading.rows == after, let cell = reading.cell,
      let height = reading.slot?.height, let moved = reading.units["8-9"]
    else {
      XCTFail(
        "after `Ayy` the slot's rows must become \(after), the line wrapped after \(cols)"
          + " columns; the last reading is \(grown.summary)")
      return
    }
    XCTAssertEqual(
      height, h0 + cell.height, accuracy: Fixture.tolerance,
      "a wrap must grow the slot by one cell: it was \(h0) px, the cell is \(cell.height) px,"
        + " and it reads \(height) px")
    XCTAssertEqual(
      moved.top + reading.scroll, t0 + cell.height, accuracy: Fixture.tolerance,
      "a wrap must move the block 8-9 below the slot down by one cell: its document top was"
        + " \(t0) px, the cell is \(cell.height) px, and it reads \(moved.top + reading.scroll) px")
  }

  // MARK: - EF4

  /// EF4. `j` from a unit's last line presents the next unit with its rows, renders the one left
  /// again, and moves no block above the upper of the two at any wake.
  func testJFromAUnitsLastLineMovesTheSlotAndNothingAbove() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 49),
      awaitPresented(
        fixture, unit: "48-49", rows: ["Filler paragraph 20.", ""], "on line 49") != nil
    else { return }
    _ = fixture.evaluateInPage(
      "const s = window.__wolfInPlace.slot();"
        + " window.scrollTo(0, Math.round(s.top - innerHeight / 3)); return '';")
    let start = fixture.readOnce()
    let tolerance = Fixture.tolerance
    guard let reading = start.reading, let slot = reading.slot, let cell = reading.cell,
      let next = reading.units["50-51"], reading.scroll > 0,
      slot.top >= reading.scroll - tolerance,
      slot.top + slot.height <= reading.scroll + reading.viewport + tolerance,
      next.top >= -tolerance, next.bottom + 3 * cell.height <= reading.viewport + tolerance
    else {
      XCTFail(
        "premise: the page must scroll past its top with the slot and the unit 50-51, plus three"
          + " cells below it, wholly in view, so a retarget needs no scroll; the reading is"
          + " \(start.summary), 50-51 at \(String(describing: start.reading?.units["50-51"]))")
      return
    }
    var above: [String: Double] = [:]
    for (unit, element) in reading.units {
      let last = unit.split(separator: "-").last.flatMap { Int($0) } ?? Int.max
      if last < 48 {
        above[unit] = element.top
      }
    }

    fixture.type("j")
    let twentyOne = ["Filler paragraph 21.", ""]
    var moved: [String] = []
    let check: (Fixture.PageRead) -> Void = { read in
      guard let units = read.reading?.units else {
        moved.append(read.summary)
        return
      }
      for (unit, top) in above {
        guard let now = units[unit]?.top, abs(now - top) <= tolerance else {
          moved.append("\(unit) from \(top) to \(String(describing: units[unit]?.top))")
          continue
        }
      }
    }
    fixture.watch(until: { fixture.presents($0, unit: "50-51", rows: twentyOne) }, each: check)
    fixture.watch(for: Fixture.settle, each: check)
    let after = fixture.readOnce()

    XCTAssertNil(
      fixture.notPresented(after, unit: "50-51", rows: twentyOne),
      "after `j` from line 49 the page must present the unit 50-51, and render 48-49 again")
    XCTAssertEqual(
      moved, [],
      "no block above 48-49, the upper of the two units, may move in the viewport at any wake"
        + " from `j` through a \(Fixture.settle) s settle; these did, each from its viewport top"
        + " before `j`. A move of them all by one amount is a scroll")
  }

  // MARK: - EF5

  /// EF5. The pane's grid is the page's answer, and a line one cell longer than its columns wraps
  /// to two rows in the page. The grid is the heading's before the cursor moves, and is read with
  /// the paragraph's slot standing, so its columns are those the paragraph fits.
  func testTheGridIsSizedInThePagesCells() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard awaitHeadingGrid(fixture) != nil, fixture.moveCursor(to: 6),
      awaitPresented(fixture, unit: "6-7", rows: charlie, "on line 6") != nil
    else { return }
    guard let page = fixture.pageGrid(), let native = fixture.nativeGrid() else {
      XCTFail(
        "premise: the page must answer a grid and the pane have a native one; the page answers"
          + " \(String(describing: fixture.pageGrid())), the native cells give"
          + " \(String(describing: fixture.nativeGrid()))")
      return
    }
    guard page != native else {
      XCTFail(
        "premise: the page's grid \(page) must differ from the native grid \(native), or a grid"
          + " sized in either reads the same")
      return
    }
    var seen: Fixture.GridCells?
    let sized = fixture.base.wake(until: {
      seen = fixture.gridCells()
      return seen == page
    })
    XCTAssertTrue(
      sized,
      "the pane's grid must become the page's answer \(page); it reads"
        + " \(String(describing: seen)), the native cells giving \(native)")
    guard sized else { return }
    XCTAssertEqual(
      strays(from: page, fixture), [],
      "the pane's grid must stay the page's answer \(page) through a \(Fixture.settle) s settle;"
        + " these reads differ, the native cells giving \(native)")

    let cols = page.cols
    fixture.base.typeEx("call setline(6, repeat('x', \(cols + 1)))")
    let rows = wrapped(cols + 1, at: cols)
    let read = fixture.read { fixture.presents($0, unit: "6-7", rows: rows) }
    XCTAssertNil(
      fixture.notPresented(read, unit: "6-7", rows: rows),
      "a line of \(cols + 1) characters must wrap to two rows of \(cols) and 1, so Neovim's"
        + " window is \(cols) columns wide, the page's answer")
  }

  // MARK: - EF6

  /// EF6. A narrower pane changes the grid's columns and the slot's rows together. The grid is
  /// the heading's before the cursor moves, and each grid is then read with the paragraph's slot
  /// standing, so its columns are those the paragraph fits.
  func testANarrowerPaneChangesTheColumnsAndTheSlotsRowsTogether() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard awaitHeadingGrid(fixture) != nil, fixture.moveCursor(to: 6),
      awaitPresented(fixture, unit: "6-7", rows: charlie, "on line 6") != nil,
      let wide = awaitPageGrid(fixture)
    else { return }
    let c0 = wide.cols
    let count = 2 * c0 + 1
    fixture.base.typeEx("call setline(6, repeat('x', \(count)))")
    guard
      awaitPresented(
        fixture, unit: "6-7", rows: wrapped(count, at: c0), "at \(c0) columns") != nil
    else { return }

    fixture.window.setContentSize(NSSize(width: 480, height: 640))
    defer { fixture.window.setContentSize(TerminalViewFixture.windowSize) }
    var narrow: Fixture.GridCells?
    let answered = fixture.base.wake(until: {
      narrow = fixture.pageGrid()
      return (narrow?.cols ?? c0) < c0
    })
    guard answered, let c1 = narrow?.cols else {
      XCTFail(
        "premise: the page in a 480 pt window must answer fewer columns than \(c0); it answers"
          + " \(String(describing: narrow))")
      return
    }
    guard (count + c1 - 1) / c1 != 3 else {
      XCTFail(
        "premise: the line of \(count) must wrap to other than 3 rows at \(c1) columns, or the"
          + " slot's rows read the same at both widths")
      return
    }

    var seen: Fixture.GridCells?
    let resized = fixture.base.wake(until: {
      seen = fixture.gridCells()
      return seen?.cols == c1
    })
    XCTAssertTrue(
      resized,
      "the pane's grid must take the page's \(c1) columns once the pane narrows from \(c0); it"
        + " reads \(String(describing: seen))")
    let rows = wrapped(count, at: c1)
    let read = fixture.read { fixture.presents($0, unit: "6-7", rows: rows) }
    XCTAssertNil(
      fixture.notPresented(read, unit: "6-7", rows: rows),
      "at \(c1) columns the line of \(count) must wrap to \(rows.count - 1) rows in the slot,"
        + " the first \(c1) wide; rows of \(c0) mean the grid kept its columns")
  }

  // MARK: - EF7

  /// EF7. Edit, which makes the pane plain, gives its grid the native size, and Edit in Place,
  /// which turns it back in place, presents the cursor's unit and gives the grid the page's again.
  func testFlippingToPlainShowsTheNativeGridAndBackPresentsTheCursorsUnit() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.win
    guard fixture.moveCursor(to: 3),
      awaitPresented(
        fixture, unit: "3-5", rows: ["Bravo paragraph one", "bravo paragraph two", ""],
        "on line 3") != nil,
      let page = awaitPageGrid(fixture)
    else { return }
    guard let native = fixture.nativeGrid(), native != page else {
      XCTFail(
        "premise: the page's grid \(page) must differ from the native grid"
          + " \(String(describing: fixture.nativeGrid())), or Edit changes no size")
      return
    }

    container.editSource()
    guard fixture.base.wake(until: { container.previewWebViews[win] == nil }) else {
      XCTFail("premise: the pane Edit made plain must leave its page")
      return
    }
    var seen: Fixture.GridCells?
    let plain = fixture.base.wake(until: {
      seen = fixture.gridCells()
      return seen == fixture.nativeGrid()
    })
    XCTAssertTrue(
      plain,
      "the plain pane's grid must take the native size \(String(describing: fixture.nativeGrid()));"
        + " it reads \(String(describing: seen)), the page having answered \(page)")
    if plain, let now = fixture.nativeGrid() {
      XCTAssertEqual(
        strays(from: now, fixture), [],
        "the plain pane's grid must stay the native size \(now) through a \(Fixture.settle) s"
          + " settle; these reads differ")
    }

    fixture.base.typeEx("call cursor(6, 1)")
    container.editInPlace()
    guard fixture.waitForCursorLine(6), fixture.waitForPage() else { return }
    let back = fixture.read { fixture.presents($0, unit: "6-7", rows: self.charlie) }
    XCTAssertNil(
      fixture.notPresented(back, unit: "6-7", rows: charlie),
      "after Edit to plain, a move to line 6 and Edit in Place, the page must present the unit"
        + " 6-7")
    guard let answer = fixture.pageGrid() else {
      XCTFail("premise: the returning page answered no grid")
      return
    }
    let returned = fixture.base.wake(until: {
      seen = fixture.gridCells()
      return seen == answer
    })
    XCTAssertTrue(
      returned,
      "the grid must take the returning page's answer \(answer); it reads"
        + " \(String(describing: seen)), the native cells giving"
        + " \(String(describing: fixture.nativeGrid()))")
    if returned {
      XCTAssertEqual(
        strays(from: answer, fixture), [],
        "the grid must stay the page's answer \(answer) through a \(Fixture.settle) s settle;"
          + " these reads differ")
    }
  }

  // MARK: - EF8

  /// EF8. A line added in Insert mode swaps in the body whose table takes it and keeps the slot
  /// on the cursor's unit, with no reading between that shows the old body with the new range or
  /// the new body with nothing active.
  func testATableTakenAfterAnEditSwapsTheBodyAndKeepsTheSlot() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 6),
      awaitPresented(fixture, unit: "6-7", rows: charlie, "before the keys") != nil
    else { return }

    fixture.type("A")
    fixture.pressReturn()
    fixture.type("Y")
    var broken: [String] = []
    let check: (Fixture.PageRead) -> Void = { read in
      guard let reading = read.reading, reading.slots == 1,
        reading.hidden == ["6-7"] || reading.hidden == ["6-8"]
      else {
        broken.append(read.summary)
        return
      }
    }
    let rows = ["Charlie paragraph", "Y", ""]
    fixture.watch(until: { fixture.presents($0, unit: "6-8", rows: rows) }, each: check)
    let after = fixture.readOnce()
    fixture.watch(for: Fixture.settle, each: check)
    fixture.pressEscape()

    XCTAssertNil(
      fixture.notPresented(after, unit: "6-8", rows: rows),
      "after `A`, Return and `Y` on line 6 the page must present the unit 6-8, the new body's,"
        + " with the typed line among its rows")
    XCTAssertEqual(
      broken, [],
      "every reading from the keys through a \(Fixture.settle) s settle must hold one slot with"
        + " 6-7 or 6-8 hidden; these do not. 6-7 and 8-9 hidden is the old body under the new"
        + " range, and nothing hidden a body with nothing active")
  }

  // MARK: - EF9

  /// EF9. Two panes edit the source in place: typing in one moves the other's range with its
  /// lines, and scrolls nothing in the other's page.
  func testTypingInOnePaneMovesTheOthersRangeAndScrollsNothingThere() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let probePath = fixture.probePath
    let b = fixture.win
    guard fixture.moveCursor(to: 6) else { return }
    fixture.base.typeEx("vsplit")
    var a: Int64 = 0
    var rows: [Int64] = []
    let split = fixture.base.wake(until: {
      a = container.activeWin
      // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalars out.
      rows = []
      for row in handle.in_place() where row.source_path().toString() == probePath {
        rows.append(row.win())
      }
      return a != 0 && a != b && rows.contains(a) && rows.contains(b)
    })
    guard split else {
      XCTFail(
        "premise: `:vsplit` must make a window other than \(b) active, both editing probe.md in"
          + " place; the active window is \(a), and in_place() holds \(rows) on it")
      return
    }
    guard
      waitForLoadedPage(
        of: a, in: container, live: fixture.base.live, file: #filePath, line: #line),
      waitForLoadedPage(
        of: b, in: container, live: fixture.base.live, file: #filePath, line: #line),
      awaitPageGrid(fixture, win: b) != nil,
      awaitPresented(fixture, unit: "6-7", rows: charlie, win: b, "in window \(b)") != nil
    else { return }
    guard let web = container.previewWebViews[b] else {
      XCTFail("premise: window \(b) must host its page's web view")
      return
    }
    _ = evaluateInLoadedPage(
      "const s = window.__wolfInPlace.slot();"
        + " window.scrollTo(0, Math.ceil(s.top + s.height) + 50); return '';", in: web,
      file: #filePath, line: #line)
    let start = fixture.readOnce(b)
    guard let reading = start.reading, let slot = reading.slot,
      slot.top + slot.height <= reading.scroll + Fixture.tolerance
    else {
      XCTFail(
        "premise: the scroll must leave window \(b)'s slot wholly above its viewport, so a"
          + " scroll to show it would move the page; the reading is \(start.summary)")
      return
    }
    let scroll = reading.scroll

    fixture.base.typeEx("call cursor(3, 1)")
    fixture.type("oInserted")
    fixture.pressEscape()
    var scrolled: [String] = []
    let check: (Fixture.PageRead) -> Void = { read in
      guard let now = read.reading?.scroll, abs(now - scroll) <= Fixture.tolerance else {
        scrolled.append(read.summary)
        return
      }
    }
    fixture.watch(
      b, until: { fixture.presents($0, unit: "7-8", rows: self.charlie, win: b) }, each: check)
    let after = fixture.readOnce(b)
    fixture.watch(b, for: Fixture.settle, each: check)

    XCTAssertNil(
      fixture.notPresented(after, unit: "7-8", rows: charlie, win: b),
      "a line opened below line 3 in window \(a) moves window \(b)'s cursor line to 7, so \(b)'s"
        + " page must present the unit 7-8; 6-7 means its frame was never presented again")
    XCTAssertEqual(
      scrolled, [],
      "window \(b)'s page must hold its scroll \(scroll) at every wake from the keys in \(a)"
        + " through a \(Fixture.settle) s settle; these readings differ. A scroll to its slot is"
        + " a presentation carrying a cursor")
  }

  // MARK: - EF10

  /// EF10. The focused pane's cursor takes the mode's shape, filled; a pane not focused shows a
  /// hollow cursor.
  func testAPaneNotFocusedShowsAHollowCursorAndAFocusedOneTheModesShape() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 3),
      awaitPresented(
        fixture, unit: "3-5", rows: ["Bravo paragraph one", "bravo paragraph two", ""],
        "on line 3") != nil
    else { return }
    fixture.window.reportsKey = true
    defer { fixture.window.reportsKey = false }
    let tolerance = Fixture.tolerance
    let transparent = self.transparent

    let block = fixture.read {
      guard let cursor = $0.cursor, let cell = $0.cell else { return false }
      return cursor.border == "none" && cursor.background != transparent
        && abs(cursor.width - cell.width) <= tolerance
    }
    let blockCursor = block.reading?.cursor
    XCTAssertEqual(
      blockCursor?.border, "none",
      "in a key window in Normal mode the cursor must have no border; the reading is"
        + " \(block.summary), a solid border meaning it was drawn hollow, nil no cursor")
    XCTAssertNotEqual(
      blockCursor?.background ?? transparent, transparent,
      "in a key window in Normal mode the cursor must be filled; the reading is \(block.summary)")
    XCTAssertEqual(
      blockCursor?.width ?? 0, block.reading?.cell?.width ?? -1, accuracy: tolerance,
      "in Normal mode the cursor must be a block one cell wide; the reading is \(block.summary)")

    fixture.type("i")
    let bar = fixture.read {
      guard let cursor = $0.cursor, let cell = $0.cell else { return false }
      return cursor.background != transparent && abs(cursor.width - cell.width * 0.25) <= tolerance
    }
    fixture.pressEscape()
    XCTAssertNotEqual(
      bar.reading?.cursor?.background ?? transparent, transparent,
      "in Insert mode the focused cursor must be filled; the reading is \(bar.summary)")
    XCTAssertEqual(
      bar.reading?.cursor?.width ?? 0, (bar.reading?.cell?.width ?? -1) * 0.25,
      accuracy: tolerance,
      "in Insert mode the cursor must be a bar a quarter of the cell wide, the mode's ver25; the"
        + " reading is \(bar.summary), a cell-wide one meaning the mode's shape was not drawn")

    fixture.window.reportsKey = false
    let hollow = fixture.read {
      $0.cursor?.border == "solid" && $0.cursor?.background == transparent
    }
    XCTAssertEqual(
      hollow.reading?.cursor?.border, "solid",
      "in a window that is not key the cursor must be drawn hollow, with a solid border; the"
        + " reading is \(hollow.summary)")
    XCTAssertEqual(
      hollow.reading?.cursor?.background, transparent,
      "in a window that is not key the cursor must paint no fill; the reading is"
        + " \(hollow.summary)")
  }

  // MARK: - EF11

  /// EF11. A preview of the source beside the pane is presented nothing at any wake, and follows
  /// the cursor as the in-place page presents its unit.
  func testAPreviewBesideThePaneIsPresentedNothingAndFollowsTheCursor() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let probePath = fixture.probePath
    guard fixture.waitForCursorLine(1),
      awaitPresented(fixture, unit: "1-2", rows: ["# Alpha heading", ""], "on arrival") != nil
    else { return }

    container.previewInOtherPane()
    var other: Int64 = 0
    let previewed = fixture.base.wake(until: {
      other = 0
      // `previews()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.previews()
      where row.win() != fixture.win && row.source_path().toString() == probePath {
        other = row.win()
      }
      return other != 0
    })
    guard previewed, container.activeWin == fixture.win else {
      XCTFail(
        "premise: Preview in Another Pane must preview probe.md in a window other than"
          + " \(fixture.win), leaving that one active; found window \(other), the active one"
          + " being \(container.activeWin)")
      return
    }
    guard
      waitForLoadedPage(
        of: other, in: container, live: fixture.base.live, file: #filePath, line: #line)
    else { return }
    var active: [String] = []
    var lastPreview = fixture.readOnce(other)
    guard let startScroll = lastPreview.reading?.scroll else {
      XCTFail("premise: the preview's page must answer a reading; it reads \(lastPreview.raw)")
      return
    }
    let check: (Fixture.PageRead) -> Void = { read in
      lastPreview = read
      guard let reading = read.reading, reading.slots == 0, reading.hidden.isEmpty else {
        active.append(read.summary)
        return
      }
    }
    check(lastPreview)

    fixture.base.typeEx("call cursor(130, 1)")
    let zulu = ["Zulu paragraph"]
    var inPlace = fixture.readOnce()
    fixture.watch(
      other,
      until: { preview in
        inPlace = fixture.readOnce()
        return preview.scroll > startScroll
          && (inPlace.reading.map { fixture.presents($0, unit: "130-130", rows: zulu) } ?? false)
      }, each: check)

    XCTAssertNil(
      fixture.notPresented(inPlace, unit: "130-130", rows: zulu),
      "after a move to line 130 the in-place page must present the unit 130-130")
    XCTAssertGreaterThan(
      lastPreview.reading?.scroll ?? startScroll, startScroll,
      "the preview must follow the source's cursor to line 130, scrolling down from"
        + " \(startScroll); the last reading is \(lastPreview.summary)")
    XCTAssertEqual(
      active, [],
      "the preview's page must hide no unit and hold no slot at any wake; these readings do")
  }

  // MARK: - EF12

  /// EF12. While the newest body leads the one the window's frame names, a coalesced reload pass
  /// reads no body across the bridge and leaves the selection cached for the page, which Copy
  /// reads.
  ///
  /// Neovim is made to refuse every unit table core offers from then on, as it refuses one whose
  /// tick has passed, so the frame keeps naming its body while an edit publishes a newer one.
  /// The pass runs with no wake and no turn of the run loop between the selection's caching and
  /// the reads, so no message from the page can change the cache.
  func testAReloadPassOverAFramedPageReadsNoBodyAndKeepsTheSelection() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard fixture.moveCursor(to: 3),
      awaitPresented(
        fixture, unit: "3-5", rows: ["Bravo paragraph one", "bravo paragraph two", ""],
        "on line 3") != nil
    else { return }
    guard let named = fixture.coreFrame()?.version else {
      XCTFail("premise: window \(win) must have a frame once its page presents the unit 3-5")
      return
    }

    fixture.base.typeEx("lua wolf_set_unit_table = function() return false end")
    fixture.base.typeEx("call setline(130, 'Zulu edited')")
    var newest: UInt64 = 0
    var frame: UInt64?
    let leads = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.in_place() where row.win() == win {
        newest = row.body_version()
      }
      frame = fixture.coreFrame()?.version
      return newest > named && frame == named
    }
    guard leads else {
      XCTFail(
        "premise: after line 130 changed, with every unit table refused, the newest body must"
          + " lead the body \(named) the frame named; the newest is \(newest) and the frame names"
          + " \(String(describing: frame))")
      return
    }
    guard container.previewLiveDocuments[win] != nil, container.previewNavigations[win] == nil,
      container.pendingPreviewFragments[win] == nil,
      let held = container.lastPreviewLoads[win], held.bodyVersion != newest
    else {
      XCTFail(
        "premise: window \(win)'s page must hold a committed document, with no load in flight and"
          + " no fragment waiting, at a load other than the newest body \(newest), so the pass"
          + " takes the window and would swap the body in place; the live document is"
          + " \(String(describing: container.previewLiveDocuments[win])), the navigation in"
          + " flight \(String(describing: container.previewNavigations[win])) and the load held"
          + " \(String(describing: container.lastPreviewLoads[win]))")
      return
    }

    let selection = PreviewCopySeam.Selection(text: "Bravo paragraph one")
    container.recordPreviewSelection(win: win, selection: selection)
    let reads = container.pushedBodyReads
    container.reloadDirtyPreviews()

    XCTAssertEqual(
      container.pushedBodyReads - reads, 0,
      "a coalesced reload pass over window \(win), whose newest body \(newest) leads the body"
        + " \(named) its frame names, must read no body across the bridge; left is the bodies it"
        + " read, each copied whole for a page that takes only a body a frame names")
    XCTAssertEqual(
      container.activePaneSelection, selection,
      "the pass swaps no body into the page, which still holds the body its selection was made"
        + " in, so it must leave the selection Copy reads; left is activePaneSelection")
  }

  // MARK: - EF13

  /// EF13. A change of the window's key state, through `windowKeyChanged()` as both of
  /// `WolfWindowController`'s key handlers call it, presents the page with no wake: the cursor
  /// turns hollow when the window resigns key, and takes Insert mode's bar when it becomes key.
  func testAKeyChangePresentsTheCursorHollowAndBackWithNoWake() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 3),
      awaitPresented(
        fixture, unit: "3-5", rows: ["Bravo paragraph one", "bravo paragraph two", ""],
        "on line 3") != nil
    else { return }
    let window = fixture.window
    window.reportsKey = true
    defer { window.reportsKey = false }
    let tolerance = Fixture.tolerance
    let transparent = self.transparent
    let isBar: (Fixture.PageReading) -> Bool = { reading in
      guard let cursor = reading.cursor, let cell = reading.cell else { return false }
      return cursor.border == "none" && cursor.background != transparent
        && abs(cursor.width - cell.width * 0.25) <= tolerance
    }
    let isHollow: (Fixture.PageReading) -> Bool = {
      $0.cursor?.border == "solid" && $0.cursor?.background == transparent
    }

    fixture.type("i")
    let focused = fixture.read(until: isBar)
    guard focused.reading.map(isBar) ?? false else {
      XCTFail(
        "premise: in a key window in Insert mode the cursor must be a filled bar a quarter of a"
          + " cell wide, the mode's ver25; the reading is \(focused.summary)")
      return
    }

    window.reportsKey = false
    fixture.container.windowKeyChanged()
    let resigned = readWithNoWake(fixture, until: isHollow)
    XCTAssertTrue(
      resigned.reading.map(isHollow) ?? false,
      "once the window resigns key, windowKeyChanged() must present the cursor hollow, a solid"
        + " border with no fill, with no wake; the reading is \(resigned.summary), a filled bar"
        + " meaning no present ran")

    window.reportsKey = true
    fixture.container.windowKeyChanged()
    let became = readWithNoWake(fixture, until: isBar)
    XCTAssertTrue(
      became.reading.map(isBar) ?? false,
      "once the window becomes key again, windowKeyChanged() must present the cursor in Insert"
        + " mode's shape, a filled bar a quarter of a cell wide, with no wake; the reading is"
        + " \(became.summary), a hollow block meaning no present ran")
    fixture.pressEscape()
  }

  // MARK: - EF14

  /// EF14. `v` then `j` from a unit's last line presents both units raw, the selected blank line
  /// in `Visual`'s background, moves no block above the upper unit at any wake, and Escape
  /// presents the cursor's unit alone, rendering the one the selection started in.
  func testVThenJAcrossAUnitsEndShowsBothUnitsRawAndEscRendersTheLeftOne() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let visual = fixture.visualBackground(), fixture.moveCursor(to: 49),
      awaitPresented(
        fixture, unit: "48-49", rows: ["Filler paragraph 20.", ""], "on line 49") != nil
    else { return }
    _ = fixture.evaluateInPage(
      "const s = window.__wolfInPlace.slot();"
        + " window.scrollTo(0, Math.round(s.top - innerHeight / 3)); return '';")
    let start = fixture.readOnce()
    let tolerance = Fixture.tolerance
    guard let reading = start.reading, let slot = reading.slot, let cell = reading.cell,
      let next = reading.units["50-51"], reading.scroll > 0,
      slot.top >= reading.scroll - tolerance,
      slot.top + slot.height <= reading.scroll + reading.viewport + tolerance,
      next.top >= -tolerance, next.bottom + 3 * cell.height <= reading.viewport + tolerance
    else {
      XCTFail(
        "premise: the page must scroll past its top with the slot and the unit 50-51, plus three"
          + " cells below it, wholly in view, so the selection's growth needs no scroll; the"
          + " reading is \(start.summary), 50-51 at"
          + " \(String(describing: start.reading?.units["50-51"]))")
      return
    }
    let unpainted = fixture.paintedRows()
    guard let unpainted, unpainted.allSatisfy({ $0.backgrounds.isEmpty }) else {
      XCTFail(
        "premise: before `v` no run in the slot may paint a background, so one after `j` is the"
          + " selection's; the rows as (data-row, backgrounds) are"
          + " \(String(describing: unpainted))")
      return
    }
    var above: [String: Double] = [:]
    for (unit, element) in reading.units {
      let last = unit.split(separator: "-").last.flatMap { Int($0) } ?? Int.max
      if last < 48 {
        above[unit] = element.top
      }
    }
    var moved: [String] = []
    let check: (Fixture.PageRead) -> Void = { read in
      guard let units = read.reading?.units else {
        moved.append(read.summary)
        return
      }
      for (unit, top) in above {
        guard let now = units[unit]?.top, abs(now - top) <= tolerance else {
          moved.append("\(unit) from \(top) to \(String(describing: units[unit]?.top))")
          continue
        }
      }
    }

    fixture.type("v")
    fixture.type("j")
    let both = ["Filler paragraph 20.", "", "Filler paragraph 21.", ""]
    fixture.watch(until: { $0.hidden == ["48-49", "50-51"] && $0.rows == both }, each: check)
    fixture.watch(for: Fixture.settle, each: check)
    let selected = fixture.readOnce()
    let grown = selected.reading.flatMap { r in
      r.slot.flatMap { s in r.cell.map { abs(s.height - 4 * $0.height) <= tolerance } }
    }
    XCTAssertTrue(
      selected.reading?.hidden == ["48-49", "50-51"] && selected.reading?.rows == both
        && grown == true,
      "after `v` then `j` from line 49 the page must hide exactly 48-49 and 50-51, the units of"
        + " the selection's start and of the cursor, behind a slot 4 cells tall holding \(both);"
        + " the reading is \(selected.summary). 50-51 alone hidden is the cursor's unit alone")
    let painted = fixture.paintedRows()
    let visualRows = painted?.filter { $0.backgrounds.contains(visual) }.map(\.row)
    XCTAssertEqual(
      visualRows, ["1"],
      "after `v` then `j`, slot row 1, line 49, the selected blank line, must hold a run painting"
        + " `Visual`'s background \(visual), and no other row; the rows as (data-row,"
        + " backgrounds) are \(String(describing: painted))")

    fixture.pressEscape()
    let twentyOne = ["Filler paragraph 21.", ""]
    fixture.watch(until: { fixture.presents($0, unit: "50-51", rows: twentyOne) }, each: check)
    fixture.watch(for: Fixture.settle, each: check)
    let after = fixture.readOnce()
    XCTAssertNil(
      fixture.notPresented(after, unit: "50-51", rows: twentyOne),
      "after Escape the page must present the unit 50-51 alone, the cursor's, and render 48-49"
        + " again. 48-49 still hidden is a selection's range that outlived the mode")
    XCTAssertEqual(
      moved, [],
      "no block above 48-49, the selection's upper unit, may move in the viewport at any wake"
        + " from `v` through Escape and a \(Fixture.settle) s settle; these did, each from its"
        + " viewport top before `v`. A move of them all by one amount is a scroll")
  }

  // MARK: - EF15

  /// EF15. The pane's grid follows the cursor's block: on the heading it is the columns the
  /// heading's slot fits, and a heading line as long as them wraps there; on the indented
  /// paragraph it is the paragraph's, more of them, and a line one longer wraps there; back on
  /// the heading it is the heading's again (specs/edit-in-place.md#the-panes-grid).
  func testTheGridFollowsTheCursorFromAHeadingToAParagraphAndBack() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let heading = awaitHeadingGrid(fixture) else { return }
    let hc = heading.cols
    fixture.base.typeEx("call setline(1, '# ' . repeat('x', \(hc)))")
    let alpha = headingRows("#", hc, at: hc)
    let long = fixture.read { fixture.presents($0, unit: "1-2", rows: alpha) }
    XCTAssertNil(
      fixture.notPresented(long, unit: "1-2", rows: alpha),
      "a heading line of `# ` and \(hc) `x`s must wrap at the heading's \(hc) columns, the run"
        + " on a row of its own")

    guard fixture.moveCursor(to: 6),
      awaitPresented(fixture, unit: "6-7", rows: charlie, "on line 6") != nil,
      let paragraph = awaitGridFollows(fixture, "after a move to the paragraph on line 6")
    else { return }
    let pc = paragraph.cols
    guard pc > hc + 2 else {
      XCTFail(
        "premise: the paragraph's slot must fit more columns than the heading's \(hc) and its"
          + " `# `, or a line of either wraps alike; it fits \(pc)")
      return
    }
    fixture.base.typeEx("call setline(6, repeat('x', \(pc + 1)))")
    let rows = wrapped(pc + 1, at: pc)
    let wide = fixture.read { fixture.presents($0, unit: "6-7", rows: rows) }
    XCTAssertNil(
      fixture.notPresented(wide, unit: "6-7", rows: rows),
      "a line of \(pc + 1) `x`s on line 6 must wrap at the paragraph's \(pc) columns; rows of"
        + " \(hc) mean Neovim's window kept the heading's columns")

    guard fixture.moveCursor(to: 1) else { return }
    var seen: Fixture.GridCells?
    let back = fixture.base.wake(until: {
      seen = fixture.gridCells()
      return seen == heading
    })
    XCTAssertTrue(
      back,
      "back on the heading the pane's grid must be the heading's \(heading) again; it reads"
        + " \(String(describing: seen)), \(paragraph) being the paragraph's")
    let again = fixture.read { fixture.presents($0, unit: "1-2", rows: alpha) }
    XCTAssertNil(
      fixture.notPresented(again, unit: "1-2", rows: alpha),
      "back on the heading its line must wrap at its \(hc) columns again")
  }

  // MARK: - EF16

  /// EF16. One move to a long heading below the viewport, whose slot fits fewer columns than the
  /// paragraph the cursor left, ends with the cursor's box wholly in the viewport once the grid
  /// follows: the frame the resized grid brings follows the cursor as the move's would have
  /// (specs/edit-in-place-page.md#page-rules).
  func testAMoveToALongHeadingBelowShowsTheCursorOnceTheGridFollows() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 3),
      awaitPresented(
        fixture, unit: "3-5", rows: ["Bravo paragraph one", "bravo paragraph two", ""],
        "on line 3") != nil,
      let start = awaitGridFollows(fixture, "with the cursor on line 3")
    else { return }
    let count = start.cols - 3
    fixture.base.typeEx("call setline(120, '## ' . repeat('x', \(count)))")
    fixture.base.typeEx("call cursor(120, 9999)")

    var page: Fixture.GridCells?
    let read = fixture.read { reading in
      page = fixture.pageGrid()
      guard let cols = page?.cols, fixture.gridCells() == page else { return false }
      return fixture.presents(
        reading, unit: "120-121", rows: self.headingRows("##", count, at: cols))
    }
    guard let cols = page?.cols, cols < start.cols,
      fixture.notPresented(read, unit: "120-121", rows: headingRows("##", count, at: cols)) == nil,
      read.reading.map({ $0.rows.count > 2 }) == true
    else {
      XCTFail(
        "premise: after a move to the end of line 120, `## ` and \(count) `x`s, the page must"
          + " present 120-121 wrapped at the heading's columns, fewer than line 3's \(start.cols),"
          + " on more than one row, with the pane's grid the page's; the page answers"
          + " \(String(describing: page)), the pane's grid reads"
          + " \(String(describing: fixture.gridCells())), and the reading is \(read.summary)")
      return
    }
    let tolerance = Fixture.tolerance
    let cursor = read.reading?.cursor
    let viewport = read.reading?.viewport ?? 0
    XCTAssertTrue(
      cursor.map { $0.top >= -tolerance && $0.top + $0.height <= viewport + tolerance } ?? false,
      "once the grid follows the move to line 120, the cursor's box must lie wholly in the"
        + " \(viewport) px viewport; it reads top \(String(describing: cursor?.top)) and height"
        + " \(String(describing: cursor?.height)), nil for no cursor")
  }

  // MARK: - EF17

  /// The script that wraps the page logic's `present()`, so that each call, once it returns,
  /// records its frame's `first`, `last` and `columns` and the page's `reach`: the largest right
  /// edge of a `.wolf-row > span` whose nearest `.wolf-slot` is the first slot not fixed over the
  /// viewport, less that slot's right edge, or `null` with none. It answers `installed`.
  private static let recorderScript = """
    const logic = window.__wolfInPlace;
    if (!logic) { return 'no page logic'; }
    window.__wolfPresentRecords = [];
    const seen = new WeakSet();
    const present = logic.present;
    logic.present = function (p) {
      const answer = present.apply(this, arguments);
      if (p && typeof p === 'object' && !seen.has(p)) {
        seen.add(p);
        const slot = Array.from(document.querySelectorAll('.wolf-slot'))
          .find((s) => getComputedStyle(s).position !== 'fixed');
        let reach = null;
        if (slot) {
          const edge = slot.getBoundingClientRect().right;
          for (const run of slot.querySelectorAll('.wolf-row > span')) {
            if (run.closest('.wolf-slot') !== slot) { continue; }
            const past = run.getBoundingClientRect().right - edge;
            reach = reach === null ? past : Math.max(reach, past);
          }
        }
        const f = p.frame || {};
        window.__wolfPresentRecords.push(
          { first: f.first, last: f.last, columns: f.columns, reach });
      }
      return answer;
    };
    return 'installed';
    """

  /// The script that answers what `recorderScript` recorded, as JSON, `null` with no recorder.
  private static let recordsScript =
    "return JSON.stringify(window.__wolfPresentRecords || null);"

  /// One call of `present()` as `recorderScript` records it.
  private struct PresentRecord: Decodable, CustomStringConvertible {
    let first: Int
    let last: Int
    let columns: Int
    let reach: Double?

    var description: String {
      "\(first)-\(last) at \(columns) columns, reach \(reach.map { "\($0)" } ?? "null")"
    }
  }

  /// EF17. No presentation the front-end hands the page leaves a row past the right edge of the
  /// slot that stands: on the move back from the paragraph to a heading line as long as the
  /// heading's columns, whose first frame comes wrapped at the paragraph's, the page shows what
  /// it showed until the frame at the heading's columns comes
  /// (specs/edit-in-place-page.md#page-rules). The test reads the page after each `present()` the
  /// front-end makes, through a wrapper it installs in the page, and records each presentation
  /// object once: the page's own draw at the bound hands `present()` the object it held, which
  /// the rule lets it draw as it came.
  func testNoPresentationLeavesARowPastItsSlotsRightEdge() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let heading = awaitHeadingGrid(fixture) else { return }
    let hc = heading.cols
    fixture.base.typeEx("call setline(1, '# ' . repeat('x', \(hc)))")
    let alpha = headingRows("#", hc, at: hc)
    guard
      awaitPresented(fixture, unit: "1-2", rows: alpha, "with line 1 `# ` and \(hc) `x`s") != nil,
      let web = fixture.web,
      let installed = evaluateInLoadedPage(
        Self.recorderScript, in: web, file: #filePath, line: #line)
    else { return }
    guard installed == "installed" else {
      XCTFail(
        "premise: the recorder must wrap the page logic's present(); it answered \(installed)")
      return
    }

    guard fixture.moveCursor(to: 6),
      awaitPresented(fixture, unit: "6-7", rows: charlie, "on line 6") != nil,
      let paragraph = awaitGridFollows(fixture, "after a move to the paragraph on line 6")
    else { return }
    let pc = paragraph.cols
    guard pc > hc + 2 else {
      XCTFail(
        "premise: the paragraph's slot must fit more columns than the heading's \(hc) and its"
          + " `# `, or line 1 wraps alike at both and no frame of it runs past the heading's"
          + " slot; it fits \(pc)")
      return
    }

    guard fixture.moveCursor(to: 1) else { return }
    var seen: Fixture.GridCells?
    guard
      fixture.base.wake(until: {
        seen = fixture.gridCells()
        return seen == heading
      })
    else {
      XCTFail(
        "premise: back on the heading the pane's grid must be the heading's \(heading) again; it"
          + " reads \(String(describing: seen)), \(paragraph) being the paragraph's")
      return
    }
    guard awaitPresented(fixture, unit: "1-2", rows: alpha, "back on the heading") != nil,
      let raw = evaluateInLoadedPage(Self.recordsScript, in: web, file: #filePath, line: #line)
    else { return }
    guard let records = try? JSONDecoder().decode([PresentRecord].self, from: Data(raw.utf8))
    else {
      XCTFail(
        "premise: the recorder's records must decode, each a frame's first, last and columns and"
          + " a reach; they read \(raw), null for a page that lost the recorder")
      return
    }
    let listing = records.map(\.description).joined(separator: "; ")
    guard records.contains(where: { $0.first == 1 && $0.last == 2 && $0.columns == pc }) else {
      XCTFail(
        "premise: a record must name 1-2 at the paragraph's \(pc) columns, the first frame of the"
          + " move back wrapped at the paragraph's count, or this test reads no frame the page"
          + " must hold back; the records are \(listing)")
      return
    }
    let past = records.filter { ($0.reach ?? -.infinity) > Fixture.tolerance }
    XCTAssertTrue(
      past.isEmpty,
      "after every present() the front-end made, the rightmost run of the slot that stands must"
        + " end at most \(Fixture.tolerance) px past its right edge, or no slot or run must stand;"
        + " the heading fits \(hc) columns and the paragraph \(pc). Past it:"
        + " \(past.map(\.description)). Every record, in order: \(listing)")
  }
}

// The frames an edit-in-place page presents and its pane's grid, in a real web view over a core.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// What the page of an edit pane that edits in place shows of its window's frames
/// (`specs/markdown-stylesheet.md#active-range`, `specs/edit-in-place.md#presenting-frames`), and
/// the pane's grid sized in the page's cells while it shows the page
/// (`specs/edit-in-place.md#the-panes-grid`): the slot holds the frame's
/// rows, typing reaches them, a wrap grows the slot, a retarget moves nothing above, the grid
/// follows the page's answer and leaves it with the page, a table taken after an edit keeps the
/// slot, another window's page follows its own frame, the cursor hollows out of focus, on a wake
/// and on a key change, a preview is presented nothing, and a reload pass reads no body for a
/// framed page and keeps its selection. A selection across a unit's end shows both units raw
/// with the selection drawn, and its end renders the unit left.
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
///   one; the long lines here are runs of `x`, which wrap at the window's width.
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
@MainActor
final class EditInPlaceFrameTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The rows of the unit `6-7` as the source writes it.
  private let charlie = ["Charlie paragraph", ""]

  /// The computed background of an element that paints none.
  private let transparent = "rgba(0, 0, 0, 0)"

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
  /// by one cell.
  func testALineThatWrapsGrowsTheSlotByACellAndMovesTheBlockBelow() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let grid = awaitPageGrid(fixture) else { return }
    let cols = grid.cols
    fixture.base.typeEx("call setline(6, repeat('x', \(cols - 1)))")
    guard fixture.moveCursor(to: 6) else { return }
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
  /// to two rows in the page.
  func testTheGridIsSizedInThePagesCells() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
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
    guard fixture.moveCursor(to: 6) else { return }
    let rows = wrapped(cols + 1, at: cols)
    let read = fixture.read { fixture.presents($0, unit: "6-7", rows: rows) }
    XCTAssertNil(
      fixture.notPresented(read, unit: "6-7", rows: rows),
      "a line of \(cols + 1) characters must wrap to two rows of \(cols) and 1, so Neovim's"
        + " window is \(cols) columns wide, the page's answer")
  }

  // MARK: - EF6

  /// EF6. A narrower pane changes the grid's columns and the slot's rows together.
  func testANarrowerPaneChangesTheColumnsAndTheSlotsRowsTogether() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let wide = awaitPageGrid(fixture) else { return }
    let c0 = wide.cols
    let count = 2 * c0 + 1
    fixture.base.typeEx("call setline(6, repeat('x', \(count)))")
    guard fixture.moveCursor(to: 6),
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

  /// EF7. Flipping the pane to plain gives its grid the native size, and flipping it back
  /// presents the cursor's unit and gives the grid the page's again.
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
          + " \(String(describing: fixture.nativeGrid())), or the flip changes no size")
      return
    }

    container.toggleEditInPlace()
    guard fixture.base.wake(until: { container.previewWebViews[win] == nil }) else {
      XCTFail("premise: the pane turned plain must leave its page")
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
    container.toggleEditInPlace()
    guard fixture.waitForCursorLine(6), fixture.waitForPage() else { return }
    let back = fixture.read { fixture.presents($0, unit: "6-7", rows: self.charlie) }
    XCTAssertNil(
      fixture.notPresented(back, unit: "6-7", rows: charlie),
      "after a flip to plain, a move to line 6 and a flip back, the page must present the unit"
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
    guard container.previewLiveDocuments[win] != nil, container.previewLoadsInFlight[win] == nil,
      container.pendingPreviewFragments[win] == nil,
      let held = container.lastPreviewLoads[win], held.bodyVersion != newest
    else {
      XCTFail(
        "premise: window \(win)'s page must hold a committed document, with no load in flight and"
          + " no fragment waiting, at a load other than the newest body \(newest), so the pass"
          + " takes the window and would swap the body in place; the live document is"
          + " \(String(describing: container.previewLiveDocuments[win])), the loads in flight"
          + " \(String(describing: container.previewLoadsInFlight[win])) and the load held"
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

  /// `Visual`'s background as the page computes a run's, `rgb(r, g, b)`, read from Neovim through
  /// a typed `writefile`; `nil`, with the test failed as a premise, when it never lands or is no
  /// `#rrggbb`. It types a command line, so it runs before any selection.
  private func visualBackground(_ fixture: Fixture) -> String? {
    let path = (fixture.probePath as NSString).deletingLastPathComponent + "/visual.txt"
    try? FileManager.default.removeItem(atPath: path)
    fixture.base.typeEx(
      "call writefile([synIDattr(synIDtrans(hlID('Visual')), 'bg#')], '\(path)')")
    var hex = ""
    _ = fixture.base.wake(until: {
      hex =
        (try? String(contentsOfFile: path, encoding: .utf8))?
        .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      return !hex.isEmpty
    })
    let digits = hex.dropFirst()
    guard hex.hasPrefix("#"), digits.count == 6, let value = Int(digits, radix: 16) else {
      XCTFail("premise: Neovim must write `Visual`'s background as #rrggbb; it wrote \(hex)")
      return nil
    }
    return "rgb(\(value >> 16), \((value >> 8) & 0xff), \(value & 0xff))"
  }

  /// Each slot row's `data-row` and the computed background of each of its runs that paints one,
  /// read from the page with no wake; `nil` when the page answers no such list.
  private func paintedRows(_ fixture: Fixture) -> [(row: String, backgrounds: [String])]? {
    guard
      let raw = fixture.evaluateInPage(
        "return JSON.stringify(Array.from(document.querySelectorAll('.wolf-slot .wolf-row'),"
          + " (row) => [row.getAttribute('data-row'), Array.from(row.children,"
          + " (run) => getComputedStyle(run).backgroundColor).filter((bg) => bg !== '"
          + transparent + "')]));"),
      let rows = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [[Any]]
    else { return nil }
    var painted: [(row: String, backgrounds: [String])] = []
    for entry in rows {
      guard entry.count == 2, let row = entry[0] as? String, let backgrounds = entry[1] as? [String]
      else { return nil }
      painted.append((row, backgrounds))
    }
    return painted
  }

  /// EF14. `v` then `j` from a unit's last line presents both units raw, the selected blank line
  /// in `Visual`'s background, moves no block above the upper unit at any wake, and Escape
  /// presents the cursor's unit alone, rendering the one the selection started in.
  func testVThenJAcrossAUnitsEndShowsBothUnitsRawAndEscRendersTheLeftOne() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let visual = visualBackground(fixture), fixture.moveCursor(to: 49),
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
    let unpainted = paintedRows(fixture)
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
    let painted = paintedRows(fixture)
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
}

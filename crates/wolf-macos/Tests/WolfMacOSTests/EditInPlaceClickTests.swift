// Clicks on an edit-in-place page and on its pane's strip, in a real web view over a live core.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A press, drag and release of the primary button over the page of an edit pane that edits in
/// place (`specs/edit-in-place.md#clicks`, `specs/edit-in-place-page.md#the-rows`,
/// `specs/edit-in-place-page.md#page-rules`, `specs/preview-trust.md#4-following-a-clicked-link`):
/// a click on rendered text places the cursor and keeps its unit's top where it was, a click on
/// the rows places it at the cell, a drag on the rows selects in Neovim and a drag on rendered
/// text is the page's own, a click focuses its pane, a link is followed but with Option, a
/// preview's page asks nothing, and a press on the pane's strip sends Neovim nothing. On the
/// rows, a double click selects a word in Neovim, a Shift press extends the selection and a
/// right press asks nothing; a move at a press's own point on rendered text makes no drag; and a
/// click left of the slot, in its block's indent, places the cursor at its row's first cell.
///
/// Each test builds an `EditInPlaceViewFixture` over `source` and waits for its page. AppKit
/// routes no event to a page offscreen, so a test drives the page's own listeners with
/// `MouseEvent`s dispatched through `EditInPlaceViewFixture.dispatchMouse`, and the strip with the
/// container's `mouseDown` and `mouseUp`. A dispatched event runs no default action, so a test
/// stands in for the page's selection by setting it from script, and for a link's navigation by
/// asking the page's navigation delegate with a `StubNavigationAction`. A point is read from the
/// page: a cell's is the centre of the box `cell(row, col)` answers, and a word's the centre of a
/// `Range` over it outside `.wolf-slot`.
///
/// ## Premises about the components
///
/// - A dispatched, cancelable `mousedown` answers `false` to `dispatchEvent` when a listener on an
///   ancestor cancels it and `true` on rendered text; a span inside a `cursor: text` box computes
///   `text` and a paragraph `auto`; and a capture listener on `document` reads the event's
///   `button`, `buttons`, `detail` and `altKey`. This printed
///   `[false,true,"text","auto",[[0,1,1,true],[0,1,2,false]]]`:
///
///   ~~~sh
///   nix develop --command tools/webview-probe.sh \
///     --markdown crates/wolf-core/tests/testdata/active-range/click.markdown \
///     --js "const d = document.createElement('div'); d.style.cursor = 'text';
///     const s = d.appendChild(document.createElement('span')); document.body.appendChild(d);
///     d.addEventListener('mousedown', (e) => e.preventDefault()); const seen = [];
///     document.addEventListener('mousedown', (e) => seen.push([e.button, e.buttons, e.detail,
///     e.altKey]), true); const ev = (init) => new MouseEvent('mousedown',
///     Object.assign({ bubbles: true, cancelable: true }, init));
///     const p = document.querySelector('p');
///     return [s.dispatchEvent(ev({ buttons: 1, detail: 1, altKey: true })),
///     p.dispatchEvent(ev({ buttons: 1, detail: 2 })), getComputedStyle(s).cursor,
///     getComputedStyle(p).cursor, seen];"
///   ~~~
/// - A capture listener on `document` reads a dispatched event's `button`, `buttons`, `detail`,
///   `shiftKey` and `ctrlKey` as the event was made, for the secondary button too (CK9 to CK11).
///   This printed `[[2,2,1,false,false],[0,1,2,true,false]]`:
///
///   ~~~sh
///   nix develop --command tools/webview-probe.sh \
///     --markdown crates/wolf-core/tests/testdata/active-range/click.markdown \
///     --js "const seen = []; document.addEventListener('mousedown', (e) => seen.push([e.button,
///     e.buttons, e.detail, e.shiftKey, e.ctrlKey]), true); const p = document.querySelector('p');
///     p.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 2,
///     buttons: 2, detail: 1, shiftKey: false })); p.dispatchEvent(new MouseEvent('mousedown',
///     { bubbles: true, cancelable: true, button: 0, buttons: 1, detail: 2, shiftKey: true }));
///     return seen;"
///   ~~~
/// - Under Wolf's runtime, a press with a click count of 2 on a word selects it, the cursor at its
///   end; a plain press places the cursor at the cell; a Shift press extends a selection from the
///   cursor to the cell; and a Ctrl press jumps to a tag and selects nothing (CK9, CK10). Each
///   case runs in a Neovim of its own, so that Neovim's own click timing makes no multi-click of
///   two presses. The modifier is the one core sends for a press: the count, then `C-` and `S-`.
///   The first loop printed `["v",1,7,1,15]` and `["n",1,9,1,9]`, the second
///   `["v",1,1,2,7,""]` and `["n",2,7,2,7,"E426: Tag not found: paragraph"]`:
///
///   ~~~sh
///   for m in 2 ''; do nix develop --command tools/nvim-probe.sh --wolf --ui 40x6 --only '' \
///     --ex 'call setline(1, ["Bravo paragraph one", "bravo paragraph two"])' \
///     --ex "lua vim.api.nvim_input_mouse(\"left\", \"press\", \"$m\", 2, 0, 8)
///     vim.api.nvim_input_mouse(\"left\", \"release\", \"\", 2, 0, 8)" \
///     --eval '[mode(1), line("v"), col("v"), line("."), col(".")]'; done
///   for m in S- C-; do nix develop --command tools/nvim-probe.sh --wolf --ui 40x6 --only '' \
///     --ex 'call setline(1, ["Bravo paragraph one", "bravo paragraph two"])' \
///     --ex 'call cursor(1, 1)' \
///     --ex "lua vim.api.nvim_input_mouse(\"left\", \"press\", \"$m\", 2, 1, 6)
///     vim.api.nvim_input_mouse(\"left\", \"release\", \"\", 2, 1, 6)" \
///     --eval '[mode(1), line("v"), col("v"), line("."), col("."), v:errmsg]'; done
///   ~~~
/// - A press and a drag that reach Neovim together select nothing
///   (`notes/edit-in-place-measurements-clicks.md#queued-mouse-events`), so CK3 waits for its
///   press to land before it drags.
/// - A drag to another row after a press that landed draws the rows from the press's to the
///   drag's in one highlight, and `mode(1)` reads `v`, before the release; a release there with no
///   drag does the same, so CK3 reads its selection after the drag and before it releases. After
///   the lines Neovim draws at its start, the first command printed `"n"`, then
///   `grid_line 2 0 2 [["pha beta gamma",44]]` and `grid_line 2 1 0 [["delta ",44],["",0]]` with
///   the statusline's, then `"v"` twice, the release drawing nothing; the second printed the same
///   lines after its release, then `"v"`:
///
///   ~~~sh
///   nix develop --command tools/nvim-probe.sh --ui 40x6 --hl --only grid_line \
///     --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --ex 'set mouse=a' \
///     --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2)' --eval 'mode(1)' \
///     --ex 'lua vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 6)' --eval 'mode(1)' \
///     --ex 'lua vim.api.nvim_input_mouse("left", "release", "", 2, 1, 6)' --eval 'mode(1)'
///   nix develop --command tools/nvim-probe.sh --ui 40x6 --hl --only grid_line \
///     --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --ex 'set mouse=a' \
///     --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2)' --eval 'mode(1)' \
///     --ex 'lua vim.api.nvim_input_mouse("left", "release", "", 2, 1, 6)' --eval 'mode(1)'
///   ~~~
///
/// | ID | Test |
/// | --- | --- |
/// | CK1 | `testAClickOnAWordPlacesTheCursorThereAndKeepsItsUnitsTop` |
/// | CK2 | `testAClickOnACellOfTheRowsPlacesTheCursorAtItsLineAndColumn` |
/// | CK3 | `testADragAcrossTheRowsSelectsInNeovimAndStartsNoPageSelection` |
/// | CK4 | `testADragAcrossRenderedTextLeavesThePagesSelectionAndTheCursor` |
/// | CK5 | `testAClickInAPaneNotActiveMakesItActiveAndPlacesItsCursor` |
/// | CK6 | `testALinkIsFollowedAndWithOptionTheCursorGoesInsideItsSource` |
/// | CK7 | `testAClickOnAPreviewsPageAsksNothingAndMovesNoCursor` |
/// | CK8 | `testAPressOnThePanesStripSendsNeovimNothing` |
/// | CK9 | `testADoubleClickOnACellSelectsItsWordInNeovim` |
/// | CK10 | `testAShiftPressOnACellExtendsTheSelectionInNeovim` |
/// | CK11 | `testARightPressOnACellAsksNothingAndMovesNoCursor` |
/// | CK12 | `testAPressAndAMoveAtItsOwnPointOnRenderedTextMakeAClick` |
/// | CK13 | `testAClickInARowsIndentPlacesTheCursorAtItsFirstCell` |
@MainActor
final class EditInPlaceClickTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The source every test edits, its units `1-2`, `3-5`, `6-7` (a paragraph holding a link),
  /// `8-13` (a paragraph of five lines), `(12+2k)-(13+2k)` for the filler paragraph `k` from 1
  /// to 40, `94-95` and `96-97` (a quoted paragraph of two lines).
  static let source: String = {
    var lines = [
      "# Alpha heading", "", "Bravo paragraph one", "bravo paragraph two", "",
      "See the [Lima link](other.md) here.", "", "Mike line one", "mike line two",
      "mike line three", "mike line four", "mike line five", "",
    ]
    for k in 1...40 {
      lines += [String(format: "Filler paragraph %02d.", k), ""]
    }
    lines += ["Zulu paragraph", "", "> Quebec quoted one", "> quebec quoted two"]
    return lines.joined(separator: "\n") + "\n"
  }()

  /// The rows of the unit `96-97`.
  private let quebec = ["> Quebec quoted one", "> quebec quoted two"]

  /// The rows of the unit `1-2`.
  private let alpha = ["# Alpha heading", ""]

  /// The rows of the unit `3-5`.
  private let bravo = ["Bravo paragraph one", "bravo paragraph two", ""]

  // MARK: - Helpers

  /// A box in a page's viewport, and the viewport's size.
  private struct Box {
    let left: Double
    let top: Double
    let width: Double
    let height: Double
    let viewportWidth: Double
    let viewportHeight: Double

    var midX: Double { left + width / 2 }
    var midY: Double { top + height / 2 }
  }

  /// A fixture over `source` whose page has loaded; `nil`, with the test failed, when it does
  /// not.
  private func loadedFixture(file: StaticString = #filePath, line: UInt = #line) -> Fixture? {
    Fixture.loaded(source: Self.source, file: file, line: line)
  }

  /// Runs render wakes until window `win`'s page presents `unit` with `rows`, then settles, and
  /// answers whether it did; `false`, with the test failed as a premise naming `what`, when it
  /// never does.
  private func awaitPresented(
    _ fixture: Fixture, unit: String, rows: [String], win: Int64? = nil, _ what: String,
    file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let read = fixture.read(win) { fixture.presents($0, unit: unit, rows: rows, win: win) }
    if let wrong = fixture.notPresented(read, unit: unit, rows: rows, win: win) {
      XCTFail(
        "premise: the page must present the unit \(unit) with its rows \(what); \(wrong)",
        file: file, line: line)
      return false
    }
    fixture.settle()
    return true
  }

  /// The box `script` leaves in `box`, a `DOMRect` or `null`, in window `win`'s page, the pane's
  /// own when `nil`; `nil`, with the test failed as a premise naming `what`, when there is none or
  /// its centre lies outside the viewport.
  private func box(
    _ fixture: Fixture, _ what: String, _ script: String, win: Int64? = nil,
    file: StaticString = #filePath, line: UInt = #line
  ) -> Box? {
    let win = win ?? fixture.win
    guard let web = fixture.container.previewWebViews[win] else {
      XCTFail("premise: window \(win) hosts no web view to read \(what) in", file: file, line: line)
      return nil
    }
    let answer = evaluateInLoadedPage(
      script + "\nif (!box) { return 'null'; }\n"
        + "return JSON.stringify([box.left, box.top, box.width, box.height, innerWidth,"
        + " innerHeight]);", in: web, file: file, line: line)
    guard let answer,
      let values = try? JSONSerialization.jsonObject(with: Data(answer.utf8)) as? [NSNumber],
      values.count == 6
    else {
      XCTFail(
        "premise: window \(win)'s page must answer a box for \(what); it answered"
          + " \(String(describing: answer))", file: file, line: line)
      return nil
    }
    let v = values.map(\.doubleValue)
    let found = Box(
      left: v[0], top: v[1], width: v[2], height: v[3], viewportWidth: v[4], viewportHeight: v[5])
    guard found.midX >= 0, found.midX < found.viewportWidth, found.midY >= 0,
      found.midY < found.viewportHeight
    else {
      XCTFail(
        "premise: \(what) must have its centre inside window \(win)'s viewport, or no point on"
          + " it can be clicked; its box is \(found)", file: file, line: line)
      return nil
    }
    return found
  }

  /// The box of `word` in the first occurrence of `text` outside `.wolf-slot` in window `win`'s
  /// page, as `box` answers it.
  private func wordBox(
    _ fixture: Fixture, _ word: String, in text: String, win: Int64? = nil,
    file: StaticString = #filePath, line: UInt = #line
  ) -> Box? {
    let script = """
      const text = '\(text)';
      const from = text.indexOf('\(word)');
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      let box = null;
      for (let n = walker.nextNode(); n && !box; n = walker.nextNode()) {
        const at = n.data.indexOf(text);
        if (at < 0 || from < 0 || n.parentElement.closest('.wolf-slot')) { continue; }
        const range = document.createRange();
        range.setStart(n, at + from);
        range.setEnd(n, at + from + \(word.count));
        box = range.getBoundingClientRect();
      }
      """
    return box(
      fixture, "the word \(word) of \(text)", script, win: win, file: file, line: line)
  }

  /// The box of the cell at `row` and `col` of the window's grid, as the page logic's `cell`
  /// answers it, as `box` answers it.
  private func cellBox(
    _ fixture: Fixture, row: Int, col: Int, file: StaticString = #filePath, line: UInt = #line
  ) -> Box? {
    box(
      fixture, "the cell at row \(row), column \(col)",
      "const box = window.__wolfInPlace.cell(\(row), \(col));", file: file, line: line)
  }

  /// The box of the first line of the first link outside `.wolf-slot`, as `box` answers it.
  private func linkBox(_ fixture: Fixture, file: StaticString = #filePath, line: UInt = #line)
    -> Box?
  {
    box(
      fixture, "the link",
      "const a = Array.from(document.querySelectorAll('a[href]'))"
        + ".find((e) => !e.closest('.wolf-slot'));\n"
        + "const box = a ? a.getClientRects()[0] : null;", file: file, line: line)
  }

  /// Dispatches a `mousedown` and a `mouseup` at the centre of `box` in window `win`'s page.
  private func click(
    _ fixture: Fixture, _ box: Box, alt: Bool = false, win: Int64? = nil,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    for type in ["mousedown", "mouseup"] {
      fixture.dispatchMouse(
        type, x: box.midX, y: box.midY, alt: alt, win: win, file: file, line: line)
    }
  }

  /// The cursor line and column of window `win`'s `in_place()` row, or `nil` when it has none.
  private func cursor(_ fixture: Fixture, _ win: Int64? = nil) -> (line: UInt32, col: UInt32)? {
    // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalars out.
    for row in fixture.handle.in_place() where row.win() == (win ?? fixture.win) {
      return (row.cursor_line(), row.cursor_col())
    }
    return nil
  }

  /// Runs render wakes for `Fixture.settle`, and answers what `stray` says of each wake, `nil`
  /// being a wake that holds, with when it was read.
  private func strays(_ fixture: Fixture, _ stray: () -> String?) -> [String] {
    var strays: [String] = []
    let start = Date()
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      fixture.container.onRenderWake()
      if let wrong = stray() {
        strays.append("\(wrong) at \(Date().timeIntervalSince(start)) s")
      }
      return false
    }
    return strays
  }

  /// The `data-row` of each row of `rows` that holds a run painting `visual`, `nil` for no rows.
  private func visualRows(_ rows: [(row: String, backgrounds: [String])]?, _ visual: String)
    -> [String]?
  {
    rows?.filter { $0.backgrounds.contains(visual) }.map(\.row)
  }

  /// Moves the cursor to line 3, column 0, waits for the page to present 3-5, and answers
  /// whether core's frame starts the range at line 3 with no row above the window, so the grid's
  /// row 0 is line 3 and its row 1 line 4; `false`, with the test failed as a premise, when not.
  private func onBravo(_ fixture: Fixture, file: StaticString = #filePath, line: UInt = #line)
    -> Bool
  {
    guard fixture.moveCursor(to: 3, file: file, at: line),
      awaitPresented(fixture, unit: "3-5", rows: bravo, "on line 3", file: file, line: line)
    else { return false }
    guard let frame = fixture.coreFrame(), frame.first == 3, frame.anchor == 0,
      let at = cursor(fixture), at.line == 3, at.col == 0
    else {
      XCTFail(
        "premise: core's frame must start the range at line 3 with no row above the window, so"
          + " the grid's row 0 is line 3, and the cursor read line 3, column 0; the frame is"
          + " \(String(describing: fixture.coreFrame())), the cursor"
          + " \(String(describing: cursor(fixture)))", file: file, line: line)
      return false
    }
    return true
  }

  /// What `strays` reads of window `win`'s cursor line when it is not `want`.
  private func cursorLineStrays(_ fixture: Fixture, _ want: UInt32, _ win: Int64? = nil)
    -> [String]
  {
    strays(fixture) {
      let now = cursor(fixture, win)?.line
      return now == want ? nil : "cursor line \(String(describing: now))"
    }
  }

  // MARK: - CK1

  /// CK1. A click at the centre of a word in a rendered paragraph puts the cursor in that word's
  /// line, shows that paragraph raw, and keeps its top edge where it was in the viewport, though
  /// the unit left shrinks above it. The page is scrolled to the middle of the slot of 8-13 first,
  /// so the scroll that keeps the clicked unit's top is above 0 and no clamp keeps it.
  func testAClickOnAWordPlacesTheCursorThereAndKeepsItsUnitsTop() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let mike = [
      "Mike line one", "mike line two", "mike line three", "mike line four", "mike line five", "",
    ]
    guard fixture.moveCursor(to: 8), awaitPresented(fixture, unit: "8-13", rows: mike, "on line 8")
    else { return }
    let scrolled = fixture.evaluateInPage(
      "const s = window.__wolfInPlace.slot(); const y = Math.round(s.top + s.height / 2);"
        + " window.scrollTo(0, y); return JSON.stringify([y, scrollY]);")
    let asked = scrolled.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) }
    guard let pair = asked as? [NSNumber], pair.count == 2, pair[0] == pair[1] else {
      XCTFail(
        "premise: the page must scroll to the middle of the slot of 8-13, unclamped; the scroll"
          + " asked and the one read are \(String(describing: scrolled))")
      return
    }
    let start = fixture.readOnce()
    guard let leftSlot = start.reading?.slot, let top = start.reading?.units["16-17"]?.top,
      let word = wordBox(fixture, "paragraph", in: "Filler paragraph 02.")
    else {
      XCTFail(
        "premise: the reading must hold the slot of 8-13 and the unit 16-17; it is"
          + " \(start.summary)")
      return
    }

    click(fixture, word)
    let landed = fixture.base.wake(until: { cursor(fixture)?.line == 16 })
    XCTAssertTrue(
      landed,
      "a click on `paragraph` of the rendered `Filler paragraph 02.` must move the cursor to its"
        + " line 16; it reads \(String(describing: cursor(fixture))). Line 8 means the click"
        + " never reached core, or reached it as no click")
    guard landed else { return }
    let filler = ["Filler paragraph 02.", ""]
    let presented = fixture.read { fixture.presents($0, unit: "16-17", rows: filler) }
    XCTAssertNil(
      fixture.notPresented(presented, unit: "16-17", rows: filler),
      "after the click the page must present the clicked paragraph's unit 16-17")
    fixture.settle()

    let after = fixture.readOnce()
    let maxScroll = fixture.evaluateInPage(
      "return String(document.documentElement.scrollHeight - innerHeight);"
    ).flatMap(Double.init)
    guard let reading = after.reading, let slot = reading.slot, let cell = reading.cell,
      let shown = reading.units["8-13"], let maxScroll
    else {
      XCTFail(
        "premise: the reading after the click must hold the slot, the cell and the rendered"
          + " 8-13, and the page its scroll range; it is \(after.summary), the scroll range"
          + " \(String(describing: maxScroll))")
      return
    }
    guard leftSlot.height - (shown.bottom - shown.top) >= 2 * cell.height - Fixture.tolerance,
      reading.scroll > 0, reading.scroll < maxScroll
    else {
      XCTFail(
        "premise: the slot of 8-13, \(leftSlot.height) px, must be at least two \(cell.height) px"
          + " cells taller than its rendered box, \(shown.bottom - shown.top) px, so a held"
          + " scroll would move the clicked unit, and the scroll after the click,"
          + " \(reading.scroll), must lie inside (0, \(maxScroll)), so no clamp kept it")
      return
    }
    XCTAssertEqual(
      slot.top - reading.scroll, top, accuracy: 0.5 + Fixture.tolerance,
      "the clicked unit's slot must stand where its rendered top stood in the viewport; left is"
        + " the slot's viewport top after the click, right the unit's before it, and the unit 8-13"
        + " above it shrank by \(leftSlot.height - (shown.bottom - shown.top)) px")
  }

  // MARK: - CK2

  /// CK2. A click on a cell of the slot's rows moves the cursor to that cell's line and column.
  func testAClickOnACellOfTheRowsPlacesTheCursorAtItsLineAndColumn() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 3), awaitPresented(fixture, unit: "3-5", rows: bravo, "on line 3")
    else { return }
    guard let frame = fixture.coreFrame(), frame.first == 3, frame.anchor == 0 else {
      XCTFail(
        "premise: core's frame must start the range at line 3 with no row above the window, so"
          + " the grid's row 1 is line 4; it is \(String(describing: fixture.coreFrame()))")
      return
    }
    guard let cell = cellBox(fixture, row: 1, col: 4) else { return }

    click(fixture, cell)
    var seen = cursor(fixture)
    let placed = fixture.base.wake(until: {
      seen = cursor(fixture)
      return seen?.line == 4 && seen?.col == 4
    })
    XCTAssertTrue(
      placed,
      "a click on the cell at row 1, column 4 of the rows of 3-5 must move the cursor to line 4,"
        + " column 4; it reads \(String(describing: seen)), as (line, column). Line 3, column 0"
        + " means the click never reached Neovim; another column, that it reached another cell")
  }

  // MARK: - CK3

  /// CK3. Over the slot's rows the pointer is the text cursor, a press starts no page selection,
  /// and a drag across them draws a Visual selection in the rows before the release, which leaves
  /// it drawn.
  func testADragAcrossTheRowsSelectsInNeovimAndStartsNoPageSelection() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let visual = fixture.visualBackground(), fixture.moveCursor(to: 3),
      awaitPresented(fixture, unit: "3-5", rows: bravo, "on line 3"),
      let from = cellBox(fixture, row: 0, col: 2), let to = cellBox(fixture, row: 1, col: 6)
    else { return }
    let unpainted = fixture.paintedRows()
    guard let unpainted, unpainted.allSatisfy({ $0.backgrounds.isEmpty }) else {
      XCTFail(
        "premise: before the press no run in the slot may paint a background, so one after the"
          + " drag is the selection's; the rows as (data-row, backgrounds) are"
          + " \(String(describing: unpainted))")
      return
    }

    let pointer = fixture.evaluateInPage(
      "return getComputedStyle(document.elementFromPoint(\(from.midX), \(from.midY))).cursor;")
    XCTAssertEqual(
      pointer, "text",
      "the pointer over a cell of the rows must be the text cursor, as over a plain grid; auto"
        + " is the page's arrow")
    let pressed = fixture.dispatchMouse("mousedown", x: from.midX, y: from.midY)
    XCTAssertEqual(
      pressed, false,
      "a press on the rows must be cancelled by the page, so a drag from them selects no page"
        + " text; true means WebKit would start its own selection there")
    var seen = cursor(fixture)
    guard
      fixture.base.wake(until: {
        seen = cursor(fixture)
        return seen?.line == 3 && seen?.col == 2
      })
    else {
      XCTFail(
        "premise: the press on row 0, column 2 must move the cursor to line 3, column 2 before"
          + " the drag; it reads \(String(describing: seen)), as (line, column)")
      return
    }
    fixture.dispatchMouse("mousemove", x: to.midX, y: to.midY)

    var painted = fixture.paintedRows()
    let visualRows = { (rows: [(row: String, backgrounds: [String])]?) in
      rows?.filter { $0.backgrounds.contains(visual) }.map(\.row)
    }
    let selected = fixture.base.wake(until: {
      painted = fixture.paintedRows()
      return visualRows(painted) == ["0", "1"]
    })
    XCTAssertTrue(
      selected,
      "after a drag from row 0, column 2 to row 1, column 6, and before its release, rows 0 and 1"
        + " must each hold a run painting `Visual`'s background \(visual), and no other row; the"
        + " rows as (data-row, backgrounds) are \(String(describing: painted)). None means the drag"
        + " never reached Neovim, or reached it as no drag")
    guard selected else { return }
    fixture.dispatchMouse("mouseup", x: to.midX, y: to.midY)
    XCTAssertEqual(
      strays(fixture) {
        let now = fixture.paintedRows()
        return visualRows(now) == ["0", "1"] ? nil : "rows \(String(describing: now))"
      }, [],
      "the selection must stay drawn on rows 0 and 1 through the release and a \(Fixture.settle) s"
        + " settle; these wakes read otherwise")
  }

  // MARK: - CK4

  /// CK4. A drag across rendered text leaves the page's own selection, which Copy reads, and the
  /// cursor where it was.
  func testADragAcrossRenderedTextLeavesThePagesSelectionAndTheCursor() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForCursorLine(1),
      awaitPresented(fixture, unit: "1-2", rows: alpha, "on arrival"),
      let word = wordBox(fixture, "paragraph", in: "Filler paragraph 03.")
    else { return }
    let left = word.left + 1
    let right = word.left + word.width - 1

    let pressed = fixture.dispatchMouse("mousedown", x: left, y: word.midY)
    XCTAssertEqual(
      pressed, true,
      "a press on rendered text must not be cancelled, so WebKit starts its own selection there;"
        + " false means the page cancels presses outside the rows")
    fixture.dispatchMouse("mousemove", x: right, y: word.midY)
    let chosen = fixture.evaluateInPage(
      """
      const text = 'Filler paragraph 03.';
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        const at = n.data.indexOf(text);
        if (at < 0 || n.parentElement.closest('.wolf-slot')) { continue; }
        const range = document.createRange();
        range.setStart(n, at + 7);
        range.setEnd(n, at + 16);
        getSelection().removeAllRanges();
        getSelection().addRange(range);
        break;
      }
      return getSelection().toString();
      """)
    guard chosen == "paragraph" else {
      XCTFail(
        "premise: the page's selection must be set to `paragraph`, standing in for the drag's;"
          + " it reads \(String(describing: chosen))")
      return
    }
    fixture.dispatchMouse("mouseup", x: right, y: word.midY)

    XCTAssertEqual(
      cursorLineStrays(fixture, 1), [],
      "a drag across rendered text must leave the cursor on line 1 at every wake through a"
        + " \(Fixture.settle) s settle; these wakes read otherwise. Line 18 means core took the"
        + " drag's press and release as a click")
    XCTAssertEqual(
      fixture.container.activePaneSelection?.text, "paragraph",
      "the page's selection after the drag must be what Copy reads; nil means the release"
        + " pushed no selection")
  }

  // MARK: - CK5

  /// CK5. A click on the page of a pane that is not active makes that pane active at once, and
  /// places its window's cursor, moving no other window's.
  func testAClickInAPaneNotActiveMakesItActiveAndPlacesItsCursor() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let probePath = fixture.probePath
    let b = fixture.win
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
      awaitPresented(fixture, unit: "1-2", rows: alpha, win: b, "in window \(b)"),
      let word = wordBox(fixture, "paragraph", in: "Filler paragraph 02.", win: b)
    else { return }
    guard let paneB = container.paneForWin(b), container.activePaneId != paneB,
      cursor(fixture, a)?.line == 1
    else {
      XCTFail(
        "premise: window \(b)'s pane must not be active and window \(a)'s cursor must read"
          + " line 1; the active pane is"
          + " \(String(describing: container.activePaneId)), \(a)'s cursor"
          + " \(String(describing: cursor(fixture, a)))")
      return
    }

    click(fixture, word, win: b)
    let focused = fixture.base.live.waitFor(timeout: TerminalViewFixture.timeout) {
      container.activePaneId == paneB
    }
    XCTAssertTrue(
      focused,
      "a click on window \(b)'s page must make its pane \(paneB) active before any wake; the"
        + " active pane is \(String(describing: container.activePaneId)). Window \(a)'s pane"
        + " means the click focused nothing, and it waits for core to move the focus")
    var moved: [String] = []
    var seen = cursor(fixture, b)
    let placed = fixture.base.wake(until: {
      if let other = cursor(fixture, a)?.line, other != 1 {
        moved.append("line \(other)")
      }
      seen = cursor(fixture, b)
      return seen?.line == 16 && handle.active_win() == b
    })
    XCTAssertTrue(
      placed,
      "the click must move window \(b)'s cursor to line 16 and make it Neovim's window; its"
        + " cursor reads \(String(describing: seen)) and Neovim's window is"
        + " \(handle.active_win())")
    moved += cursorLineStrays(fixture, 1, a)
    XCTAssertEqual(
      moved, [],
      "window \(a)'s cursor must stay on line 1 from the click through a \(Fixture.settle) s"
        + " settle; these wakes read otherwise")
  }

  // MARK: - CK6

  /// CK6. A click with Option on a link follows nothing and puts the cursor inside the link's
  /// source; a plain click on it moves no cursor and follows it.
  func testALinkIsFollowedAndWithOptionTheCursorGoesInsideItsSource() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let probePath = fixture.probePath
    let otherPath = (probePath as NSString).deletingLastPathComponent + "/other.md"
    do {
      try "# Other\n".write(toFile: otherPath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(otherPath): \(error)")
      return
    }
    guard let web = fixture.web, let delegate = fixture.container.previewNavDelegates[fixture.win]
    else {
      XCTFail("premise: window \(fixture.win) must host a web view with a navigation delegate")
      return
    }
    let ask = { (flags: NSEvent.ModifierFlags) -> WKNavigationActionPolicy? in
      var answer: WKNavigationActionPolicy?
      delegate.webView(
        web,
        decidePolicyFor: StubNavigationAction(
          .linkActivated, URL(fileURLWithPath: otherPath), modifierFlags: flags),
        decisionHandler: { answer = $0 })
      return answer
    }
    let fileStrays = { (want: String) in
      self.strays(fixture) {
        let now = handle.current_file().toString()
        return now == want ? nil : "current_file() \(now.debugDescription)"
      }
    }
    guard fixture.waitForCursorLine(1),
      awaitPresented(fixture, unit: "1-2", rows: alpha, "on arrival"),
      let link = linkBox(fixture)
    else { return }

    click(fixture, link, alt: true)
    var seen = cursor(fixture)
    let inside = fixture.base.wake(until: {
      seen = cursor(fixture)
      return seen?.line == 6 && (9...17).contains(seen?.col ?? 0)
    })
    XCTAssertTrue(
      inside,
      "an Option-click on the link must put the cursor on line 6 inside `[Lima link]`, columns 9"
        + " to 17; it reads \(String(describing: seen)), as (line, column). Line 1 means no press"
        + " reached core with Option, since one without does nothing on a link")
    let optioned = ask(.option)
    XCTAssertEqual(
      optioned, .cancel,
      "the delegate asked about an Option-click on the link must cancel it; it answered"
        + " \(String(describing: optioned))")
    XCTAssertEqual(
      fileStrays(probePath), [],
      "an Option-click on the link must follow nothing, current_file() reading \(probePath) at"
        + " every wake through a \(Fixture.settle) s settle; these wakes read otherwise")

    guard fixture.moveCursor(to: 1),
      awaitPresented(fixture, unit: "1-2", rows: alpha, "back on line 1"),
      let again = linkBox(fixture)
    else { return }
    click(fixture, again)
    XCTAssertEqual(
      cursorLineStrays(fixture, 1), [],
      "a plain click on the link must move no cursor, reading line 1 at every wake through a"
        + " \(Fixture.settle) s settle; these wakes read otherwise. Line 6 means the press"
        + " reached core with Option")
    let plain = ask([])
    XCTAssertEqual(
      plain, .cancel,
      "the delegate asked about a plain click on the link must cancel it and follow it out of"
        + " band; it answered \(String(describing: plain))")
    var current = ""
    let followed = fixture.base.wake(until: {
      current = handle.current_file().toString()
      return current == otherPath
    })
    XCTAssertTrue(
      followed,
      "a plain click on the link must open other.md in the pane; current_file() reads"
        + " \(current.debugDescription). probe.md means the link was not followed")
  }

  // MARK: - CK7

  /// CK7. A click on a preview's page asks it nothing and moves no cursor.
  func testAClickOnAPreviewsPageAsksNothingAndMovesNoCursor() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let probePath = fixture.probePath
    guard fixture.waitForCursorLine(1),
      awaitPresented(fixture, unit: "1-2", rows: alpha, "on arrival")
    else { return }

    container.previewInOtherPane()
    var p: Int64 = 0
    let previewed = fixture.base.wake(until: {
      p = 0
      // `previews()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.previews()
      where row.win() != fixture.win && row.source_path().toString() == probePath {
        p = row.win()
      }
      return p != 0
    })
    guard previewed,
      waitForLoadedPage(of: p, in: container, live: fixture.base.live, file: #filePath, line: #line)
    else {
      XCTFail(
        "premise: Preview in Another Pane must preview probe.md in a window other than"
          + " \(fixture.win), and its page load; found window \(p)")
      return
    }
    fixture.settle()
    guard let word = wordBox(fixture, "paragraph", in: "Filler paragraph 05.", win: p) else {
      return
    }

    click(fixture, word, win: p)
    XCTAssertEqual(
      strays(fixture) {
        let line = cursor(fixture)?.line
        let hits = container.pageHits[p]
        return line == 1 && hits == nil
          ? nil : "cursor line \(String(describing: line)), asks \(String(describing: hits))"
      }, [],
      "a click on the preview's page must leave window \(fixture.win)'s cursor on line 1 and the"
        + " container holding no ask of window \(p)'s page at every wake through a"
        + " \(Fixture.settle) s settle; these wakes read otherwise. An ask means the preview's"
        + " page was asked what is under the point")
  }

  // MARK: - CK8

  /// CK8. A press on the pane's statusbar strip, outside its page, sends Neovim nothing, so the
  /// cursor stays where it was.
  func testAPressOnThePanesStripSendsNeovimNothing() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard fixture.moveCursor(to: 2),
      awaitPresented(fixture, unit: "1-2", rows: alpha, "on line 2")
    else { return }
    guard let frame = fixture.coreFrame(), frame.first == 1, frame.anchor == 0 else {
      XCTFail(
        "premise: core's frame must start the range at line 1 with no row above the window, so"
          + " the grid's row 0 shows line 1; it is \(String(describing: fixture.coreFrame()))")
      return
    }
    guard let pane = container.paneForWin(fixture.win),
      let rect = container.paneRects().first(where: { $0.0 == pane })?.1,
      let web = fixture.web
    else {
      XCTFail("premise: window \(fixture.win) must have a pane with a rect and a web view")
      return
    }
    let point = CGPoint(x: rect.midX, y: (rect.minY + web.frame.minY) / 2)
    guard web.frame.minY - rect.minY >= 2, rect.contains(point), !web.frame.contains(point)
    else {
      XCTFail(
        "premise: the strip between the pane's top \(rect.minY) and the web view's"
          + " \(web.frame.minY) must be at least 2 pt tall, and \(point) inside the pane \(rect)"
          + " and outside the web view \(web.frame)")
      return
    }
    guard let down = fixture.base.mouseEvent(.leftMouseDown, at: point),
      let up = fixture.base.mouseEvent(.leftMouseUp, at: point)
    else { return }

    container.mouseDown(with: down)
    container.mouseUp(with: up)
    XCTAssertEqual(
      cursorLineStrays(fixture, 2), [],
      "a press on the pane's strip must leave the cursor on line 2 at every wake through a"
        + " \(Fixture.settle) s settle; these wakes read otherwise. Line 1 means the press"
        + " reached Neovim at the grid's row 0")
  }

  // MARK: - CK9

  /// CK9. A double click on a cell of the slot's rows, a press and a release each with a click
  /// count of 2, selects the cell's word in Neovim: the cursor goes to the word's last byte and
  /// the word's row alone paints `Visual`.
  func testADoubleClickOnACellSelectsItsWordInNeovim() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let visual = fixture.visualBackground(), onBravo(fixture),
      let cell = cellBox(fixture, row: 0, col: 8)
    else { return }

    for type in ["mousedown", "mouseup"] {
      fixture.dispatchMouse(type, x: cell.midX, y: cell.midY, detail: 2)
    }
    var seen = cursor(fixture)
    var painted = fixture.paintedRows()
    let selected = fixture.base.wake(until: {
      seen = cursor(fixture)
      painted = fixture.paintedRows()
      return seen?.line == 3 && seen?.col == 14 && visualRows(painted, visual) == ["0"]
    })
    XCTAssertTrue(
      selected,
      "a double click on the cell at row 0, column 8, in `paragraph` of `Bravo paragraph one`,"
        + " must select that word in Neovim: the cursor at line 3, column 14, and row 0 alone"
        + " holding a run painting `Visual`'s background \(visual); the cursor reads"
        + " \(String(describing: seen)), as (line, column), and the rows as (data-row,"
        + " backgrounds) \(String(describing: painted)). Line 3, column 8 with no `Visual` row"
        + " means Neovim took a plain press at the cell, so the click count of 2 never reached it")
  }

  // MARK: - CK10

  /// CK10. A Shift press on a cell of the slot's rows, with the cursor at line 3, column 0,
  /// extends a selection from the cursor to that cell in Neovim.
  func testAShiftPressOnACellExtendsTheSelectionInNeovim() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let visual = fixture.visualBackground(), onBravo(fixture),
      let cell = cellBox(fixture, row: 1, col: 6)
    else { return }

    for type in ["mousedown", "mouseup"] {
      fixture.dispatchMouse(type, x: cell.midX, y: cell.midY, shift: true)
    }
    var seen = cursor(fixture)
    var painted = fixture.paintedRows()
    let extended = fixture.base.wake(until: {
      seen = cursor(fixture)
      painted = fixture.paintedRows()
      return seen?.line == 4 && seen?.col == 6 && visualRows(painted, visual) == ["0", "1"]
    })
    XCTAssertTrue(
      extended,
      "a Shift press on the cell at row 1, column 6 must extend a selection from line 3, column 0"
        + " to it in Neovim: the cursor at line 4, column 6, and rows 0 and 1 alone holding a run"
        + " painting `Visual`'s background \(visual); the cursor reads \(String(describing: seen)),"
        + " as (line, column), and the rows as (data-row, backgrounds)"
        + " \(String(describing: painted)). Line 4, column 6 with no `Visual` row means the press"
        + " reached Neovim with no Shift: a plain press, or a Ctrl press, which jumps to a tag")
  }

  // MARK: - CK11

  /// CK11. A press and a release of the secondary button on a cell of the slot's rows ask the
  /// page nothing and move no cursor.
  func testARightPressOnACellAsksNothingAndMovesNoCursor() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard onBravo(fixture), let cell = cellBox(fixture, row: 1, col: 4) else { return }
    guard container.pageHits[fixture.win] == nil else {
      XCTFail(
        "premise: before the press the container must hold no ask of window \(fixture.win)'s"
          + " page, so one after it is the press's; it holds"
          + " \(String(describing: container.pageHits[fixture.win]))")
      return
    }

    for type in ["mousedown", "mouseup"] {
      fixture.dispatchMouse(type, x: cell.midX, y: cell.midY, button: 2)
    }
    XCTAssertEqual(
      strays(fixture) {
        let now = cursor(fixture)
        let hits = container.pageHits[fixture.win]
        return now?.line == 3 && now?.col == 0 && hits == nil
          ? nil
          : "cursor \(String(describing: now)), asks \(String(describing: hits))"
      }, [],
      "a right press and release on the cell at row 1, column 4 must leave the cursor at line 3,"
        + " column 0, as (line, column), and the container holding no ask of window"
        + " \(fixture.win)'s page at every wake through a \(Fixture.settle) s settle; these wakes"
        + " read otherwise. An ask means the page posted the press; line 4, column 4 that core"
        + " took it as a left press at the cell")
  }

  // MARK: - CK12

  /// CK12. On rendered text, a press, a move with the button held at the press's own point and a
  /// release there place the cursor as CK1's click does: the page's script posts no drag for a
  /// move at the point it last posted.
  func testAPressAndAMoveAtItsOwnPointOnRenderedTextMakeAClick() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForCursorLine(1),
      awaitPresented(fixture, unit: "1-2", rows: alpha, "on arrival"),
      let word = wordBox(fixture, "paragraph", in: "Filler paragraph 02.")
    else { return }

    for type in ["mousedown", "mousemove", "mouseup"] {
      fixture.dispatchMouse(type, x: word.midX, y: word.midY)
    }
    var seen = cursor(fixture)
    let landed = fixture.base.wake(until: {
      seen = cursor(fixture)
      return seen?.line == 16
    })
    XCTAssertTrue(
      landed,
      "a press, a move with the button held at its own point and a release there, on `paragraph`"
        + " of the rendered `Filler paragraph 02.`, must move the cursor to its line 16, as a click"
        + " does; it reads \(String(describing: seen)), as (line, column). Line 1 means the move"
        + " reached core as a drag, or that nothing reached core, which CK1 tells apart")
  }

  // MARK: - CK13

  /// CK13. A click left of a quoted paragraph's slot, in its indent, at the height of the slot's
  /// second row, moves the cursor to that row's line, column 0
  /// (specs/edit-in-place-page.md#what-is-under-a-point).
  func testAClickInARowsIndentPlacesTheCursorAtItsFirstCell() {
    guard let fixture = loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard fixture.moveCursor(to: 96),
      awaitPresented(fixture, unit: "96-97", rows: quebec, "on line 96")
    else { return }
    guard let frame = fixture.coreFrame(), frame.first == 96, frame.anchor == 0,
      let at = cursor(fixture), at.line == 96, at.col == 0
    else {
      XCTFail(
        "premise: core's frame must start the range at line 96 with no row above the window, so"
          + " the grid's row 1 is line 97, and the cursor read line 96, column 0; the frame is"
          + " \(String(describing: fixture.coreFrame())), the cursor"
          + " \(String(describing: cursor(fixture)))")
      return
    }
    guard
      let raw = fixture.evaluateInPage(
        """
        const s = getComputedStyle(document.body);
        const column = document.body.getBoundingClientRect().left + parseFloat(s.paddingLeft)
          + parseFloat(s.borderLeftWidth);
        const slot = document.querySelector('.wolf-slot').getBoundingClientRect();
        const cell = window.__wolfInPlace.cell(1, 0);
        return JSON.stringify([column, slot.left, cell.top, cell.height, cell.width]);
        """),
      let values = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [NSNumber],
      values.count == 5
    else {
      XCTFail("premise: the page must answer the column's and the slot's left edges and cell(1, 0)")
      return
    }
    let v = values.map(\.doubleValue)
    let (column, slot, top, height, width) = (v[0], v[1], v[2], v[3], v[4])
    guard slot - column >= width else {
      XCTFail(
        "premise: the quoted paragraph's slot must stand at least a cell, \(width) px, right of"
          + " the content column's left edge \(column), so a point between them lies in its"
          + " indent; the slot's left edge reads \(slot)")
      return
    }

    let x = (column + slot) / 2
    let y = top + height / 2
    for type in ["mousedown", "mouseup"] {
      fixture.dispatchMouse(type, x: x, y: y)
    }
    var seen = cursor(fixture)
    let placed = fixture.base.wake(until: {
      seen = cursor(fixture)
      return seen?.line == 97 && seen?.col == 0
    })
    XCTAssertTrue(
      placed,
      "a click at (\(x), \(y)), midway between the column's left edge \(column) and the slot's"
        + " \(slot), at row 1's height, must move the cursor to line 97, column 0; it reads"
        + " \(String(describing: seen)), as (line, column). Line 96, column 0 is a cursor the"
        + " click did not move")
  }
}

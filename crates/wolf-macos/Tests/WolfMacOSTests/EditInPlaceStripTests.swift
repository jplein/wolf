// The strip beside a code block's rows on an edit-in-place page, over a live core with orlando.

import AppKit
import WebKit
import XCTest

@testable import WolfMacOS

/// The strip each row of a code block's slot paints left of the slot, in a real web view over a
/// live core whose `init.lua` loads the vendored orlando, as the bundle does
/// (`specs/edit-in-place-page.md#the-rows`, `specs/edit-in-place-page.md#what-is-under-a-point`):
/// each row whose line orlando paints holds one strip in `OrlandoCodeBlock`'s background, the
/// blank line closing the block's unit holds none, a selection from a row's first column leaves
/// the strip in the line's colour, and a click in a row's strip places the cursor at the row's
/// first cell.
///
/// Each test stages a copy of `init.lua` beside the tree `WOLF_TEST_ORLANDO_DIR` names, builds an
/// `EditInPlaceViewFixture` over `source` on it, and waits for its page.
///
/// ## Premises about the components
///
/// - Orlando attached through `init.lua` paints every cell of each line from a fenced block's
///   opening fence to its closing one, an empty line included, in `OrlandoCodeBlock`, and neither
///   the blank line after the block nor an indented block's lines; after `v` `j` from a line's
///   first column `Visual` paints that line's text from column 0 and leaves its cells past the
///   text in `OrlandoCodeBlock`, while after `V` the cursor's cell keeps the line's colour. Each
///   is `notes/edit-in-place-measurements-slot.md#a-code-blocks-strip-and-its-line-background`'s
///   P9, read in the Linux dev shell, and SB1 polls the first and the second as its premises.
///
/// | ID | Test |
/// | --- | --- |
/// | SB1 | `testACodeBlocksRowsPaintTheirLineBackgroundBesideTheSlot` |
/// | SB2 | `testAClickInARowsStripPlacesTheCursorAtItsFirstCell` |
@MainActor
final class EditInPlaceStripTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The source every test edits, its units `1-2`, `3-4`, `5-10` (a fenced code block, its line
  /// 7 empty, and the blank line after it) and `11-11`.
  static let source =
    "# Strip probe\n\nAlpha paragraph opens the page.\n\n```text\nBravo code one\n\n"
    + "bravo code three\n```\n\nCharlie paragraph closes the page.\n"

  /// The rows of the unit `5-10`, trailing spaces trimmed.
  private let code = ["```text", "Bravo code one", "", "bravo code three", "```", ""]

  // MARK: - Helpers

  /// One slot row's paint, as `paintScript` reads it.
  private struct RowPaint: Decodable {
    /// Its `data-row`.
    let row: Int
    /// The computed background of its first run, `nil` when it holds none.
    let first: String?
    /// The computed background of its last run, `nil` when it holds none.
    let last: String?
    /// The computed background of each of its strips.
    let strips: [String]
  }

  /// The script that answers each `.wolf-row` of the slot in `data-row` order, as `RowPaint`
  /// JSON: a row's runs are its children that are no `.wolf-strip`.
  private static let paintScript = """
    const strip = (e) => e.classList.contains('wolf-strip');
    const bg = (e) => (e ? getComputedStyle(e).backgroundColor : null);
    const rows = Array.from(document.querySelectorAll('.wolf-slot .wolf-row'), (row) => {
      const kids = Array.from(row.children);
      const runs = kids.filter((e) => !strip(e));
      return {
        row: Number(row.getAttribute('data-row')),
        first: bg(runs[0]),
        last: bg(runs[runs.length - 1]),
        strips: kids.filter(strip).map(bg),
      };
    });
    return JSON.stringify(rows.sort((a, b) => a.row - b.row));
    """

  /// `paintScript`'s answer decoded, `nil` when it is no such list.
  private func paint(_ raw: String) -> [RowPaint]? {
    try? JSONDecoder().decode([RowPaint].self, from: Data(raw.utf8))
  }

  /// A copy of `init.lua` in a `LiveCore.scratchDirectory()` beside a copy of the vendored
  /// orlando as `orlando/`, which `init.lua` loads from beside itself; `nil`, with the test
  /// failed, when the tree, `init.lua` or the directory does not resolve.
  private static func stageOrlando(file: StaticString = #filePath, line: UInt = #line) throws
    -> String?
  {
    let key = "WOLF_TEST_ORLANDO_DIR"
    guard let tree = LiveCore.runfile(key) else {
      let raw = ProcessInfo.processInfo.environment[key] ?? "unset"
      XCTFail(
        "\(key) (\(raw)) resolves to no staged tree: the WolfMacOSTests target must stage"
          + " //bazel/orlando:orlando_tree", file: file, line: line)
      return nil
    }
    guard let initLua = LiveCore.stagedInitLua(file: file, line: line) else { return nil }
    guard let root = LiveCore.scratchDirectory(file: file, line: line) else { return nil }
    let staged = (root as NSString).appendingPathComponent("init.lua")
    try Data(contentsOf: URL(fileURLWithPath: initLua)).write(to: URL(fileURLWithPath: staged))
    // The TreeArtifact holds `orlando/` itself; the tree's root is taken when it does not.
    let inner = (tree as NSString).appendingPathComponent("orlando")
    let plugin = (inner as NSString).appendingPathComponent("plugin")
    let source = FileManager.default.fileExists(atPath: plugin) ? inner : tree
    try FileManager.default.copyItem(
      atPath: (source as NSString).resolvingSymlinksInPath,
      toPath: (root as NSString).appendingPathComponent("orlando"))
    return staged
  }

  /// A fixture over `source` on a core whose `init.lua` loads orlando, its page loaded; `nil`,
  /// with the test failed, when either does not happen.
  private func loadedFixture(file: StaticString = #filePath, line: UInt = #line) throws
    -> Fixture?
  {
    guard let initLua = try Self.stageOrlando(file: file, line: line) else { return nil }
    return Fixture.loaded(source: Self.source, initLua: initLua, file: file, line: line)
  }

  /// Runs render wakes until the page presents `5-10` with its rows, then settles, and answers
  /// whether it did; `false`, with the test failed as a premise, when it never does.
  private func awaitPresented(
    _ fixture: Fixture, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let read = fixture.read { fixture.presents($0, unit: "5-10", rows: code) }
    if let wrong = fixture.notPresented(read, unit: "5-10", rows: code) {
      XCTFail(
        "premise: the page must present the unit 5-10 with its rows on line 6; \(wrong)",
        file: file, line: line)
      return false
    }
    fixture.settle()
    return true
  }

  /// The cursor line and column of the pane's `in_place()` row, or `nil` when it has none.
  private func cursor(_ fixture: Fixture) -> (line: UInt32, col: UInt32)? {
    // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalars out.
    for row in fixture.handle.in_place() where row.win() == fixture.win {
      return (row.cursor_line(), row.cursor_col())
    }
    return nil
  }

  /// Moves the cursor to line 6, waits for the page to present `5-10`, and answers whether
  /// core's frame starts the range at line 5 with no row above the window and the cursor reads
  /// line 6, column 0, so the slot's row `k` is line `5 + k`; `false`, with the test failed as a
  /// premise, when not.
  private func onCode(_ fixture: Fixture, file: StaticString = #filePath, line: UInt = #line)
    -> Bool
  {
    guard fixture.moveCursor(to: 6, file: file, at: line),
      awaitPresented(fixture, file: file, line: line)
    else { return false }
    guard let frame = fixture.coreFrame(), frame.first == 5, frame.anchor == 0,
      let at = cursor(fixture), at.line == 6, at.col == 0
    else {
      XCTFail(
        "premise: core's frame must start the range at line 5 with no row above the window, so"
          + " the slot's row k is line 5 + k, and the cursor read line 6, column 0; the frame is"
          + " \(String(describing: fixture.coreFrame())), the cursor"
          + " \(String(describing: cursor(fixture)))", file: file, line: line)
      return false
    }
    return true
  }

  // MARK: - SB1

  /// SB1. With the cursor in a fenced code block, each of its rows from the opening fence to the
  /// closing one, the empty line included, holds one strip in `OrlandoCodeBlock`'s background,
  /// and the blank line closing the unit holds none; after `v` `j` from row 1's first column,
  /// whose first run then paints `Visual`, row 1's strip keeps `OrlandoCodeBlock`'s background.
  func testACodeBlocksRowsPaintTheirLineBackgroundBesideTheSlot() throws {
    guard let fixture = try loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard let block = fixture.background(of: "OrlandoCodeBlock"),
      let visual = fixture.visualBackground()
    else { return }
    guard block != visual, block != Fixture.transparent else {
      XCTFail(
        "premise: OrlandoCodeBlock's background \(block) must differ from Visual's \(visual) and"
          + " from \(Fixture.transparent), so a strip of the line's colour is told from one of"
          + " the selection's and from none")
      return
    }
    guard onCode(fixture) else { return }

    let painted = (0...4).map { _ in block } + [Fixture.transparent]
    let lined = fixture.answer(Self.paintScript) { raw in
      paint(raw).map { rows in rows.map { $0.last ?? Fixture.transparent } == painted } ?? false
    }
    guard let rows = paint(lined), rows.map({ $0.last ?? Fixture.transparent }) == painted else {
      XCTFail(
        "premise: orlando must paint rows 0 to 4's last runs, the fence to the fence, in"
          + " OrlandoCodeBlock's \(block), and row 5's, the blank line after the block, in none;"
          + " the rows read \(lined)")
      return
    }
    let strips = rows.map(\.strips)
    let wanted = (0...4).map { _ in [block] } + [[]]
    XCTAssertEqual(
      strips, wanted,
      "left is the backgrounds of each slot row's strips, rows 0 to 5, right what they must be:"
        + " one in OrlandoCodeBlock's \(block) beside each row whose last run paints it, none"
        + " beside row 5, whose last run paints none. An empty list where one is wanted is a row"
        + " with no strip; a colour other than \(block) is a strip in another row colour")

    fixture.type("v")
    fixture.type("j")
    defer { fixture.pressEscape() }
    let selected = fixture.answer(Self.paintScript) { raw in
      paint(raw).map { rows in rows.first { $0.row == 1 }?.first == visual } ?? false
    }
    guard let row = paint(selected)?.first(where: { $0.row == 1 }), row.first == visual else {
      XCTFail(
        "premise: after v and j from line 6, column 0, row 1's first run must paint Visual's"
          + " \(visual), so its first run's colour differs from its last's; the rows read"
          + " \(selected)")
      return
    }
    XCTAssertEqual(
      row.strips, [block],
      "left is the backgrounds of row 1's strips after v and j from its first column, its first"
        + " run in Visual's \(visual) and its last \(row.last ?? "none"); right is one"
        + " strip in OrlandoCodeBlock's \(block), the line's own colour. \(visual) is a strip"
        + " that takes the first run's colour")
  }

  // MARK: - SB2

  /// SB2. A click at the centre of row 3's strip, left of the slot, moves the cursor from line 6
  /// to row 3's line, 8, column 0.
  func testAClickInARowsStripPlacesTheCursorAtItsFirstCell() throws {
    guard let fixture = try loadedFixture() else { return }
    defer { fixture.shutdown() }
    guard onCode(fixture) else { return }
    guard
      let raw = fixture.evaluateInPage(
        """
        const slot = document.querySelector('.wolf-slot').getBoundingClientRect();
        const row = document.querySelector('.wolf-slot .wolf-row[data-row="3"]');
        const strips = row ? Array.from(row.querySelectorAll('.wolf-strip')) : [];
        return JSON.stringify([slot.left, strips.map((e) => {
          const r = e.getBoundingClientRect();
          return [r.left, r.top, r.width, r.height];
        })]);
        """),
      let values = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [Any],
      values.count == 2, let slot = (values[0] as? NSNumber)?.doubleValue,
      let boxes = values[1] as? [[NSNumber]]
    else {
      XCTFail("premise: the page must answer the slot's left edge and row 3's strips")
      return
    }
    guard boxes.count == 1, boxes[0].count == 4 else {
      XCTFail(
        "premise: row 3, line 8, must hold one strip to click in; it holds \(boxes) as [left,"
          + " top, width, height], left of the slot at \(slot)")
      return
    }
    let box = boxes[0].map(\.doubleValue)
    let (left, top, width, height) = (box[0], box[1], box[2], box[3])
    guard abs(left + width - slot) <= 0.5, width >= 1 else {
      XCTFail(
        "premise: row 3's strip must end within 0.5 px of the slot's left edge \(slot) and be at"
          + " least 1 px wide, so its centre lies beside the slot; it reads from \(left),"
          + " \(width) px wide")
      return
    }

    let x = left + width / 2
    let y = top + height / 2
    for type in ["mousedown", "mouseup"] {
      fixture.dispatchMouse(type, x: x, y: y)
    }
    var seen = cursor(fixture)
    let placed = fixture.base.wake(until: {
      seen = cursor(fixture)
      return seen?.line == 8 && seen?.col == 0
    })
    XCTAssertTrue(
      placed,
      "a click at (\(x), \(y)), the centre of row 3's strip from \(left), \(width) px wide, beside"
        + " the slot at \(slot), must move the cursor to line 8, column 0; it reads"
        + " \(String(describing: seen)), as (line, column). Line 6, column 0 is a cursor the"
        + " click did not move")
  }
}

// Drives the overlays' shared list through its search field's delegate and reads its selection.

import AppKit
import XCTest

@testable import WolfMacOS

@MainActor
final class PickerListViewTests: XCTestCase {

  /// Moving the selection past the last row the list shows scrolls it into view, downward and
  /// back up, so a key move never leaves the selected row off screen.
  func testMovingPastTheLastVisibleRowKeepsTheSelectionVisible() {
    let names = (0..<200).map { String(format: "row%03d", $0) }
    let fixture = ListFixture(rowSource: { _ in names })
    fixture.list.open()
    _ = fixture.renderer.render()
    XCTAssertFalse(
      fixture.isShown(row: 20),
      "premise: row 20 is inside the list's visible rect at open, in \(fixture.visibleRows): the"
        + " list is tall enough to show it, so a move to it proves nothing about scrolling")

    fixture.send(#selector(NSResponder.moveDown(_:)), times: 20)
    XCTAssertEqual(
      fixture.selection, 20, "premise: twenty Down moves from row 0 must select row 20")
    XCTAssertTrue(
      fixture.isShown(row: 20),
      "the selected row 20 is outside the visible rect, which shows \(fixture.visibleRows):"
        + " moving the selection did not scroll it into view")
    guard fixture.isShown(row: 20) else { return }
    XCTAssertFalse(
      fixture.isShown(row: 0),
      "premise: row 0 is still inside the visible rect, \(fixture.visibleRows), after the list"
        + " scrolled to row 20, so the move back up would prove nothing")

    fixture.send(#selector(NSResponder.moveUp(_:)), times: 20)
    XCTAssertEqual(fixture.selection, 0, "premise: twenty Up moves from row 20 must select row 0")
    XCTAssertTrue(
      fixture.isShown(row: 0),
      "the selected row 0 is outside the visible rect, which shows \(fixture.visibleRows):"
        + " moving the selection up did not scroll it back into view")
  }

  /// Enter activates the selected row of the list the typed query produced, never a row of the
  /// list before the query, nor the first row when another is selected.
  func testEnterActivatesTheSelectedRowOfTheCurrentList() {
    let fruits = ["apple", "banana", "cherry", "mango", "papaya"]
    var activated: [String] = []
    let fixture = ListFixture(
      rowSource: { query in query.isEmpty ? fruits : fruits.filter { $0.contains(query) } },
      onActivate: { activated.append($0) })
    fixture.list.open()
    _ = fixture.renderer.render()
    fixture.send(#selector(NSResponder.moveDown(_:)), times: 4)
    XCTAssertEqual(
      fixture.selection, 4, "premise: four Down moves over five rows must select papaya, row 4")

    fixture.typeQuery("an")
    fixture.send(#selector(NSResponder.moveDown(_:)))
    fixture.send(#selector(NSResponder.insertNewline(_:)))
    XCTAssertEqual(
      activated, ["mango"],
      "Enter after typing \"an\" and one Down activated \(activated), want [mango], the second"
        + " row of [banana, mango]. [papaya] means Enter acted on the list before the query,"
        + " [banana] that it took the first row rather than the selected one, and [] that"
        + " nothing activated")
  }

  /// A refresh under the same query keeps the selected row, as a streaming wake's does, and a
  /// changed query puts the selection back on the top row.
  func testTheRowSourcesChangeResetsTheSelection() {
    var names = (0..<30).map { String(format: "row%02d", $0) }
    let fixture = ListFixture(
      rowSource: { query in query.isEmpty ? names : names.filter { $0.contains(query) } })
    fixture.list.open()
    _ = fixture.renderer.render()
    fixture.send(#selector(NSResponder.moveDown(_:)), times: 3)
    XCTAssertEqual(fixture.selection, 3, "premise: three Down moves must select row 3")

    names += (30..<40).map { String(format: "row%02d", $0) }
    fixture.list.refresh()
    XCTAssertEqual(
      fixture.list.rows.count, 40,
      "premise: a refresh after the source grew to 40 names must list them all")
    XCTAssertEqual(
      fixture.selection, 3,
      "a refresh under an unchanged query left the selection on row \(fixture.selection), want"
        + " 3: 0 means it reset to the top as a typed query does, -1 that it dropped the selection")

    fixture.typeQuery("row1")
    XCTAssertEqual(
      fixture.list.rows.count, 10,
      "premise: the query row1 must list row10 to row19, ten rows; it lists"
        + " \(fixture.list.rows)")
    XCTAssertEqual(
      fixture.selection, 0,
      "typing a new query left the selection on row \(fixture.selection), want 0, the top: 3"
        + " means the selection from before the query was kept")
  }

  /// Each open selects the list's open row, whatever was selected when it last closed, and
  /// clamps it to the last row when the list is shorter.
  func testOpenSelectsTheOpenRowClampedToTheList() {
    var names = ["a.md", "b.md", "c.md", "d.md", "e.md"]
    let fixture = ListFixture(openSelection: 1, rowSource: { _ in names })
    fixture.list.open()
    XCTAssertEqual(
      fixture.selection, 1,
      "the first open with open row 1 selected row \(fixture.selection), want 1: 0 means the"
        + " open selected the top row as a refresh under a new query does")

    fixture.send(#selector(NSResponder.moveDown(_:)))
    XCTAssertEqual(fixture.selection, 2, "premise: one Down move from row 1 must select row 2")
    fixture.list.close()
    fixture.list.open()
    XCTAssertEqual(
      fixture.selection, 1,
      "reopening after closing on row 2 selected row \(fixture.selection), want the open row 1:"
        + " 2 means the open kept the last session's selection")

    fixture.list.close()
    names = ["only.md"]
    fixture.list.open()
    XCTAssertEqual(
      fixture.list.rows, ["only.md"], "premise: the reopened list must hold only.md alone")
    XCTAssertEqual(
      fixture.selection, 0,
      "opening a one-row list with open row 1 selected row \(fixture.selection), want 0, the"
        + " open row clamped to the list: -1 means it selected the missing row 1 and so none")
  }
}

/// A `PickerListView` of plain strings, each drawn as its own title with no icon, pinned top,
/// leading and trailing in a container an `OffscreenRenderer` hosts, as a panel holds a list.
@MainActor
private final class ListFixture {
  /// The container's size: room for the tallest list the view sizes itself to.
  static let size = NSSize(width: 600, height: 600)

  let list: PickerListView<String>
  let renderer: OffscreenRenderer

  init(
    openSelection: Int = 0, rowSource: @escaping (String) -> [String],
    onActivate: @escaping (String) -> Void = { _ in }
  ) {
    list = PickerListView(
      placeholder: "Pick a row…", openSelection: openSelection, rowSource: rowSource,
      display: { PickerRow(icon: nil, title: $0) }, onActivate: onActivate)
    let container = NSView(frame: NSRect(origin: .zero, size: Self.size))
    list.translatesAutoresizingMaskIntoConstraints = false
    container.addSubview(list)
    NSLayoutConstraint.activate([
      list.topAnchor.constraint(equalTo: container.topAnchor),
      list.leadingAnchor.constraint(equalTo: container.leadingAnchor),
      list.trailingAnchor.constraint(equalTo: container.trailingAnchor),
    ])
    renderer = OffscreenRenderer(hosting: container, size: Self.size)
  }

  /// The selected row, or -1 for none.
  var selection: Int { list.tableView.selectedRow }

  /// The rows whose rects meet the table's visible rect, for a failure message.
  var visibleRows: String {
    let range = list.tableView.rows(in: list.tableView.visibleRect)
    return "rows \(range.location)..<\(range.location + range.length)"
  }

  /// Whether `row`'s whole rect lies inside the table's visible rect.
  func isShown(row: Int) -> Bool {
    list.tableView.visibleRect.contains(list.tableView.rect(ofRow: row))
  }

  /// Sends `command` `times` times through the search field's delegate, as AppKit sends a key
  /// the focused field does not handle itself.
  func send(_ command: Selector, times: Int = 1) {
    for _ in 0..<times {
      _ = list.control(list.searchField, textView: NSTextView(), doCommandBy: command)
    }
  }

  /// Makes `text` the search field's contents and reports the edit, as the field does.
  func typeQuery(_ text: String) {
    list.searchField.stringValue = text
    list.controlTextDidChange(
      Notification(name: NSControl.textDidChangeNotification, object: list.searchField))
  }
}

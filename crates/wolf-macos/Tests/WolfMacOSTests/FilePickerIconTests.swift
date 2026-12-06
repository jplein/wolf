// Lists a live core's files in the file picker and records which file types it resolves icons for.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

@MainActor
final class FilePickerIconTests: XCTestCase {
  /// How many files the picker lists: more rows than its list shows without scrolling.
  private static let fileCount = 60
  /// The hosting container's size: room for the tallest list the picker sizes itself to.
  private static let hostSize = NSSize(width: 600, height: 600)
  /// How long the cwd move and the file search's walk get to land.
  private static let timeout: TimeInterval = 15

  /// A refresh resolves icons only for the rows the list lays out, never for every ranked row.
  /// Each file has an extension of its own, so a resolved type key names exactly one row, and
  /// the resolver is a stand-in that records its key and returns a blank image.
  func testARefreshResolvesIconsOnlyForVisibleRows() {
    guard let dir = LiveCore.scratchDirectory() else { return }
    for i in 0..<Self.fileCount {
      let path = (dir as NSString).appendingPathComponent(String(format: "f%02d.k%02d", i, i))
      guard FileManager.default.createFile(atPath: path, contents: Data("\(i)\n".utf8)) else {
        XCTFail("premise: could not write \(path)")
        return
      }
    }
    guard let live = LiveCore.start() else { return }
    defer { live.shutdown() }
    let handle = live.handle
    handle.chdir(dir)
    XCTAssertTrue(
      live.waitFor(timeout: Self.timeout) { handle.cwd().toString() == dir },
      "premise: the core's cwd is \(handle.cwd().toString()), not \(dir), \(Self.timeout) s"
        + " after chdir")

    let paneContainer = PaneContainerView(
      handle: handle, metrics: live.metrics, optionAsAlt: false)
    var resolved: [String] = []
    let iconSide = PickerRowCellView.iconSize
    let icons = PickerIconCache<NSImage>(resolve: { key in
      resolved.append(key)
      return NSImage(size: NSSize(width: iconSide, height: iconSide))
    })
    let picker = PickerView(handle: handle, paneContainer: paneContainer, icons: icons)
    let host = NSView(frame: NSRect(origin: .zero, size: Self.hostSize))
    picker.translatesAutoresizingMaskIntoConstraints = false
    host.addSubview(picker)
    NSLayoutConstraint.activate([
      picker.topAnchor.constraint(equalTo: host.topAnchor),
      picker.leadingAnchor.constraint(equalTo: host.leadingAnchor),
      picker.trailingAnchor.constraint(equalTo: host.trailingAnchor),
    ])
    let renderer = OffscreenRenderer(hosting: host, size: Self.hostSize)
    defer { withExtendedLifetime((renderer, paneContainer)) {} }

    picker.open()
    defer { picker.close() }
    let listed = live.waitFor(timeout: Self.timeout) {
      picker.refresh()
      return picker.list.rows.count >= Self.fileCount
    }
    XCTAssertTrue(
      listed,
      "premise: the picker lists \(picker.list.rows.count) rows, fewer than the \(Self.fileCount)"
        + " files in \(dir), \(Self.timeout) s after opening")
    guard listed else { return }
    _ = renderer.render()

    let rows = picker.list.rows
    let table = picker.list.tableView
    let visible = table.rows(in: table.visibleRect)
    let shown = visible.location..<(visible.location + visible.length)
    XCTAssertTrue(
      !shown.isEmpty && shown.count < rows.count,
      "premise: the list shows rows \(shown) of \(rows.count): it must show some rows and"
        + " leave others to scroll to, or no row is left unshown for an icon to be skipped")
    XCTAssertFalse(
      resolved.isEmpty,
      "premise: no icon was resolved after the list was laid out over \(rows.count) rows: the"
        + " table built no row, or the picker draws rows without its icon cache")
    let shownKeys = Set(shown.map { PickerIconCache<NSImage>.typeKey(forPath: rows[$0].path) })
    let extras = resolved.filter { !shownKeys.contains($0) }
    XCTAssertTrue(
      extras.isEmpty,
      "\(resolved.count) icons were resolved for rows \(shown) of \(rows.count), and these"
        + " \(extras.count) types belong to no shown row: \(extras). Icons were resolved for rows"
        + " the list does not show")
  }
}

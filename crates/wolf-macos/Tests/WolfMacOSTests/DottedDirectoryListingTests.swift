// Lists a live core's files under directories whose names begin with a period, in the file picker
// and in the sidebar's file tree.

import AppKit
import XCTest

@testable import WolfMacOS

/// The file picker and the file tree list what `specs/project-files.md` lists, which hides no file
/// or directory for a leading period.
///
/// The scratch directory lies inside a repository, the one Bazel's exec root links, so its listing
/// is by whichever rule of the spec applies there; neither hides a dotted name.
@MainActor
final class DottedDirectoryListingTests: XCTestCase {
  /// How long the cwd move and the file search's listing get to land.
  private static let timeout: TimeInterval = 15
  /// The files under dotted directories that both views must list.
  private static let dotted = [".circleci/config.yml", ".buildkite/pipeline/README.md"]
  /// A file beside them, listed whatever the views do with a leading period.
  private static let plain = "README.md"

  /// D2a. The picker's rows for the empty query hold the files under dotted directories.
  func testThePickerListsFilesUnderDottedDirectories() {
    guard let live = startInProject() else { return }
    defer { live.shutdown() }
    let paneContainer = PaneContainerView(
      handle: live.handle, metrics: live.metrics, optionAsAlt: false)
    let picker = PickerView(handle: live.handle, paneContainer: paneContainer)
    defer { withExtendedLifetime(paneContainer) {} }

    picker.open()
    defer { picker.close() }
    var titles: [String] = []
    let listed = live.waitFor(timeout: Self.timeout) {
      picker.refresh()
      titles = picker.list.rows.map(\.title)
      return (Self.dotted + [Self.plain]).allSatisfy(titles.contains)
    }
    XCTAssertTrue(
      listed,
      "the picker's rows are \(titles), \(Self.timeout) s after opening, lacking one of"
        + " \(Self.dotted + [Self.plain]). \(Self.plain) listed without the others means files"
        + " under a directory whose name begins with a period were hidden; \(Self.plain) missing"
        + " too, that the search listed nothing in time")
  }

  /// D2b. The tree's root holds the dotted directories as directories, and `.circleci` holds its
  /// file, read through the view's own data source.
  func testTheSidebarListsADottedDirectory() {
    guard let live = startInProject() else { return }
    defer { live.shutdown() }
    let paneContainer = PaneContainerView(
      handle: live.handle, metrics: live.metrics, optionAsAlt: false)
    let tree = FileTreeView(handle: live.handle, paneContainer: paneContainer)
    defer { withExtendedLifetime(paneContainer) {} }

    tree.start()
    defer { tree.close() }
    var top: [TreeItem] = []
    let listed = live.waitFor(timeout: Self.timeout) {
      tree.refresh()
      guard let root = treeChildren(of: nil, in: tree).first else { return false }
      top = treeChildren(of: root, in: tree)
      return top.contains { !$0.isDir && $0.name == Self.plain }
        && [".circleci", ".buildkite"].allSatisfy { name in
          top.contains { $0.isDir && $0.name == name }
        }
    }
    let shown = top.map { "\($0.name)\($0.isDir ? "/" : "")" }
    XCTAssertTrue(
      listed,
      "the tree's root holds \(shown), \(Self.timeout) s after start, lacking one of the"
        + " directories .circleci/ and .buildkite/ or the file \(Self.plain). \(Self.plain)"
        + " present without the others means a directory whose name begins with a period was"
        + " hidden; \(Self.plain) missing too, that the search listed nothing in time")
    guard listed, let circleci = top.first(where: { $0.name == ".circleci" }) else { return }
    let inside = treeChildren(of: circleci, in: tree).map { "\($0.name)\($0.isDir ? "/" : "")" }
    XCTAssertEqual(
      inside, ["config.yml"],
      "the tree's .circleci/ holds \(inside), not its one file config.yml")
  }

  /// Writes the dotted files and the plain one in a scratch directory, starts a core and moves
  /// its cwd there; `nil`, with the test failed, when any step fails.
  private func startInProject() -> LiveCore? {
    guard let dir = LiveCore.scratchDirectory() else { return nil }
    for rel in Self.dotted + [Self.plain] {
      let path = (dir as NSString).appendingPathComponent(rel)
      do {
        try FileManager.default.createDirectory(
          atPath: (path as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
      } catch {
        XCTFail("premise: could not create the directory of \(path): \(error)")
        return nil
      }
      guard FileManager.default.createFile(atPath: path, contents: Data("\(rel)\n".utf8)) else {
        XCTFail("premise: could not write \(path)")
        return nil
      }
    }
    guard let live = LiveCore.start() else { return nil }
    live.handle.chdir(dir)
    guard live.waitFor(timeout: Self.timeout, { live.handle.cwd().toString() == dir }) else {
      XCTFail(
        "premise: the core's cwd is \(live.handle.cwd().toString()), not \(dir), \(Self.timeout)"
          + " s after chdir")
      live.shutdown()
      return nil
    }
    return live
  }

  /// The items `tree`'s data source gives as the children of `item`, `nil` for the outline's top.
  private func treeChildren(of item: Any?, in tree: FileTreeView) -> [TreeItem] {
    let outline = NSOutlineView()
    let count = tree.outlineView(outline, numberOfChildrenOfItem: item)
    return (0..<count).compactMap {
      tree.outlineView(outline, child: $0, ofItem: item) as? TreeItem
    }
  }
}

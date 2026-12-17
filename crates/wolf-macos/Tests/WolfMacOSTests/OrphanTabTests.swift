// The orphans a launch carries: the bridge tabs launch read, dropped once opened and written back.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A launch's orphans, the saved tabs no view took, carried as the bridge tabs launch read
/// (`WindowStateCodec.Tab.loaded`), so a commit writes each back whole
/// (`specs/application-state.md#5-restoring-at-launch`). The fields only the bridge tab holds,
/// such as a terminal's number and name, cross no accessor Swift reads, so these tests follow
/// the tabs by ID, and `crates/wolf-ffi/tests/orphan_tab.rs` checks the fields.
///
/// Each test seeds its own window state in `LiveCore`'s `WOLF_STATE_DIR`, which
/// `LiveCore.scratchDirectory` prepares before the first `wolf_ffi_app_state_*` call opens the
/// store, and reads it back as launch does. A failure prefixed `premise:` is a setup step that
/// did not happen.
@MainActor
final class OrphanTabTests: XCTestCase {

  /// The seeded window's ID, its two tabs' IDs, and the directory they are on.
  private struct Seed {
    let window: String
    let tabs: [String]
    let directory: String
  }

  /// A fresh lowercase ID, as the store writes one.
  private static func freshId() -> String {
    UUID().uuidString.lowercased()
  }

  /// A window of `tabs`, each a folder tab on `directory`, at a frame with a position.
  private static func savedWindow(id: String, tabs: [String], directory: String)
    -> WindowStateCodec.Window
  {
    WindowStateCodec.Window(
      id: id, frame: CGRect(x: 100, y: 200, width: 800, height: 600), activeTab: 0,
      minimized: false,
      tabs: tabs.map {
        .saved(RestoreSeam.SavedTab(cwd: directory, sidebarVisible: true, layout: nil, id: $0))
      },
      recency: Array(tabs.indices))
  }

  /// A tab's ID, whatever carries it; a core tab's reads `core:` and its ID, which no saved tab
  /// matches.
  private static func tabId(_ tab: WindowStateCodec.Tab) -> String {
    switch tab {
    case .core(let id): return "core:\(id)"
    case .saved(let saved): return saved.id
    case .loaded(let loaded): return loaded.id().toString()
    }
  }

  /// Each window of `windows` as its ID and its tabs' IDs.
  private static func ids(_ windows: [WindowStateCodec.Window]) -> [[String]] {
    windows.map { [$0.id] + $0.tabs.map(tabId) }
  }

  /// Submits one window of two folder tabs and reads the state back as launch does; `nil`, with
  /// the test failed, when it does not read back as that window alone.
  private func seedState(file: StaticString = #filePath, line: UInt = #line)
    -> (Seed, [WindowStateCodec.LoadedWindow])?
  {
    guard let directory = LiveCore.scratchDirectory(file: file, line: line) else { return nil }
    let seed = Seed(
      window: Self.freshId(), tabs: [Self.freshId(), Self.freshId()], directory: directory)
    WindowStateCodec.submit([
      Self.savedWindow(id: seed.window, tabs: seed.tabs, directory: directory)
    ])
    XCTAssertTrue(
      wolf_ffi_app_state_flush(), "premise: the seeded window state must flush", file: file,
      line: line)
    let loaded = WindowStateCodec.load(wolf_ffi_app_state_window_state())
    let read = loaded.map { [$0.id] + $0.tabs.map(\.saved.id) }
    guard read == [[seed.window] + seed.tabs] else {
      XCTFail(
        "premise: the state must read back as the seeded window and its tabs, each as [window, "
          + "tabs…]: read \(read), seeded \([[seed.window] + seed.tabs])", file: file, line: line)
      return nil
    }
    return (seed, loaded)
  }

  /// The orphans of `loaded` when no view took any of its tabs, as launch carries them; `nil`,
  /// with the test failed, unless they are its one window with every tab `.loaded`.
  private func launchOrphans(
    _ loaded: [WindowStateCodec.LoadedWindow], file: StaticString = #filePath, line: UInt = #line
  ) -> [WindowStateCodec.Window]? {
    let orphans = LaunchRestorer.unmaterializedWindows([:], windows: loaded)
    let allLoaded = orphans.allSatisfy { window in
      window.tabs.allSatisfy { tab in
        if case .loaded = tab { return true }
        return false
      }
    }
    guard orphans.count == 1, allLoaded else {
      XCTFail(
        "premise: the launch's orphans must be the one seeded window, every tab carried as "
          + "`.loaded`: \(orphans.count) window(s), all loaded \(allLoaded)", file: file,
        line: line)
      return nil
    }
    return orphans
  }

  // MARK: - OT2: the orphans are the bridge tabs launch read

  /// OT2: every tab no view took is carried as the bridge tab launch read in its position.
  func testALaunchCarriesEachOrphanAsTheBridgeTabItRead() {
    guard let seeded = seedState() else { return }
    let (seed, loaded) = seeded
    let orphans = LaunchRestorer.unmaterializedWindows([:], windows: loaded)
    XCTAssertEqual(
      orphans.map(\.tabs.count), [seed.tabs.count],
      "OT2: with no view taken, the orphans must be the seeded window's tabs, as one count per "
        + "window; another shape means unmaterializedWindows lost or split them")
    guard let window = orphans.first, window.tabs.count == seed.tabs.count else { return }
    for (position, tab) in window.tabs.enumerated() {
      guard case .loaded(let bridge) = tab else {
        XCTFail(
          "OT2a: orphan \(position) is \(tab), and must be `.loaded`, the bridge tab launch "
            + "read; `.saved` is the projection, which writes back no terminal's number or name")
        continue
      }
      let read = loaded[0].tabs[position].tab
      XCTAssertEqual(
        [bridge.id().toString(), bridge.directory().toString()],
        [read.id().toString(), read.directory().toString()],
        "OT2: orphan \(position)'s bridge tab, as [id, directory], is the left value and must be "
          + "the one launch read in that position, the right")
    }
  }

  // MARK: - OT3: an orphan a later attach opened leaves the orphans

  /// OT3: a `.loaded` orphan a later attach opened leaves its window by its ID.
  func testAnOpenedOrphanLeavesTheOrphansByItsId() {
    guard let seeded = seedState(), let orphans = launchOrphans(seeded.1) else { return }
    let seed = seeded.0
    let (t0, t1) = (seed.tabs[0], seed.tabs[1])
    XCTAssertEqual(
      Self.ids(SessionSeam.orphans(orphans, without: t0)), [[seed.window, t1]],
      "OT3a: without \(t0), the orphans as [window, tabs…] are the left value and must hold "
        + "\(t1) alone; both tabs mean the `.loaded` tab was not matched by its ID, so a "
        + "restarted launch tab would be written twice")
    XCTAssertEqual(
      Self.ids(SessionSeam.orphans(orphans, without: t1)), [[seed.window, t0]],
      "OT3: without \(t1), the orphans as [window, tabs…] are the left value and must hold "
        + "\(t0) alone")
  }

  // MARK: - OT4: a commit writes the orphans back

  /// OT4: a commit carrying the orphans writes their window back with its tabs.
  func testACommitWritesTheOrphansBack() {
    guard let seeded = seedState(), let orphans = launchOrphans(seeded.1) else { return }
    let seed = seeded.0
    guard let directory = LiveCore.scratchDirectory() else { return }
    let marker = Self.savedWindow(id: Self.freshId(), tabs: [Self.freshId()], directory: directory)
    WindowStateCodec.submit(orphans + [marker])
    XCTAssertTrue(wolf_ffi_app_state_flush(), "premise: the commit must flush")

    let written = WindowStateCodec.load(wolf_ffi_app_state_window_state())
    let byId = Dictionary(
      written.map { ($0.id, $0.tabs.map(\.saved.id)) }, uniquingKeysWith: { first, _ in first })
    XCTAssertEqual(
      byId[marker.id], marker.tabs.map(Self.tabId),
      "premise: the marker window must be written, or the commit wrote nothing and the seed "
        + "stands: written \(byId)")
    XCTAssertEqual(
      byId[seed.window], seed.tabs,
      "OT4a: window \(seed.window)'s tabs read back are the left value and must be the "
        + "orphans' \(seed.tabs); nil beside the marker means the commit dropped the `.loaded` "
        + "tabs, which left their window with none: written \(byId)")
  }
}

// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import Foundation
import XCTest

@testable import WolfKeyMap

private typealias LiveTab = OpenFolderSeam.LiveTab
private typealias LiveWindow = OpenFolderSeam.LiveWindow

/// `FileOpenSeam` routes a request from outside Wolf, `specs/cli-and-file-open.md` §4 and §5.1:
/// a `WOLF_SESSION_ID` a live tab shows names the current tab, or the tab a file opens in, the
/// frontmost window's active tab when it is one of several, and otherwise the current tab is the
/// frontmost window's active tab and a file goes to its project. A path of another machine goes
/// to Open Remote Folder on the nearest directory of that machine's tabs that contains it, else
/// on its own directory, as `crates/wolf-gnome/tests/open_request.rs`'s RF1 holds it too.
///
/// Every live window list is passed out of stacking order, so only the stacking can put the
/// current tab right, and tab ids never equal a tab index. Routes are compared through
/// `describe`, so no conformance is assumed.
///
/// The project lookup runs through wolf-ffi's builder scratch, never the store, so this file
/// needs no `StateDirFence`.
final class FileOpenSeamTests: XCTestCase {

  private let dirA = "/wolf-file-open-test/alpha"
  private let dirB = "/wolf-file-open-test/beta"
  private let dirC = "/wolf-file-open-test/gamma"

  /// The session tab 11's terminals carry, which `sessions` maps.
  private let sessionOf11 = "3f1c6a52-0b7e-4d2a-9c41-5e8f0a7b6c11"
  /// The session of tab 22.
  private let sessionOf22 = "8a2d4e61-7c3b-4f9e-a052-1d6b9c8e7f22"
  /// A well-formed session no tab shows: an ended session, or one whose tabs have closed.
  private let unshownSession = "c7e1b0d4-2f5a-4b68-9e3c-a4d7f2e1b033"
  /// The session `sessions` gives tab 99, which no live window holds.
  private let closedTabSession = "5b9e3a71-d2c4-4e86-8f10-b6a3c5d9e044"

  /// Tab 11 on A, alone in the back window; tab 21 on C and tab 22 on B, 22 selected, in the
  /// front window.
  private var windows: [LiveWindow] {
    [
      LiveWindow(tabs: [LiveTab(id: 11, directory: dirA)], selected: 11),
      LiveWindow(
        tabs: [LiveTab(id: 21, directory: dirC), LiveTab(id: 22, directory: dirB)], selected: 22),
    ]
  }

  private var sessions: [Int: String] { [11: sessionOf11, 22: sessionOf22, 99: closedTabSession] }

  /// The stacking that focuses `tabs` in order, so the last is frontmost.
  private func stacking(focusing tabs: [Int]) -> StackingOrder {
    var stacking = StackingOrder()
    for tab in tabs { stacking.focus(tab) }
    return stacking
  }

  /// The front window, holding 21 and 22, ahead of the back one, which the list puts first.
  private var frontSecond: StackingOrder { stacking(focusing: [11, 21, 22]) }

  // MARK: - F1: activate

  func testAnActivateRequestCarriesTheFrontmostWindowsActiveTab() {
    let route = FileOpenSeam.route(
      FileOpenSeam.Request(target: .activate, sessionId: ""), windows: windows,
      sessions: sessions, stacking: frontSecond)
    XCTAssertEqual(
      describe(route), "activate(22)",
      "a bare `wolf` must activate the frontmost window's active tab, 22, the front window's "
        + "selected tab; activate(nil) means the current tab is dropped, activate(11) that the "
        + "first window in list order was taken as frontmost")
  }

  func testAWindowWithNoSelectedTabFallsBackToItsMostRecentTab() {
    let front = LiveWindow(
      tabs: [LiveTab(id: 21, directory: dirC), LiveTab(id: 22, directory: dirB)], selected: nil)
    XCTAssertEqual(
      FileOpenSeam.currentTab(windows: [front], stacking: stacking(focusing: [21, 22])), 22,
      "with no selected tab, the frontmost window's active tab is its most recently focused, 22; "
        + "21 means the first tab in tab order was taken")
  }

  // MARK: - F2, F3: a directory

  func testADirectoryWithAShownSessionUsesItsTabAsCurrent() {
    let route = FileOpenSeam.route(
      FileOpenSeam.Request(target: .directory(dirC), sessionId: sessionOf11), windows: windows,
      sessions: sessions, stacking: frontSecond)
    XCTAssertEqual(
      describe(route), "openFolder(\(dirC), 11)",
      "a directory sent from tab 11's terminal is Open Folder with 11 as the current tab, though "
        + "tab 22 is frontmost; openFolder(…, 22) means the session is ignored for directories")
  }

  func testADirectoryWithASessionNoLiveTabShowsUsesTheFrontmostActiveTab() {
    for stale in [unshownSession, closedTabSession] {
      let route = FileOpenSeam.route(
        FileOpenSeam.Request(target: .directory(dirC), sessionId: stale), windows: windows,
        sessions: sessions, stacking: frontSecond)
      XCTAssertEqual(
        describe(route), "openFolder(\(dirC), 22)",
        "a session no live tab shows (\(stale)) is handled as unset, so the current tab is the "
          + "frontmost window's active tab, 22; 11 means the first window in list order was "
          + "taken as frontmost, 99 that a tab in no window counted as showing the session")
    }
  }

  // MARK: - F4, F5, F6: a file

  /// SX23a.
  func testASessionRoutesAFileToTheTabShowingIt() {
    let file = (dirB as NSString).appendingPathComponent("notes.md")
    let route = FileOpenSeam.route(
      FileOpenSeam.Request(target: .file(file), sessionId: sessionOf11), windows: windows,
      sessions: sessions, stacking: frontSecond)
    XCTAssertEqual(
      describe(route), "openFile(\(file), 11)",
      "§5.1 rule 1: a file sent from tab 11, a background tab, opens in tab 11, though it lies "
        + "in B, open in tab 22; openFileInProject means the project was resolved ahead of the "
        + "session")
  }

  func testAFileWithASessionNoLiveTabShowsGoesToItsProject() {
    let file = (dirB as NSString).appendingPathComponent("notes.md")
    for stale in [unshownSession, closedTabSession] {
      let route = FileOpenSeam.route(
        FileOpenSeam.Request(target: .file(file), sessionId: stale), windows: windows,
        sessions: sessions, stacking: frontSecond)
      XCTAssertEqual(
        describe(route), "openFileInProject(\(file), \(dirB), 22)",
        "a file with a session no live tab shows (\(stale)) goes to its project, B, open in "
          + "tab 22, with the frontmost active tab as current; openFile(…, 22) means the session "
          + "fell back to the current tab rather than to resolution")
    }
  }

  func testAFileInAnOpenSubdirectoryOfARepositoryGoesToThatSubdirectory() throws {
    let root = try repository()
    let sub = (root as NSString).appendingPathComponent("packages/app")
    let file = (sub as NSString).appendingPathComponent("src/main.md")
    try FileManager.default.createDirectory(
      atPath: (file as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
    try "# main\n".write(toFile: file, atomically: true, encoding: .utf8)
    let live = [
      LiveWindow(tabs: [LiveTab(id: 31, directory: sub)], selected: 31),
      LiveWindow(tabs: [LiveTab(id: 41, directory: dirA)], selected: 41),
    ]
    let route = FileOpenSeam.route(
      FileOpenSeam.Request(target: .file(file), sessionId: ""), windows: live, sessions: [:],
      stacking: stacking(focusing: [31, 41]))
    XCTAssertEqual(
      describe(route), "openFileInProject(\(file), \(sub), 41)",
      "§5.1 step 2.1: inside the repository \(root), the nearest directory open in a tab that "
        + "contains the file is \(sub), so it is the project; the repository root means the "
        + "lookup was given no open directories")
  }

  /// RT4: a request from outside Wolf finds no project through a tab on another machine. The
  /// same tab of this machine makes its directory the file's project, so the tab's directory
  /// is the answer were the machine ignored, and the repository the answer with it counted.
  func testATabOnAnotherMachineIsNoProjectForAFileFromOutside() throws {
    let root = try repository()
    let proj = (root as NSString).appendingPathComponent("proj")
    let file = (proj as NSString).appendingPathComponent("sub/f.md")
    try FileManager.default.createDirectory(
      atPath: (file as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
    try "# f\n".write(toFile: file, atomically: true, encoding: .utf8)
    let route = { (machine: String) -> String in
      let live = [
        LiveWindow(tabs: [LiveTab(id: 131, directory: proj, machine: machine)], selected: 131),
        LiveWindow(tabs: [LiveTab(id: 141, directory: self.dirA)], selected: 141),
      ]
      return self.describe(
        FileOpenSeam.route(
          FileOpenSeam.Request(target: .file(file), sessionId: ""), windows: live, sessions: [:],
          stacking: self.stacking(focusing: [131, 141])))
    }
    XCTAssertEqual(
      route(""), "openFileInProject(\(file), \(proj), 141)",
      "premise: a tab of this machine on \(proj) makes it the project of a file under it")
    XCTAssertEqual(
      route("devbox"), "openFileInProject(\(file), \(root), 141)",
      "with that tab on devbox, the file's project must be its repository \(root), as if no tab "
        + "were open; \(proj) means a tab on another machine was taken for this machine's")
  }

  /// SX23b.
  func testOfSeveralTabsTheFrontmostActiveOneWins() {
    let shared = "9d3e5f71-a2b4-4c6d-8e0f-1a2b3c4d5e66"
    let file = (dirA as NSString).appendingPathComponent("notes.md")
    let route = FileOpenSeam.route(
      FileOpenSeam.Request(target: .file(file), sessionId: shared), windows: windows,
      sessions: [21: shared, 22: shared], stacking: frontSecond)
    XCTAssertEqual(
      describe(route), "openFile(\(file), 22)",
      "tabs 21 and 22 of the front window show one session and 22 is selected, so a file sent "
        + "with that session opens in 22; openFile(…, 21) means the first tab in tab-bar order "
        + "won over the frontmost window's active tab")
  }

  // MARK: - RF1: a path of another machine

  /// RF1. Tabs of `m2` and of this machine on a nearer directory do not count, and a folder
  /// holds a file by whole components.
  func testAPathOfAnotherMachineRoutesToItsNearestOpenFolder() {
    let live = [
      LiveWindow(
        tabs: [
          LiveTab(id: 51, directory: "/r/proj", machine: "m1"),
          LiveTab(id: 52, directory: "/r/proj/docs/sub", machine: "m2"),
        ], selected: 51),
      LiveWindow(
        tabs: [
          LiveTab(id: 61, directory: "/r/proj/docs", machine: "m1"),
          LiveTab(id: 62, directory: "/r/pro", machine: "m1"),
          LiveTab(id: 63, directory: "/r/proj/docs/sub"),
        ], selected: 62),
    ]
    let order = stacking(focusing: [51, 61, 63, 62])
    let route = { (target: FileOpenSeam.Target) -> String in
      self.describe(
        FileOpenSeam.remoteRoute(
          FileOpenSeam.Request(target: target, sessionId: "", machine: "m1"), windows: live,
          stacking: order))
    }
    let files = [
      (
        "/r/proj/docs/sub/a.md", "/r/proj/docs",
        "m1's nearest folder containing it, past m1's /r/proj; /r/proj/docs/sub means a tab of m2 "
          + "or of this machine counted, /r/proj that the farthest folder won"
      ),
      (
        "/r/other/b.md", "/r/other",
        "its own directory, since no m1 tab contains it; the file itself means its directory was "
          + "not taken"
      ),
      (
        "/r/project/c.md", "/r/project",
        "its own directory; /r/proj or /r/pro means a folder was matched by a prefix of a "
          + "component"
      ),
    ]
    for (file, folder, why) in files {
      XCTAssertEqual(
        route(.file(file)), "openFile(\(file), \(folder), 62)",
        "RF1: \(file) on m1 must open in \(folder), \(why); current must be tab 62")
    }
    XCTAssertEqual(
      route(.directory("/r/x")), "openFolder(/r/x, 62)",
      "RF1: the directory /r/x on m1 must be Open Remote Folder from tab 62, the frontmost "
        + "window's selected tab; 51 means the first window in list order was taken")
    XCTAssertEqual(
      route(.activate), "nil", "RF1: an activate names no path of m1, so it has no remote route")
  }

  // MARK: - Helpers

  /// A fresh repository under `TEST_TMPDIR`, canonical as core reports paths: a directory with a
  /// `.git` directory.
  private func repository() throws -> String {
    let made = try scratchDirectory("file-open-repo")
    try FileManager.default.createDirectory(
      atPath: (made as NSString).appendingPathComponent(".git"),
      withIntermediateDirectories: true)
    return made
  }

  /// A current tab's id, or `nil`.
  private func label(_ tab: Int?) -> String {
    tab.map { String($0) } ?? "nil"
  }

  private func describe(_ route: FileOpenSeam.RemoteRoute?) -> String {
    switch route {
    case nil:
      return "nil"
    case .openFolder(let directory, let current):
      return "openFolder(\(directory), \(label(current)))"
    case .openFile(let file, let folder, let current):
      return "openFile(\(file), \(folder), \(label(current)))"
    }
  }

  private func describe(_ route: FileOpenSeam.Route) -> String {
    switch route {
    case .activate(let current):
      return "activate(\(label(current)))"
    case .openFolder(let directory, let current):
      return "openFolder(\(directory), \(label(current)))"
    case .openFile(let file, let tab):
      return "openFile(\(file), \(tab))"
    case .openFileInProject(let file, let project, let current):
      return "openFileInProject(\(file), \(project), \(label(current)))"
    }
  }
}

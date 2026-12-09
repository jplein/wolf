// Checks that a window's ID is its native tab group's, kept as tabs join and leave the group.

import AppKit
import XCTest

@testable import WolfMacOS

/// `TabGroupIds`, the window IDs of `specs/application-state.md` §2 on macOS, where a window is
/// a native tab group: every window of a group reads the group's ID, a window added to a group
/// takes the group's ID, the first tab moved out of a group takes a fresh ID while the group
/// keeps its own, and a group seeded with a saved ID gives it to a window added later.
///
/// The windows are titled, carry the tabbing identifier `MainWindow` sets, and are never
/// ordered front, which `addTabbedWindow(_:ordered:)` and `moveTabToNewWindow(_:)` do not need.
/// Each test asserts the AppKit premise it rests on: which windows share a tab group, and that
/// a group keeps its object as a tab joins or leaves it.
@MainActor
final class TabGroupIdsTests: XCTestCase {
  /// `MainWindow`'s tabbing identifier, which lets its windows tab together.
  private static let tabbingIdentifier = "com.wolf.editor"

  /// A titled window, never shown, that tabs with the others.
  private func window() -> NSWindow {
    // AppKit's window machinery is set up by the shared application.
    _ = NSApplication.shared
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 400, height: 300),
      styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: true)
    window.isReleasedWhenClosed = false
    window.tabbingIdentifier = Self.tabbingIdentifier
    return window
  }

  /// G1: every window of a group reads one ID, on every ask, and another group reads another.
  func testAGroupKeepsOneIdForEveryWindowInIt() {
    let (a, b, solo) = (window(), window(), window())
    b.addTabbedWindow(a, ordered: .above)
    XCTAssertTrue(
      a.tabGroup != nil && a.tabGroup === b.tabGroup && solo.tabGroup !== a.tabGroup,
      "premise: A tabbed into B must share B's tab group, and the solo window must not")

    let ids = TabGroupIds()
    let id = ids.id(of: a)
    XCTAssertTrue(
      isVersion4(id),
      "a group's ID must be a lowercase version-4 UUID; it is \"\(id)\"")
    XCTAssertEqual(
      [ids.id(of: b), ids.id(of: a)], [id, id],
      "B and a second ask of A must read A's ID \(id): another ID for B means the windows of one"
        + " group are keyed apart, and for A that an ID is minted on every ask")
    XCTAssertNotEqual(
      ids.id(of: solo), id,
      "a window in another group must read another ID; \(id) means one ID names two windows")
  }

  /// G2: a window added to a group takes the group's ID, and the group keeps it.
  func testAWindowAddedToAGroupTakesItsId() {
    let (a, b) = (window(), window())
    let ids = TabGroupIds()
    let (idA, idB) = (ids.id(of: a), ids.id(of: b))
    XCTAssertNotEqual(idA, idB, "premise: two solo windows read two IDs")
    let group = a.tabGroup
    a.addTabbedWindow(b, ordered: .above)
    XCTAssertTrue(
      group != nil && a.tabGroup === group && b.tabGroup === group,
      "premise: B added to A's group must join it, and A must keep its group object")

    XCTAssertEqual(
      [ids.id(of: a), ids.id(of: b)], [idA, idA],
      "after B joins A's group both must read A's ID \(idA), as (A, B); B's own \(idB) means a"
        + " dropped tab keeps the ID of the window it left")
  }

  /// G3: the first tab moved out of a group takes a fresh ID, and the group keeps its own.
  func testTheFirstTabMovedOutTakesAFreshIdAndTheGroupKeepsIts() {
    let (a, b) = (window(), window())
    a.addTabbedWindow(b, ordered: .above)
    XCTAssertEqual(
      a.tabGroup?.windows, [a, b], "premise: A is the first tab of the group [A, B]")
    let ids = TabGroupIds()
    let id = ids.id(of: a)

    a.moveTabToNewWindow(nil)
    XCTAssertTrue(
      a.tabGroup !== b.tabGroup,
      "premise: A moved to a new window must no longer share B's group")
    let (after, moved) = (ids.id(of: b), ids.id(of: a))
    XCTAssertEqual(
      after, id,
      "B stays in the group, so it must keep the group's ID \(id); it reads \(after), so the ID"
        + " follows the tab that leaves")
    XCTAssertNotEqual(
      moved, id,
      "A's new window must take a fresh ID; \(id) means two windows share it")
  }

  /// G4: a group seeded with a saved ID gives it to its windows, a window added later included.
  func testASeededGroupGivesItsSavedIdToAWindowAddedLater() {
    let (a, b) = (window(), window())
    let saved = "2c3d4e5f-6a7b-4c8d-9e0f-1a2b3c4d5e6f"
    let ids = TabGroupIds()
    ids.seed(saved, for: a)
    XCTAssertEqual(
      ids.id(of: a), saved,
      "a seeded window must read the saved ID \(saved); another ID means the seed is dropped")
    let group = a.tabGroup
    a.addTabbedWindow(b, ordered: .above)
    XCTAssertTrue(
      group != nil && a.tabGroup === group && b.tabGroup === group,
      "premise: B added to A's group must join it, and A must keep its group object")
    XCTAssertEqual(
      ids.id(of: b), saved,
      "a window added to the seeded group must read the saved ID \(saved)")
  }

  /// Whether `id` is a lowercase version-4 UUID in the 8-4-4-4-12 form: hex digits, hyphens
  /// at 8, 13, 18 and 23, the version digit `4`, and a variant digit of `8` to `b`.
  private func isVersion4(_ id: String) -> Bool {
    let chars = Array(id)
    guard chars.count == 36 else { return false }
    for (i, char) in chars.enumerated() {
      if [8, 13, 18, 23].contains(i) {
        guard char == "-" else { return false }
      } else if !("0123456789abcdef".contains(char)) {
        return false
      }
    }
    return chars[14] == "4" && "89ab".contains(chars[19])
  }
}

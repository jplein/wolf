// The View menu's Toggle Edit in Place item, built by AppMenu.install, and its checkmark.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// `AppMenu.install(target:)` over a bare `AppDelegate`, as `TerminalMenuTests` builds it: the
/// View menu offers Toggle Edit in Place right after Edit, with no key equivalent, dispatching
/// through `handleCommandMenuItem(_:)` and always enabled. Its checkmark is set by
/// `AppMenu.checkEditInPlace(in:handle:)`, which `AppDelegate.menuNeedsUpdate` calls as the menu
/// opens, and `validateMenuItem(_:)` leaves it as that set it.
///
/// AppKit opens no menu offscreen, so the tests call `checkEditInPlace` themselves. A bare
/// delegate has no key controller, so a `validateMenuItem` that set the checkmark itself would
/// find no core and clear it. A failure prefixed `premise:` is a setup step that did not happen.
@MainActor
final class EditInPlaceMenuTests: XCTestCase {

  /// The menus `AppMenu.install(target:)` returns over a bare delegate, and Toggle Edit in
  /// Place's item in the View menu; `nil`, with the test failed, when the item is missing.
  private func install() -> (AppDelegate, AppMenu.InstalledMenus, NSMenuItem)? {
    // `NSApp` is nil until `NSApplication.shared` is first touched.
    _ = NSApplication.shared
    let delegate = AppDelegate()
    let menus = AppMenu.install(target: delegate)
    guard let item = menus.view.items.first(where: { $0.title == "Toggle Edit in Place" }) else {
      XCTFail(
        "the View menu must offer Toggle Edit in Place; it holds \(menus.view.items.map(\.title))")
      return nil
    }
    return (delegate, menus, item)
  }

  /// TE12.
  func testTheViewMenuOffersToggleEditInPlaceAfterEditWithNoKeyEquivalent() {
    defer { NSApp.mainMenu = nil }
    guard let (delegate, menus, item) = install() else { return }
    let titles = menus.view.items.map(\.title)
    guard let edit = titles.firstIndex(of: "Edit") else {
      XCTFail("premise: the View menu must offer Edit; it holds \(titles)")
      return
    }
    XCTAssertEqual(
      menus.view.index(of: item), edit + 1,
      "Toggle Edit in Place must sit right after Edit, at \(edit + 1); the View menu holds"
        + " \(titles)")
    let decoded = CommandKind(ffi: UInt8(truncatingIfNeeded: item.tag))
    XCTAssertEqual(
      decoded, .toggleEditInPlace,
      "the item's tag \(item.tag) decodes to \(String(describing: decoded)): another command means"
        + " the item runs that one, nil that the tag is no command_kind")
    XCTAssertEqual(
      item.keyEquivalent, "",
      "Toggle Edit in Place has no key equivalent; it has \(item.keyEquivalent.debugDescription)")
    XCTAssertTrue(
      item.target === delegate,
      "the item must target the app delegate; \(String(describing: item.target)) means the"
        + " action reaches some other object or the responder chain")
    XCTAssertEqual(
      item.action, #selector(AppDelegate.handleCommandMenuItem(_:)),
      "the item must send handleCommandMenuItem(_:); another selector runs another command")
    XCTAssertTrue(
      delegate.validateMenuItem(item),
      "validateMenuItem must enable Toggle Edit in Place with no key window; false means it is"
        + " greyed out where the command could still run")

    item.state = .on
    AppMenu.checkEditInPlace(in: menus.view, handle: nil)
    XCTAssertEqual(
      item.state, .off,
      "with no core to read, checkEditInPlace must clear the checkmark; .on means it kept the"
        + " state it found")
  }

  /// TE13. The checkmark follows the active edit pane's mode, or the setting with no edit pane
  /// active, in each case of the rule: a preview active with the setting each way, then an edit
  /// pane in each mode. Whatever the setting the test starts from, the four cases cover them all.
  func testTheCheckmarkFollowsTheActiveEditPaneAndTheSetting() {
    defer { NSApp.mainMenu = nil }
    guard let (delegate, menus, item) = install() else { return }
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let container = fixture.container
    // No edit pane is active, so the checkmark answers the setting.
    let s0 = handle.is_edit_in_place_active()

    func check(_ want: Bool, _ state: String) {
      AppMenu.checkEditInPlace(in: menus.view, handle: handle)
      XCTAssertEqual(
        item.state, want ? .on : .off,
        "with \(state), checkEditInPlace must set the checkmark \(want ? "on" : "off")")
      guard want else { return }
      _ = delegate.validateMenuItem(item)
      XCTAssertEqual(
        item.state, .on,
        "with \(state), validateMenuItem must leave the checkmark checkEditInPlace set; .off"
          + " means it set the checkmark from a state of its own")
    }

    check(s0, "a preview active and the setting \(s0)")

    container.toggleEditInPlace()
    check(!s0, "a preview active and the setting \(!s0)")

    container.editSource()
    XCTAssertTrue(
      fixture.base.wake { !container.activePaneIsPreview },
      "premise: editSource() over the preview must make the active pane an edit pane")
    // Before core settles the pane's mode the checkmark answers the setting, the same value.
    check(!s0, "an edit pane that took the setting \(!s0)")

    container.toggleEditInPlace()
    check(s0, "that edit pane flipped to \(s0)")
  }
}

// The View menu's Edit in Place item, built by AppMenu.install, and the mode its gates read.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// `AppMenu.install(target:)` over a bare `AppDelegate`, as `TerminalMenuTests` builds it: the
/// View menu offers Edit in Place right after Edit, with no key equivalent and no checkmark,
/// dispatching through `handleCommandMenuItem(_:)`. Its gate, and Edit's, read whether the active
/// pane edits in place from the layout the pane container last applied, which a live fixture
/// reads over each kind of pane; `PaneModeSeamTests`' MK1 holds the rule over those inputs.
///
/// A failure prefixed `premise:` is a setup step that did not happen.
///
/// | ID | Test |
/// | --- | --- |
/// | MM1 | `testTheViewMenuOffersEditInPlaceAfterEditWithNoKeyEquivalentOrCheckmark` |
/// | MM2 | `testTheActivePanesModeIsReadFromTheAppliedLayout` |
@MainActor
final class EditInPlaceMenuTests: XCTestCase {

  /// MM1.
  func testTheViewMenuOffersEditInPlaceAfterEditWithNoKeyEquivalentOrCheckmark() {
    // `NSApp` is nil until `NSApplication.shared` is first touched.
    _ = NSApplication.shared
    let delegate = AppDelegate()
    _ = AppMenu.install(target: delegate)
    defer { NSApp.mainMenu = nil }
    guard
      let viewMenu = NSApp.mainMenu?.items.first(where: { $0.submenu?.title == "View" })?.submenu
    else {
      XCTFail("premise: AppMenu.install must set a main menu with a View submenu")
      return
    }
    let titles = viewMenu.items.map(\.title)
    guard let item = viewMenu.items.first(where: { $0.title == "Edit in Place" }) else {
      XCTFail("the View menu must offer Edit in Place; it holds \(titles)")
      return
    }
    guard let edit = titles.firstIndex(of: "Edit") else {
      XCTFail("premise: the View menu must offer Edit; it holds \(titles)")
      return
    }
    XCTAssertEqual(
      viewMenu.index(of: item), edit + 1,
      "Edit in Place must sit right after Edit, at \(edit + 1); the View menu holds \(titles)")
    let decoded = CommandKind(ffi: UInt8(truncatingIfNeeded: item.tag))
    XCTAssertEqual(
      decoded, .editInPlace,
      "the item's tag \(item.tag) decodes to \(String(describing: decoded)): another command means"
        + " the item runs that one, nil that the tag is no command_kind")
    XCTAssertEqual(
      item.keyEquivalent, "",
      "Edit in Place has no key equivalent; it has \(item.keyEquivalent.debugDescription)")
    XCTAssertTrue(
      item.target === delegate,
      "the item must target the app delegate; \(String(describing: item.target)) means the"
        + " action reaches some other object or the responder chain")
    XCTAssertEqual(
      item.action, #selector(AppDelegate.handleCommandMenuItem(_:)),
      "the item must send handleCommandMenuItem(_:); another selector runs another command")

    _ = delegate.validateMenuItem(item)
    XCTAssertEqual(
      item.state, .off,
      "validateMenuItem must leave Edit in Place with no checkmark; .on means it sets one")
    delegate.menuNeedsUpdate(viewMenu)
    XCTAssertEqual(
      item.state, .off,
      "the View menu opening must leave Edit in Place with no checkmark; .on means it sets one")
  }

  /// MM2. `activePaneEditsInPlace`, which the View menu's gates read, is `false` over a preview,
  /// `true` once Edit in Place has turned the pane in place, and `false` once Edit has made it
  /// plain.
  func testTheActivePanesModeIsReadFromTheAppliedLayout() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    XCTAssertTrue(container.activePaneIsPreview, "premise: the active pane is a preview")
    XCTAssertFalse(
      container.activePaneEditsInPlace,
      "over a preview activePaneEditsInPlace must be false, so Edit in Place is offered there")

    container.editInPlace()
    XCTAssertTrue(
      fixture.base.wake(until: { container.activePaneEditsInPlace }),
      "after Edit in Place over the preview, activePaneEditsInPlace must come to read true, so"
        + " Edit is offered and Edit in Place is not; false means the applied layout reads the"
        + " pane as no pane in place")

    container.editSource()
    XCTAssertTrue(
      fixture.base.wake(until: { !container.activePaneEditsInPlace }),
      "after Edit over the pane in place, activePaneEditsInPlace must come to read false, so"
        + " Edit in Place is offered again")
    XCTAssertFalse(
      container.activePaneIsPreview,
      "Edit over the pane in place must leave it an edit pane, not a preview")
  }
}

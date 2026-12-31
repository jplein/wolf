// The View menu's Edit in Place item, built by AppMenu.install, the mode its gates read, and
// the gate of Edit in Another Pane.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// `AppMenu.install(target:)` over a bare `AppDelegate`, as `TerminalMenuTests` builds it: the
/// View menu offers Edit in Place right after Edit, with no key equivalent and no checkmark,
/// dispatching through `handleCommandMenuItem(_:)`. Its gate, and Edit's, read whether the active
/// pane edits in place from the layout the pane container last applied, which a live fixture
/// reads over each kind of pane; `PaneModeSeamTests`' MK1 holds the rule over those inputs. Edit
/// in Another Pane is offered over a preview and over a pane in place, by the answer
/// `validateCommandItem(_:keyController:)` gives over stand-in reads of each kind of pane
/// (`specs/pane-model.md#edit-in-place`, `specs/pane-model.md#the-edit-in-place-command`).
///
/// A failure prefixed `premise:` is a setup step that did not happen.
///
/// | ID | Test |
/// | --- | --- |
/// | MM1 | `testTheViewMenuOffersEditInPlaceAfterEditWithNoKeyEquivalentOrCheckmark` |
/// | MM2 | `testTheActivePanesModeIsReadFromTheAppliedLayout` |
/// | MM3 | `testEditInAnotherPaneIsOfferedFromAPreviewAndAPaneInPlace` |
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

  /// MM3. Over each kind of active pane, as the key window's controller reads it, Edit in Another
  /// Pane is offered from a preview and from a pane in place, on Markdown or not, and from no
  /// other pane, nor with no Wolf window key.
  func testEditInAnotherPaneIsOfferedFromAPreviewAndAPaneInPlace() {
    _ = NSApplication.shared
    let delegate = AppDelegate()
    _ = AppMenu.install(target: delegate)
    defer { NSApp.mainMenu = nil }
    guard
      let viewMenu = NSApp.mainMenu?.items.first(where: { $0.submenu?.title == "View" })?.submenu,
      let item = viewMenu.items.first(where: { $0.title == "Edit in Another Pane" })
    else {
      XCTFail("premise: AppMenu.install must set a View menu offering Edit in Another Pane")
      return
    }
    let decoded = CommandKind(ffi: UInt8(truncatingIfNeeded: item.tag))
    XCTAssertEqual(
      decoded, .editInOtherPane,
      "premise: the item's tag \(item.tag) decodes to Edit in Another Pane; it decodes to"
        + " \(String(describing: decoded))")

    let rows: [(pane: String, reads: StandInReads, offered: Bool)] = [
      ("a plain edit pane on Markdown", StandInReads(markdown: true), false),
      ("a plain edit pane on another buffer", StandInReads(), false),
      ("an edit pane in place on Markdown", StandInReads(markdown: true, inPlace: true), true),
      ("an edit pane in place on another buffer", StandInReads(inPlace: true), true),
      ("a preview", StandInReads(preview: true), true),
      ("a terminal pane, the drawer or no pane", StandInReads(), false),
    ]
    for row in rows {
      let answer = delegate.validateCommandItem(item, keyController: row.reads)
      XCTAssertEqual(
        answer, row.offered,
        "over \(row.pane) (isMarkdownActive \(row.reads.isMarkdownActive), isPreviewActive"
          + " \(row.reads.isPreviewActive), activePaneEditsInPlace"
          + " \(row.reads.activePaneEditsInPlace)) Edit in Another Pane must be"
          + " \(row.offered ? "offered" : "greyed"); validateCommandItem answered \(answer)")
    }
    let unkeyed = delegate.validateCommandItem(item, keyController: nil)
    XCTAssertFalse(
      unkeyed,
      "with no Wolf window key, Edit in Another Pane must be greyed; validateCommandItem answered"
        + " \(unkeyed)")
  }
}

/// The reads of a key window's controller that `AppDelegate.validateCommandItem(_:keyController:)`
/// takes, each set by the test, with nothing to copy and no full width.
private final class StandInReads: MenuValidationReads {
  let canCopy = false
  let isMarkdownActive: Bool
  let isPreviewActive: Bool
  let activePaneEditsInPlace: Bool
  let isFullWidthActive = false

  init(markdown: Bool = false, preview: Bool = false, inPlace: Bool = false) {
    isMarkdownActive = markdown
    isPreviewActive = preview
    activePaneEditsInPlace = inPlace
  }
}

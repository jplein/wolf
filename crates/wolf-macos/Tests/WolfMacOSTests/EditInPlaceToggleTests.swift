// Toggle Edit in Place through PaneContainerView.toggleEditInPlace, over a live core and Neovim.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// Toggle Edit in Place's dispatch reaches `PaneContainerView.toggleEditInPlace()` through
/// `WolfWindowController.toggleEditInPlace()`, so each test calls the container's method over a
/// real core and Neovim: with an edit pane active it flips the pane's mode and sets the setting to
/// it with no toast, and with a preview pane active it flips the setting and says what it became
/// in the toast (`specs/pane-model.md#toggle-edit-in-place`).
///
/// Every core of the process reads the setting from one `wolf.sqlite` under `LiveCore`'s state
/// directory, so each test reads the setting it starts from and puts it back before it ends: a
/// setting left on turns every later test's first pane, on the Markdown-typed `Untitled.md`, into
/// a page. A failure prefixed `premise:` is a setup step that did not happen.
@MainActor
final class EditInPlaceToggleTests: XCTestCase {

  /// `wolf_core::EDIT_IN_PLACE_ON_TOAST`: the toast of a toggle that turned the setting on.
  private let onToast = "Edit in place is on for new edit panes"

  /// `wolf_core::EDIT_IN_PLACE_OFF_TOAST`: the toast of a toggle that turned the setting off.
  private let offToast = "Edit in place is off for new edit panes"

  /// Core's toast lines, each its chunks' text, joined with newlines, as `RefusalToastTests`
  /// reads them.
  private func toastText(_ handle: WolfCoreHandle) -> String {
    let lines = handle.toast().lines()
    return (0..<lines.len()).map { index in
      let chunks = lines[index].chunks()
      return (0..<chunks.len()).map { chunks[$0].text().toString() }.joined()
    }.joined(separator: "\n")
  }

  /// TE10. With the first pane, an edit pane, active, the toggle flips its mode, sets the setting
  /// to the mode after the flip, and shows no toast.
  ///
  /// Premise, measured on the pinned Neovim: two echoes sent one after the other both stay in the
  /// toast, so a toast the toggle queued still shows once the marker echoed after it does.
  func testTheToggleOnAnEditPaneFlipsItAndTheSettingWithNoToast() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    XCTAssertFalse(
      handle.is_preview_active(), "premise: the fixture's first pane must be an edit pane")
    let before = handle.is_edit_in_place_active()

    fixture.container.toggleEditInPlace()
    // A toggle over the same edit pane sets the setting back to its mode after this one's flip.
    defer { fixture.container.toggleEditInPlace() }

    XCTAssertEqual(
      handle.is_edit_in_place_active(), !before,
      "the toggle over an edit pane whose checkmark read \(before) must flip the pane's mode;"
        + " \(before) means it did not reach the pane")

    // A new core's first pane takes the setting, and until it settles its checkmark answers the
    // setting itself, so either read is the setting the toggle left.
    guard let other = LiveCore.start() else { return }
    defer { other.shutdown() }
    XCTAssertEqual(
      other.handle.is_edit_in_place_active(), !before,
      "the toggle over an edit pane must set the setting to the pane's mode after the flip,"
        + " \(!before); a new core reading \(before) means the setting was left alone or set to"
        + " the mode before the flip")

    let marker = "edit in place toggle marker"
    handle.echo_error(marker)
    XCTAssertTrue(
      fixture.wake { self.toastText(handle).contains(marker) },
      "premise: the marker echoed after the toggle must show in the toast; it reads"
        + " \(toastText(handle).debugDescription)")
    let toast = toastText(handle)
    for text in [onToast, offToast] {
      XCTAssertFalse(
        toast.contains(text),
        "with an edit pane active the toggle must show no toast, but the toast holds"
          + " \(text.debugDescription): \(toast.debugDescription)")
    }
  }

  /// TE11. With a preview pane active, the toggle flips the setting and says what it became in
  /// the toast, one way and then back.
  func testTheToggleOnAPreviewFlipsTheSettingAndSaysSoInTheToast() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    // No edit pane is active, so the checkmark is the setting.
    let before = handle.is_edit_in_place_active()

    for setting in [!before, before] {
      fixture.container.toggleEditInPlace()
      XCTAssertEqual(
        handle.is_edit_in_place_active(), setting,
        "with a preview pane active the toggle must flip the setting to \(setting); \(!setting)"
          + " means it left the setting alone")
      let want = setting ? onToast : offToast
      let shown = fixture.base.wake { self.toastText(handle).contains(want) }
      XCTAssertTrue(
        shown,
        "after the toggle turned the setting \(setting), the toast must say"
          + " \(want.debugDescription); it reads \(toastText(handle).debugDescription). An empty"
          + " toast means the toggle showed none, the other text that it named the setting"
          + " before the flip")
    }
  }
}

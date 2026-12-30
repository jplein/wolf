// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class PaneModeSeamTests: XCTestCase {

  // MARK: - the active win previewing -> preview mode

  func testActiveWinInPreviewWinsIsPreview() {
    XCTAssertEqual(
      PaneModeSeam.mode(activeWin: 10, previewWins: Set<Int64>([10, 11])), .preview,
      "an active window that carries a preview puts the pane in PREVIEW mode")
  }

  // MARK: - the active win absent from the set -> edit mode

  func testActiveWinAbsentFromPreviewWinsIsEdit() {
    XCTAssertEqual(
      PaneModeSeam.mode(activeWin: 12, previewWins: Set<Int64>([10, 11])), .edit,
      "an active window with no preview of its own is an EDIT pane")
  }

  // MARK: - the unknown/degenerate activeWin == 0 -> edit mode

  func testZeroActiveWinIsEdit() {
    XCTAssertEqual(
      PaneModeSeam.mode(activeWin: 0, previewWins: Set<Int64>([10])), .edit,
      "activeWin == 0 (no bound pane yet) must fall back to EDIT mode, even with previews live elsewhere"
    )
  }

  // MARK: - an empty preview set -> edit mode

  func testEmptyPreviewWinsIsEdit() {
    XCTAssertEqual(
      PaneModeSeam.mode(activeWin: 10, previewWins: Set<Int64>()), .edit,
      "with no previews anywhere every pane is an EDIT pane")
  }

  // MARK: - only ANOTHER pane previewing -> the active pane stays edit mode

  func testOtherPanePreviewingKeepsActivePaneEdit() {
    XCTAssertEqual(
      PaneModeSeam.mode(activeWin: 10, previewWins: Set<Int64>([11])), .edit,
      "a preview in a DIFFERENT pane must not flip the active pane to preview mode — the mode is per-pane, keyed on the active pane's own window"
    )
  }

  // MARK: - MK1: the View menu's Edit and Edit in Place by kind of pane

  /// MK1. Edit is offered from a preview and from a pane that edits in place; Edit in Place from
  /// a preview and from a plain pane whose buffer is Markdown. A terminal pane, the drawer and a
  /// tab with no pane read as a plain pane on no Markdown buffer.
  func testTheEditGatesByKindOfPane() {
    let rows:
      [(
        pane: String, markdownActive: Bool, previewActive: Bool, editsInPlace: Bool,
        edit: Bool, editInPlace: Bool
      )] = [
        ("a plain edit pane on Markdown", true, false, false, false, true),
        ("a plain edit pane on another buffer", false, false, false, false, false),
        ("an edit pane in place on Markdown", true, false, true, true, false),
        ("an edit pane in place on another buffer", false, false, true, true, false),
        ("a preview", false, true, false, true, true),
        ("a terminal, the drawer or no pane", false, false, false, false, false),
      ]
    for row in rows {
      let edit = PaneModeSeam.offersEdit(
        previewActive: row.previewActive, editsInPlace: row.editsInPlace)
      let editInPlace = PaneModeSeam.offersEditInPlace(
        previewActive: row.previewActive, markdownActive: row.markdownActive,
        editsInPlace: row.editsInPlace)
      XCTAssertEqual(
        [edit, editInPlace], [row.edit, row.editInPlace],
        "over \(row.pane), the View menu must offer Edit \(row.edit) and Edit in Place"
          + " \(row.editInPlace); left is what offersEdit and offersEditInPlace answer")
    }
  }
}

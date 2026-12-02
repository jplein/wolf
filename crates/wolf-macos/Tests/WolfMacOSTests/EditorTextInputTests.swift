// Text inserted with no keystroke, as the emoji picker and dictation insert it, in an editor pane.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// `PaneContainerView.insertText` with no terminal pane active, over a live core and Neovim,
/// read back from the text of the active window's grid.
///
/// Premises: the fixture's one pane is an editor, so `activeTerminal` is nil, which each test
/// checks; and the shipped `init.lua` sets no line numbers or sign column, so the buffer's
/// first line starts at the grid's column 0.
///
/// A failure prefixed `premise:` is a setup step that did not happen.
@MainActor
final class EditorTextInputTests: XCTestCase {

  /// `FfiKeyEvent.kind` of a printable character.
  private static let kindChar: UInt8 = 0

  /// What `insertText` is given: a precomposed `ï` and an emoji outside the BMP, which no
  /// key on a US layout types.
  private static let inserted = "na\u{EF}ve \u{1F600}"

  /// Inserted text with no keystroke reaches Neovim when no terminal is active.
  func testInsertTextWithNoTerminalTypesIntoNeovim() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    guard noTerminalActive(fixture) else { return }

    fixture.handle.send_key(charKey("i"))
    fixture.container.insertText(
      Self.inserted, replacementRange: NSRange(location: NSNotFound, length: 0))

    var row = ""
    let shown = fixture.wake {
      row = firstRow(fixture)
      return row.contains(Self.inserted)
    }
    XCTAssertTrue(
      shown,
      "row 0 of the editor pane reads \"\(row)\", not \"\(Self.inserted)\": insertText with no"
        + " terminal active did not send its text to Neovim")
  }

  /// The text is typed, not pasted: an insert-mode abbreviation expands on it, which
  /// `nvim_paste` skips (measured on the pinned Neovim).
  func testInsertTextIsTypedNotPasted() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    guard noTerminalActive(fixture) else { return }

    fixture.typeEx("iabbrev teh the")
    fixture.handle.send_key(charKey("i"))
    fixture.container.insertText(
      "teh ", replacementRange: NSRange(location: NSNotFound, length: 0))

    var row = ""
    let typed = fixture.wake {
      row = firstRow(fixture)
      return row.hasPrefix("the ")
    }
    XCTAssertTrue(
      typed,
      "row 0 of the editor pane reads \"\(row)\", not \"the \": \"teh \" means the text was"
        + " pasted, past the abbreviation, and an empty row means it never reached Neovim")
  }

  // MARK: - Helpers

  /// Whether the fixture's active pane is an editor; `false`, with the test failed as a
  /// premise, when a terminal is active.
  private func noTerminalActive(_ fixture: TerminalViewFixture) -> Bool {
    guard let session = fixture.container.activeTerminal else { return true }
    XCTFail("premise: the fixture's pane is terminal session \(session), not an editor")
    return false
  }

  /// The text of row 0 of the active window's grid. A wide glyph's trailing cell is empty.
  private func firstRow(_ fixture: TerminalViewFixture) -> String {
    let handle = fixture.handle
    let frame = handle.read_frame_for_grid(handle.grid_for_win(handle.active_win()))
    let cells = frame.cells()
    let cols = min(Int(frame.cols()), Int(cells.len()))
    return (0..<cols).map { cells[$0].text().toString() }.joined()
  }

  /// A modifier-free key event of the printable character `char`.
  private func charKey(_ char: Character) -> FfiKeyEvent {
    FfiKeyEvent(
      kind: Self.kindChar, ch: char.unicodeScalars.first?.value ?? 0, fnum: 0, ctrl: false,
      shift: false, alt: false, meta: false)
  }
}

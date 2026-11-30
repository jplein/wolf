// Refuses Edit Source on an edit pane through a live container and checks the toast says why.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

@MainActor
final class RefusalToastTests: XCTestCase {

  /// Core's toast lines, each its chunks' text, joined with newlines, as `TerminalToastTests`
  /// reads them.
  private func toastText(_ fixture: TerminalViewFixture) -> String {
    let lines = fixture.handle.toast().lines()
    return (0..<lines.len()).map { index in
      let chunks = lines[index].chunks()
      return (0..<chunks.len()).map { chunks[$0].text().toString() }.joined()
    }.joined(separator: "\n")
  }

  /// MM1. `editSource()` on the container's first pane, an edit pane of the startup buffer,
  /// is refused, and the refusal shows in the toast.
  ///
  /// Premise, read from `wolf_edit_source` in `runtime/nvim/init.lua` and not measured: it
  /// answers `0` for a buffer with no `b:wolf_preview_source`, which the startup buffer has
  /// not.
  func testEditSourceOnAnEditPaneSaysWhyInTheToast() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let before = toastText(fixture)
    XCTAssertFalse(
      before.contains(RefusalSeam.sourceNotEdited),
      "premise: the toast must not show the refusal before Edit Source; it reads"
        + " \(before.debugDescription)")

    fixture.container.editSource()

    let shown = fixture.wake { self.toastText(fixture).contains(RefusalSeam.sourceNotEdited) }
    XCTAssertTrue(
      shown,
      "after editSource() on an edit pane the toast must show \(RefusalSeam.sourceNotEdited);"
        + " it reads \(toastText(fixture).debugDescription). An empty toast means the refusal"
        + " was only logged, or edit_source()'s 0 was not taken as refused; other text means"
        + " Edit Source ran or another error was shown")
  }
}

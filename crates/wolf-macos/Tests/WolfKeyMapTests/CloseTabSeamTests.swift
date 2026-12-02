// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

/// `CloseTabSeam.decision(confirmed:liveness:ask:)`, the decision `windowShouldClose(_:)`
/// makes, and `CloseTabAnswer`'s raw values, which mirror wolf-ffi's `mod close_tab_answer`.
final class CloseTabSeamTests: XCTestCase {

  /// One row per case: the inputs, then the decision the seam must give and how many times it
  /// must ask the tab's Neovim.
  private struct Row {
    let name: String
    let confirmed: Bool
    let liveness: NvimLiveness
    let answer: CloseTabAnswer
    let want: CloseTabSeam.Decision
    let asks: Int
  }

  func testDecisionTable() {
    let rows: [Row] = [
      // S1: Neovim refused, and has echoed E37 or E162 in the tab.
      Row(
        name: "a modified tab", confirmed: false, liveness: .alive, answer: .refused,
        want: .keep, asks: 1),
      // S2: Neovim notified close_tab, whose drain closes the window confirmed.
      Row(
        name: "an unmodified tab", confirmed: false, liveness: .alive, answer: .closing,
        want: .keep, asks: 1),
      // S3: the ask failed or timed out, so a wedged tab stays closable.
      Row(
        name: "a tab whose Neovim gives no answer", confirmed: false, liveness: .alive,
        answer: .noAnswer, want: .closeUnchecked, asks: 1),
      // S4: a crashed or restarting Neovim is never asked.
      Row(
        name: "a dead Neovim", confirmed: false, liveness: .dead, answer: .refused,
        want: .closeUnchecked, asks: 0),
      // S5: a stalled Neovim is not asked, which would stall the UI for another timeout.
      Row(
        name: "a stalled Neovim", confirmed: false, liveness: .notResponding, answer: .refused,
        want: .closeUnchecked, asks: 0),
      // S6: a drained close_tab, or termination the user has confirmed.
      Row(
        name: "a confirmed close", confirmed: true, liveness: .alive, answer: .refused,
        want: .close, asks: 0),
      // S7: Neovim waits on the user, after a half-typed command or at a prompt, so nothing was
      // asked and the raised tab stays.
      Row(
        name: "a tab whose Neovim waits on the user", confirmed: false, liveness: .alive,
        answer: .waiting, want: .keep, asks: 1),
    ]
    for row in rows {
      var asks = 0
      let got = CloseTabSeam.decision(
        confirmed: row.confirmed, liveness: row.liveness,
        ask: {
          asks += 1
          return row.answer
        })
      let inputs: String =
        "\(row.name) (confirmed \(row.confirmed), \(row.liveness), answer \(row.answer))"
      let outcomes: String =
        "a close for .refused closes over unsaved edits, for .waiting closes a tab whose Neovim"
        + " waits on the user, and for .closing closes before Neovim's close_tab drains; .keep"
        + " for .noAnswer or a dead or stalled Neovim leaves a wedged tab unclosable; .close"
        + " where .closeUnchecked is due quits a Neovim that was only busy with `qa!`, which"
        + " deletes its swap files; .closeUnchecked for a confirmed close kills a Neovim whose"
        + " check passed, leaving stale swap files"
      XCTAssertEqual(
        got, row.want, "\(inputs) must decide \(row.want): \(outcomes)")
      XCTAssertEqual(
        asks, row.asks,
        "\(row.name) must ask Neovim \(row.asks) time(s): an ask of a dead or stalled Neovim, or"
          + " of a confirmed close, means a guard is missing; more than one means it asks twice")
    }
  }

  /// C1a: a confirmed close whose closure decided nothing, as when AppKit declined
  /// `performClose(_:)`, must leave the tab's next close asking its Neovim.
  func testADeclinedConfirmedCloseLeavesTheNextCloseAsking() {
    let confirmation = CloseTabSeam.Confirmation()
    confirmation.confirming {}
    var asks = 0
    let got = CloseTabSeam.decision(
      confirmed: confirmation.isConfirmed, liveness: .alive,
      ask: {
        asks += 1
        return .refused
      })
    XCTAssertFalse(
      confirmation.isConfirmed,
      "the confirmation must end with the close it confirmed: still confirmed means a declined"
        + " close leaves every later close of the tab unchecked")
    XCTAssertEqual(
      got, .keep,
      "a modified tab's close after a declined confirmed close must keep the window: .close"
        + " means the stale confirmation closed over unsaved edits; .closeUnchecked means the"
        + " liveness or answer handling changed")
    XCTAssertEqual(
      asks, 1,
      "the close after a declined confirmed close must ask Neovim once: 0 means the stale"
        + " confirmation skipped the check; 2 means it asks twice")
  }

  /// C1b: a decision `windowShouldClose(_:)` takes inside `confirming`, the drained close itself,
  /// must close without asking.
  func testADecisionInsideConfirmingCloses() {
    let confirmation = CloseTabSeam.Confirmation()
    var asks = 0
    var got: CloseTabSeam.Decision?
    confirmation.confirming {
      got = CloseTabSeam.decision(
        confirmed: confirmation.isConfirmed, liveness: .alive,
        ask: {
          asks += 1
          return .refused
        })
    }
    XCTAssertEqual(
      got, .close,
      "the decision inside a confirmed close must be .close: .keep means the drained close_tab"
        + " was asked again and refused, so Neovim's own verdict never closes the tab; nil means"
        + " `confirming` never ran its closure")
    XCTAssertEqual(
      asks, 0,
      "a confirmed close must not ask Neovim: an ask means the confirmation was not set while"
        + " the close ran")
  }

  func testAnswerRawValuesMatchTheBridge() {
    let rows: [(raw: UInt8, answer: CloseTabAnswer?)] = [
      (0, .noAnswer), (1, .refused), (2, .closing), (3, .waiting), (4, nil),
    ]
    for row in rows {
      XCTAssertEqual(
        CloseTabAnswer(rawValue: row.raw), row.answer,
        "raw \(row.raw) must decode to \(String(describing: row.answer)), as wolf-ffi's"
          + " close_tab_answer numbers it: another case means a raw value moved or two traded,"
          + " so a refusal could read as closing or a wait as no answer; a value for 4 means a"
          + " case the bridge never sends")
    }
  }
}

// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

/// `CloseTabSeam.decision(confirmed:liveness:detaches:ask:)`, the decision
/// `windowShouldClose(_:)` makes.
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

  /// M1: a tab that detaches from its session closes with nothing asked, whatever its Neovim's
  /// liveness, since its close loses nothing and its teardown detaches.
  func testADetachingTabClosesUnasked() {
    for liveness in [NvimLiveness.alive, .notResponding, .dead] {
      var asks = 0
      let got = CloseTabSeam.decision(
        confirmed: false, liveness: liveness, detaches: true,
        ask: {
          asks += 1
          return .refused
        })
      XCTAssertEqual(
        got, .close,
        "a detaching tab whose Neovim is \(liveness) and would refuse must close: .keep means the"
          + " refusal kept a tab whose close loses nothing; .closeUnchecked that it was taken"
          + " for a tab whose Neovim ends with it")
      XCTAssertEqual(
        asks, 0,
        "a detaching tab whose Neovim is \(liveness) must not be asked; \(asks) asks mean its"
          + " Neovim's check ran on a close that detaches")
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

  /// DC1: an answer no case of `CloseTabAnswer` holds, as a Rust side ahead of its mirror
  /// sends, must keep the tab rather than close it unchecked.
  func testAnUnknownAnswerKeepsTheTab() {
    let raw = firstUnknownDiscriminant("close_tab_answer")
    var asks = 0
    let got = CloseTabSeam.decision(
      confirmed: false, liveness: .alive,
      ask: {
        asks += 1
        return CloseTabAnswer(ffi: raw)
      })
    XCTAssertEqual(
      got, .keep,
      "close_tab_answer \(raw), which no case holds, must keep the tab: .closeUnchecked means"
        + " it decoded as .noAnswer, so the tab closes over unsaved edits unchecked; .close"
        + " means the close was taken as confirmed")
    XCTAssertEqual(
      asks, 1,
      "the close must ask Neovim once: 0 means a guard closed before asking; 2 that it asks"
        + " twice")
  }

  /// DC3: a liveness no case of `NvimLiveness` holds must still ask the tab's Neovim before a
  /// close, rather than close it unchecked as a dead or stalled one.
  func testAnUnknownLivenessAsksBeforeClosing() {
    let raw = firstUnknownDiscriminant("liveness")
    var asks = 0
    let got = CloseTabSeam.decision(
      confirmed: false, liveness: NvimLiveness(ffi: raw),
      ask: {
        asks += 1
        return .refused
      })
    XCTAssertEqual(
      got, .keep,
      "a tab whose liveness is \(raw), which no case holds, and whose Neovim refuses must stay:"
        + " .closeUnchecked means the liveness decoded as .dead or .notResponding, so the tab"
        + " closes over unsaved edits without asking")
    XCTAssertEqual(
      asks, 1,
      "a tab whose liveness is \(raw) must ask Neovim once: 0 means the unknown liveness"
        + " skipped the check")
  }
}

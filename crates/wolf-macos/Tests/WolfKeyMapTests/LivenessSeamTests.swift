// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class LivenessSeamTests: XCTestCase {

  /// Every liveness the FFI reports, listed by hand: `NvimLiveness` need not be
  /// `CaseIterable`, and a new case should be added here deliberately.
  private let allLiveness: [NvimLiveness] = [.alive, .notResponding, .dead]

  /// Both answers core's `may_auto_restart` can give.
  private let answers = [true, false]

  /// The whole decision table: each liveness with core allowing an automatic restart and
  /// with core refusing one.
  func testDecisionTable() {
    let rows: [(liveness: NvimLiveness, mayAutoRestart: Bool, expected: LivenessSeam.Decision)] =
      [
        (
          .alive, true,
          LivenessSeam.Decision(
            overlay: .hidden, autoRestart: false, render: true, drain: true, persist: true)
        ),
        (
          .alive, false,
          LivenessSeam.Decision(
            overlay: .hidden, autoRestart: false, render: true, drain: true, persist: true)
        ),
        (
          .notResponding, true,
          LivenessSeam.Decision(
            overlay: .stalled, autoRestart: false, render: false, drain: true, persist: false)
        ),
        (
          .notResponding, false,
          LivenessSeam.Decision(
            overlay: .stalled, autoRestart: false, render: false, drain: true, persist: false)
        ),
        (
          .dead, true,
          LivenessSeam.Decision(
            overlay: .crashed(retrying: true), autoRestart: true, render: false, drain: true,
            persist: false)
        ),
        (
          .dead, false,
          LivenessSeam.Decision(
            overlay: .crashed(retrying: false), autoRestart: false, render: false, drain: true,
            persist: false)
        ),
      ]
    XCTAssertEqual(
      rows.count, allLiveness.count * answers.count,
      "the table must cover every liveness at both of core's answers; a missing row leaves a"
        + " cell unpinned")
    for row in rows {
      XCTAssertEqual(
        LivenessSeam.decision(liveness: row.liveness, mayAutoRestart: row.mayAutoRestart),
        row.expected,
        "decision(\(row.liveness), mayAutoRestart: \(row.mayAutoRestart)) differs from the"
          + " table: a wrong overlay misreports the core, a wrong autoRestart loops or never"
          + " recovers, a wrong render paints a dead core, a false drain strands a queued close"
          + " or quit, a wrong persist loses files opened since the last commit or saves a dead"
          + " core")
    }
  }

  /// M1: when core refuses an automatic restart, a dead core's wake leaves the tab stopped:
  /// the overlay says the automatic restart failed and no restart is scheduled.
  func testARefusedAutomaticRestartLeavesTheStoppedState() {
    XCTAssertTrue(
      LivenessSeam.decision(liveness: .dead, mayAutoRestart: true).autoRestart,
      "M1: a dead core that core allows to restart must auto-restart; false means crash"
        + " recovery never starts, and the refusal below would hold vacuously")
    XCTAssertEqual(
      LivenessSeam.decision(liveness: .dead, mayAutoRestart: false),
      LivenessSeam.Decision(
        overlay: .crashed(retrying: false), autoRestart: false, render: false, drain: true,
        persist: false),
      "M1: a dead core whose restart core refused must be left stopped: autoRestart true"
        + " restarts the Neovim core refused, so one that dies on what it reopens loops"
        + " forever; retrying: true promises a restart that never comes; render true paints a"
        + " dead frame")
  }

  /// `drain` is always true; see notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#commands-drain-in-every-liveness-state
  func testDrainRunsInEveryLivenessState() {
    for liveness in allLiveness {
      for mayAutoRestart in answers {
        XCTAssertTrue(
          LivenessSeam.decision(liveness: liveness, mayAutoRestart: mayAutoRestart).drain,
          "drain must be true for \(liveness) at mayAutoRestart \(mayAutoRestart): false"
            + " strands a close or quit queued just before the crash, and the window stays"
            + " behind the overlay")
      }
    }
  }

  /// Only a dead core that core allows to restart restarts by itself; a stalled core is
  /// never force-killed, since a restart loses what is not in a swap file.
  func testOnlyADeadCoreThatCoreAllowsAutoRestarts() {
    for liveness in allLiveness {
      for mayAutoRestart in answers {
        let expected = liveness == .dead && mayAutoRestart
        let reason: String
        if liveness == .notResponding {
          reason = "a stalled core must never auto-restart: the restart force-kills Neovim"
        } else if liveness == .alive {
          reason = "an alive core has nothing to recover"
        } else if expected {
          reason = "a dead core that core allows to restart must auto-restart"
        } else {
          reason = "a dead core whose restart core refused must wait for the button"
        }
        XCTAssertEqual(
          LivenessSeam.decision(liveness: liveness, mayAutoRestart: mayAutoRestart).autoRestart,
          expected,
          "autoRestart for \(liveness) at mayAutoRestart \(mayAutoRestart): \(reason)")
      }
    }
  }

  /// The render wake runs only for an alive core: the overlay hides a frozen
  /// frame, and core's answer must never stop a live editor painting.
  func testRenderOnlyWhenAlive() {
    for liveness in allLiveness {
      for mayAutoRestart in answers {
        XCTAssertEqual(
          LivenessSeam.decision(liveness: liveness, mayAutoRestart: mayAutoRestart).render,
          liveness == .alive,
          liveness == .alive
            ? "an alive core must render at mayAutoRestart \(mayAutoRestart): core's answer"
              + " must not freeze it"
            : "\(liveness) must not render: the frame sits behind the overlay")
      }
    }
  }

  /// Only an alive wake commits the session, so a file opened or a pane split is saved before
  /// a forced quit; a stalled or dead core's maps are stale and must not overwrite it.
  func testOnlyAnAliveWakePersists() {
    for mayAutoRestart in answers {
      XCTAssertTrue(
        LivenessSeam.decision(liveness: .alive, mayAutoRestart: mayAutoRestart).persist,
        "an alive wake at mayAutoRestart \(mayAutoRestart) must persist: false leaves every"
          + " file opened since the last unrelated commit to applicationWillTerminate, which a"
          + " kill skips")
      XCTAssertFalse(
        LivenessSeam.decision(liveness: .notResponding, mayAutoRestart: mayAutoRestart).persist,
        "a stalled wake at mayAutoRestart \(mayAutoRestart) must not persist: its maps are"
          + " frozen")
      XCTAssertFalse(
        LivenessSeam.decision(liveness: .dead, mayAutoRestart: mayAutoRestart).persist,
        "a dead wake at mayAutoRestart \(mayAutoRestart) must not persist: a dead core reports"
          + " no windows, and the commit would write every tab without its files")
    }
  }
}

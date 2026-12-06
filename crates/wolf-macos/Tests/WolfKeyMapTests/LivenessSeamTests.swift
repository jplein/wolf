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

  /// The raw values are the discriminants of wolf-ffi's `mod liveness`
  /// (`crates/wolf-ffi/src/lib.rs`), which `WolfHandle.liveness()` returns.
  func testNvimLivenessRawValues() {
    XCTAssertEqual(
      NvimLiveness(rawValue: 0), .alive, "FFI ALIVE is 0; a mismatch reads a live core as broken")
    XCTAssertEqual(
      NvimLiveness(rawValue: 1), .notResponding,
      "FFI NOT_RESPONDING is 1; a mismatch shows the wrong overlay for a stall")
    XCTAssertEqual(
      NvimLiveness(rawValue: 2), .dead,
      "FFI DEAD is 2; a mismatch leaves a crash unrecovered or restarts a live core")
    XCTAssertNil(
      NvimLiveness(rawValue: 3),
      "3 is no FFI liveness; decoding it to a case would hide an FFI change")
  }

  // MARK: - restoreSteps(for:launchCwd:)

  private typealias View = LivenessSeam.CapturedView
  private typealias Step = LivenessSeam.RestoreStep

  /// The launch directory of the restore cases that do not test the re-root: home.
  private let home = "/Users/alice"

  /// The open steps of a restore, in order, with every other step dropped.
  private func opens(_ steps: [Step]) -> [String] {
    steps.compactMap { step in
      if case .open(let path) = step { return path }
      return nil
    }
  }

  /// Whether `steps` holds any `.chdir`.
  private func hasChdir(_ steps: [Step]) -> Bool {
    steps.contains { step in
      if case .chdir = step { return true }
      return false
    }
  }

  /// L1: a restarted Neovim respawns in the tab's launch directory, so a tab launched at home
  /// and later moved to `/p` is re-rooted there before its files open.
  func testRestoreReRootsAtTheCapturedCwd() {
    let steps = LivenessSeam.restoreSteps(
      for: View(cwd: "/p", files: ["/p/a.md", "/p/b.md"], activePath: "/p/a.md"),
      launchCwd: home)
    XCTAssertEqual(
      steps, [.chdir("/p"), .open("/p/b.md"), .open("/p/a.md")],
      "L1: the tab must chdir to its captured /p, then open its files with the active one last;"
        + " a missing .chdir leaves a folder opened from the empty state showing home after a"
        + " restart, and a .chdir after the opens resolves nothing it should")
  }

  /// L2: a tab whose cwd is still its launch directory needs no re-root.
  func testRestoreSkipsTheReRootAtTheLaunchDirectory() {
    let steps = LivenessSeam.restoreSteps(
      for: View(cwd: "/p", files: ["/p/a.md"], activePath: "/p/a.md"), launchCwd: "/p")
    XCTAssertEqual(
      steps, [.open("/p/a.md")],
      "L2: a tab whose cwd is its launch directory must only reopen its files; a .chdir(\"/p\")"
        + " here repeats the directory the respawned Neovim already starts in")
    XCTAssertFalse(hasChdir(steps), "L2: no .chdir at the launch directory; got \(steps)")
  }

  /// The active file opens last, so it is the one left focused; the rest keep their
  /// captured order.
  func testActiveFileOpensLast() {
    let middle = LivenessSeam.restoreSteps(
      for: View(cwd: "/p", files: ["/p/a.md", "/p/b.md", "/p/c.md"], activePath: "/p/b.md"),
      launchCwd: home)
    XCTAssertEqual(
      opens(middle), ["/p/a.md", "/p/c.md", "/p/b.md"],
      "the active /p/b.md must open last and the others in captured order; b first leaves "
        + "c focused, and b twice means the active file was not filtered out of the list")

    let noActive = LivenessSeam.restoreSteps(
      for: View(cwd: "/p", files: ["/p/a.md", "/p/b.md", "/p/c.md"], activePath: ""),
      launchCwd: home)
    XCTAssertEqual(
      opens(noActive), ["/p/a.md", "/p/b.md", "/p/c.md"],
      "an empty active path means none: the files must open verbatim, with no empty open")

    let missingActive = LivenessSeam.restoreSteps(
      for: View(cwd: "/p", files: ["/p/a.md", "/p/c.md"], activePath: "/p/z.md"),
      launchCwd: home)
    XCTAssertEqual(
      opens(missingActive), ["/p/a.md", "/p/c.md", "/p/z.md"],
      "an active file missing from the captured files must still open, last; without it "
        + "the tab comes back focused on another file")

    let duplicated = LivenessSeam.restoreSteps(
      for: View(
        cwd: "/p", files: ["/p/b.md", "/p/a.md", "/p/b.md", "/p/c.md"], activePath: "/p/b.md"),
      launchCwd: home)
    XCTAssertEqual(
      opens(duplicated), ["/p/a.md", "/p/c.md", "/p/b.md"],
      "every copy of the active file must be filtered out before it is appended once; an "
        + "earlier copy left in opens it out of order")
  }

  /// A tab captured with no cwd is not re-rooted.
  func testEmptyCwdSkipsTheReRoot() {
    let steps = LivenessSeam.restoreSteps(
      for: View(cwd: "", files: ["/p/a.md"], activePath: "/p/a.md"), launchCwd: home)
    XCTAssertEqual(
      steps, [.open("/p/a.md")],
      "an empty cwd means none: the tab must only open its file, since .chdir(\"\") is a"
        + " request to change to no directory")
    XCTAssertFalse(hasChdir(steps), "no .chdir for an empty cwd; got \(steps)")
  }

  // MARK: - Terminal restore after a restart

  /// One `terminalRestore` case.
  private struct RestoreRow {
    let name: String
    let splits: [UInt64]
    let drawerOpen: Bool
    let live: Set<UInt64>
    let expected: [LivenessSeam.TerminalRestoreStep]
  }

  /// The steps that put live sessions back: the captured splits that are still live, once
  /// each, in ascending id order, then the drawer when the view had it open.
  func testTerminalRestorePutsLiveSplitsInOrderThenTheDrawer() {
    let rows: [RestoreRow] = [
      RestoreRow(
        name: "no sessions and no drawer restore nothing", splits: [], drawerOpen: false,
        live: [], expected: []),
      RestoreRow(
        name: "splits come back in ascending id order; another order means they are not sorted",
        splits: [3, 1, 2], drawerOpen: false, live: [1, 2, 3],
        expected: [.split(1), .split(2), .split(3)]),
      RestoreRow(
        name: "a session captured twice is restored once", splits: [2, 2, 1], drawerOpen: false,
        live: [1, 2], expected: [.split(1), .split(2)]),
      RestoreRow(
        name: "a session that died across the restart is skipped; .split(4) means no live filter",
        splits: [1, 4, 2], drawerOpen: false, live: [1, 2], expected: [.split(1), .split(2)]),
      RestoreRow(
        name: "an open drawer comes back LAST, after every split, so a split never lands in it",
        splits: [2, 1], drawerOpen: true, live: [1, 2, 5],
        expected: [.split(1), .split(2), .drawer]),
      RestoreRow(
        name: "an open drawer is reopened even with no live session, since the toggle starts one",
        splits: [], drawerOpen: true, live: [], expected: [.drawer]),
    ]
    for row in rows {
      XCTAssertEqual(
        LivenessSeam.terminalRestore(
          splits: row.splits, drawerOpen: row.drawerOpen, live: row.live),
        row.expected,
        "terminalRestore(splits: \(row.splits), drawerOpen: \(row.drawerOpen), live: "
          + "\(row.live.sorted())): \(row.name)")
    }
  }
}

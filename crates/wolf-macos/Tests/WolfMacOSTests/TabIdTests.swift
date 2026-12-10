// Each tab's ID and WOLF_SESSION_ID: given by TabCore.start, kept across a restart.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// Stands in for a tab's window controller, which cannot be built offscreen, and counts the
/// restart notices its `TabCore` flashes.
private final class RestartCountingView: TabCoreView {
  private(set) var flashes = 0

  func onRenderWake() {}
  func drainAndDispatchCommands() {}
  func onPickerWake() {}
  func onTreeWake() {}
  func onSearchWake() {}
  func showNvimOverlay(_ mode: NvimStatusMode) {}
  func hideNvimOverlay() {}
  func flashRestartNotice() { flashes += 1 }
  func resetAfterRestart() {}
  func sessionEnded() {}
  func showVeil(_ shown: Bool) {}
}

/// The tab IDs and `WOLF_SESSION_ID` of `specs/cli-and-file-open.md` §3 over real cores from
/// `TabCore.start`, as `TabCoreTests` starts them: a tab started with no saved ID has a fresh
/// version-4 UUID as its `wolfTabId`, a restored tab keeps its saved one, a terminal the tab
/// starts prints its `terminalSessionId` from `WOLF_SESSION_ID`, one per tab, and a crash
/// restart of the tab's Neovim keeps both.
///
/// A terminal is a `/bin/sh -c` that prints `WOLFSID<…>` around the variable and then sleeps,
/// so its frame holds the value until the core shuts down, and an unset variable prints
/// `WOLFSID<>`. No wake callback is installed, so the restart test drives `onWake()` itself.
@MainActor
final class TabIdTests: XCTestCase {
  /// How long a core gets to attach, print or restart.
  private static let timeout: TimeInterval = 30

  /// The terminal's command: the session ID between markers, then a sleep that outlives the
  /// test.
  private static let printSessionId =
    "printf 'WOLFSID<%s>\\n' \"$WOLF_SESSION_ID\"; exec sleep 600"

  /// `FfiKeyEvent.kind` of a printable character.
  private static let kindChar: UInt8 = 0
  /// `FfiKeyEvent.kind` of the Return key.
  private static let kindEnter: UInt8 = 1

  // MARK: - T1 and SX25a: two tabs, two IDs, each tab's terminals carrying its own session

  func testEachTabHasItsOwnIdAndItsTerminalsCarryItsSession() {
    guard let dir = LiveCore.scratchDirectory() else { return }
    var cores: [TabCore] = []
    defer { shutDown(cores) }
    guard let a = start(at: dir, into: &cores), let b = start(at: dir, into: &cores) else {
      return
    }

    for (name, core) in [("a", a), ("b", b)] {
      XCTAssertTrue(
        isVersion4(core.wolfTabId),
        "tab \(name)'s wolfTabId must be a lowercase version-4 UUID; it is"
          + " \"\(core.wolfTabId)\". Empty means TabCore.start never asked core for one")
    }
    XCTAssertNotEqual(
      a.wolfTabId, b.wolfTabId,
      "two tabs must have distinct IDs; one ID means assign_tab_id reuses a process-wide ID,"
        + " so a file sent from one tab's terminal could land in the other")

    for (name, core) in [("a", a), ("b", b)] {
      XCTAssertTrue(
        isVersion4(core.terminalSessionId),
        "tab \(name)'s terminalSessionId must be a lowercase version-4 UUID; it is"
          + " \"\(core.terminalSessionId)\". Empty means its core reports no session ID")
    }
    XCTAssertNotEqual(
      a.terminalSessionId, b.terminalSessionId,
      "two tabs in process must carry distinct session IDs; one ID means the cores share it")

    for (name, core, other) in [("a", a, b), ("b", b, a)] {
      guard let printed = printedSessionId(core) else { continue }
      XCTAssertEqual(
        printed, core.terminalSessionId,
        "a terminal in tab \(name) must see its tab's terminalSessionId in WOLF_SESSION_ID."
          + (printed == other.terminalSessionId
            ? " It sees the other tab's."
            : printed.isEmpty ? " It sees none." : ""))
    }
  }

  // MARK: - T2: a crash restart keeps the IDs

  func testACrashRestartKeepsTheTabsIdAndSession() {
    guard let dir = LiveCore.scratchDirectory() else { return }
    var cores: [TabCore] = []
    defer { shutDown(cores) }
    guard let core = start(at: dir, into: &cores) else { return }
    let view = RestartCountingView()
    core.view = view
    let before = core.wolfTabId
    let session = core.terminalSessionId
    guard let first = printedSessionId(core) else { return }
    XCTAssertTrue(
      isVersion4(first) && first == session,
      "premise: a terminal before the crash must see the tab's session \(session), a version-4"
        + " UUID; it sees \"\(first)\"")

    typeEx("lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)", into: core)
    let restarted = LiveCore.spin(timeout: Self.timeout) {
      core.onWake()
      return view.flashes > 0 && core.handle.liveness() == NvimLiveness.alive.rawValue
    }
    XCTAssertTrue(
      restarted,
      "premise: the SIGKILLed Neovim must restart automatically: liveness"
        + " \(core.handle.liveness()), flashes \(view.flashes)")
    guard restarted else { return }
    let attached = LiveCore.spin(timeout: Self.timeout) { core.handle.read_frame().cols() > 0 }
    XCTAssertTrue(attached, "premise: the restarted Neovim must attach")
    guard attached else { return }

    XCTAssertEqual(
      core.wolfTabId, before,
      "a crash restart is the same tab, so wolfTabId must stay \(before)")

    // The restore reopens files as queued input, which a blocking open_terminal would overtake;
    // an open queued behind it shows only once the restore has landed.
    let barrier = (dir as NSString).appendingPathComponent("barrier.md")
    do {
      try "# Barrier\n".write(toFile: barrier, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(barrier): \(error)")
      return
    }
    core.handle.open(barrier)
    var shown = ""
    let drained = LiveCore.spin(timeout: Self.timeout) {
      shown = core.handle.win_buffer(core.handle.active_win()).abs_path().toString()
      return shown == barrier
    }
    XCTAssertTrue(
      drained,
      "premise: an open queued after the restart must show \(barrier); the active window shows"
        + " \"\(shown)\", so the restart's queued restore never drained")
    guard drained else { return }
    guard let after = printedSessionId(core) else { return }
    XCTAssertEqual(
      after, first,
      "a terminal started after the restart must see the session \(first) one started before it"
        + " saw; it sees \"\(after)\"")
  }

  // MARK: - T3: a restored tab keeps its saved ID

  func testARestoredTabKeepsItsSavedIdAndItsTerminalsCarryItsSession() {
    guard let dir = LiveCore.scratchDirectory() else { return }
    var cores: [TabCore] = []
    defer { shutDown(cores) }
    let saved = "6d5c4b3a-2918-4f7e-a6d5-c4b3a2918f7e"
    guard let core = start(at: dir, tabId: saved, into: &cores) else { return }

    XCTAssertEqual(
      core.wolfTabId, saved,
      "a tab started with its saved ID \(saved) must keep it as its wolfTabId; another UUID means"
        + " TabCore.start ignored the saved ID, so a restored tab's terminals name a new tab")
    guard let printed = printedSessionId(core) else { return }
    XCTAssertTrue(
      isVersion4(printed) && printed == core.terminalSessionId,
      "a terminal in the restored tab must see its terminalSessionId"
        + " \(core.terminalSessionId), a version-4 UUID, in WOLF_SESSION_ID; it sees"
        + " \"\(printed)\"")
  }

  // MARK: - Helpers

  /// Whether `id` is a lowercase version-4 UUID in the 8-4-4-4-12 form: hex digits, hyphens
  /// at 8, 13, 18 and 23, the version digit `4`, and a variant digit of `8` to `b`.
  private func isVersion4(_ id: String) -> Bool {
    let chars = Array(id)
    guard chars.count == 36 else { return false }
    for (i, char) in chars.enumerated() {
      if [8, 13, 18, 23].contains(i) {
        guard char == "-" else { return false }
      } else if !("0123456789abcdef".contains(char)) {
        return false
      }
    }
    return chars[14] == "4" && "89ab".contains(chars[19])
  }

  /// Starts a core at `dir` through `TabCore.start`, with the saved ID `tabId` when one is
  /// given, appends it to `cores` and waits for it to attach; `nil`, with the test failed, when
  /// it does not start or attach.
  private func start(
    at dir: String, tabId: String? = nil, into cores: inout [TabCore],
    file: StaticString = #filePath, line: UInt = #line
  ) -> TabCore? {
    let started: TabCore?
    if let tabId {
      started = TabCore.start(launchCwd: dir, tabId: tabId, coordinator: nil)
    } else {
      started = TabCore.start(launchCwd: dir, coordinator: nil)
    }
    guard let core = started else {
      XCTFail("TabCore.start returned nil at \(dir)", file: file, line: line)
      return nil
    }
    cores.append(core)
    let attached = LiveCore.spin(timeout: Self.timeout) { core.handle.read_frame().cols() > 0 }
    XCTAssertTrue(attached, "premise: the core at \(dir) must attach", file: file, line: line)
    return attached ? core : nil
  }

  /// Shuts down every core in `cores` that is still registered.
  private func shutDown(_ cores: [TabCore]) {
    for core in cores where WindowRegistry.shared.tabCore(for: core.wakeToken) === core {
      core.shutdown()
    }
  }

  /// Starts a terminal in `core`'s current window that prints its `WOLF_SESSION_ID`, and
  /// returns what it printed; `nil`, with the test failed, when no terminal starts or prints.
  private func printedSessionId(
    _ core: TabCore, file: StaticString = #filePath, line: UInt = #line
  ) -> String? {
    let session = core.handle.open_terminal(0, 0, Self.printSessionId)
    guard session != 0 else {
      XCTFail("premise: open_terminal must start a session", file: file, line: line)
      return nil
    }
    var text = ""
    var printed: String?
    let landed = LiveCore.spin(timeout: Self.timeout) {
      text = frameText(core, session)
      printed = between("WOLFSID<", ">", in: text)
      return printed != nil
    }
    guard landed, let printed else {
      XCTFail(
        "premise: terminal \(session) must print WOLFSID<…>; its frame reads \(text)",
        file: file, line: line)
      return nil
    }
    return printed
  }

  /// Every row of `session`'s frame, concatenated, so a wrapped line reads whole.
  private func frameText(_ core: TabCore, _ session: UInt64) -> String {
    let frame = core.handle.terminal_frame(session)
    return (0..<frame.rows()).map { row in
      frame.row_cells(row).map { cell -> String in
        let text = cell.text().toString()
        return text.isEmpty ? " " : text
      }.joined()
    }.joined()
  }

  /// The text between the first `open` and the next `close` after it in `text`.
  private func between(_ open: String, _ close: String, in text: String) -> String? {
    guard let start = text.range(of: open),
      let end = text.range(of: close, range: start.upperBound..<text.endIndex)
    else { return nil }
    return String(text[start.upperBound..<end.lowerBound])
  }

  /// Types `:command` and Return into `core`'s Neovim.
  private func typeEx(_ command: String, into core: TabCore) {
    for scalar in (":" + command).unicodeScalars {
      core.handle.send_key(
        FfiKeyEvent(
          kind: Self.kindChar, ch: scalar.value, fnum: 0, ctrl: false, shift: false, alt: false,
          meta: false))
    }
    core.handle.send_key(
      FfiKeyEvent(
        kind: Self.kindEnter, ch: 0, fnum: 0, ctrl: false, shift: false, alt: false, meta: false))
  }
}

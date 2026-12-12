// One tab's captive Neovim: its core, its wakes, its crash restart and its session.

import AppKit
import Foundation
import WolfFFI
import WolfKeyMap

/// What a `TabCore` asks of the tab it serves. `WolfWindowController` conforms; a live test
/// stands a recording view in for it, since a window controller cannot be built offscreen.
protocol TabCoreView: AnyObject {
  /// Paints the tab from the core's latest frame.
  func onRenderWake()
  /// Drains and dispatches the core's queued user commands.
  func drainAndDispatchCommands()
  /// Refreshes the tab's file picker on a file-search wake.
  func onPickerWake()
  /// Refreshes the tab's file-tree sidebar on a tree wake.
  func onTreeWake()
  /// Refreshes the tab's sidebar search panel on a content-search wake.
  func onSearchWake()
  /// Shows the crash/stall overlay for `mode`.
  func showNvimOverlay(_ mode: NvimStatusMode)
  /// Hides the crash/stall overlay.
  func hideNvimOverlay()
  /// Flashes the transient "Neovim was restarted" banner.
  func flashRestartNotice()
  /// Resets the tab's view of its panes after a successful restart; core's pane model rebinds
  /// them, its terminals and drawer included.
  func resetAfterRestart()
  /// Closes the tab unasked: its session ended, here or in another client.
  func sessionEnded()
}

/// One tab's captive Neovim. Every tab has one of its own, which no other tab shares, so a
/// crash, a stall or a `:cd` reaches that tab alone (`specs/application-state.md#8-one-neovim-per-tab`).
///
/// A folder tab in attach mode (`attachesSessions`) is a client of its session's server, and
/// its teardown detaches, leaving the session running; every other tab's core runs in a session
/// server inside the app, which ends with the tab. Main-thread-only (like
/// `WolfWindowController` / `WindowRegistry`).
final class TabCore {
  /// Initial grid width in columns (the core's launch UI size).
  private static let initialCols: UInt16 = 80
  /// Initial grid height in rows.
  private static let initialRows: UInt16 = 24

  /// How long an automatic restart waits after the `Dead` wake that scheduled it.
  ///
  /// `handle.restart()` blocks the main thread for the whole respawn, so the crash
  /// overlay must be drawn before it runs. A timer that is not yet due makes the
  /// run loop go through its before-waiting pass, where AppKit displays and Core
  /// Animation commits; an immediate main-queue block does not guarantee that.
  /// wolf-gnome measured the same thing: an idle callback never presented the
  /// overlay, and a 50 ms timer did (`RESTART_DEFER` in
  /// `crates/wolf-gnome/src/shell.rs`). The latency is cosmetic and paid once per
  /// automatic restart.
  private static let autoRestartDelay: TimeInterval = 0.05

  /// Reentrancy guard for `respawnNeovim` (a nested/concurrent restart is a no-op).
  private var restarting = false

  /// Whether an automatic restart is scheduled but not yet run, so a burst of
  /// `Dead` wakes schedules exactly one attempt.
  private var restartScheduled = false

  /// The core handle of this tab's captive Neovim.
  let handle: WolfCoreHandle

  /// The core's wake-routing token (minted per handle). The front-end
  /// registers ONE process-global wake callback per channel, serving every tab's
  /// core, and looks this token up in `WindowRegistry` to reach this tab.
  let wakeToken: UInt64

  /// The directory the core was started in, where a restart respawns it.
  let launchCwd: String

  /// The tab's ID (`specs/cli-and-file-open.md` §3), by which the window state and the window
  /// and tab commands name it: a restored tab's saved ID, else a fresh one. Assigned once at
  /// `start`, and kept by a crash restart, since the tab is the same tab.
  let wolfTabId: String

  /// The session ID every terminal the core starts carries in `WOLF_SESSION_ID`
  /// (`specs/cli-and-file-open.md#wolf_session_id`), by which a request from one of them is
  /// routed to this tab: an attached core's session, else the session its tab is saved under.
  /// Read once, after the tab ID is assigned and before any view can start a terminal.
  let terminalSessionId: String

  /// Whether the core is a session server's client whose teardown detaches, leaving the session
  /// running: the tab closes unasked (`CloseTabSeam`).
  let detaches: Bool

  /// The session the tab attached to, `""` for a core in a server of the app's.
  let sessionId: String

  /// The machine of the tab's session, by the name given to `ssh`, `""` for this machine. The
  /// directories of a tab of another machine are that machine's.
  let machine: String

  /// The last `setBackground` value, which a tab replacing this one on its session takes.
  private(set) var dark = true

  /// Set once a lost connection showed the reconnecting overlay, so a burst of wakes schedules
  /// one reconnect.
  private var reconnecting = false

  /// Set while the overlay offers to start the session again, whose button cold-starts it.
  private var startsAgain = false

  /// The tab this core serves. Weak: the tab's controller holds the core strongly.
  weak var view: TabCoreView?

  /// The coordinator, asked to schedule state commits. Weak so the coordinator owns
  /// the lifetime of the controllers that own the cores.
  weak var coordinator: AppDelegate?

  private init(
    handle: WolfCoreHandle, wakeToken: UInt64, launchCwd: String, wolfTabId: String,
    coordinator: AppDelegate?
  ) {
    self.handle = handle
    self.wakeToken = wakeToken
    self.launchCwd = launchCwd
    self.wolfTabId = wolfTabId
    self.coordinator = coordinator
    self.detaches = handle.detaches()
    self.sessionId = handle.session_id().toString()
    self.machine = handle.machine().toString()
    self.terminalSessionId = handle.terminal_session_id().toString()
  }

  /// Whether folder tabs attach to session servers rather than run their core in a session
  /// server inside the app: the bundle holds an executable `bin/wolf`. Read once; an xctest
  /// bundle has none, so its tabs are served inside it.
  static let attachesSessions: Bool = wolfBinPath() != nil

  /// The bundled `wolf` binary at `Contents/Resources/bin/wolf`, which session servers run, or
  /// `nil` when absent or not executable.
  static func wolfBinPath() -> String? {
    guard let resourcePath = Bundle.main.resourcePath else { return nil }
    let candidate = resourcePath + "/bin/wolf"
    guard FileManager.default.isExecutableFile(atPath: candidate) else { return nil }
    return candidate
  }

  /// Attaches a tab to the running session `session` on `machine`, `""` for this machine, as tab
  /// `tabId`, `""` for a fresh ID. Its launch directory is the session's. An `AttachFailure`
  /// when the machine or the session does not answer, or its server speaks another version.
  static func attach(
    session: String, tabId: String, machine: String = "", coordinator: AppDelegate?
  ) -> Result<TabCore, AttachFailure> {
    setLaunchDefaults()
    let attached =
      machine.isEmpty
      ? wolf_ffi_attach(session, tabId) : wolf_ffi_attach_remote(machine, session, tabId)
    guard let handle = attached.take_handle() else {
      return .failure(
        AttachFailure(error: attached.error().toString(), otherVersion: attached.other_version()))
    }
    return .success(
      register(
        handle, launchCwd: handle.session_dir().toString(), tabId: tabId, coordinator: coordinator))
  }

  /// A tab core over `handle`, given its tab ID and registered under its wake token.
  private static func register(
    _ handle: WolfCoreHandle, launchCwd: String, tabId: String, coordinator: AppDelegate?
  ) -> TabCore {
    let token = handle.wake_token()
    let tabCore = TabCore(
      handle: handle, wakeToken: token, launchCwd: launchCwd,
      wolfTabId: handle.assign_tab_id(tabId).toString(), coordinator: coordinator)
    WindowRegistry.shared.register(tabCore, token: token)
    return tabCore
  }

  /// Starts a FRESH captive Neovim at `launchCwd` in a session server inside the app, which
  /// ends with the tab, and registers it in `WindowRegistry` under its wake token: an empty
  /// tab's core, and a folder tab's in an app that does not attach sessions. The ONLY caller of
  /// `wolf_ffi_start_served`. `tabId` is a restored tab's saved ID, which the core keeps when it
  /// parses; `""` gives a fresh one. Returns `nil` when the core fails to start (the caller then
  /// decides whether to present a fatal alert).
  static func start(launchCwd: String, tabId: String = "", coordinator: AppDelegate?) -> TabCore? {
    setLaunchDefaults()
    guard
      let handle = wolf_ffi_start_served(
        Self.initLuaPath(), launchCwd, Self.initialCols, Self.initialRows)
    else {
      return nil
    }
    return register(handle, launchCwd: launchCwd, tabId: tabId, coordinator: coordinator)
  }

  /// Points wolf-core at the bundled Neovim, ripgrep and terminfo entry, each unless a developer
  /// has already exported its variable, so the dev override wins. A server inside the app and a
  /// client's content search read them; a session server started from the app finds its own
  /// beside its binary, since the launch record is undone for it.
  private static func setLaunchDefaults() {
    if let bin = Self.nvimBinPath() {
      Self.setLaunchDefault("WOLF_NVIM_BIN", bin)
    }
    if let rg = Self.rgBinPath() {
      Self.setLaunchDefault("WOLF_RG_BIN", rg)
    }
    if let terminfo = Self.terminfoDirPath() {
      Self.setLaunchDefault("WOLF_TERMINFO_DIR", terminfo)
    }
  }

  /// Pushes the resolved appearance to this tab's nvim (`:set background=`).
  /// `dark: true` selects dark, `false` light. Called by `AppDelegate` when the
  /// core starts and live in `auto` mode when the OS toggles.
  func setBackground(dark: Bool) {
    self.dark = dark
    handle.set_background(dark)
  }

  /// Reports this tab's focus to its Neovim (`nvim_ui_set_focus`). `gained: true`
  /// fires `FocusGained`, which the init.lua `WolfAutoRead` augroup rides to
  /// `:checktime`, so a file another tab saved reloads here. Called by
  /// `AppDelegate.refreshTabFocus()` with each `TabFocusSeam` edge.
  func setUiFocus(gained: Bool) {
    handle.set_ui_focus(gained)
  }

  /// Makes this tab's client its session's driver once the server takes it. Called by
  /// `AppDelegate.refreshTabFocus()` for the tab `TabFocusSeam.claimant` names.
  func claimDriver() {
    handle.take_driver()
  }

  /// Handles one render-wake pass for this tab, which `WakeBridge` runs once per burst of
  /// this core's wakes.
  ///
  /// A tab on a session first acts on `AttachSeam.wakeAction`: an ended session closes the tab,
  /// and a lost connection shows the reconnecting overlay once and schedules the coordinator's
  /// reconnect.
  ///
  /// It then reads the captive nvim's LIVENESS and acts on `LivenessSeam`'s decision: it
  /// shows the overlay on this tab, renders only for an `Alive` core, schedules at
  /// most one deferred automatic restart for a `Dead` one (see `autoRestartDelay`),
  /// and drains the tab's queued commands in every state. The drain runs last
  /// because a drained close can tear the tab down and shut the core down.
  func onWake() {
    FrameMetrics.noteWake()

    switch AttachSeam.wakeAction(ended: handle.session_ended(), lost: handle.connection_lost()) {
    case .closeTab:
      view?.sessionEnded()
      return
    case .reconnect:
      if !reconnecting {
        reconnecting = true
        view?.showNvimOverlay(.reconnecting)
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.autoRestartDelay) { [weak self] in
          guard let self else { return }
          self.coordinator?.reconnect(self, attempt: 0)
        }
      }
      return
    case .live:
      break
    }

    let liveness = currentLiveness()
    // Asked only of a dead Neovim: through a client it is a request on every wake otherwise.
    let decision = LivenessSeam.decision(
      liveness: liveness, mayAutoRestart: liveness == .dead && handle.may_auto_restart())
    applyOverlay(decision.overlay)
    if decision.render {
      view?.onRenderWake()
    }
    if decision.persist {
      coordinator?.scheduleStateSnapshot()
    }
    if decision.autoRestart, !restarting, !restartScheduled {
      scheduleAutoRestart()
    }
    if decision.drain {
      view?.drainAndDispatchCommands()
    }
  }

  /// Forwards a file-search wake to this tab's picker.
  func onPickerWake() {
    view?.onPickerWake()
  }

  /// Forwards a file-tree wake to this tab's sidebar.
  func onTreeWake() {
    view?.onTreeWake()
  }

  /// Forwards a content-search wake to this tab's search panel.
  func onSearchWake() {
    view?.onSearchWake()
  }

  /// The captive nvim's liveness. An unknown discriminant reads as `.alive`.
  private func currentLiveness() -> NvimLiveness {
    NvimLiveness(ffi: handle.liveness())
  }

  /// Shows `overlay` on this tab.
  private func applyOverlay(_ overlay: LivenessSeam.Overlay) {
    guard let view else { return }
    switch overlay {
    case .hidden:
      view.hideNvimOverlay()
    case .crashed(let retrying):
      view.showNvimOverlay(.dead(retrying: retrying))
    case .stalled:
      view.showNvimOverlay(.notResponding)
    }
  }

  /// Schedules ONE automatic respawn `autoRestartDelay` from now. It counts
  /// nothing: core counts the restart when it runs.
  private func scheduleAutoRestart() {
    restartScheduled = true
    DispatchQueue.main.asyncAfter(deadline: .now() + Self.autoRestartDelay) { [weak self] in
      guard let self else { return }
      self.restartScheduled = false
      self.respawnNeovim()
    }
  }

  /// Restarts the captive Neovim IN PLACE: the "Restart Neovim" button's entry.
  /// It asks core nothing, so core's restart limit never refuses the user.
  func restartNeovim() {
    respawnNeovim()
  }

  /// The overlay button's action: "Start Again" after the session's server stopped or the
  /// reconnect gave up, which starts the session again in a tab replacing this one; else
  /// "Restart Neovim".
  func overlayAction() {
    if startsAgain {
      coordinator?.reattach(self, coldStart: true)
    } else {
      restartNeovim()
    }
  }

  /// Shows that the session's server stopped, with the button that starts it again.
  func showServerGone() {
    startsAgain = true
    view?.showNvimOverlay(.serverGone)
  }

  /// Shows that the reconnect gave up after `AttachSeam.attemptLimit` attempts, with the button
  /// that starts the session again, as `showServerGone()` does.
  func showReconnectFailed() {
    startsAgain = true
    view?.showNvimOverlay(.reconnectFailed)
  }

  /// Shows that the reconnect met a server of another version whose restart opened no tab, with
  /// the button that starts the session again, as `showServerGone()` does.
  func showOtherVersion() {
    startsAgain = true
    view?.showNvimOverlay(.otherVersion)
  }

  /// Restarts the captive Neovim IN PLACE after a crash/stall, then resets the tab's view.
  ///
  /// Core reopens the tab's open files itself, the active one last, in the directory its
  /// Neovim had moved to (`WolfCoreHandle.restart`). Guarded against re-entry.
  ///
  /// When no restart happened, it applies only the overlay of a fresh decision,
  /// never its `autoRestart`: scheduling is `onWake`'s alone, behind
  /// `restartScheduled`.
  private func respawnNeovim() {
    guard !restarting else { return }
    restarting = true
    defer { restarting = false }

    // Only an actual restart reopens. `false` means nvim self-recovered first, the respawn failed
    // or the core is gone, so refresh only the overlay from a fresh liveness read.
    guard handle.restart() else {
      applyOverlay(
        LivenessSeam.decision(
          liveness: currentLiveness(), mayAutoRestart: handle.may_auto_restart()
        ).overlay)
      return
    }

    view?.resetAfterRestart()

    // The banner is independent of the liveness overlay, which the fresh nvim's Alive wake clears
    // at once. Only the success path flashes it.
    view?.hideNvimOverlay()
    view?.flashRestartNotice()
  }

  /// Shuts the captive Neovim down, or detaches from the tab's session, and unregisters the wake
  /// token. Called by the tab's teardown.
  func shutdown() {
    handle.shutdown()
    WindowRegistry.shared.unregister(token: wakeToken)
  }

  /// Kills the captive Neovim, so the swap files of its unsaved buffers survive, or detaches from
  /// the tab's session, and unregisters the wake token. Called by the teardown of a tab that
  /// closed without its Neovim's check.
  func kill() {
    handle.kill()
    WindowRegistry.shared.unregister(token: wakeToken)
  }

  // MARK: - Bundled-runtime resolution

  /// Sets `name` to `value` when the environment lacks it, and then names it in
  /// `WOLF_LAUNCH_ENV`, so terminal panes leave it out of their shells
  /// (`specs/terminal-panes.md#terminal-sessions`). No prior value is recorded,
  /// since a variable that was set is left alone.
  private static func setLaunchDefault(_ name: String, _ value: String) {
    guard getenv(name) == nil else { return }
    setenv(name, value, 1)
    if let recorded = getenv("WOLF_LAUNCH_ENV") {
      setenv("WOLF_LAUNCH_ENV", String(cString: recorded) + ":" + name, 1)
    } else {
      setenv("WOLF_LAUNCH_ENV", name, 1)
    }
  }

  /// Resolves the bundled Neovim binary at `Contents/Resources/nvim/bin/nvim`,
  /// or `nil` when absent/not executable (so a `WOLF_NVIM_BIN` export wins).
  private static func nvimBinPath() -> String? {
    guard let resourcePath = Bundle.main.resourcePath else { return nil }
    let candidate = resourcePath + "/nvim/bin/nvim"
    guard FileManager.default.isExecutableFile(atPath: candidate) else {
      return nil
    }
    return candidate
  }

  /// Resolves the bundled ripgrep binary at `Contents/Resources/rg/rg`, or `nil`
  /// when absent/not executable (so a `WOLF_RG_BIN` export wins, and an
  /// unbundled dev build degrades gracefully to no content search).
  static func rgBinPath() -> String? {
    guard let resourcePath = Bundle.main.resourcePath else { return nil }
    let candidate = resourcePath + "/rg/rg"
    guard FileManager.default.isExecutableFile(atPath: candidate) else {
      return nil
    }
    return candidate
  }

  /// Resolves the bundled terminfo database at `Contents/Resources/terminfo`, or
  /// `nil` when absent (an unbundled dev build, whose panes fall back to
  /// `xterm-256color`).
  static func terminfoDirPath() -> String? {
    guard let resourcePath = Bundle.main.resourcePath else { return nil }
    let candidate = resourcePath + "/terminfo"
    var isDirectory: ObjCBool = false
    guard FileManager.default.fileExists(atPath: candidate, isDirectory: &isDirectory),
      isDirectory.boolValue
    else {
      return nil
    }
    return candidate
  }

  /// Resolves the bundled `runtime/nvim/init.lua`; a `WOLF_INIT_LUA` override is
  /// honored first (for development).
  private static func initLuaPath() -> String {
    if let override = ProcessInfo.processInfo.environment["WOLF_INIT_LUA"],
      !override.isEmpty
    {
      return override
    }
    if let resource = Bundle.main.path(forResource: "init", ofType: "lua") {
      return resource
    }
    return "runtime/nvim/init.lua"
  }
}

/// Why `TabCore.attach` attached no tab: the attach's error, and whether the session's server
/// speaks another version of Wolf, which a restart mends (`specs/sessions.md#versions`).
struct AttachFailure: Error {
  let error: String
  let otherVersion: Bool
}

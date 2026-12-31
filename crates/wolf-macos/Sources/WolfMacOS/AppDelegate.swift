// The application coordinator: launch setup, the window controllers, and Cmd-N.

import AppKit
import Foundation
import WolfFFI
import WolfKeyMap

/// The application delegate, a thin COORDINATOR over a collection of per-TAB
/// `WolfWindowController`s (each its own OS window; several may share one native
/// tab group), each running its own captive Neovim. It performs the once-only
/// launch setup, restores the saved window/tab tree through `LaunchRestorer`, opens new
/// windows (⇧⌘N) and tabs (⌘T / the native "+"), places a session's tab, reports which tab is
/// focused to the tabs' Neovims, and owns the coalesced whole-tree state snapshot.
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation, NSMenuDelegate {
  /// The once-measured shared cell metrics (nil until launch).
  private var metrics: CellMetrics?
  /// The once-loaded shared user config (nil until launch).
  private var config: FfiConfig?

  /// The resolved appearance as a boolean (`true` == dark), computed by
  /// `applyResolvedAppearance()` from the config's `appearance` mode. In `auto`
  /// mode this tracks the live OS appearance; in `dark`/`light` it is fixed.
  /// Every tab's nvim is driven to this via `setBackground`.
  private var resolvedDark: Bool = true

  /// The `NSApp.effectiveAppearance` KVO token, installed ONLY in `auto` mode so
  /// an OS dark/light toggle re-resolves + re-pushes live. Must be stored — an
  /// `NSKeyValueObservation` invalidates itself when deallocated.
  private var appearanceObservation: NSKeyValueObservation?

  /// The live per-TAB controllers, each owning its tab's `TabCore`. One OS window
  /// per controller; several controllers may belong to one native tab group.
  private var controllers: [WolfWindowController] = []

  /// The tab whose Neovim was last told it has focus (`refreshTabFocus()`), or `nil`.
  private var focusedTabId: Int?

  /// The window ID `reportFocusedWindow()` last gave the store, `""` for none.
  private var reportedFocus = ""

  /// The main window's tab at the last `refreshTabFocus()`, whose panes are captured when
  /// another tab becomes main.
  private var lastMainTabId: Int?

  /// The next monotonic tab id to mint: the Window-menu / raise key and the stacking
  /// order's tab id.
  private var nextTabId = 0

  /// Each window's ID (`specs/application-state.md` §2), kept by its native tab group.
  private let tabGroupIds = TabGroupIds()

  /// The window stacking order and tab recency (`specs/application-state.md` §3), fed by
  /// main-window changes and minimize events and seeded once the launch restore has
  /// assembled its windows.
  private var stacking = StackingOrder()

  /// Throttles whole-tree snapshots: the first request arms one walk + commit
  /// `snapshotCoalesceDelay` later, and requests until then join it. A throttle, not a
  /// debounce, so a steady stream of wakes never starves the commit.
  private lazy var snapshotCoalescer = PickerRefreshCoalescer(
    schedule: { fire in
      DispatchQueue.main.asyncAfter(deadline: .now() + Self.snapshotCoalesceDelay, execute: fire)
    },
    perform: { [weak self] in self?.snapshotNow() })

  /// The whole-tree snapshot coalesce delay.
  private static let snapshotCoalesceDelay: TimeInterval = 0.15

  /// Set as `applicationWillTerminate` starts, so a view torn down from then on
  /// commits nothing over the terminate commit (`closeCommit(for:)`).
  private(set) var isTerminating = false

  /// Set once the launch restore, or the fresh run's empty window, is in place. Requests from
  /// the socket and from Finder wait in `openQueue` until then, so a cold launch restores the
  /// session first (`specs/cli-and-file-open.md` §2).
  private var isLaunched = false

  /// One item of `openQueue`: an open request, or a window or tab command from `wolf`.
  private enum QueuedRequest {
    case open(FileOpenSeam.Request)
    case command(FfiOpenItem)
  }

  /// The requests and commands from the socket and from Finder not yet handled, in arrival
  /// order.
  private var openQueue: [QueuedRequest] = []

  /// The saved windows, or the saved tabs of a window, that no live view took at launch: a core
  /// that did not start, or a session that was not reached or did not attach. Never retried, but
  /// carried into every commit so the next launch can try them again.
  private var orphanWindows: [WindowStateCodec.Window] = []

  /// The Window submenu (returned by `AppMenu.install`), rebuilt with the
  /// dynamic per-window list on window open/close/cwd-change. `nil` until launch.
  private var windowMenu: NSMenu?

  /// The File > Open Recent submenu (returned by `AppMenu.install`), rebuilt
  /// lazily in `menuNeedsUpdate` from the recent-dirs MRU. `nil` until launch.
  private var openRecentMenu: NSMenu?

  /// The recent folders backing the current Open Recent submenu, each a machine, `""` for this
  /// one, and a path, captured in `menuNeedsUpdate` so `openRecentMenuItem(_:)` can resolve
  /// `tag` -> folder.
  private var recentFolders: [(machine: String, path: String)] = []

  /// The machines whose broker launch could not reach, whose later tabs launch leaves out rather
  /// than wait on `ssh` again, and which its toast names.
  private var unreachableAtLaunch: Set<String> = []

  /// The restored tabs whose session's server speaks another version, in plan order, which
  /// launch leaves out and restarts once its windows show (`restartLaunchTabs`).
  private var launchRestarts: [LaunchRestart] = []

  /// The History submenu (returned by `AppMenu.install`), rebuilt lazily in
  /// `menuNeedsUpdate` from the key window's ACTIVE pane. Wolf holds no copy of the
  /// history — core is the single source of truth. `nil` until launch.
  private var historyMenu: NSMenu?

  /// The key window as far as owning-controller lookups are concerned. While a
  /// picker panel is key, `NSApp.keyWindow` is the borderless child panel (which no
  /// controller owns); the panel is a child window of its `MainWindow`, so resolve
  /// to that parent. Otherwise it is the key window itself.
  private var effectiveKeyWindow: NSWindow? {
    let key = NSApp.keyWindow
    return key?.parent ?? key
  }

  func applicationDidFinishLaunching(_ notification: Notification) {
    // Arm frame-time instrumentation first, so the once-only `FrameMetrics.enabled` read happens
    // here rather than mid-frame.
    FrameMetrics.start()

    // Register each process-global wake callback once; the per-core ones route by the firing
    // core's token through `WindowRegistry`.
    WakeBridge.install()
    PickerWakeBridge.install()
    TreeWakeBridge.install()
    SearchWakeBridge.install()
    OpenWakeBridge.install()

    // Listen before the restore, so a launching `wolf` connects as soon as it can; its request
    // waits in the queue until `isLaunched`.
    let listening = wolf_ffi_open_listen("").toString()
    if listening.isEmpty {
      wolf_ffi_open_answer_windows()
    } else {
      NSLog("wolf: the open channel is not listening: \(listening)")
    }

    // Keep the menus that change: Window rebuilds from lifecycle hooks, while Open Recent and
    // History rebuild in `menuNeedsUpdate`, which dispatches on menu identity.
    let menus = AppMenu.install(target: self)
    windowMenu = menus.window
    openRecentMenu = menus.openRecent
    openRecentMenu?.delegate = self
    // The History submenu rebuilds the same lazy way, from the key window's
    // active pane, so it always reflects the pane the user is looking at.
    historyMenu = menus.history
    historyMenu?.delegate = self

    // Register fonts and load the config before measuring, so `CellMetrics` resolves the configured
    // family, size and line height. Measured once and shared by every window.
    FontRegistration.registerBundledFonts()
    let config = wolf_ffi_load_config()
    let metrics = CellMetrics.measured(config: config)
    self.config = config
    self.metrics = metrics

    // Resolve the appearance before any core starts, so every core below gets the value; `auto`
    // follows and observes the live OS appearance.
    applyResolvedAppearance()

    // Read the window state before any core starts. A fresh run restores nothing and opens one
    // empty-state window.
    let loaded = WindowStateCodec.load(wolf_ffi_app_state_window_state())

    if loaded.isEmpty {
      // Fresh first run: always the empty state (no folder), nvim at home.
      guard let controller = startEmptyStateWindow() else {
        presentStartupFailureAndQuit()
        return
      }
      controllers.append(controller)
      refreshTabFocus()
      rebuildWindowMenu()
      scheduleStateSnapshot()
      isLaunched = true
      handleOpenRequests()
      return
    }

    // Plan one tab, with its own Neovim, per saved tab, materialize them, then assemble the OS
    // windows and tab groups in stacking order, which seeds the live stacking order.
    let plan = RestoreSeam.plan(
      windows: loaded.map { window in
        RestoreSeam.SavedWindow(tabs: window.tabs.map { Self.located($0.saved) })
      },
      home: homeDir(),
      isDirectory: isDirectoryCheck())
    let restorer = LaunchRestorer(
      makeTab: { [unowned self] tab, loadedTab in self.restoreTab(tab, loadedTab) },
      tabGroupIds: tabGroupIds)
    let byGroup = restorer.materializeTabs(plan, windows: loaded)
    stacking = StackingOrder(seed: restorer.assembleWindows(byGroup, windows: loaded))
    orphanWindows = LaunchRestorer.unmaterializedWindows(byGroup, windows: loaded)

    // No saved tab opened: the empty state, as on a first run, and only its own failure quits.
    if RestoreSeam.opensEmptyState(restoredTabs: controllers.count) {
      guard let controller = startEmptyStateWindow() else {
        presentStartupFailureAndQuit()
        return
      }
      controllers.append(controller)
    }
    if let refusal = RefusalSeam.machinesNotReached(Array(unreachableAtLaunch)) {
      (controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first)?.refuse(refusal)
    }
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    isLaunched = true
    handleOpenRequests()
    let restarts = launchRestarts.map { restart in
      LaunchRestart(
        target: restart.target, tabId: restart.tabId, window: loaded[restart.groupIndex].id,
        frame: loaded[restart.groupIndex].frame, groupIndex: restart.groupIndex)
    }
    launchRestarts = []
    restartLaunchTabs(restarts[...], landed: [:])
  }

  /// A restored tab whose session's server speaks another version (`restartLaunchTabs`).
  private struct LaunchRestart {
    /// The session to restart.
    let target: RestartTarget
    /// The tab's saved ID, which it attaches under.
    let tabId: String
    /// Its saved window's ID, `""` until the launch reads it.
    var window = ""
    /// Its saved window's frame.
    var frame: CGRect?
    /// Its saved window's index in the window state.
    let groupIndex: Int
  }

  /// Restarts the session of each of `pending`'s tabs in turn, the next once the previous landed
  /// or was refused, so each prompt names one folder
  /// (`specs/application-state.md#5-restoring-at-launch`). `landed` holds the window each saved
  /// window's first restarted tab opened in.
  private func restartLaunchTabs(
    _ pending: ArraySlice<LaunchRestart>, landed: [String: WolfWindowController]
  ) {
    guard let next = pending.first else { return }
    restartSession(next.target, over: nil) { [weak self] refusal in
      guard let self else { return }
      var landed = landed
      if let refusal {
        self.frontmostView()?.refuse(refusal)
      } else if let controller = self.landLaunchTab(next, landed: landed) {
        landed[next.window] = controller
      }
      self.restartLaunchTabs(pending.dropFirst(), landed: landed)
    }
  }

  /// Opens `restart`'s tab once its session restarted: in the window of its saved window's ID
  /// while that is open, else beside `landed`'s tab of that window, else in a new window at the
  /// saved frame. A landed tab leaves `orphanWindows`; one that does not land keeps its orphan
  /// and refuses in the frontmost tab.
  private func landLaunchTab(_ restart: LaunchRestart, landed: [String: WolfWindowController])
    -> WolfWindowController?
  {
    let target = restart.target
    let tabCore: TabCore
    switch attachTabCore(session: target.session, tabId: restart.tabId, machine: target.machine) {
    case .failure(let failure):
      frontmostView()?.refuse(RefusalSeam.sessionNotOpened(target.folder, error: failure.error))
      return nil
    case .success(let attached):
      tabCore = attached
    }
    let landing = FolderTab(
      tabCore: tabCore, restoredTab: Self.sessionTab(tabCore), frame: restart.frame)
    let savedWindow = controllers.first { view in
      !view.isTornDown && view.nsWindow.map { tabGroupIds.id(of: $0) } == restart.window
    }
    let controller: WolfWindowController
    if let into = savedWindow ?? landed[restart.window].flatMap({ $0.isTornDown ? nil : $0 }) {
      controller = addCommandTab(landing, to: into)
    } else {
      guard let opened = openWindow(landing) else { return nil }
      controller = opened
    }
    orphanWindows = SessionSeam.orphans(orphanWindows, without: restart.tabId)
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    return controller
  }

  /// The key window's view, else the first live one: where a refusal no tab owns shows.
  private func frontmostView() -> WolfWindowController? {
    controllers.first { !$0.isTornDown && $0.owns(effectiveKeyWindow) }
      ?? controllers.first { !$0.isTornDown }
  }

  /// A session of another version a route restarts (`restartSession`).
  struct RestartTarget {
    /// The session.
    let session: String
    /// Its machine, `""` for this one.
    let machine: String
    /// Its folder, as the route's refusals name it (`CwdTitleSeam.locatedDirectory`).
    let folder: String
  }

  /// A restart's answer, read off the main thread.
  private struct RestartAnswer {
    let ended: Bool
    let unsaved: Bool
    let waiting: Bool
    let programs: [String]
    let error: String
  }

  /// Restarts `target`'s session with `force`, through `wolf`, `""` for none; blocks.
  private static func restart(_ target: RestartTarget, wolf: String, force: Bool) -> RestartAnswer {
    let reply = wolf_ffi_session_restart(wolf, target.machine, target.session, force)
    return RestartAnswer(
      ended: reply.ended(), unsaved: reply.unsaved(), waiting: reply.waiting(),
      programs: reply.programs().map { $0.as_str().toString() }, error: reply.error().toString())
  }

  /// Restarts `target`'s session, unforced and on a global queue, as End Session's wait is, and
  /// acts on the answer through `RestartSeam.step`: `then` gets `nil` once the session started
  /// again, so the route attaches its tab, and the refusal's text otherwise. A refusal for
  /// unsaved work asks first, in a sheet on `window`, app-modal when `nil`, whose Restart Session
  /// restarts it forced (`specs/sessions.md#versions`). `window` closing before the person
  /// answers is Cancel (`RestartPrompt`).
  func restartSession(
    _ target: RestartTarget, over window: NSWindow?, then: @escaping (String?) -> Void
  ) {
    let prompt = RestartPrompt(window: window, folder: target.folder, then: then)
    restartOffMain(target, force: false, prompt: prompt)
  }

  /// Restarts `target`'s session with `force` on a global queue, then acts on the answer on the
  /// main queue (`restartAnswered`).
  private func restartOffMain(_ target: RestartTarget, force: Bool, prompt: RestartPrompt) {
    let wolf = TabCore.wolfBinPath() ?? ""
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      let answer = Self.restart(target, wolf: wolf, force: force)
      DispatchQueue.main.async {
        self?.restartAnswered(target, answer, forced: force, prompt: prompt)
      }
    }
  }

  /// Acts on `answer`, to a restart of `target`'s session, `forced` or not, for `prompt`'s route
  /// (`restartSession`).
  private func restartAnswered(
    _ target: RestartTarget, _ answer: RestartAnswer, forced: Bool, prompt: RestartPrompt
  ) {
    let step = RestartSeam.step(
      ended: answer.ended, unsaved: answer.unsaved, waiting: answer.waiting,
      programs: answer.programs, error: answer.error, forced: forced, folder: target.folder)
    switch step {
    case .attach:
      prompt.answer(nil)
    case .refuse(let text):
      prompt.answer(text)
    case .prompt(let asked):
      prompt.ask(asked) { [weak self] in
        self?.restartOffMain(target, force: true, prompt: prompt)
      }
    }
  }

  /// The view of one planned tab at launch, built and kept in `controllers`, or `nil` when its
  /// core does not start (`LaunchRestorer.makeTab`). Only a tab planned with a folder rebuilds
  /// its saved layout; one whose directory is missing shows the empty state and keeps its saved
  /// tab in its cache.
  ///
  /// In attach mode a folder tab attaches to its reference's session, starting it under its ID
  /// when no server runs it, and restores only its sidebar, since the server restored the tab. A
  /// tab that cannot attach marks its session served, so the store writes no row over the
  /// server's. A folder tab whose reference names no session opens its directory's, which it
  /// seeds when it is new.
  ///
  /// A folder tab of another machine attaches through its broker, which starts its session
  /// under its ID when no server runs it, on the main thread like every launch attach. A machine
  /// an earlier tab could not reach is not asked again, and its tab is left out, its reference
  /// kept.
  ///
  /// A tab whose session's server speaks another version is left out as well, and recorded in
  /// `launchRestarts`, which launch restarts once its windows show.
  private func restoreTab(
    _ tab: RestoreSeam.PlannedTab, _ loadedTab: WindowStateCodec.LoadedTab
  ) -> WolfWindowController? {
    let saved = loadedTab.saved
    var restoredTab = RestoredTabState(
      saved: saved, tab: loadedTab.tab, rebuild: tab.hasFolder ? loadedTab.rebuild : nil)
    let machine = wolf_ffi_app_state_tab_machine(saved.id).toString()
    let tabCore: TabCore?
    if tab.hasFolder, !machine.isEmpty {
      let session = wolf_ffi_app_state_tab_session(saved.id).toString()
      let attached = restoreRemoteTabCore(
        session: session, tabId: saved.id, machine: machine, dir: tab.launchCwd)
      tabCore = try? attached?.get()
      deferRestart(attached, session: session, machine: machine, tab: tab, tabId: saved.id)
      restoredTab =
        tabCore.flatMap { Self.sessionTab($0) }
        ?? RestoredTabState(saved: saved, tab: loadedTab.tab, rebuild: nil, seeds: false)
    } else if tab.hasFolder, TabCore.attachesSessions, let wolf = TabCore.wolfBinPath() {
      let session = wolf_ffi_app_state_tab_session(saved.id).toString()
      let target =
        session.isEmpty
        ? wolf_ffi_session_open(wolf, tab.launchCwd)
        : wolf_ffi_session_ensure(wolf, session, tab.launchCwd)
      let opened = target.session().toString()
      let attached = opened.isEmpty ? nil : attachTabCore(session: opened, tabId: saved.id)
      tabCore = try? attached?.get()
      deferRestart(attached, session: opened, machine: "", tab: tab, tabId: saved.id)
      if tabCore == nil, !session.isEmpty {
        wolf_ffi_app_state_serve_tab(saved.id, session)
      }
      if !target.fresh() {
        restoredTab = RestoredTabState(
          saved: saved, tab: loadedTab.tab, rebuild: nil, seeds: false)
      }
    } else {
      tabCore = startTabCore(launchCwd: tab.launchCwd, tabId: saved.id)
    }
    guard let tabCore else { return nil }
    let controller = makeController(
      tabId: mintTabId(), tabCore: tabCore, restoredTab: restoredTab, placement: .system,
      hasFolder: tab.hasFolder)
    controller.build()
    controllers.append(controller)
    return controller
  }

  /// Records in `launchRestarts` the tab `tabId`, planned as `tab`, whose attach to `session` on
  /// `machine` answered `attached`, when that failed for a server of another version.
  private func deferRestart(
    _ attached: Result<TabCore, AttachFailure>?, session: String, machine: String,
    tab: RestoreSeam.PlannedTab, tabId: String
  ) {
    guard case .failure(let failure)? = attached, failure.otherVersion else { return }
    let folder = CwdTitleSeam.locatedDirectory(tab.launchCwd, machine: machine)
    launchRestarts.append(
      LaunchRestart(
        target: RestartTarget(session: session, machine: machine, folder: folder), tabId: tabId,
        groupIndex: tab.groupIndex))
  }

  /// Launch's tab on `machine`'s session `session` in `dir`, as tab `tabId`: the session is
  /// started under its ID when no server runs it, then attached. `nil` with no session, and
  /// for a machine in `unreachableAtLaunch`; a broker that cannot be reached adds its machine to
  /// the set.
  private func restoreRemoteTabCore(session: String, tabId: String, machine: String, dir: String)
    -> Result<TabCore, AttachFailure>?
  {
    guard !session.isEmpty, !unreachableAtLaunch.contains(machine) else { return nil }
    guard wolf_ffi_remote_ensure(machine, session, dir).reached() else {
      unreachableAtLaunch.insert(machine)
      return nil
    }
    return attachTabCore(session: session, tabId: tabId, machine: machine)
  }

  /// `saved` with the machine its tab's reference was read with, so a tab of another machine
  /// plans its folder with no check of this Mac's disk.
  private static func located(_ saved: RestoreSeam.SavedTab) -> RestoreSeam.SavedTab {
    RestoreSeam.SavedTab(
      cwd: saved.cwd, sidebarVisible: saved.sidebarVisible, layout: saved.layout,
      focused: saved.focused, sidebar: saved.sidebar, drawer: saved.drawer, id: saved.id,
      machine: wolf_ffi_app_state_tab_machine(saved.id).toString())
  }

  /// Starts a tab's captive Neovim in a session server inside the app at `launchCwd` and pushes
  /// the resolved appearance to it, so its first paint uses the right background (the config
  /// value is restart-only). `tabId` is a restored tab's saved ID, `""` for a new tab. `nil`
  /// when the core fails to start.
  private func startTabCore(launchCwd: String, tabId: String = "") -> TabCore? {
    guard let tabCore = TabCore.start(launchCwd: launchCwd, tabId: tabId, coordinator: self) else {
      return nil
    }
    tabCore.setBackground(dark: resolvedDark)
    return tabCore
  }

  /// Attaches a tab to the running session `session` on `machine`, `""` for this machine, as tab
  /// `tabId`, and pushes the resolved appearance to it. An `AttachFailure` when the session does
  /// not answer or its server speaks another version, which a restart mends
  /// (`restartSession`).
  private func attachTabCore(session: String, tabId: String, machine: String = "")
    -> Result<TabCore, AttachFailure>
  {
    TabCore.attach(session: session, tabId: tabId, machine: machine, coordinator: self).map {
      tabCore in
      tabCore.setBackground(dark: resolvedDark)
      return tabCore
    }
  }

  /// Why an attach to `session` on `machine` in `dir` failed, as `failure` says, with the
  /// restart it asks for when the server speaks another version.
  private static func attachFailed(
    _ failure: AttachFailure, session: String, machine: String, dir: String
  ) -> FolderFailure {
    let located = CwdTitleSeam.locatedDirectory(dir, machine: machine)
    return FolderFailure(
      message: RefusalSeam.sessionNotOpened(located, error: failure.error),
      restart: failure.otherVersion
        ? RestartTarget(session: session, machine: machine, folder: located) : nil)
  }

  /// Refuses `failure` in `toast`'s tab, else the frontmost, unless it asks for a restart the
  /// route has not made (`RestartSeam.restarts`): the session then restarts (`restartSession`),
  /// asking in a sheet on `toast`'s window, and `again` runs the route once more, or the
  /// restart's refusal shows.
  private func refuseOrRestart(
    _ failure: FolderFailure, restarted: Bool, toast: WolfWindowController?,
    again: @escaping () -> Void
  ) {
    let toast = toast.flatMap { $0.isTornDown ? nil : $0 }
    guard
      RestartSeam.restarts(otherVersion: failure.restart != nil, restarted: restarted),
      let target = failure.restart
    else {
      (toast ?? frontmostView())?.refuse(failure.message)
      return
    }
    restartSession(target, over: toast?.nsWindow) { [weak self, weak toast] refusal in
      guard let refusal else {
        again()
        return
      }
      (toast.flatMap { $0.isTornDown ? nil : $0 } ?? self?.frontmostView())?.refuse(refusal)
    }
  }

  /// The tab `tabCore`'s session holds, as its view restores it: its sidebar only, since the
  /// server restored the tab. `nil` when the server holds no tab yet.
  private static func sessionTab(_ tabCore: TabCore) -> RestoredTabState? {
    guard tabCore.handle.has_saved_tab() else { return nil }
    let loaded = WindowStateCodec.loadTab(tabCore.handle.saved_tab())
    return RestoredTabState(saved: loaded.saved, tab: loaded.tab, rebuild: nil, seeds: false)
  }

  /// Starts a fresh empty-state tab (nvim at home) in a window of its own at `placement`,
  /// carrying `newTabSidebar` for a tab New Tab makes. Returns the view, or `nil` when the core
  /// fails to start. The caller appends it.
  private func startEmptyStateWindow(
    placement: WindowPlacement = .system, newTabSidebar: Bool? = nil
  ) -> WolfWindowController? {
    guard let tabCore = startTabCore(launchCwd: homeDir()) else { return nil }
    let controller = makeController(
      tabId: mintTabId(), tabCore: tabCore, restoredTab: nil, placement: placement,
      hasFolder: false, newTabSidebar: newTabSidebar)
    controller.build()
    return controller
  }

  /// The user's home directory path (the empty-state launch cwd).
  private func homeDir() -> String {
    FileManager.default.homeDirectoryForCurrentUser.path
  }

  // MARK: - Appearance (OS dark/light resolution + observation)

  /// The `NSApp.appearance` that `mode` forces on the whole app: Dark Aqua or
  /// Aqua for a forced mode, `nil` (follow the system) for `auto`. Every window,
  /// and so its title, inherits it.
  static func appAppearance(for mode: AppearanceMode) -> NSAppearance? {
    mode.forcedDark.flatMap { NSAppearance(named: $0 ? .darkAqua : .aqua) }
  }

  /// Resolves the configured appearance to `resolvedDark` and applies it to the
  /// app chrome, then pushes it to every live tab. It forces
  /// `NSApp.appearance` (the whole app, not just the grid) from the mode, and
  /// installs the OS-toggle observer only in `auto`, which follows the system.
  /// An unknown discriminant falls back to `auto`.
  private func applyResolvedAppearance() {
    let raw = config?.appearance() ?? AppearanceMode.auto.rawValue
    let mode = AppearanceMode(ffi: raw)
    NSApp.appearance = Self.appAppearance(for: mode)
    // Read after the assignment: in `auto` this is the system's; a forced mode ignores it.
    let systemDark = NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
    resolvedDark = mode.resolvesDark(systemDark: systemDark)
    if mode == .auto {
      installAppearanceObserverIfNeeded()
    } else {
      removeAppearanceObserver()
    }
    pushAppearanceToAllTabs()
  }

  /// Installs the `NSApp.effectiveAppearance` KVO observer (auto mode only), if
  /// not already installed. The token is STORED (`appearanceObservation`) — an
  /// `NSKeyValueObservation` invalidates itself once deallocated.
  private func installAppearanceObserverIfNeeded() {
    guard appearanceObservation == nil else { return }
    appearanceObservation = NSApp.observe(\.effectiveAppearance, options: [.new]) {
      [weak self] _, _ in
      self?.systemAppearanceChanged()
    }
  }

  /// Tears down the appearance observer (fixed dark/light modes, or app teardown).
  private func removeAppearanceObserver() {
    appearanceObservation?.invalidate()
    appearanceObservation = nil
  }

  /// The `auto`-mode observer callback: re-resolves the live OS appearance and,
  /// when it actually changed, re-pushes it to every tab. No debounce:
  /// the KVO fires once per real OS toggle and re-applying an unchanged background
  /// is a harmless no-op.
  private func systemAppearanceChanged() {
    let nowDark = NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
    guard nowDark != resolvedDark else { return }
    resolvedDark = nowDark
    pushAppearanceToAllTabs()
  }

  /// Fans the resolved appearance out to every live tab's nvim (`:set
  /// background=…`). A no-op before any tab exists (e.g. the launch call).
  private func pushAppearanceToAllTabs() {
    for controller in controllers where !controller.isTornDown {
      controller.tabCore.setBackground(dark: resolvedDark)
    }
  }

  /// Recomputes which tab is focused and reports the change to the tabs' Neovims
  /// (`TabFocusSeam`): a tab is focused while the app is active and its window is
  /// main, so a gain fires `FocusGained` and the `WolfAutoRead` `:checktime` reloads
  /// a file another tab saved. Main rather than key, so a picker panel taking key
  /// reports nothing.
  ///
  /// The main window's tab also moves to the front of the stacking order, which
  /// schedules a snapshot when it changes the order. When the main window's tab changes,
  /// the tab switched away from captures its panes' cursors and scroll first (§4); the
  /// app resigning active leaves the main tab as it is, so it captures nothing.
  ///
  /// The tab focus moves to claims its session's driver (`TabFocusSeam.claimant`).
  func refreshTabFocus() {
    let mainTab = controllers.first { !$0.isTornDown && $0.owns(NSApp.mainWindow) }?.tabId
    if let mainTab {
      if let previous = lastMainTabId, previous != mainTab {
        controllers.first { $0.tabId == previous }?.captureViewports()
      }
      lastMainTabId = mainTab
      let before = stacking
      stacking.focus(mainTab)
      if stacking != before { scheduleStateSnapshot() }
    }
    let next = TabFocusSeam.focusedTab(appActive: NSApp.isActive, mainTab: mainTab)
    let claimant = TabFocusSeam.claimant(from: focusedTabId, to: next)
    for edge in TabFocusSeam.edges(from: focusedTabId, to: next) {
      let tab = controllers.first { $0.tabId == edge.tab && !$0.isTornDown }
      tab?.tabCore.setUiFocus(gained: edge.gained)
    }
    if let claimant {
      controllers.first { $0.tabId == claimant && !$0.isTornDown }?.tabCore.claimDriver()
    }
    focusedTabId = next
    reportFocusedWindow()
  }

  /// Gives the store the focused window, by `TabFocusSeam`'s rule: the tab group of the focused
  /// tab, `""` with none. Only a change is reported.
  private func reportFocusedWindow() {
    let focused = focusedTabId.flatMap { id in
      controllers.first { !$0.isTornDown && $0.tabId == id }?.nsWindow
    }
    let id = focused.map { tabGroupIds.id(of: $0) } ?? ""
    guard id != reportedFocus else { return }
    reportedFocus = id
    wolf_ffi_app_state_set_focused(id)
  }

  /// A FileManager-backed `isDirectory` check for `RestoreSeam`/`StateSeam`.
  private func isDirectoryCheck() -> (String) -> Bool {
    { path in
      var isDir: ObjCBool = false
      return FileManager.default.fileExists(atPath: path, isDirectory: &isDir)
        && isDir.boolValue
    }
  }

  /// Mints the next monotonic tab id.
  private func mintTabId() -> Int {
    let id = nextTabId
    nextTabId += 1
    return id
  }

  /// The app regained OS focus (e.g. Dock reactivation, Cmd-Tab back): its main
  /// window's tab gains focus, so an edit made in another app reloads there.
  func applicationDidBecomeActive(_ notification: Notification) {
    refreshTabFocus()
  }

  /// The app lost OS focus: the focused tab loses it. `didResign` rather than
  /// `willResign`, so `NSApp.isActive` already reads `false`.
  func applicationDidResignActive(_ notification: Notification) {
    refreshTabFocus()
  }

  func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
    true
  }

  /// Quit's check, which a logout or shutdown also reaches: every tab of every window is asked,
  /// windows frontmost first and tabs in tab order (`WindowCloseSeam.quit`). The first tab that
  /// is unsaved, or whose Neovim waits on the user, is raised, an unsaved one showing E37 or
  /// E162, and the quit is cancelled. Otherwise it terminates, and `applicationWillTerminate`
  /// commits the session.
  func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
    let groups = liveGroups()
    let ordered = stacking.order(groups.map { $0.members.map(\.tabId) }).map { groups[$0] }
    let answers = ordered.lazy.map { group in group.members.lazy.map { $0.unsavedAnswer() } }
    switch WindowCloseSeam.quit(answers) {
    case .show(let window, let tab):
      ordered[window].members[tab].showUnsaved()
      return .terminateCancel
    case .quit:
      return .terminateNow
    }
  }

  /// Close Window: asks every tab of `window`'s tab group (`WindowCloseSeam.closeWindow`), and
  /// shows the first unsaved or waiting one, closing nothing, or closes the whole group.
  func closeWindow(_ window: NSWindow) {
    closeGroup(Self.group(of: window))
  }

  /// Files `window`'s should-close request with `closeScopes`, `group` being its tab group.
  func requestCloseScope(_ window: NSWindow, group: [NSWindow]) {
    closeScopes.request(window, group: group)
  }

  /// Tells the red close button of a tab group, which AppKit sends to every window of the
  /// group, from one tab's close, once `WindowCloseSeam.closeScopeSettle` has passed.
  private lazy var closeScopes = CloseScopeSeam<NSWindow>(
    schedule: { end in
      DispatchQueue.main.asyncAfter(
        deadline: .now() + WindowCloseSeam.closeScopeSettle, execute: end)
    },
    decide: { [weak self] decision in
      guard let self else { return }
      switch decision {
      case .window(let group):
        self.closeGroup(group)
      case .tab(let window):
        self.controllers.first { !$0.isTornDown && $0.owns(window) }?.closeTabChecked()
      }
    })

  /// `window`'s tab group's windows in tab order, or `window` alone when the group lists it not.
  private static func group(of window: NSWindow) -> [NSWindow] {
    guard let windows = window.tabGroup?.windows, windows.contains(window) else {
      return [window]
    }
    return windows
  }

  /// Close Window's check over `group`, then its close. Every window closes with `close()`,
  /// which asks no `windowShouldClose`, in one loop, so `closeBurst` commits the tree read at
  /// the first close: the last window keeps every tab, and one of several drops its tabs.
  /// Returns whether the group closed.
  @discardableResult
  private func closeGroup(_ group: [NSWindow]) -> Bool {
    let members = group.compactMap { window in
      controllers.first { !$0.isTornDown && $0.owns(window) }
    }
    switch WindowCloseSeam.closeWindow(members.lazy.map { $0.unsavedAnswer() }) {
    case .show(let tab):
      members[tab].showUnsaved()
      return false
    case .closeAll:
      for window in group { window.close() }
      return true
    }
  }

  func applicationWillTerminate(_ notification: Notification) {
    isTerminating = true

    // Stop listening first, so no `wolf` hands a request to an app that is quitting.
    wolf_ffi_open_stop()

    // Flush the final partial frame-stats interval. Best-effort: this does not
    // run on a force-quit. No-op unless WOLF_FRAME_STATS is set.
    FrameMetrics.emit()

    // Stop observing the OS appearance before teardown.
    removeAppearanceObserver()

    // Capture every tab, then commit synchronously, as a coalesced snapshot may not have fired,
    // and flush before any teardown shuts a Neovim down (§4). Teardown is also the backstop.
    SessionSeam.terminate(
      controllers, capture: { $0.captureViewports() }, commit: { snapshotNow() },
      flush: { _ = wolf_ffi_app_state_flush() }, teardown: { $0.teardown() })
  }

  /// The Cmd-N (⇧⌘N) entry point: opens a new STANDALONE window. Cmd-N ALWAYS
  /// opens the empty state (no folder), regardless of the originating window's
  /// cwd — nvim launches at home, the sidebar is hidden, and the "no folder open"
  /// overlay is shown. `originatingCwd` is ignored (kept as a label for
  /// the shared dispatcher call site). The window takes the active window's normal
  /// size and cascades from it (`newWindowPlacement`), and inherits nothing else.
  /// Returns the new window's controller, `nil` when none opened.
  @discardableResult
  func makeNewWindow(originatingCwd _: String) -> WolfWindowController? {
    // Metrics/config are set at launch before any window opens; bail if not.
    guard metrics != nil, config != nil else { return nil }
    // A new window is a new tab with its own fresh nvim, in the empty state.
    let placement = newWindowPlacement(stored: nil)
    guard let controller = startEmptyStateWindow(placement: placement) else {
      controllers.first { $0.owns(effectiveKeyWindow) }?.refuse(RefusalSeam.newWindowNotOpened)
      return nil
    }
    controllers.append(controller)
    // Its window became main before it joined `controllers`, so that refresh missed it.
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    return controller
  }

  /// The ⌘T / `:WolfNewTab` entry point: opens New Window's empty tab
  /// (`specs/application-state.md#7-new-windows-and-tabs`), `addTabbedWindow`-ed into `key`'s
  /// window group and selected. It carries `key`'s sidebar visibility, read before the tab is
  /// built, for a folder later opened into it. A no-op before launch; a core that fails to
  /// start is refused in `key`'s toast. Returns the new tab's controller, `nil` when none opened.
  @discardableResult
  func makeNewTab(from key: WolfWindowController) -> WolfWindowController? {
    guard metrics != nil, config != nil else { return nil }
    guard let controller = startEmptyStateWindow(newTabSidebar: key.sidebarVisible) else {
      key.refuse(RefusalSeam.newTabNotOpened)
      return nil
    }
    if let keyWindow = key.nsWindow, let newWindow = controller.nsWindow {
      keyWindow.addTabbedWindow(newWindow, ordered: .above)
      newWindow.makeKeyAndOrderFront(nil)
    }
    controllers.append(controller)
    // Its window became main before it joined `controllers`, so that refresh missed it.
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    return controller
  }

  /// The native tab bar's "+" button forwards here (NSApp → delegate). Opens a
  /// new tab in the key window's group, falling back to the first controller.
  @objc func newWindowForTab(_ sender: Any?) {
    let key = controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first
    guard let key else { return }
    makeNewTab(from: key)
  }

  /// The native menu-item command entry point: decodes the item's `tag` (an FFI
  /// `command_kind` discriminant, set by `AppMenu`) into a `CommandKind` and
  /// funnels through `CommandDispatcher`, targeting the current key window — the
  /// SAME dispatcher the nvim-drained command path uses. An unknown tag is
  /// ignored.
  @objc func handleCommandMenuItem(_ sender: NSMenuItem) {
    guard let kind = CommandKind(ffi: UInt8(truncatingIfNeeded: sender.tag)) else { return }
    let key = effectiveKeyWindow
    let target = controllers.first { $0.owns(key) }
    let cwd = target?.currentCwd ?? ""
    CommandDispatcher.dispatch(
      kind, window: key, coordinator: self, originatingCwd: cwd, controller: target)
  }

  /// Drops `controller` from the collection (called by the controller at
  /// teardown / window close), then rebuilds the dynamic Window menu.
  func removeController(_ controller: WolfWindowController) {
    controllers.removeAll { $0 === controller }
    stacking.remove(controller.tabId)
    rebuildWindowMenu()
  }

  /// Notified by a controller when its window was minimized or restored, which acts on
  /// its whole tab group: the group's tabs are marked in the stacking order, and a
  /// snapshot is scheduled.
  func windowMinimizedChanged(_ controller: WolfWindowController, minimized: Bool) {
    guard let window = controller.nsWindow else { return }
    let tabs = (window.tabGroup?.windows ?? [window]).compactMap { tabWindow in
      controllers.first { !$0.isTornDown && $0.owns(tabWindow) }?.tabId
    }
    if minimized {
      stacking.minimize(tabs)
    } else {
      stacking.deminimize(tabs)
    }
    scheduleStateSnapshot()
  }

  /// Rebuilds the dynamic Window-menu per-window list from the live controllers.
  /// A no-op before the menu is installed at launch.
  private func rebuildWindowMenu() {
    guard let windowMenu else { return }
    AppMenu.rebuildWindowMenu(windowMenu, controllers: controllers, target: self)
  }

  /// The dynamic Window-menu item action: raises the tab whose `tabId` equals
  /// the item's `tag`.
  @objc func raiseWindowMenuItem(_ sender: NSMenuItem) {
    controllers.first { $0.tabId == sender.tag }?.raise()
  }

  /// View > Project: reveals the key window's sidebar and switches it
  /// to the file tree (a no-op checkmark is applied in `validateMenuItem`).
  @objc func showProjectTreeMenuItem(_ sender: NSMenuItem) {
    controllers.first { $0.owns(effectiveKeyWindow) }?.showSidebar(panel: .tree)
  }

  /// View > Search: reveals the key window's sidebar and switches it to the
  /// content-search panel.
  @objc func showSearchMenuItem(_ sender: NSMenuItem) {
    controllers.first { $0.owns(effectiveKeyWindow) }?.showSidebar(panel: .search)
  }

  /// The About panel's preamble, Linux's About dialog sentence verbatim.
  private static let aboutPreamble =
    "A Markdown editor that embeds Neovim as its editing engine."

  /// Wolf > About Wolf: the standard About panel whose credits are the preamble, the
  /// bundled fonts' licence notices (`wolf_ffi_font_license_notices()`) and then the
  /// linked libraries' (`wolf_ffi_library_license_notices()`).
  /// `.foregroundColor` must stay `labelColor`: an attributed credits string with no
  /// colour renders black on the dark panel in dark mode.
  @objc func showAboutPanel(_ sender: NSMenuItem) {
    let credits = NSAttributedString(
      string: Self.aboutPreamble + "\n\n" + wolf_ffi_font_license_notices().toString() + "\n"
        + wolf_ffi_library_license_notices().toString(),
      attributes: [
        .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize),
        .foregroundColor: NSColor.labelColor,
      ])
    NSApp.orderFrontStandardAboutPanel(options: [.credits: credits])
  }

  /// The OTHER open tabs (all live controllers EXCEPT `excluding`), as
  /// `(tabId, currentCwd)` pairs, a tab of another machine's cwd named with its machine — the
  /// command palette's "Switch to Window" candidate source. The current tab is excluded (it
  /// cannot switch to itself).
  func otherWindows(excluding: WolfWindowController) -> [(index: Int, cwd: String)] {
    controllers
      .filter { $0 !== excluding }
      .map {
        (
          index: $0.tabId,
          cwd: CwdTitleSeam.locatedDirectory($0.persistedCwd, machine: $0.tabCore.machine)
        )
      }
  }

  /// The live windows as `OpenFolderSeam` reads them: each tab's live directory and machine.
  private func liveFolderWindows() -> [OpenFolderSeam.LiveWindow] {
    liveGroups().map { group in
      OpenFolderSeam.LiveWindow(
        tabs: group.members.map(Self.liveTab), selected: group.selected?.tabId)
    }
  }

  /// `view`'s tab as `OpenFolderSeam` reads it.
  private static func liveTab(_ view: WolfWindowController) -> OpenFolderSeam.LiveTab {
    OpenFolderSeam.LiveTab(
      id: view.tabId, directory: view.persistedCwd, machine: view.tabCore.machine)
  }

  /// Open Folder, for every entry point: applies `specs/application-state.md` §6 to `path`,
  /// from `current`, the key window's view, `nil` when no Wolf window is key.
  ///
  /// `OpenFolderSeam.step` decides over every live tab of this machine. A focus raises the tab §4's
  /// rule picks; a fill replaces the empty current tab with the folder's tab (`folderTab`);
  /// otherwise a new window opens on it. The landed tab's core records the folder in the
  /// recent directories, since its Neovim starts there and core records no launch directory,
  /// and the landed tab's view is handed to `then`.
  ///
  /// A refusal shows in `current`'s toast, else the frontmost tab's. A session whose server
  /// speaks another version, unless `restarted`, is restarted first (`restartSession`), and the
  /// route runs again.
  func openFolder(
    _ path: String, from current: WolfWindowController?, restarted: Bool = false,
    then: ((WolfWindowController) -> Void)? = nil
  ) {
    guard metrics != nil, config != nil else { return }
    let directory = OpenFolderSeam.canonicalDirectory(path)
    let windows = liveFolderWindows()
    let current = current.flatMap { $0.isTornDown ? nil : $0 }
    let invoking = current.map(Self.liveTab)
    var failure = FolderFailure(message: RefusalSeam.folderNotOpened(directory))
    let landed: WolfWindowController?
    switch OpenFolderSeam.step(
      directory: directory, current: invoking, windows: windows, stacking: stacking)
    {
    case .focus(let tab):
      landed = controllers.first { $0.tabId == tab && !$0.isTornDown }
      landed?.raise()
    case .fill:
      switch current.map({ ($0, folderTab(at: directory)) }) {
      case .some((let empty, .success(let tab))): landed = fill(empty, with: tab)
      case .none: landed = nil
      case .some((_, .failure(let refused))):
        landed = nil
        failure = refused
      }
    case .newWindow:
      switch folderTab(at: directory) {
      case .success(let tab): landed = openWindow(tab)
      case .failure(let refused):
        landed = nil
        failure = refused
      }
    }
    guard let landed else {
      refuseOrRestart(failure, restarted: restarted, toast: current) {
        [weak self, weak current] in
        self?.openFolder(path, from: current, restarted: true, then: then)
      }
      return
    }
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    landed.tabCore.handle.record_recent_dir(directory)
    then?(landed)
  }

  /// What `wolf_ffi_remote_open` answered, read off the main thread.
  private struct RemoteOpened {
    let dir: String
    let session: String
    let fresh: Bool
    let error: String
  }

  /// Open Remote Folder (`specs/application-state.md#6-opening-a-folder`) of `path` on
  /// `machine`, from `current`, the key window's view, `nil` when no Wolf window is key.
  ///
  /// The machine's broker checks the path and finds or starts its session on a global queue,
  /// since it waits on `ssh`; the rest runs on the main thread. `OpenFolderSeam.step` decides
  /// over the tabs of that machine: a focus raises the tab, else a tab attached to the session
  /// fills the empty current tab or opens in a new window, restoring the session's tab unless it
  /// is new. The landed tab records the folder, with its machine, and is handed to `then`. A
  /// session whose server speaks another version is restarted first, as Open Folder's is.
  func openRemoteFolder(
    machine: String, path: String, from current: WolfWindowController?,
    then: ((WolfWindowController) -> Void)? = nil
  ) {
    guard metrics != nil, config != nil else { return }
    DispatchQueue.global(qos: .userInitiated).async { [weak self, weak current] in
      let answer = wolf_ffi_remote_open(machine, path)
      let opened = RemoteOpened(
        dir: answer.dir().toString(), session: answer.session().toString(),
        fresh: answer.fresh(), error: answer.error().toString())
      DispatchQueue.main.async {
        self?.landRemoteFolder(
          opened, machine: machine, path: path, from: current, restarted: false, then: then)
      }
    }
  }

  /// Open Remote Folder's main-thread half: lands `opened`, the folder `path` on `machine`, from
  /// `current`, and hands the landed tab to `then`, or refuses in the toast of `current`, else of
  /// the frontmost tab. A tab whose session's server speaks another version, unless `restarted`,
  /// restarts it and lands again.
  private func landRemoteFolder(
    _ opened: RemoteOpened, machine: String, path: String, from current: WolfWindowController?,
    restarted: Bool, then: ((WolfWindowController) -> Void)?
  ) {
    let current = current.flatMap { $0.isTornDown ? nil : $0 }
    let toast = current ?? frontmostView()
    guard !opened.session.isEmpty else {
      toast?.refuse(
        RefusalSeam.remoteFolderNotOpened(machine: machine, path: path, error: opened.error))
      return
    }
    let step = OpenFolderSeam.step(
      directory: opened.dir, machine: machine, current: current.map(Self.liveTab),
      windows: liveFolderWindows(), stacking: stacking)
    let located = CwdTitleSeam.locatedDirectory(opened.dir, machine: machine)
    var failure = FolderFailure(
      message: RefusalSeam.sessionNotOpened(located, error: "its tab has closed"))
    let landed: WolfWindowController?
    if case .focus(let tab) = step {
      landed = controllers.first { $0.tabId == tab && !$0.isTornDown }
      landed?.raise()
    } else {
      switch attachTabCore(session: opened.session, tabId: "", machine: machine) {
      case .success(let tabCore):
        let landing = FolderTab(
          tabCore: tabCore, restoredTab: opened.fresh ? nil : Self.sessionTab(tabCore),
          frame: nil)
        landed = step == .fill ? current.flatMap { fill($0, with: landing) } : openWindow(landing)
      case .failure(let refused):
        landed = nil
        failure = Self.attachFailed(
          refused, session: opened.session, machine: machine, dir: opened.dir)
      }
    }
    guard let landed else {
      refuseOrRestart(failure, restarted: restarted, toast: current) {
        [weak self, weak current] in
        self?.landRemoteFolder(
          opened, machine: machine, path: path, from: current, restarted: true, then: then)
      }
      return
    }
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    landed.tabCore.handle.record_recent_dir(opened.dir)
    then?(landed)
  }

  /// Open Remote Folder…: `controller`'s dialog, else one run modally, whose folder Open Remote
  /// Folder opens with no current tab.
  func presentOpenRemoteFolder(from controller: WolfWindowController?) {
    if let controller {
      controller.presentOpenRemoteFolderDialog()
      return
    }
    TextDialogs.askFolder(on: nil) { [weak self] folder in
      self?.openRemoteFolder(machine: folder.machine, path: folder.path, from: nil)
    }
  }

  // MARK: - Opening from outside Wolf (`specs/cli-and-file-open.md`)

  /// Finder's "Open With" and a drop on the Dock icon: each file URL is handled as a request
  /// with no `WOLF_SESSION_ID` (§7), through the same queue as the socket's requests.
  func application(_ application: NSApplication, open urls: [URL]) {
    for url in urls where url.isFileURL {
      openQueue.append(.open(FileOpenSeam.Request(wolf_ffi_open_item(url.path))))
    }
    handleOpenRequests()
  }

  /// Takes the socket's requests and commands into `openQueue`, then, once launched and while
  /// not quitting, handles every queued one in order against the live windows. An item whose
  /// command does not decode is dropped, which answers its command.
  func handleOpenRequests() {
    // Popped, so each request owns its item: iterating borrows, and the vec's drop ends waits.
    let items = wolf_ffi_open_drain()
    var popped: [FfiOpenItem] = []
    while let item = items.pop() { popped.append(item) }
    for item in popped.reversed() {
      switch FileOpenSeam.WindowCommandKind(ffi: item.command()) {
      case .open?: openQueue.append(.open(FileOpenSeam.Request(owning: item)))
      case .some: openQueue.append(.command(item))
      case nil: break
      }
    }
    guard isLaunched, !isTerminating else { return }
    while !openQueue.isEmpty {
      switch openQueue.removeFirst() {
      case .open(let request): performOpenRequest(request)
      case .command(let item): performWindowCommand(item)
      }
    }
  }

  /// Routes `request` through `FileOpenSeam` over the live tabs, the session each one's
  /// terminals carry and the stacking order, and acts on the route: raise, Open Folder, or a
  /// file into its tab. A request naming another machine routes through
  /// `FileOpenSeam.remoteRoute` and lands as Open Remote Folder does.
  private func performOpenRequest(_ request: FileOpenSeam.Request) {
    let live = controllers.filter { !$0.isTornDown }
    let windows = liveFolderWindows()
    func controller(_ tab: Int?) -> WolfWindowController? {
      tab.flatMap { id in live.first { $0.tabId == id } }
    }
    if !request.machine.isEmpty {
      let machine = request.machine
      switch FileOpenSeam.remoteRoute(request, windows: windows, stacking: stacking) {
      case nil:
        return
      case .openFolder(let directory, let current)?:
        openRemoteFolder(machine: machine, path: directory, from: controller(current))
      case .openFile(let file, let folder, let current)?:
        let wait = request.wait
        openRemoteFolder(machine: machine, path: folder, from: controller(current)) { view in
          view.openFile(file, wait: wait)
        }
      }
      return
    }
    var sessions: [Int: String] = [:]
    for controller in live where !controller.tabCore.terminalSessionId.isEmpty {
      sessions[controller.tabId] = controller.tabCore.terminalSessionId
    }
    switch FileOpenSeam.route(request, windows: windows, sessions: sessions, stacking: stacking) {
    case .activate(let current):
      if let view = controller(current) {
        view.raise()
      } else {
        NSApp.activate(ignoringOtherApps: true)
      }
    case .openFolder(let directory, let current):
      openFolder(directory, from: controller(current)) { $0.raise() }
    case .openFile(let file, let tab):
      controller(tab)?.openFile(file, wait: request.wait)
    case .openFileInProject(let file, let project, let current):
      openFolder(project, from: controller(current)) { $0.openFile(file, wait: request.wait) }
    }
  }

  // MARK: - Window and tab commands

  /// Carries out a window or tab command from `wolf` (`specs/wolf-command.md` §3) and answers it
  /// after a snapshot, so a `list-` or `get-` run after it sees the change. A `close-tab` whose
  /// Neovim checks the close is answered at that tab's teardown. A `new-window` or `new-tab`
  /// naming another machine goes to `performRemoteCommand`. One whose session's server speaks
  /// another version, unless `restarted`, restarts it and is carried out again (`answerFailure`).
  private func performWindowCommand(_ item: FfiOpenItem, restarted: Bool = false) {
    guard let kind = FileOpenSeam.WindowCommandKind(ffi: item.command()) else { return }
    if kind == .newWindow || kind == .newTab, !item.machine().toString().isEmpty {
      performRemoteCommand(item, kind: kind)
      return
    }
    let windowId = item.command_window().toString()
    let tabId = item.command_tab().toString()
    let refusal = "a tab has unsaved changes or its Neovim waits on you"
    switch kind {
    case .open:
      return
    case .newWindow:
      openCommandWindow(item, restarted: restarted)
    case .newTab:
      let groups = liveGroups()
      let group: LiveGroup?
      if windowId.isEmpty {
        group = stacking.order(groups.map { $0.members.map(\.tabId) }).first.map { groups[$0] }
      } else {
        guard let named = commandGroup(windowId, in: groups) else {
          item.answer_not_found("no window has ID \(windowId)")
          return
        }
        group = named
      }
      guard let from = group?.selected ?? group?.members.first else {
        openCommandWindow(item, restarted: restarted)
        return
      }
      let opened: WolfWindowController
      switch commandLanding(item) {
      case nil:
        guard let controller = makeNewTab(from: from) else {
          item.answer_refused(RefusalSeam.newTabNotOpened)
          return
        }
        opened = controller
      case .success(let landing)?:
        opened = addCommandTab(landing, to: from)
      case .failure(let failure)?:
        answerFailure(item, failure, restarted: restarted, over: from.nsWindow) {
          [weak self] in self?.performWindowCommand(item, restarted: true)
        }
        return
      }
      opened.raise()
      answerCommand(item, controller: opened, tab: true)
    case .closeWindow:
      guard let group = commandGroup(windowId, in: liveGroups()) else {
        item.answer_not_found("no window has ID \(windowId)")
        return
      }
      if closeGroup(Self.group(of: group.selectedWindow)) {
        snapshotNow()
        item.answer(windowId, "", "")
      } else {
        item.answer_refused(refusal)
      }
    case .closeTab:
      guard let controller = commandTab(tabId), let window = controller.nsWindow else {
        item.answer_not_found("no tab has ID \(tabId)")
        return
      }
      let id = tabGroupIds.id(of: window)
      switch controller.closeTabForCommand() {
      case .closed:
        snapshotNow()
        item.answer(id, tabId, "")
      case .closing:
        controller.answerOnClose(item, window: id)
      case .kept:
        item.answer_refused(refusal)
      }
    case .focusWindow:
      guard let group = commandGroup(windowId, in: liveGroups()) else {
        item.answer_not_found("no window has ID \(windowId)")
        return
      }
      (group.selected ?? group.members.first)?.raise()
      snapshotNow()
      item.answer(windowId, "", "")
    case .focusTab:
      guard let controller = commandTab(tabId), let window = controller.nsWindow else {
        item.answer_not_found("no tab has ID \(tabId)")
        return
      }
      if item.focus_window() {
        controller.raise()
      } else {
        window.tabGroup?.selectedWindow = window
      }
      answerCommand(item, controller: controller, tab: true)
    }
  }

  /// `new-window`'s window, raised, holding New Window's empty tab or the tab its `--session` or
  /// `--dir` attaches, or its refusal; a session of another version restarts unless `restarted`.
  private func openCommandWindow(_ item: FfiOpenItem, restarted: Bool) {
    let opened: WolfWindowController
    switch commandLanding(item) {
    case nil:
      guard let controller = makeNewWindow(originatingCwd: "") else {
        item.answer_refused(RefusalSeam.newWindowNotOpened)
        return
      }
      opened = controller
    case .success(let landing)?:
      guard let controller = openWindow(landing) else {
        item.answer_refused(RefusalSeam.newWindowNotOpened)
        return
      }
      refreshTabFocus()
      rebuildWindowMenu()
      scheduleStateSnapshot()
      opened = controller
    case .failure(let failure)?:
      answerFailure(item, failure, restarted: restarted, over: nil) { [weak self] in
        self?.performWindowCommand(item, restarted: true)
      }
      return
    }
    opened.raise()
    answerCommand(item, controller: opened, tab: true)
  }

  /// Answers `item` with `failure`: `not-found` when it names nothing, else `refused`. A failure
  /// that asks for a restart the command has not made (`RestartSeam.restarts`) restarts the
  /// session instead, asking in a sheet on `window`, app-modal when `nil`, then runs `again`, or
  /// answers `refused` with why not.
  private func answerFailure(
    _ item: FfiOpenItem, _ failure: FolderFailure, restarted: Bool = false,
    over window: NSWindow? = nil, again: (() -> Void)? = nil
  ) {
    if failure.notFound {
      item.answer_not_found(failure.message)
      return
    }
    guard
      let again, RestartSeam.restarts(otherVersion: failure.restart != nil, restarted: restarted),
      let target = failure.restart
    else {
      item.answer_refused(failure.message)
      return
    }
    restartSession(target, over: window) { refusal in
      guard let refusal else {
        again()
        return
      }
      item.answer_refused(refusal)
    }
  }

  /// A `new-window` or `new-tab` naming another machine: its broker finds the session `--session`
  /// names, starting a saved one in its listed directory, or checks `--dir` and finds or starts
  /// its session, on a global queue, since it waits on `ssh`; `landRemoteCommand` lands the tab
  /// on the main thread, after later queued items may have run.
  private func performRemoteCommand(_ item: FfiOpenItem, kind: FileOpenSeam.WindowCommandKind) {
    let machine = item.machine().toString()
    let session = item.command_session().toString()
    let dir = item.command_dir().toString()
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      let found = Self.findRemote(machine: machine, session: session, dir: dir)
      DispatchQueue.main.async {
        self?.landRemoteCommand(item, kind: kind, machine: machine, found: found, restarted: false)
      }
    }
  }

  /// `performRemoteCommand`'s broker step, off the main thread: the session and directory the
  /// tab attaches, or why there is none. A session the broker lists nowhere is not found.
  private static func findRemote(machine: String, session: String, dir: String)
    -> Result<RemoteOpened, FolderFailure>
  {
    guard !session.isEmpty else {
      let answer = wolf_ffi_remote_open(machine, dir)
      let opened = RemoteOpened(
        dir: answer.dir().toString(), session: answer.session().toString(),
        fresh: answer.fresh(), error: answer.error().toString())
      guard !opened.session.isEmpty else {
        return .failure(
          FolderFailure(
            message: RefusalSeam.remoteFolderNotOpened(
              machine: machine, path: dir, error: opened.error)))
      }
      return .success(opened)
    }
    let located = CwdTitleSeam.locatedDirectory(session, machine: machine)
    let listed = wolf_ffi_remote_running(machine, session)
    guard listed.reached() else {
      let error = listed.error().toString()
      return .failure(FolderFailure(message: RefusalSeam.sessionNotOpened(located, error: error)))
    }
    let listedDir = listed.dir().toString()
    guard !listedDir.isEmpty else {
      return .failure(
        FolderFailure(message: "no session has ID \(session) on \(machine)", notFound: true))
    }
    if !listed.running() {
      let ensured = wolf_ffi_remote_ensure(machine, session, listedDir)
      guard !ensured.session().toString().isEmpty else {
        let error = ensured.error().toString()
        return .failure(
          FolderFailure(message: RefusalSeam.sessionNotOpened(located, error: error)))
      }
    }
    return .success(RemoteOpened(dir: listedDir, session: session, fresh: false, error: ""))
  }

  /// `performRemoteCommand`'s main-thread half: attaches a tab to `found`'s session on
  /// `machine`, restoring the session's tab unless its folder is new, in a new window or beside
  /// the selected tab of the window the `new-tab` names, else the frontmost, then raises it and
  /// answers `item`. A session whose server speaks another version, unless `restarted`, is
  /// restarted, and the tab lands again.
  private func landRemoteCommand(
    _ item: FfiOpenItem, kind: FileOpenSeam.WindowCommandKind, machine: String,
    found: Result<RemoteOpened, FolderFailure>, restarted: Bool
  ) {
    let opened: RemoteOpened
    switch found {
    case .failure(let failure):
      answerFailure(item, failure)
      return
    case .success(let value):
      opened = value
    }
    let tabCore: TabCore
    switch attachTabCore(session: opened.session, tabId: "", machine: machine) {
    case .success(let attached):
      tabCore = attached
    case .failure(let refused):
      let failure = Self.attachFailed(
        refused, session: opened.session, machine: machine, dir: opened.dir)
      let window = kind == .newTab ? frontmostView()?.nsWindow : nil
      answerFailure(item, failure, restarted: restarted, over: window) { [weak self] in
        self?.landRemoteCommand(
          item, kind: kind, machine: machine, found: .success(opened), restarted: true)
      }
      return
    }
    let landing = FolderTab(
      tabCore: tabCore, restoredTab: opened.fresh ? nil : Self.sessionTab(tabCore), frame: nil)
    var from: WolfWindowController?
    if kind == .newTab {
      let windowId = item.command_window().toString()
      let groups = liveGroups()
      let group: LiveGroup?
      if windowId.isEmpty {
        group = stacking.order(groups.map { $0.members.map(\.tabId) }).first.map { groups[$0] }
      } else {
        guard let named = commandGroup(windowId, in: groups) else {
          tabCore.shutdown()
          item.answer_not_found("no window has ID \(windowId)")
          return
        }
        group = named
      }
      from = group?.selected ?? group?.members.first
    }
    let controller: WolfWindowController
    if let from {
      controller = addCommandTab(landing, to: from)
    } else {
      guard let opened = openWindow(landing) else {
        item.answer_refused(RefusalSeam.newWindowNotOpened)
        return
      }
      refreshTabFocus()
      rebuildWindowMenu()
      scheduleStateSnapshot()
      controller = opened
    }
    controller.raise()
    answerCommand(item, controller: controller, tab: true)
  }

  /// The tab a `new-window` or `new-tab` attaches (`specs/wolf-command.md` §3): `nil` for an
  /// empty tab; else the session `--session` names, started under its ID when it is saved, as
  /// the session picker starts it, or the directory `--dir` names, as Open Folder's steps 2 and
  /// 3 land it; or why it did not open. A session a folder tab runs inside the app is refused,
  /// and one neither running nor saved is not found. Neither focuses a tab already on the
  /// session.
  private func commandLanding(_ item: FfiOpenItem) -> Result<FolderTab, FolderFailure>? {
    let session = item.command_session().toString()
    if !session.isEmpty {
      if wolf_ffi_app_state_runs_inside(session) {
        return .failure(FolderFailure(message: RefusalSeam.sessionRunsInside(session)))
      }
      guard let listing = wolf_ffi_find_session(session) else {
        return .failure(FolderFailure(message: "no session has ID \(session)", notFound: true))
      }
      if !listing.running() {
        let dir = listing.dir().toString()
        let target = TabCore.wolfBinPath().map { wolf_ffi_session_ensure($0, session, dir) }
        guard let target, !target.session().toString().isEmpty else {
          let error = target?.error().toString() ?? ""
          return .failure(FolderFailure(message: RefusalSeam.sessionNotOpened(dir, error: error)))
        }
      }
      switch attachTabCore(session: session, tabId: "") {
      case .success(let tabCore):
        return .success(
          FolderTab(tabCore: tabCore, restoredTab: Self.sessionTab(tabCore), frame: nil))
      case .failure(let failure):
        return .failure(
          Self.attachFailed(failure, session: session, machine: "", dir: listing.dir().toString()))
      }
    }
    let directory = item.command_dir().toString()
    guard !directory.isEmpty else { return nil }
    return folderTab(at: OpenFolderSeam.canonicalDirectory(directory))
  }

  /// A new tab holding `landing`'s tab, `addTabbedWindow`-ed into `key`'s window group and
  /// selected, as `makeNewTab` adds an empty one.
  private func addCommandTab(_ landing: FolderTab, to key: WolfWindowController)
    -> WolfWindowController
  {
    let controller = makeController(
      tabId: mintTabId(), tabCore: landing.tabCore, restoredTab: landing.restoredTab,
      placement: .system, hasFolder: true)
    controller.build()
    if let keyWindow = key.nsWindow, let newWindow = controller.nsWindow {
      keyWindow.addTabbedWindow(newWindow, ordered: .above)
      newWindow.makeKeyAndOrderFront(nil)
    }
    controllers.append(controller)
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    return controller
  }

  /// Answers `item` after a snapshot with `controller`'s window ID, its tab ID when `tab`, and
  /// the session its tab attached, `""` for a tab whose server is the app's.
  private func answerCommand(_ item: FfiOpenItem, controller: WolfWindowController, tab: Bool) {
    snapshotNow()
    let window = controller.nsWindow.map { tabGroupIds.id(of: $0) } ?? ""
    item.answer(window, tab ? controller.tabCore.wolfTabId : "", controller.tabCore.sessionId)
  }

  /// The live group among `groups` whose window ID is `id`.
  private func commandGroup(_ id: String, in groups: [LiveGroup]) -> LiveGroup? {
    groups.first { tabGroupIds.id(of: $0.selectedWindow) == id }
  }

  /// The live tab whose tab ID is `id`.
  private func commandTab(_ id: String) -> WolfWindowController? {
    controllers.first { !$0.isTornDown && $0.tabCore.wolfTabId == id }
  }

  // MARK: - Install and Uninstall `wolf` Command (§1)

  /// Where Install `wolf` Command puts the link.
  private static let commandLinkPath = "/usr/local/bin/wolf"

  /// Wolf > Install wolf Command: links `/usr/local/bin/wolf` to the bundled binary, asking for
  /// administrator rights when needed, and reports the outcome in an alert.
  @objc func installCommandMenuItem(_ sender: NSMenuItem) {
    guard let resources = Bundle.main.resourcePath else {
      showCommandAlert("The wolf command could not be found in Wolf.app.", detail: "")
      return
    }
    let bundled = resources + "/bin/wolf"
    guard FileManager.default.isExecutableFile(atPath: bundled) else {
      showCommandAlert("The wolf command could not be found in Wolf.app.", detail: bundled)
      return
    }
    showCommandOutcome(
      CommandInstallSeam.install(
        linkPath: Self.commandLinkPath, bundled: bundled, runPrivileged: Self.runPrivileged))
  }

  /// Wolf > Uninstall wolf Command: removes `/usr/local/bin/wolf` when it is Wolf's link, and
  /// reports the outcome in an alert.
  @objc func uninstallCommandMenuItem(_ sender: NSMenuItem) {
    showCommandOutcome(
      CommandInstallSeam.uninstall(
        linkPath: Self.commandLinkPath, runPrivileged: Self.runPrivileged))
  }

  /// Runs `source` as an AppleScript, which prompts for an administrator's password; whether it
  /// ran without error, a cancelled prompt included.
  private static func runPrivileged(_ source: String) -> Bool {
    guard let script = NSAppleScript(source: source) else { return false }
    var error: NSDictionary?
    script.executeAndReturnError(&error)
    return error == nil
  }

  /// Reports an install or uninstall outcome in an alert.
  private func showCommandOutcome(_ outcome: CommandInstallSeam.Outcome) {
    switch outcome {
    case .installed:
      showCommandAlert(
        "The wolf command is installed.", detail: "\(Self.commandLinkPath) runs Wolf's command.")
    case .alreadyInstalled:
      showCommandAlert("The wolf command is already installed.", detail: Self.commandLinkPath)
    case .removed:
      showCommandAlert("The wolf command is uninstalled.", detail: Self.commandLinkPath)
    case .nothingToRemove:
      showCommandAlert("The wolf command is not installed.", detail: Self.commandLinkPath)
    case .refused(let what):
      showCommandAlert("Wolf left \(Self.commandLinkPath) alone.", detail: what)
    case .failed(let why):
      showCommandAlert("The wolf command could not be changed.", detail: why)
    }
  }

  private func showCommandAlert(_ message: String, detail: String) {
    let alert = NSAlert()
    alert.messageText = message
    alert.informativeText = detail
    alert.runModal()
  }

  /// Opens `landing`'s tab at `empty`'s position in its window, selects it, then closes `empty`
  /// (§6). The stored frame applies only when `empty` was its window's only tab. `nil`, with
  /// `empty` kept and `landing`'s core shut down, when `empty` has no window.
  ///
  /// A replacement rather than a chdir of the empty tab's Neovim: core's cwd moves only when
  /// Neovim reports it, so a rebuild racing the chdir would start its shells in the old
  /// directory, and a snapshot between the two would write the empty tab over the project state.
  private func fill(_ empty: WolfWindowController, with landing: FolderTab)
    -> WolfWindowController?
  {
    guard let emptyWindow = empty.nsWindow else {
      landing.tabCore.shutdown()
      return nil
    }
    let windowTabs = emptyWindow.tabGroup?.windows.count ?? 1
    let controller = makeController(
      tabId: mintTabId(), tabCore: landing.tabCore, restoredTab: landing.restoredTab,
      placement: .system, hasFolder: true, newTabSidebar: empty.newTabSidebar)
    controller.build()
    if let newWindow = controller.nsWindow {
      emptyWindow.addTabbedWindow(newWindow, ordered: .above)
      if let frame = OpenFolderSeam.fillFrame(
        stored: landing.frame, windowTabs: windowTabs,
        screenVisibleFrames: NSScreen.screens.map(\.visibleFrame))
      {
        newWindow.setFrame(frame, display: true)
      }
      newWindow.makeKeyAndOrderFront(nil)
    }
    controllers.append(controller)
    // Deferred: the dialog calls in from the empty window's own sheet completion.
    DispatchQueue.main.async { emptyWindow.close() }
    return controller
  }

  /// §6 step 2 or 3 in a new window holding `landing`'s tab, at its stored frame when that
  /// intersects a screen, else as `newWindowPlacement` places a new window.
  private func openWindow(_ landing: FolderTab) -> WolfWindowController? {
    let placement = newWindowPlacement(stored: landing.frame)
    let controller = makeController(
      tabId: mintTabId(), tabCore: landing.tabCore, restoredTab: landing.restoredTab,
      placement: placement, hasFolder: true)
    controller.build()
    controllers.append(controller)
    return controller
  }

  /// What Open Folder lands on a directory: the tab's core, the tab it restores, and the stored
  /// frame of the directory's project state.
  private struct FolderTab {
    let tabCore: TabCore
    let restoredTab: RestoredTabState?
    let frame: CGRect?
  }

  /// Why Open Folder landed nothing, as the toast says it, or why a command's tab did not open.
  private struct FolderFailure: Error {
    let message: String
    /// Whether the command names nothing there is, which it answers `not-found`.
    var notFound = false
    /// The session to restart, when the tab's attach met a server of another version.
    var restart: RestartTarget? = nil
  }

  /// The tab Open Folder lands on `directory` (`specs/application-state.md#6-opening-a-folder`).
  /// It reads the directory's project state first, since a new session's server writes it
  /// from its own first capture. When the app does not attach sessions, its core runs in a
  /// server inside the app and opens the project state's tab, or a fresh one. In attach mode it
  /// attaches to the directory's session, the running one, else the saved one started under its
  /// ID, whose server restored its tab, else a new one, which opens the project state's tab as a
  /// served tab does.
  private func folderTab(at directory: String) -> Result<FolderTab, FolderFailure> {
    let project = WindowStateCodec.loadProject(wolf_ffi_app_state_project_state(directory))
    let stored = Self.restoredTab(project, at: directory)
    guard TabCore.attachesSessions, let wolf = TabCore.wolfBinPath() else {
      guard let tabCore = startTabCore(launchCwd: directory) else {
        return .failure(FolderFailure(message: RefusalSeam.folderNotOpened(directory)))
      }
      return .success(FolderTab(tabCore: tabCore, restoredTab: stored, frame: project?.frame))
    }
    let target = wolf_ffi_session_open(wolf, directory)
    let session = target.session().toString()
    guard !session.isEmpty else {
      return .failure(
        FolderFailure(
          message: RefusalSeam.sessionNotOpened(directory, error: target.error().toString())))
    }
    let tabCore: TabCore
    switch attachTabCore(session: session, tabId: "") {
    case .success(let attached):
      tabCore = attached
    case .failure(let failure):
      return .failure(Self.attachFailed(failure, session: session, machine: "", dir: directory))
    }
    let restoredTab = target.fresh() ? stored : Self.sessionTab(tabCore)
    return .success(FolderTab(tabCore: tabCore, restoredTab: restoredTab, frame: project?.frame))
  }

  /// The restored tab a project state opens as, on `directory`; `nil` with no project state.
  private static func restoredTab(
    _ project: WindowStateCodec.LoadedProject?, at directory: String
  ) -> RestoredTabState? {
    guard let project else { return nil }
    let saved = project.tab.saved
    return RestoredTabState(
      saved: RestoreSeam.SavedTab(
        cwd: directory, sidebarVisible: saved.sidebarVisible, layout: saved.layout,
        focused: saved.focused, sidebar: saved.sidebar, drawer: saved.drawer),
      tab: project.tab.tab, rebuild: project.tab.rebuild)
  }

  /// The session picker's choice of `row`, from `view`: raises the tab that shows its session,
  /// else attaches to it, starting it when no server runs it, filling `view` when it is empty,
  /// else in a new window. A session whose server speaks another version, unless `restarted`,
  /// is restarted and the choice runs again, in a new window when `view` is gone meanwhile.
  func openSession(
    _ row: SessionPickerSeam.Row, from view: WolfWindowController, restarted: Bool = false
  ) {
    var openTabs: [String: Int] = [:]
    for controller in controllers where !controller.isTornDown {
      let session = controller.tabCore.sessionId
      if !session.isEmpty { openTabs[session] = controller.tabId }
    }
    switch SessionPickerSeam.activation(row, openTabs: openTabs) {
    case .raise(let tab):
      raiseWindow(tabId: tab)
    case .open(let session):
      if !session.running {
        let target = TabCore.wolfBinPath().map {
          wolf_ffi_session_ensure($0, session.id, session.dir)
        }
        guard let target, !target.session().toString().isEmpty else {
          let error = target?.error().toString() ?? ""
          view.refuse(RefusalSeam.sessionNotOpened(session.dir, error: error))
          return
        }
      }
      let tabCore: TabCore
      switch attachTabCore(session: session.id, tabId: "") {
      case .success(let attached):
        tabCore = attached
      case .failure(let failure):
        let refused = Self.attachFailed(failure, session: session.id, machine: "", dir: session.dir)
        refuseOrRestart(refused, restarted: restarted, toast: view) { [weak self] in
          self?.openSession(row, from: view, restarted: true)
        }
        return
      }
      let landing = FolderTab(
        tabCore: tabCore, restoredTab: Self.sessionTab(tabCore), frame: nil)
      let fills = !view.hasFolder && !view.isTornDown
      guard (fills ? fill(view, with: landing) : openWindow(landing)) != nil else {
        return
      }
      refreshTabFocus()
      rebuildWindowMenu()
      scheduleStateSnapshot()
    }
  }

  /// A lost connection's reconnect (`specs/sessions.md#the-client`): while the session's server
  /// runs, a new tab attaches to it in `tabCore`'s place, retried after
  /// `AttachSeam.retryDelay(attempt:)` when the attach fails; once no server runs it the overlay
  /// offers to start the session again, and so it does once `AttachSeam.givesUp(attempt:)`. A
  /// tab with no session, whose server was the app's, offers it at once. A tab of another
  /// machine asks its broker whether a server runs the session (`reconnectRemote`). A server of
  /// another version is no dropped link: `reattach` restarts its session once, and no attempt
  /// follows.
  func reconnect(_ tabCore: TabCore, attempt: Int) {
    guard isLive(tabCore) else { return }
    if AttachSeam.givesUp(attempt: attempt) {
      tabCore.showReconnectFailed()
      return
    }
    guard !tabCore.sessionId.isEmpty else {
      tabCore.showServerGone()
      return
    }
    guard tabCore.machine.isEmpty else {
      reconnectRemote(tabCore, attempt: attempt)
      return
    }
    guard wolf_ffi_session_running(tabCore.sessionId) else {
      tabCore.showServerGone()
      return
    }
    if reattach(tabCore, coldStart: false) != .failed { return }
    retryReconnect(tabCore, attempt: attempt)
  }

  /// `reconnect`'s attempt `attempt` for a tab of another machine: its broker is asked on a
  /// global queue, since it waits on `ssh`, and its answer is acted on in the main thread while
  /// the tab is live. A session no server runs offers Start Again; a running one is reattached;
  /// a broker that cannot be reached, or an attach that fails, schedules the next attempt.
  private func reconnectRemote(_ tabCore: TabCore, attempt: Int) {
    let machine = tabCore.machine
    let session = tabCore.sessionId
    DispatchQueue.global(qos: .userInitiated).async { [weak self, weak tabCore] in
      let answer = wolf_ffi_remote_running(machine, session)
      let reached = answer.reached()
      let running = answer.running()
      DispatchQueue.main.async {
        guard let self, let tabCore, self.isLive(tabCore) else { return }
        if reached, !running {
          tabCore.showServerGone()
        } else if !reached || self.reattach(tabCore, coldStart: false) == .failed {
          self.retryReconnect(tabCore, attempt: attempt)
        }
      }
    }
  }

  /// Schedules `reconnect`'s attempt after `attempt`, `AttachSeam.retryDelay(attempt:)` from now.
  private func retryReconnect(_ tabCore: TabCore, attempt: Int) {
    let delay = AttachSeam.retryDelay(attempt: attempt)
    DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self, weak tabCore] in
      guard let self, let tabCore else { return }
      self.reconnect(tabCore, attempt: attempt + 1)
    }
  }

  /// Whether `tabCore`'s tab is open and not torn down.
  private func isLive(_ tabCore: TabCore) -> Bool {
    controllers.contains { $0.tabCore === tabCore && !$0.isTornDown }
  }

  /// Replaces `tabCore`'s tab, at its place in its window, with a new tab on the same session
  /// and tab ID, which restores its sidebar from the session's tab; `coldStart` starts the
  /// session first when no server runs it. A tab with no session is replaced by a fresh empty
  /// tab. Replacing the tab, rather than its core, restarts the searches that ran on the old
  /// client. An attach that fails refuses in the old tab, whose lost link shows no toast, and
  /// answers `.failed`.
  ///
  /// A tab of another machine attaches through its broker. Its `coldStart` asks the broker to
  /// start the session on a global queue, since it waits on `ssh`, and reattaches on the main
  /// thread once it answers, refusing in the toast when it did not start; the call itself
  /// answers `.pending`.
  ///
  /// A server of another version, unless `restarted`, has its session restarted
  /// (`restartSession`) and answers `.pending`: the tab then reattaches once, showing the
  /// reconnect failed when that fails, or shows `.otherVersion` when the restart opened nothing,
  /// refusing with why.
  @discardableResult
  func reattach(_ tabCore: TabCore, coldStart: Bool, restarted: Bool = false) -> Reattached {
    guard
      let old = controllers.first(where: { $0.tabCore === tabCore && !$0.isTornDown }),
      let oldWindow = old.nsWindow
    else { return .failed }
    let session = tabCore.sessionId
    let machine = tabCore.machine
    if coldStart, !session.isEmpty, !machine.isEmpty {
      let dir = tabCore.launchCwd
      DispatchQueue.global(qos: .userInitiated).async { [weak self, weak tabCore, weak old] in
        let answer = wolf_ffi_remote_ensure(machine, session, dir)
        let started = !answer.session().toString().isEmpty
        let error = answer.error().toString()
        DispatchQueue.main.async {
          guard let self, let tabCore else { return }
          guard started else {
            let located = CwdTitleSeam.locatedDirectory(dir, machine: machine)
            old?.refuse(RefusalSeam.sessionNotOpened(located, error: error))
            return
          }
          self.reattach(tabCore, coldStart: false)
        }
      }
      return .pending
    }
    let replacement: TabCore?
    var restoredTab: RestoredTabState?
    if session.isEmpty {
      replacement = startTabCore(launchCwd: homeDir())
    } else {
      if coldStart {
        let target = TabCore.wolfBinPath().map {
          wolf_ffi_session_ensure($0, session, tabCore.launchCwd)
        }
        guard let target, !target.session().toString().isEmpty else {
          let error = target?.error().toString() ?? ""
          old.refuse(RefusalSeam.sessionNotOpened(tabCore.launchCwd, error: error))
          return .failed
        }
      }
      switch attachTabCore(session: session, tabId: tabCore.wolfTabId, machine: machine) {
      case .success(let attached):
        replacement = attached
        restoredTab = Self.sessionTab(attached)
      case .failure(let failure):
        let refused = Self.attachFailed(
          failure, session: session, machine: machine, dir: tabCore.launchCwd)
        guard
          RestartSeam.restarts(otherVersion: refused.restart != nil, restarted: restarted),
          let target = refused.restart
        else {
          old.refuse(refused.message)
          return .failed
        }
        restartSession(target, over: oldWindow) { [weak self, weak tabCore, weak old] refusal in
          guard let self, let tabCore else { return }
          guard let refusal else {
            if self.reattach(tabCore, coldStart: false, restarted: true) == .failed {
              tabCore.showReconnectFailed()
            }
            return
          }
          tabCore.showOtherVersion()
          old?.refuse(refusal)
        }
        return .pending
      }
    }
    guard let replacement else { return .failed }
    let controller = makeController(
      tabId: mintTabId(), tabCore: replacement, restoredTab: restoredTab, placement: .system,
      hasFolder: !session.isEmpty, newTabSidebar: old.newTabSidebar)
    controller.build()
    if let newWindow = controller.nsWindow {
      oldWindow.addTabbedWindow(newWindow, ordered: .above)
      newWindow.makeKeyAndOrderFront(nil)
    }
    controllers.append(controller)
    DispatchQueue.main.async { oldWindow.close() }
    refreshTabFocus()
    rebuildWindowMenu()
    scheduleStateSnapshot()
    return .replaced
  }

  /// What `reattach` did with a lost tab.
  enum Reattached {
    /// A tab on the session replaced it.
    case replaced
    /// A broker's start or a restart runs off the main thread, and the tab is replaced or told
    /// why not once it answers.
    case pending
    /// No tab replaced it.
    case failed
  }

  /// Sessions…: `controller`'s session picker, else the first tab's.
  func presentSessionPicker(from controller: WolfWindowController?) {
    (controller ?? controllers.first)?.openSessionPicker()
  }

  /// Raises the tab whose `tabId` equals `tabId` (the palette's "Switch to
  /// Window" action). A no-op when no such tab is open.
  func raiseWindow(tabId: Int) {
    controllers.first { $0.tabId == tabId }?.raise()
  }

  /// Schedules a throttled whole-tree state snapshot (`snapshotCoalescer`): a burst
  /// of triggers collapses into a single tree walk + commit, and the store skips a
  /// tree identical to the last. Every Alive render-wake pass routes here, as do geometry,
  /// sidebar, cwd, tab open/close and tear-off/merge changes.
  func scheduleStateSnapshot() {
    snapshotCoalescer.request()
  }

  /// Groups the view closes of one runloop turn (`SessionSeam.CloseBurst`); a keep
  /// commits the tree read at the burst's first close.
  private lazy var closeBurst = SessionSeam.CloseBurst<[WindowStateCodec.Window]?>(
    scheduleEnd: { DispatchQueue.main.async(execute: $0) },
    read: { [weak self] in self?.gatherTree() },
    commit: { [weak self] windows in
      if let windows { self?.commitTree(windows) }
    })

  /// What closing `view` commits, asked by its `teardown` while it still counts as
  /// live. Closing the last live view quits the app, so it commits synchronously,
  /// before returning, the tree read at the burst's first close. Only the tabs that
  /// close in one turn burst together, those whose `windowShouldClose` answers yes at
  /// once: a live tab closes on its own `close_tab`, in a turn of its own.
  ///
  /// Outside a quit it first captures every live tab of the closing view's group, so the
  /// burst's read carries the cursors (§4). A drop then writes at once, while the closing
  /// view still counts, so its directory's project state keeps the capture.
  func closeCommit(for view: WolfWindowController) -> SessionSeam.CloseCommit {
    if !isTerminating, let window = view.nsWindow {
      let group = window.tabGroup?.windows ?? [window]
      for controller in controllers where !controller.isTornDown {
        if group.contains(where: { controller.owns($0) }) { controller.captureViewports() }
      }
    }
    let others = controllers.filter { $0 !== view && !$0.isTornDown }.count
    let decision = closeBurst.close(terminating: isTerminating, otherLiveViews: others)
    if decision == .dropSubtree { snapshotNow() }
    return decision
  }

  /// Walks the live window/tab tree and submits it to the window state, when
  /// `gatherTree()` answers a tree.
  func snapshotNow() {
    // A tab torn off into a new group keeps its main window, so no focus refresh reports it.
    reportFocusedWindow()
    if let windows = gatherTree() { commitTree(windows) }
  }

  /// Walks the live window/tab tree into the windows a commit writes. Only views that are not torn
  /// down count. Windows are grouped by their native tab group (a solo window is its own group);
  /// tab order comes from `tabGroup.windows`. Each group's frame is its selected tab's normal
  /// frame, else any member's, else the selected window's frame. Every tab hands its core its
  /// folder flag and sidebar (`pushTabState()`) and is named by its core's tab ID, since each core
  /// posts its own tab. Each window carries its tab group's ID (`TabGroupIds`), and
  /// `SessionSeam.windowState` orders the windows by the stacking order and merges `orphanWindows`
  /// in. `SessionSeam.committedWindows` decides whether anything is committed at all: `nil` commits
  /// nothing.
  private func gatherTree() -> [WindowStateCodec.Window]? {
    let gathered = liveGroups().map { group in
      SessionSeam.LiveWindow(
        id: tabGroupIds.id(of: group.selectedWindow),
        frame: group.normalFrame ?? group.selectedWindow.frame,
        tabs: group.members.map { member in
          member.pushTabState()
          return SessionSeam.LiveTab(id: member.tabId, wolfTabId: member.tabCore.wolfTabId)
        },
        selected: group.selected?.tabId)
    }
    return SessionSeam.committedWindows(
      liveViews: controllers.filter { !$0.isTornDown }.count,
      windows: SessionSeam.windowState(live: gathered, stacking: stacking, orphans: orphanWindows))
  }

  /// One live OS window: its views in tab order, its selected view and its selected window.
  private struct LiveGroup {
    let members: [WolfWindowController]
    let selected: WolfWindowController?
    let selectedWindow: NSWindow

    /// The selected view's recorded normal frame, else any member's.
    var normalFrame: CGRect? {
      selected?.normalFrame ?? members.lazy.compactMap(\.normalFrame).first
    }
  }

  /// Where a new window opens (`specs/application-state.md` §7): at `stored` when it intersects
  /// a screen, else at the active window's normal size cascaded from it, else as AppKit places
  /// it. The active window is the stacking order's first, never the key one. Called before the
  /// new controller builds, since `build()` makes the new window main.
  private func newWindowPlacement(stored: CGRect?) -> WindowPlacement {
    let groups = liveGroups()
    let active = stacking.order(groups.map { $0.members.map(\.tabId) }).first.map { groups[$0] }
    let window = active.map { group in
      StateSeam.ActiveWindow(
        normalFrame: group.normalFrame, frame: group.selectedWindow.frame,
        zoomed: group.selectedWindow.isZoomed,
        fullScreen: group.selectedWindow.styleMask.contains(.fullScreen))
    }
    switch StateSeam.newWindowFrame(
      stored: stored, active: window, screenVisibleFrames: NSScreen.screens.map(\.visibleFrame))
    {
    case .stored(let frame):
      return .frame(frame)
    case .cascaded(let topLeft, let size):
      return .cascaded(topLeft: topLeft, size: size)
    case .system:
      return .system
    }
  }

  /// The live views that are not torn down, grouped by their native tab group (a solo window is
  /// its own group), each group's members in `tabGroup.windows` order.
  private func liveGroups() -> [LiveGroup] {
    let live = controllers.filter { !$0.isTornDown }
    var groups: [LiveGroup] = []
    var seenGroups = Set<ObjectIdentifier>()
    for controller in live {
      guard let window = controller.nsWindow else { continue }
      let groupWindows: [NSWindow]
      if let tabGroup = window.tabGroup {
        guard seenGroups.insert(ObjectIdentifier(tabGroup)).inserted else { continue }
        groupWindows = tabGroup.windows
      } else {
        groupWindows = [window]
      }
      let members = groupWindows.compactMap { tabWindow in live.first { $0.owns(tabWindow) } }
      let selectedWindow = window.tabGroup?.selectedWindow ?? window
      groups.append(
        LiveGroup(
          members: members, selected: members.first { $0.owns(selectedWindow) },
          selectedWindow: selectedWindow))
    }
    return groups
  }

  /// Submits `windows` to the window state (`WindowStateCodec.submit`).
  private func commitTree(_ windows: [WindowStateCodec.Window]) {
    WindowStateCodec.submit(windows)
  }

  /// `NSMenuDelegate`: rebuilds a dynamic submenu just before it opens, reading
  /// from the key window's controller (falling back to the first controller when no
  /// Wolf window is key). Dispatches on menu IDENTITY; any other menu is ignored.
  ///
  /// * Open Recent -> every machine's recent folders.
  /// * History -> the ACTIVE pane's navigation rows (newest-first, ≤10 distinct,
  ///   one checkmark), pulled fresh from core on every open.
  func menuNeedsUpdate(_ menu: NSMenu) {
    let source = controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first
    if menu === openRecentMenu {
      recentFolders = wolf_ffi_recent_folders().map {
        (machine: $0.machine().toString(), path: $0.path().toString())
      }
      AppMenu.rebuildOpenRecentMenu(menu, folders: recentFolders, target: self)
      return
    }
    if menu === historyMenu {
      AppMenu.rebuildHistoryMenu(menu, rows: source?.historyRows() ?? [], target: self)
    }
  }

  /// History > Back: moves the key window's ACTIVE pane one entry back.
  @objc func historyBackMenuItem(_ sender: NSMenuItem) {
    let target = controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first
    target?.historyBack()
  }

  /// History > Forward: moves the key window's ACTIVE pane one entry forward.
  @objc func historyForwardMenuItem(_ sender: NSMenuItem) {
    let target = controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first
    target?.historyForward()
  }

  /// A dynamic History row: jumps the key window's ACTIVE pane to the STACK index
  /// carried in the item's `tag`.
  ///
  /// That `tag` is a stack index, NOT a `command_kind` discriminant — this distinct
  /// selector is what keeps it unambiguous. Clicking the CHECKMARKED row is a true
  /// no-op: its tag is the cursor's own index, which core rejects.
  @objc func historyJumpMenuItem(_ sender: NSMenuItem) {
    let target = controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first
    target?.historyJump(index: sender.tag)
  }

  /// The dynamic Open Recent item action: Open Folder (`openFolder(_:from:restarted:then:)`), or
  /// Open Remote Folder for another machine's, by `PaletteSeam.recentOpen(machine:path:)`, on the
  /// recent folder at the item's `tag` (an index into the `recentFolders` snapshot captured in
  /// `menuNeedsUpdate`), from the key window's view. Out-of-range tags are ignored.
  @objc func openRecentMenuItem(_ sender: NSMenuItem) {
    guard sender.tag >= 0, sender.tag < recentFolders.count else { return }
    let folder = recentFolders[sender.tag]
    let key = controllers.first { $0.owns(effectiveKeyWindow) }
    switch PaletteSeam.recentOpen(machine: folder.machine, path: folder.path) {
    case .folder(let path):
      openFolder(path, from: key)
    case .remoteFolder(let machine, let path):
      openRemoteFolder(machine: machine, path: path, from: key)
    }
  }

  /// Notified by a controller when its live cwd changed (its Window-menu title
  /// is the full cwd path), rebuilding the dynamic Window menu.
  func windowCwdDidChange(_ controller: WolfWindowController) {
    rebuildWindowMenu()
  }

  /// Menu validation. Two groups of front-end-only items (they carry no
  /// `command_kind` tag) are evaluated FIRST, before the
  /// `handleCommandMenuItem` guard:
  ///
  /// 1. The three **History** branches — Back / Forward are enabled from the
  ///    active pane's stack (`historyCanBack` / `historyCanForward`), and a
  ///    dynamic jump row is always enabled (the checkmarked one is a core-side
  ///    no-op).
  /// 2. The **sidebar** branch — Project / Search set their checkmark from the
  ///    pure `SidebarMenuSeam` (checked only when the sidebar is visible AND
  ///    showing that panel) and ALWAYS return `true`, since choosing either
  ///    while the sidebar is hidden reveals it.
  ///
  /// For tagged Wolf commands it then answers as `validateCommandItem(_:keyController:)` does
  /// over the key window's controller.
  func validateMenuItem(_ item: NSMenuItem) -> Bool {
    // History items carry no `command_kind` tag, so validate them before the guard. Keep the
    // `?? controllers.first` fallback: without it Back/Forward grey out when no Wolf window is key.
    switch item.action {
    case #selector(historyBackMenuItem(_:)):
      let target = controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first
      return target?.historyCanBack ?? false
    case #selector(historyForwardMenuItem(_:)):
      let target = controllers.first { $0.owns(effectiveKeyWindow) } ?? controllers.first
      return target?.historyCanForward ?? false
    case #selector(historyJumpMenuItem(_:)):
      return true
    default:
      break
    }
    if item.action == #selector(showProjectTreeMenuItem(_:))
      || item.action == #selector(showSearchMenuItem(_:))
    {
      let c = controllers.first { $0.owns(effectiveKeyWindow) }
      let panel: SidebarPanel =
        item.action == #selector(showProjectTreeMenuItem(_:)) ? .tree : .search
      item.state =
        SidebarMenuSeam.isChecked(
          sidebarVisible: c?.sidebarVisible ?? false, current: c?.sidebarPanel, item: panel)
        ? .on : .off
      // Always enabled — choosing either while the sidebar is hidden reveals it.
      return true
    }
    guard item.action == #selector(handleCommandMenuItem(_:)) else { return true }
    return validateCommandItem(
      item, keyController: controllers.first { $0.owns(effectiveKeyWindow) })
  }

  /// `validateMenuItem(_:)`'s answer for `item`, which carries a `command_kind` tag, over
  /// `keyController`, the key window's controller, `nil` when no Wolf window is key. It disables
  /// Copy unless the window has something to copy from EITHER source — its active pane's page
  /// holds a non-empty selection, or the window is in visual mode — Preview and Preview in
  /// Another Pane unless its active buffer is Markdown, and Edit, Edit in Place and Edit in
  /// Another Pane by the kind of its active pane, through `PaneModeSeam`. It sets Use full
  /// width's checkmark, and every other item stays enabled.
  func validateCommandItem(_ item: NSMenuItem, keyController: MenuValidationReads?) -> Bool {
    let kind = CommandKind(ffi: UInt8(truncatingIfNeeded: item.tag))
    switch kind {
    case .copy:
      // Both Copy sources, via the decision `copy()` also uses; `isVisualMode` alone would grey the
      // item out over a live preview selection.
      return keyController?.canCopy ?? false
    case .preview:
      return keyController?.isMarkdownActive ?? false
    case .edit:
      return PaneModeSeam.offersEdit(
        previewActive: keyController?.isPreviewActive ?? false,
        editsInPlace: keyController?.activePaneEditsInPlace ?? false)
    case .previewInOtherPane:
      return keyController?.isMarkdownActive ?? false
    case .editInOtherPane:
      return PaneModeSeam.offersEditInOtherPane(
        previewActive: keyController?.isPreviewActive ?? false,
        editsInPlace: keyController?.activePaneEditsInPlace ?? false)
    case .fullWidth:
      // ALWAYS enabled; only the checkmark tracks the active buffer's
      // full-width state.
      item.state = (keyController?.isFullWidthActive ?? false) ? .on : .off
      return true
    case .editInPlace:
      return PaneModeSeam.offersEditInPlace(
        previewActive: keyController?.isPreviewActive ?? false,
        markdownActive: keyController?.isMarkdownActive ?? false,
        editsInPlace: keyController?.activePaneEditsInPlace ?? false)
    default:
      return true
    }
  }

  /// Builds a tab's controller owning `tabCore`, wired to this coordinator and the
  /// shared metrics/config.
  private func makeController(
    tabId: Int, tabCore: TabCore, restoredTab: RestoredTabState?, placement: WindowPlacement,
    hasFolder: Bool, newTabSidebar: Bool? = nil
  ) -> WolfWindowController {
    // `metrics` / `config` are set in `applicationDidFinishLaunching` before
    // any controller is built.
    let controller = WolfWindowController(
      tabId: tabId,
      tabCore: tabCore,
      restoredTab: restoredTab,
      placement: placement,
      hasFolder: hasFolder,
      newTabSidebar: newTabSidebar,
      metrics: metrics!,
      config: config!
    )
    controller.coordinator = self
    return controller
  }

  /// Shows a fatal alert when the core fails to start, then terminates.
  private func presentStartupFailureAndQuit() {
    let alert = NSAlert()
    alert.messageText = "Wolf could not start its editor engine."
    alert.informativeText =
      "Starting the embedded Neovim failed. The app bundles its own Neovim; "
      + "if you set WOLF_NVIM_BIN, ensure it points at a valid Neovim binary."
    alert.alertStyle = .critical
    alert.runModal()
    NSApp.terminate(nil)
  }
}

extension Array {
  /// Bounds-checked subscript: the element at `index`, or `nil` when out of
  /// range (used by Phase-B assembly to look a saved group up by index).
  subscript(safe index: Int) -> Element? {
    indices.contains(index) ? self[index] : nil
  }
}

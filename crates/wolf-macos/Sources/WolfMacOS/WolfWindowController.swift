// Owns one top-level window's stack: core binding, window, panes, sidebar, pickers.

import AppKit
import Foundation
import WolfFFI
import WolfKeyMap

/// One saved tab as the launch restores it, read out of the window state at launch, or a
/// session's tab as its server holds it. Each tab is its own captive Neovim.
struct RestoredTabState {
  /// The tab as saved, which the view restores its sidebar from.
  let saved: RestoreSeam.SavedTab
  /// The tab as saved on the bridge, which the tab's core writes until it captures its own.
  let tab: FfiAppTab
  /// The restored tab to rebuild, `nil` for one with no root or no folder.
  let rebuild: WindowStateCodec.Rebuild?
  /// Whether `build()` seeds the core with `tab` and rebuilds it: `false` for a tab attached to a
  /// session its server restored, whose view restores only its sidebar.
  var seeds: Bool = true
}

/// Where a controller's window opens before `build()` first orders it front.
enum WindowPlacement: Equatable {
  /// The built default size, where AppKit places it.
  case system
  /// A validated stored frame.
  case frame(CGRect)
  /// The active window's normal size, cascaded from its top-left (`specs/application-state.md`
  /// §7). A point rather than the window, so the controller retains no other window.
  case cascaded(topLeft: CGPoint, size: CGSize)
}

extension NSWindow {
  /// Places this new window by `specs/application-state.md` §7: gives it `size`, then cascades it
  /// down and right of `topLeft`, the active window's top-left. The size is set first, because
  /// `cascadeTopLeft(from:)` constrains the frame to the screen at the size it has when called.
  /// Only this window moves.
  func cascade(fromTopLeft topLeft: CGPoint, size: CGSize) {
    setFrame(NSRect(origin: frame.origin, size: size), display: false)
    // The first call puts this window's top-left on the active window's; the second offsets it.
    let cascaded = cascadeTopLeft(from: topLeft)
    _ = cascadeTopLeft(from: cascaded)
  }
}

/// Owns and drives a single top-level window (one tab) and its own captive Neovim.
/// Created by the `AppDelegate` coordinator (once per tab); `build()` builds and
/// shows the window. Wakes reach this controller through its `TabCore`, which
/// `WindowRegistry` resolves from the core's `wakeToken`.
final class WolfWindowController: NSObject, NSWindowDelegate, HistoryNavigating,
  PaneModeSwitching, PreviewThemeChoosing, TabCoreView
{
  /// Initial grid width in columns.
  private static let initialCols = 80
  /// Initial grid height in rows.
  private static let initialRows = 24

  /// This tab's monotonic identity (assigned by the coordinator; used as the
  /// Window-menu item tag, the `raiseWindow`/`otherWindows` key and the stacking
  /// order's tab id).
  let tabId: Int

  /// This tab's captive Neovim. Held STRONG and shut down in `teardown()`; the core
  /// holds this view WEAK, so there is no cycle.
  let tabCore: TabCore

  /// The saved facets to restore (cwd already applied to the core's launch; the
  /// sidebar visibility is applied in `start()`), or `nil` for a fresh
  /// (Cmd-N / new-tab) window.
  private let restoredTab: RestoredTabState?

  /// Where `build()` puts this window before it first orders it front.
  private let placement: WindowPlacement

  /// Whether this window has a real folder open. `false` for the empty state (a
  /// fresh first run, a Cmd-N window, or a restored window whose saved cwd was
  /// empty/deleted): the sidebar stays hidden, the file tree is not started, and
  /// the "no folder open" overlay is shown until a folder opens. Flipped
  /// to `true` (once) by `didOpenFolder()`.
  private(set) var hasFolder: Bool

  /// Whether the sidebar showed in the tab New Tab was invoked from, for a tab New Tab made or
  /// the tab a fill opens in its place; `nil` otherwise. In memory only: a folder tab with no
  /// project state shows its sidebar by it (`OpenFolderSeam.sidebarVisible`).
  let newTabSidebar: Bool?

  /// This window's cell metrics — seeded from the shared, once-measured launch
  /// metrics and RE-MEASURED per-window on a font-size change (View menu). A
  /// `var` so `setPointSize` can swap it.
  private var metrics: CellMetrics

  /// The shared, once-loaded user config (measured/loaded by the coordinator).
  private let config: FfiConfig

  /// The launch/default font size (the Reset target), resolved from the SAME
  /// `WOLF_FONT_PT`/`config.font_size` path the shared launch metrics used, so a
  /// Reset returns to exactly the size the window opened at.
  private let defaultPointSize: CGFloat

  /// This window's CURRENT font size (ephemeral, per-window). Starts at
  /// `defaultPointSize`; Increase/Decrease step it, Reset returns it to the
  /// default.
  private var currentPointSize: CGFloat

  /// The coordinator, asked to open new windows and to drop this controller at
  /// teardown. Weak so the collection owns the lifetime.
  weak var coordinator: AppDelegate?

  /// The tab core's handle (`nil` before `build()` / after `teardown()`), kept
  /// optional so the `handle?.…` call sites go quiet once the tab is torn down.
  private(set) var handle: WolfCoreHandle?

  private var window: MainWindow?
  /// This tab's close decisions and state: a drained `close_tab`'s confirmation and the unchecked
  /// mark `teardown()` reads.
  private let closeGate = TabCloseGate()
  private var paneContainer: PaneContainerView?
  /// Accessed by `WakeBridge` / `TreeWakeBridge` (via `WindowRegistry`) to
  /// refresh the sidebar on render/tree wakes.
  private(set) var tree: FileTreeView?
  /// Accessed by `SearchWakeBridge` (via `WindowRegistry`) to refresh the sidebar
  /// search panel on content-search wakes.
  private(set) var search: SearchView?
  /// The sidebar body container (tree/search switch).
  private var sidebarContainer: SidebarContainerView?
  /// Accessed by `PickerWakeBridge` (via `WindowRegistry`) to refresh the picker
  /// on file-search wakes.
  private(set) var picker: PickerView?
  /// The command-palette overlay (⌘P / the View-menu item). No wake bridge — its
  /// candidates are fixed at open and re-filtered synchronously per keystroke.
  private(set) var palette: CommandPaletteView?
  /// The buffer-picker overlay (⌘E / the View-menu item). No wake bridge — its
  /// candidates are snapshotted at open and re-filtered synchronously per
  /// keystroke.
  private(set) var bufferPicker: BufferPickerView?
  /// The terminal-picker overlays of Show, Kill and Rename Terminal, each a picker of its own. No
  /// wake bridge: their terminals are listed at open and re-filtered synchronously per keystroke.
  private(set) var showTerminalPicker: TerminalPickerView?
  private(set) var killTerminalPicker: TerminalPickerView?
  private(set) var renameTerminalPicker: TerminalPickerView?
  /// The panel hosts owning each picker's borderless child window (strong; the
  /// panel owns its picker view as `contentView`). Nulled in `teardown()` after
  /// each picker's `close()` dismisses its panel.
  private var pickerHost: PickerPanelHost?
  private var paletteHost: PickerPanelHost?
  private var bufferPickerHost: PickerPanelHost?
  private var showTerminalPickerHost: PickerPanelHost?
  private var killTerminalPickerHost: PickerPanelHost?
  private var renameTerminalPickerHost: PickerPanelHost?
  /// The "no folder open" overlay, present only while `hasFolder == false`;
  /// hidden by `didOpenFolder()` on the empty-state → open-project transition.
  private var emptyState: EmptyStateView?
  private var statePersistence: StatePersistence?
  /// KVO on the sidebar split item's `isCollapsed`, relaying visibility into the
  /// file tree's refresh gate so it defers/catches-up its outline work. A second
  /// observer alongside `StatePersistence`'s (which persists disk state); this one
  /// keeps the tree's gating out of that focused concern. Invalidated in teardown.
  private var sidebarVisibilityObservation: NSKeyValueObservation?
  /// Shows or hides this tab's terminal sessions when its group selects another tab, a change
  /// no render wake makes. Invalidated in teardown.
  private var tabSelectionObserver: TabGroupObserver?

  /// The `snapshot_generation` the last full pass read; `nil` before the first.
  private var paintedGeneration: UInt64?

  /// Guards `teardown()` against running twice (windowWillClose + the
  /// terminate-time backstop). The coordinator's commit walk skips a torn-down view.
  private(set) var isTornDown = false

  /// The `close-tab` commands whose close this tab's Neovim checks, each with its window's ID,
  /// answered at teardown.
  private var closeCommands: [(item: FfiOpenItem, window: String)] = []

  /// Whether an End Session waits for its server's answer, so a second one does nothing.
  private var endingSession = false

  /// The session picker (Sessions…) and the panel host owning its child window, `nil`
  /// until first opened and after `teardown()`.
  private var sessionPicker: SessionPickerView?
  private var sessionPickerHost: PickerPanelHost?

  /// The directory the window's title was last set for, so a full pass sets it only on a change.
  private var titleCache = CwdTitleSeam.TitleCache()

  /// The last live cwd observed on a render wake, so the dynamic Window menu is
  /// rebuilt (via the coordinator) ONLY when this window's cwd actually changes
  /// (its menu title is the full cwd path). `nil` until the first wake reads one.
  private var lastKnownCwd: String?

  /// The FIRST non-empty raw `handle.cwd()` observed on a render wake — the
  /// baseline launch cwd (nvim reports `home` for an empty-state window). Used
  /// ONLY while `hasFolder == false` to detect an nvim-initiated `:cd` away from
  /// the launch dir, which flips the window into a folder (see `onRenderWake`).
  /// `nil` until the first non-empty cwd is observed.
  private var initialCwd: String?

  init(
    tabId: Int,
    tabCore: TabCore,
    restoredTab: RestoredTabState?,
    placement: WindowPlacement,
    hasFolder: Bool,
    newTabSidebar: Bool?,
    metrics: CellMetrics,
    config: FfiConfig
  ) {
    self.tabId = tabId
    self.tabCore = tabCore
    self.restoredTab = restoredTab
    self.placement = placement
    self.hasFolder = hasFolder
    self.newTabSidebar = newTabSidebar
    self.metrics = metrics
    self.config = config
    // The passed-in shared metrics were already measured at this size, so seed
    // the default/current from the same resolution WITHOUT re-measuring.
    let seed = CellMetrics.defaultPointSize(config: config)
    self.defaultPointSize = seed
    self.currentPointSize = seed
    super.init()
  }

  /// Builds this tab's stack on its core and shows the window. The coordinator
  /// starts the core (`AppDelegate.startTabCore`), never this method.
  func build() {
    let handle = tabCore.handle
    self.handle = handle
    // Before any wake can let core capture: an empty tab must never write its Neovim's home as
    // a folder, and a restored one writes its saved tab until it captures its own.
    pushTabState()
    if let restoredTab, restoredTab.seeds { handle.seed_tab(restoredTab.tab) }

    let paneContainer = PaneContainerView(
      handle: handle, metrics: metrics, optionAsAlt: config.macos_option_as_alt())
    self.paneContainer = paneContainer

    // A divider drag (or a restore) persists the whole-tree snapshot.
    paneContainer.onLayoutChanged = { [weak self] in
      self?.coordinator?.scheduleStateSnapshot()
    }
    // Rebuild any saved layout, including a single leaf, which reopens its file or preview in the
    // tab's sole window.
    if let restoredTab, restoredTab.seeds, let rebuild = restoredTab.rebuild {
      paneContainer.requestLayoutRebuild(rebuild.layout, tab: rebuild.tab)
    }

    // The sidebar owns its own file-search session. `start()` waits for the end of this method,
    // after the `.initial` KVO seeds the refresh gate, so a collapsed sidebar never loads hidden.
    let tree = FileTreeView(handle: handle, paneContainer: paneContainer)
    self.tree = tree

    // The sidebar search panel, its own rg-backed session, behind the toolbar's search segment.
    let search = SearchView(handle: handle, paneContainer: paneContainer)
    self.search = search
    let sidebarContainer = SidebarContainerView(tree: tree, search: search)
    self.sidebarContainer = sidebarContainer

    let window = MainWindow(
      sidebar: sidebarContainer,
      paneContainer: paneContainer,
      metrics: metrics,
      cols: Self.initialCols,
      rows: Self.initialRows
    )
    // Back / Forward target this controller explicitly: it is not an NSWindowController, so it is
    // not in the responder chain and a `target: nil` action could never reach it.
    window.historyNav = self
    window.paneModes = self
    window.previewThemes = self

    // Below the container's toast and overlays, so a refusal's toast shows in an empty tab.
    let emptyState = EmptyStateView()
    paneContainer.addEmptyState(emptyState)
    emptyState.onOpenFolder = { [weak self] in self?.presentOpenFolderDialog() }
    emptyState.onOpenRemoteFolder = { [weak self] in self?.presentOpenRemoteFolderDialog() }
    emptyState.isHidden = hasFolder
    self.emptyState = emptyState

    // The overlay's button restarts this tab's Neovim, or starts its stopped session again.
    paneContainer.onRestart = { [weak self] in self?.tabCore.overlayAction() }

    // Hosted in a child panel in front of this window, so it renders above the preview
    // `WKWebView`. The host is held strongly; resign-key dismisses through a weak capture.
    let picker = PickerView(handle: handle, paneContainer: paneContainer)
    let pickerHost = PickerPanelHost(
      parentWindow: window, paneContainer: paneContainer, contentView: picker,
      onResignKey: { [weak picker] in picker?.close() })
    picker.host = pickerHost
    self.pickerHost = pickerHost
    paneContainer.onPickerTrigger = { [weak picker] in picker?.open() }
    self.picker = picker

    // The command palette, in its own child panel; activation flows to `activatePaletteRow`.
    let palette = CommandPaletteView(handle: handle, paneContainer: paneContainer)
    let paletteHost = PickerPanelHost(
      parentWindow: window, paneContainer: paneContainer, contentView: palette,
      onResignKey: { [weak palette] in palette?.close() })
    palette.host = paletteHost
    self.paletteHost = paletteHost
    palette.onActivate = { [weak self] row in self?.activatePaletteRow(row) }
    self.palette = palette

    // The buffer picker, in its own child panel; activation switches the active pane's buffer.
    let bufferPicker = BufferPickerView(handle: handle, paneContainer: paneContainer)
    let bufferPickerHost = PickerPanelHost(
      parentWindow: window, paneContainer: paneContainer, contentView: bufferPicker,
      onResignKey: { [weak bufferPicker] in bufferPicker?.close() })
    bufferPicker.host = bufferPickerHost
    self.bufferPickerHost = bufferPickerHost
    bufferPicker.onActivate = { [weak self] row in self?.activateBufferRow(row) }
    self.bufferPicker = bufferPicker

    // The terminal pickers, each in its own child panel; activation acts by the picker's mode.
    let showTerminalPicker = TerminalPickerView(
      handle: handle, paneContainer: paneContainer, mode: .show)
    let showTerminalPickerHost = PickerPanelHost(
      parentWindow: window, paneContainer: paneContainer, contentView: showTerminalPicker,
      onResignKey: { [weak showTerminalPicker] in showTerminalPicker?.close() })
    showTerminalPicker.host = showTerminalPickerHost
    self.showTerminalPickerHost = showTerminalPickerHost
    self.showTerminalPicker = showTerminalPicker
    let killTerminalPicker = TerminalPickerView(
      handle: handle, paneContainer: paneContainer, mode: .kill)
    let killTerminalPickerHost = PickerPanelHost(
      parentWindow: window, paneContainer: paneContainer, contentView: killTerminalPicker,
      onResignKey: { [weak killTerminalPicker] in killTerminalPicker?.close() })
    killTerminalPicker.host = killTerminalPickerHost
    self.killTerminalPickerHost = killTerminalPickerHost
    self.killTerminalPicker = killTerminalPicker
    let renameTerminalPicker = TerminalPickerView(
      handle: handle, paneContainer: paneContainer, mode: .rename)
    let renameTerminalPickerHost = PickerPanelHost(
      parentWindow: window, paneContainer: paneContainer, contentView: renameTerminalPicker,
      onResignKey: { [weak renameTerminalPicker] in renameTerminalPicker?.close() })
    renameTerminalPicker.host = renameTerminalPickerHost
    self.renameTerminalPickerHost = renameTerminalPickerHost
    self.renameTerminalPicker = renameTerminalPicker

    switch placement {
    case .system: break
    case .frame(let frame): window.setFrame(frame, display: false)
    case .cascaded(let topLeft, let size): window.cascade(fromTopLeft: topLeft, size: size)
    }

    // An empty-state window always hides the sidebar. A folder tab takes the stored setting, else
    // New Tab's captured one, else shows it.
    if !hasFolder {
      window.sidebarItem.isCollapsed = true
    } else {
      window.sidebarItem.isCollapsed = !OpenFolderSeam.sidebarVisible(
        stored: restoredTab?.saved.sidebarVisible, newTab: newTabSidebar)
      if let restoredTab { window.restoreSidebar(restoredTab.saved.sidebar) }
    }
    // A mode change, a toggle click and Return wake no core, so each schedules a write itself.
    sidebarContainer.onChange = { [weak self] in self?.coordinator?.scheduleStateSnapshot() }

    window.delegate = self
    // Every window opens standalone, whatever "Prefer tabs" says; the coordinator groups tabs.
    window.tabbingMode = .disallowed
    window.makeKeyAndOrderFront(nil)
    window.tabbingMode = .automatic
    // Setting the content VC can move first responder; ensure the editor pane
    // container keeps it so launch keystrokes reach Neovim.
    window.makeFirstResponder(paneContainer)
    NSApp.activate(ignoringOtherApps: true)
    self.window = window
    pushTabState()

    // Each change schedules a coalesced whole-tree snapshot; the coordinator also schedules one
    // right after this window is added, so the initial layout persists.
    let persistence = StatePersistence(
      window: window,
      sidebarItem: window.sidebarItem,
      onChange: { [weak self] in self?.coordinator?.scheduleStateSnapshot() }
    )
    persistence.install()
    statePersistence = persistence

    let selection = TabGroupObserver(window: window) { [weak self] in
      self?.paneContainer?.syncTerminalViews()
    }
    selection.install()
    tabSelectionObserver = selection

    // Relay the sidebar's collapse state into the refresh gate; `.initial` seeds it immediately.
    sidebarVisibilityObservation = window.sidebarItem.observe(
      \.isCollapsed, options: [.initial, .new]
    ) { [weak self] item, _ in
      self?.sidebarContainer?.setSidebarVisible(!item.isCollapsed)
    }

    // Start the tree last, now that the `.initial` KVO has seeded the gate. An empty-state window
    // never scans `home`; the tree reroots when a folder opens (see `didOpenFolder`).
    if hasFolder {
      tree.start()
    }

    // From here the core routes its wakes to this view.
    tabCore.view = self
  }

  /// Drives this window's render wake, by `WakePass.decide`. The full pass reads core's pane
  /// layout, redraws every pane and the cmdline strip, then reveals/bolds the current buffer
  /// in the sidebar; the terminal pass repaints only the terminal panes; a skipped wake runs
  /// nothing. Paints only: the tab core calls `drainAndDispatchCommands()` after it, in every
  /// liveness state.
  ///
  /// The gate is here rather than in `PaneContainerView.onRenderWake()`, which the file-open,
  /// preview and full-width paths call directly as the full pass.
  func onRenderWake() {
    let frameStart = FrameMetrics.begin()
    defer { FrameMetrics.end(.controllerWake, frameStart) }

    if let handle, let paneContainer {
      let generation = handle.snapshot_generation()
      switch WakePass.decide(
        generation: generation, painted: paintedGeneration,
        layoutChanged: handle.sync_panes(),
        backgroundTab: paneContainer.isBackgroundTab)
      {
      case .skip:
        return
      case .terminals:
        paneContainer.onTerminalWake()
        return
      case .full:
        paintedGeneration = generation
      }
    }

    paneContainer?.onRenderWake()
    // Two lock-free snapshot reads, no RPC. Must run after the pane container reads core's
    // layout, so `historyWin` addresses the pane the user now sees.
    window?.refreshHistoryToolbar(canBack: historyCanBack, canForward: historyCanForward)
    window?.refreshPaneModeToolbar(mode: activePaneMode)
    window?.refreshPreviewThemeToolbar(previewThemeState)
    // An empty-state window never scans or reroots; the first wake after `didOpenFolder()` reroots
    // the tree at the opened folder.
    if hasFolder {
      tree?.onRenderWake()
    }

    let cwd = handle?.cwd().toString() ?? ""

    // Detect a typed `:cd` out of the empty state against the first observed cwd (nvim reports
    // `home`). A `:cd` to that same dir does not transition.
    if !hasFolder, !cwd.isEmpty {
      if let baseline = initialCwd {
        if cwd != baseline {
          didOpenFolder()
        }
      } else {
        initialCwd = cwd
      }
    }

    // A `:cd` changes a tab's cwd with no signal of its own, so every full pass checks the title.
    let shown = persistedCwd
    let machine = tabCore.machine
    if let window, let title = titleCache.update(cwd: shown, home: Self.home, machine: machine) {
      window.title = title
      // A proxy icon would name this Mac's file at another machine's path.
      window.representedURL =
        shown.isEmpty || !machine.isEmpty ? nil : URL(fileURLWithPath: shown, isDirectory: true)
    }

    // Rebuild the Window menu, whose titles are cwd paths, and persist only when this cwd changed.
    if lastKnownCwd != cwd {
      lastKnownCwd = cwd
      coordinator?.windowCwdDidChange(self)
      coordinator?.scheduleStateSnapshot()
    }
  }

  /// Shows this view's crash/stall overlay for `mode` (asked by the tab core when
  /// it reads a non-`Alive` liveness).
  func showNvimOverlay(_ mode: NvimStatusMode) {
    paneContainer?.showNvimOverlay(mode)
  }

  /// Hides this view's crash/stall overlay (liveness returned to `Alive`).
  func hideNvimOverlay() {
    paneContainer?.hideNvimOverlay()
  }

  /// Flashes this view's transient "Neovim was restarted" banner (asked by the tab
  /// core at the end of a successful restart; auto-dismisses on its own timer).
  func flashRestartNotice() {
    paneContainer?.flashRestartNotice()
  }

  /// Resets the pane container after a crash-restart; core's pane model binds the new
  /// nvim's window on a later sync.
  func resetAfterRestart() {
    paneContainer?.resetAfterRestart()
  }

  /// The tab's session ended, here or in another client: the window closes unasked, its
  /// teardown detaching from a session that is gone.
  func sessionEnded() {
    guard !isTornDown else { return }
    window?.close()
  }

  /// End Session (`specs/application-state.md#ending-a-session`). A tab whose Neovim
  /// ends with it closes as Close Tab does. A tab on a session asks its server to end it: an
  /// end closes the tab through its wake, a Neovim waiting on the user raises the tab, an
  /// unsaved buffer or a running program asks whether to end the session anyway, and an
  /// answer with no reason is refused in the toast. The end waits for its server's answer off
  /// the main thread.
  func endSession() {
    guard !isTornDown, let window else { return }
    guard tabCore.detaches else {
      window.performClose(nil)
      return
    }
    endOffMain(force: false) { [weak self] reply in
      self?.answerEnd(reply)
    }
  }

  /// A server's answer to End Session, read off the main thread.
  private struct EndAnswer {
    let ended: Bool
    let unsaved: Bool
    let waiting: Bool
    let programs: [String]
  }

  /// Ends the session with `force` on a global queue, through the handle's ender, and hands the
  /// answer to `then` on the main queue, unless the controller is gone or torn down. Does
  /// nothing while an earlier end waits.
  private func endOffMain(force: Bool, then: @escaping (EndAnswer) -> Void) {
    guard !endingSession, let handle else { return }
    endingSession = true
    let ender = handle.session_ender()
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      let reply = ender.end_session(force)
      let answer = EndAnswer(
        ended: reply.ended(), unsaved: reply.unsaved(), waiting: reply.waiting(),
        programs: reply.programs().map { $0.as_str().toString() })
      DispatchQueue.main.async {
        guard let self else { return }
        self.endingSession = false
        guard !self.isTornDown else { return }
        then(answer)
      }
    }
  }

  /// Acts on the server's answer to an unforced End Session.
  private func answerEnd(_ reply: EndAnswer) {
    guard !reply.ended, let window else { return }
    if reply.waiting {
      raise()
      return
    }
    guard
      let prompt = EndSessionSeam.prompt(
        ended: false, unsaved: reply.unsaved, waiting: false, programs: reply.programs,
        title: CwdTitleSeam.windowTitle(
          cwd: persistedCwd, home: Self.home, machine: tabCore.machine))
    else {
      refuse(RefusalSeam.sessionNotEnded)
      return
    }
    raise()
    let alert = NSAlert()
    alert.messageText = prompt.message
    alert.informativeText = prompt.detail
    alert.alertStyle = .warning
    alert.addButton(withTitle: "End Session")
    alert.addButton(withTitle: "Cancel")
    alert.beginSheetModal(for: window) { [weak self] response in
      guard response == .alertFirstButtonReturn, let self else { return }
      self.endOffMain(force: true) { [weak self] forced in
        if !forced.ended {
          self?.refuse(RefusalSeam.sessionNotEnded)
        }
      }
    }
  }

  /// Sessions…: lists the running and saved sessions off the main queue, since a wedged
  /// server costs up to the registry's identify timeout, then opens the session picker over them.
  func openSessionPicker() {
    guard !isTornDown, let window, let paneContainer else { return }
    let picker: SessionPickerView
    if let existing = sessionPicker {
      picker = existing
    } else {
      picker = SessionPickerView()
      let host = PickerPanelHost(
        parentWindow: window, paneContainer: paneContainer, contentView: picker,
        onResignKey: { [weak picker] in picker?.close() })
      picker.host = host
      picker.onActivate = { [weak self] row in
        guard let self else { return }
        self.sessionPicker?.close()
        self.coordinator?.openSession(row, from: self)
      }
      sessionPicker = picker
      sessionPickerHost = host
    }
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      let sessions = wolf_ffi_list_sessions().map {
        SessionPickerSeam.Session(
          id: $0.id().toString(), dir: $0.dir().toString(), running: $0.running())
      }
      DispatchQueue.main.async {
        guard let self, !self.isTornDown else { return }
        self.sessionPicker?.open(sessions)
      }
    }
  }

  /// The home directory titles show as `~`.
  private static let home = FileManager.default.homeDirectoryForCurrentUser.path

  /// Refreshes this tab's picker on a file-search wake (session-local, so a wake
  /// while no picker is open is harmless).
  func onPickerWake() {
    picker?.scheduleRefresh()
  }

  /// Refreshes this tab's file-tree sidebar on a tree wake. `scheduleRefresh()` is
  /// version-gated and coalesced, so a wake with no new data does no real work.
  func onTreeWake() {
    tree?.scheduleRefresh()
  }

  /// Refreshes this tab's sidebar search panel on a content-search wake, coalesced
  /// and version-gated like `onTreeWake()`.
  func onSearchWake() {
    search?.scheduleRefresh()
  }

  /// Transitions this window from the empty state into an open project on a typed `:cd`:
  /// reveals the sidebar, hides the "no folder open" overlay, and lets the file tree start
  /// (reroot at the new folder on the next render wake). Open Folder never lands here: it
  /// replaces the empty tab instead. Idempotent.
  private func didOpenFolder() {
    guard !hasFolder else { return }
    hasFolder = true
    emptyState?.isHidden = true
    window?.sidebarItem.isCollapsed = false
    // The empty→folder transition changes this tab's persisted cwd + sidebar.
    coordinator?.scheduleStateSnapshot()
  }

  /// Drains this window's pending user-triggered commands (`:Wolf<Pascal>` /
  /// `require('wolf')` calls) and funnels each through `CommandDispatcher`,
  /// targeting THIS controller's own window/coordinator (so a command triggered
  /// in window A acts on window A) — the SAME dispatcher the native menu path
  /// uses. An unknown command kind is skipped.
  ///
  /// Separate from `onRenderWake()` so `TabCore.onWake` drains in every liveness state;
  /// see `notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#commands-drain-in-every-liveness-state`.
  func drainAndDispatchCommands() {
    guard let handle else { return }
    for cmd in handle.drain_commands() {
      guard let kind = CommandKind(ffi: cmd.kind()) else { continue }
      if kind == .closeTab {
        closeGate.closeDrained {
          CommandDispatcher.dispatch(
            kind, window: window, coordinator: coordinator, originatingCwd: currentCwd,
            controller: self)
        }
        continue
      }
      CommandDispatcher.dispatch(
        kind, window: window, coordinator: coordinator, originatingCwd: currentCwd,
        controller: self)
    }
  }

  // MARK: - File commands

  /// Opens the file-picker overlay (the `Go to File…` command / Cmd-O), mirroring
  /// the pane container's own picker trigger.
  func openFilePicker() {
    picker?.open()
  }

  /// Opens the command-palette overlay (the `Command Palette…` command / ⌘P),
  /// seeded with the OTHER open windows (from the coordinator, excluding this
  /// window) plus every machine's recent folders + the command MRU (assembled in Rust).
  func openCommandPalette() {
    let others = coordinator?.otherWindows(excluding: self) ?? []
    palette?.open(otherWindows: others)
  }

  /// Opens the buffer-picker overlay (the `Buffer Picker…` command / ⌘E),
  /// snapshotting this window's listed buffers (assembled core-side).
  func openBufferPicker() {
    bufferPicker?.open()
  }

  /// Opens the terminal picker of `mode` (Show Terminal…, Kill Terminal… or Rename Terminal…)
  /// over this tab's running terminals.
  func openTerminalPicker(_ mode: TerminalPickerSeam.Mode) {
    switch mode {
    case .show: showTerminalPicker?.open()
    case .kill: killTerminalPicker?.open()
    case .rename: renameTerminalPicker?.open()
    }
  }

  /// Rename Terminal…: renames the active pane's terminal, the drawer's included, or opens the
  /// Rename Terminal picker when the active pane shows none.
  func renameTerminal() {
    switch TerminalPickerSeam.renameTarget(activeTerminal: paneContainer?.activeTerminal) {
    case .terminal(let id): paneContainer?.renameTerminal(id)
    case .picker: openTerminalPicker(.rename)
    }
  }

  /// Opens the chosen row's buffer in the active pane, routed by the pane's
  /// mode: a PREVIEW pane previews the buffer (`preview_buffer`, falling back to
  /// a plain `switch_buffer` when the buffer is not previewable — the pane
  /// converts to edit mode); an EDIT pane switches to it (`switch_buffer`,
  /// window-scoped; the active window is resolved core-side).
  private func activateBufferRow(_ row: BufferPickerRow) {
    guard let handle else { return }
    if let paneContainer, paneContainer.activePaneIsPreview {
      let activeWin = paneContainer.activeWin
      if handle.preview_buffer(activeWin, row.bufnr) != 0 {
        paneContainer.onRenderWake()
        return
      }
    }
    handle.switch_buffer(row.bufnr)
  }

  /// Performs a chosen palette row's action, dispatched by its kind:
  /// - `.staticCommand`: decode the FFI `command_kind` and funnel through
  ///   `CommandDispatcher` (the SAME funnel every other command uses).
  /// - `.switchWindow`: raise the window at `windowIndex` (a no-op if it closed).
  /// - `.openRecent`: Open Folder, or Open Remote Folder for another machine's folder, from this
  ///   view, by `PaletteSeam.recentOpen(machine:path:)`, as File > Open Recent does.
  private func activatePaletteRow(_ row: CommandPaletteRow) {
    switch row.kind {
    case .staticCommand:
      guard let kind = CommandKind(ffi: row.commandKind) else { return }
      CommandDispatcher.dispatch(
        kind, window: window, coordinator: coordinator, originatingCwd: currentCwd,
        controller: self)
    case .switchWindow:
      coordinator?.raiseWindow(tabId: Int(row.windowIndex))
    case .openRecent:
      switch PaletteSeam.recentOpen(machine: row.machine, path: row.path) {
      case .folder(let path):
        coordinator?.openFolder(path, from: self)
      case .remoteFolder(let machine, let path):
        coordinator?.openRemoteFolder(machine: machine, path: path, from: self)
      }
    }
  }

  /// Presents a native `NSOpenPanel` (files only) as a sheet on this window and,
  /// on confirmation, opens the chosen file in this window's Neovim through
  /// `openChosenFile`. Then returns first responder to the editor pane. A tab on another machine
  /// asks for a typed path instead (`TextDialogs.askPath`), since the panel browses this Mac,
  /// and refuses one `RemoteSeam.typedPath` refuses in the toast.
  func presentOpenFileDialog() {
    guard let window else { return }
    guard tabCore.machine.isEmpty else {
      TextDialogs.askPath(on: window) { [weak self] path in
        guard let self else { return }
        if let path {
          self.openChosenFile(path)
        } else {
          self.refuse(RefusalSeam.typedPathRefused)
        }
        self.refocusEditor()
      }
      return
    }
    let panel = NSOpenPanel()
    panel.canChooseFiles = true
    panel.canChooseDirectories = false
    panel.allowsMultipleSelection = false
    let cwd = currentCwd
    if !cwd.isEmpty {
      panel.directoryURL = URL(fileURLWithPath: cwd)
    }
    panel.beginSheetModal(for: window) { [weak self] response in
      guard response == .OK, let url = panel.url else { return }
      self?.openChosenFile(url.path)
      self?.refocusEditor()
    }
  }

  /// Opens `path`, chosen in the open dialog, through
  /// `PaneContainerView.openPickedFile`, or `handle.open` when there is no container.
  private func openChosenFile(_ path: String) {
    guard let handle else { return }
    if let paneContainer {
      paneContainer.openPickedFile(path)
    } else {
      handle.open(path)
    }
  }

  /// Presents a native `NSOpenPanel` (directories only) as a sheet on this window
  /// and, on confirmation, hands the chosen folder to Open Folder
  /// (`AppDelegate.openFolder(_:from:restarted:then:)`) from this view.
  func presentOpenFolderDialog() {
    guard let window else { return }
    let panel = NSOpenPanel()
    panel.canChooseFiles = false
    panel.canChooseDirectories = true
    panel.allowsMultipleSelection = false
    let cwd = currentCwd
    if !cwd.isEmpty {
      panel.directoryURL = URL(fileURLWithPath: cwd)
    }
    panel.beginSheetModal(for: window) { [weak self] response in
      guard response == .OK, let url = panel.url, let self else { return }
      self.coordinator?.openFolder(url.path, from: self)
    }
  }

  /// Open Remote Folder… from this view: asks for a machine and a path on it as a sheet
  /// on this window, and hands them to `AppDelegate.openRemoteFolder(machine:path:from:)`.
  func presentOpenRemoteFolderDialog() {
    guard let window else { return }
    TextDialogs.askFolder(on: window) { [weak self] folder in
      guard let self else { return }
      self.coordinator?.openRemoteFolder(machine: folder.machine, path: folder.path, from: self)
    }
  }

  /// Closes this window's active pane, a split or the drawer, through
  /// `PaneContainerView.closeActivePane()`.
  func closePane() {
    paneContainer?.closeActivePane()
  }

  /// Splits this window's active pane through `PaneContainerView.splitActivePane(_:)`.
  func splitPane(_ orientation: Orientation) {
    paneContainer?.splitActivePane(orientation)
  }

  /// Opens a new empty buffer in this window's current Neovim window (`:enew`).
  func newBuffer() {
    handle?.new_buffer()
  }

  /// Toggles this window's terminal drawer (`:WolfTerminal`) through
  /// `PaneContainerView.toggleTerminal()`, which unzooms first.
  func toggleTerminal() {
    paneContainer?.toggleTerminal()
  }

  /// New Terminal: opens a terminal in this window's active pane, the drawer included, through
  /// `PaneContainerView.newTerminal()`.
  func newTerminal() {
    paneContainer?.newTerminal()
  }

  /// Zoom Pane: toggles this window's active pane between zoomed and not, through
  /// `PaneContainerView.toggleZoom()`.
  func zoomPane() {
    paneContainer?.toggleZoom()
  }

  /// Edit in Place: makes this window's active pane an edit pane that edits in place, through
  /// `PaneContainerView.toggleEditInPlace()`.
  func toggleEditInPlace() {
    paneContainer?.toggleEditInPlace()
  }

  /// The active pane's mode for the toolbar's pane mode control, by
  /// `PaneModeToolbarSeam.mode(terminal:markdown:preview:inPlace:)`: snapshot reads and the
  /// pane container's own state, with no request to core.
  var activePaneMode: PaneModeToolbarSeam.Mode? {
    PaneModeToolbarSeam.mode(
      terminal: paneContainer?.activeTerminal != nil, markdown: isMarkdownActive,
      preview: isPreviewActive, inPlace: isEditInPlaceActive)
  }

  /// What the toolbar's preview theme pop-up shows, by
  /// `PreviewThemeToolbarSeam.state(themes:paneTheme:defaultTheme:document:)` over the layout
  /// the pane container last read: enabled while the active pane has a mode.
  var previewThemeState: PreviewThemeToolbarSeam.State {
    let layout = paneContainer?.published ?? .empty
    return PreviewThemeToolbarSeam.state(
      themes: layout.themes, paneTheme: paneContainer?.activePaneTheme,
      defaultTheme: layout.defaultTheme, document: activePaneMode != nil)
  }

  /// Sets the active pane's theme to the one named `name`:
  /// `PaneContainerView.chooseActivePaneTheme(_:)`.
  func choosePreviewTheme(named name: String) {
    paneContainer?.chooseActivePaneTheme(name)
  }

  /// Puts the active pane into `mode` with the command of that name; nothing for the mode it
  /// is in, or for a pane with no mode.
  func switchPaneMode(to mode: PaneModeToolbarSeam.Mode) {
    guard let current = activePaneMode, current != mode else { return }
    switch mode {
    case .edit: editSource()
    case .editInPlace: toggleEditInPlace()
    case .preview: openPreview()
    }
  }

  /// Toggles the active buffer's content width between the `PaneContainerView.maxGridCols`
  /// cap and full pane width (`:WolfFullWidth`). Core flips `b:wolf_full_width` on the
  /// effective buffer (the SOURCE buffer for a preview scratch) and re-emits
  /// the current-file / per-window full-width / previews notifications; a repaint is
  /// requested so the editor + preview panes resize promptly on the next wake.
  func toggleFullWidth() {
    handle?.toggle_full_width()
    paneContainer?.onRenderWake()
  }

  // MARK: - Edit commands

  /// Copies the current selection to the system clipboard, from whichever source the
  /// pure `PreviewCopySeam.copySource` picks — the active terminal pane's session, the
  /// active pane's preview page, or the captive Neovim's visual-mode selection. This is a
  /// mechanical switch
  /// over that decision, and `canCopy` (which `AppDelegate.validateMenuItem` reads)
  /// is the same decision, so the menu can never claim enabled while Copy yields
  /// nothing.
  ///
  /// The preview branch is fully SYNCHRONOUS: the text was already pushed out of the
  /// page and cached, so nothing is evaluated or awaited here. It deliberately does
  /// NOT call `copy_selection()` — that is a blocking RPC that yanks INSIDE Neovim,
  /// and it would touch registers for a selection that is not Neovim's.
  func copy() {
    switch PreviewCopySeam.copySource(
      previewSelection: activePreviewSelection, isVisualMode: isVisualMode,
      terminalSelection: paneContainer?.activeTerminalSelection)
    {
    case .previewSelection(let text), .terminalSelection(let text):
      writeToPasteboard(text)
    case .neovimVisual:
      // Yanks out of the captive Neovim (blocking briefly), and writes only when the
      // returned text is non-empty.
      guard let text = handle?.copy_selection().toString(), !text.isEmpty else { return }
      writeToPasteboard(text)
    case .none:
      return
    }
  }

  /// Replaces `NSPasteboard.general`'s contents with `text`. Shared by both Copy
  /// sources so the two can never write the pasteboard differently.
  private func writeToPasteboard(_ text: String) {
    let pasteboard = NSPasteboard.general
    pasteboard.clearContents()
    pasteboard.setString(text, forType: .string)
  }

  /// Pastes the system clipboard's string into the active terminal pane's session, or
  /// else into the active document via `nvim_paste`. A no-op when the clipboard holds
  /// no string.
  func paste() {
    guard let text = NSPasteboard.general.string(forType: .string) else { return }
    if let session = paneContainer?.activeTerminal {
      handle?.terminal_paste(session, text)
    } else {
      handle?.paste(text)
    }
  }

  // MARK: - View (font size) commands

  /// Resets this window's font size to its launch default (the View-menu Reset
  /// command / Cmd-0).
  func resetFontSize() {
    setPointSize(defaultPointSize)
  }

  /// Increases this window's font size by one point, clamped at the max (the
  /// View-menu Increase command / Cmd-=).
  func increaseFontSize() {
    setPointSize(CGFloat(FontSizeSeam.increased(Double(currentPointSize))))
  }

  /// Decreases this window's font size by one point, clamped at the min (the
  /// View-menu Decrease command / Cmd--).
  func decreaseFontSize() {
    setPointSize(CGFloat(FontSizeSeam.decreased(Double(currentPointSize))))
  }

  /// Re-measures this window's `CellMetrics` at `size` and reflows the grid,
  /// keeping the OS window frame unchanged (the grid's cols/rows reflow to fit).
  /// A no-op when `size` equals the current size (e.g. already at a clamp bound).
  private func setPointSize(_ size: CGFloat) {
    guard size != currentPointSize else { return }
    currentPointSize = size
    metrics = CellMetrics.measured(config: config, pointSize: size)
    paneContainer?.applyMetrics(metrics)
  }

  /// Returns first responder to the editor pane container so keystrokes reach
  /// Neovim after a sheet or overlay dismisses.
  private func refocusEditor() {
    if let paneContainer {
      window?.makeFirstResponder(paneContainer)
    }
  }

  /// This window's LIVE working directory (empty when the core is not running);
  /// the originating cwd a menu command is dispatched with.
  var currentCwd: String {
    handle?.cwd().toString() ?? ""
  }

  /// Whether this tab's file-tree sidebar is currently visible (its persisted
  /// `sidebar_visible`). `false` before the window is built / after teardown.
  var sidebarVisible: Bool {
    guard let window else { return false }
    return !window.sidebarItem.isCollapsed
  }

  /// The active sidebar panel (file tree vs. content search), or `nil` before the
  /// window is built. Drives the View-menu "Project" / "Search" checkmarks via
  /// `SidebarMenuSeam`.
  var sidebarPanel: SidebarPanel? {
    window?.sidebarPanel
  }

  /// Reveals the sidebar (if collapsed), switches it to `panel` and focuses the
  /// search field for `.search`, through `MainWindow.showSidebar(panel:)`, which
  /// also refreshes the toolbar's sidebar control.
  func showSidebar(panel: SidebarPanel) {
    window?.showSidebar(panel: panel)
  }

  /// Toggles the sidebar (collapse/expand) via the window's animated
  /// `NSSplitViewController.toggleSidebar(_:)` path, which flips the sidebar
  /// item's `isCollapsed` so `StatePersistence`'s KVO still relays visibility.
  func toggleSidebar() {
    window?.toggleSidebar()
  }

  /// The cwd this view surfaces, in tab titles, the Window menu and the palette, and the
  /// directory Open Folder and a file's project count it as open on: its own Neovim's live
  /// cwd, or its launch directory before Neovim reports one. An empty-state view answers `""`.
  var persistedCwd: String {
    OpenFolderSeam.liveDirectory(
      hasFolder: hasFolder, reportedCwd: currentCwd, launchCwd: tabCore.launchCwd)
  }

  /// Opens `path`, a file opened from outside Wolf, in this tab's pane by
  /// `specs/cli-and-file-open.md` §5.2, and raises the tab with the pane container focused.
  /// An empty tab hides its empty state so the file shows, and stays a tab with no folder.
  /// `wait`, a drained item holding a `wolf --wait`, goes to this tab's core with the file.
  func openFile(_ path: String, wait: FfiOpenItem? = nil) {
    if !hasFolder { emptyState?.isHidden = true }
    paneContainer?.openFile(path, wait: wait)
    raise()
    if let paneContainer {
      window?.makeFirstResponder(paneContainer)
    }
  }

  /// This tab's top-level NSWindow (for tab grouping + the snapshot walk), or
  /// `nil` before the window is built / after teardown.
  var nsWindow: NSWindow? {
    window
  }

  /// The window's last recorded normal frame, un-zoomed and not full screen, or `nil` when none
  /// was recorded (`StatePersistence.normalFrame`).
  var normalFrame: CGRect? {
    statePersistence?.normalFrame
  }

  /// Whether `candidate` is this controller's own top-level window (used by the
  /// coordinator to find the key window's controller).
  func owns(_ candidate: NSWindow?) -> Bool {
    window === candidate
  }

  /// Hands this tab's core what only the view holds of the tab it saves: whether it has a
  /// folder and, once the window is built, its sidebar, as each commit records them
  /// (`AppDelegate.snapshotNow`). Core ignores an unchanged value. A no-op once torn down.
  func pushTabState() {
    guard !isTornDown, let handle else { return }
    handle.set_has_folder(hasFolder)
    guard let window else { return }
    WindowStateCodec.setSidebar(handle, visible: sidebarVisible, sidebar: window.savedSidebar)
  }

  /// Asks core to capture every pane's cursor, top line or scroll (§4), as a tab switch, a
  /// window close and the quit do. A no-op once torn down.
  func captureViewports() {
    guard !isTornDown else { return }
    handle?.capture_views()
  }

  /// Whether this window's active document is in Neovim visual mode
  /// (`v`/`V`/`<C-v>`). One of the two inputs to `canCopy`; it gates only the
  /// NEOVIM source of Edit > Copy.
  var isVisualMode: Bool { handle?.is_visual_mode() ?? false }

  /// The selection this window's ACTIVE pane's page last pushed, or `nil`
  /// when the active pane hosts no page or reported no selection. The other input
  /// to `canCopy`, and one dictionary read (see
  /// `PaneContainerView.activePaneSelection` for why it keys on the per-view active
  /// pane).
  var activePreviewSelection: PreviewCopySeam.Selection? { paneContainer?.activePaneSelection }

  /// Whether Edit > Copy has anything to copy, from any source. Read by the
  /// coordinator's menu validation; `copy()` switches over the same pure decision
  /// with the same inputs, so enablement and action cannot drift apart.
  var canCopy: Bool {
    PreviewCopySeam.isCopyEnabled(
      previewSelection: activePreviewSelection, isVisualMode: isVisualMode,
      terminalSelection: paneContainer?.activeTerminalSelection)
  }

  /// Whether this window's active buffer is a Markdown file. Read by the
  /// coordinator's menu validation to enable the View > Preview command only on
  /// a Markdown buffer.
  var isMarkdownActive: Bool { handle?.is_markdown_active() ?? false }

  /// Whether this window's active pane is a PREVIEW pane. Read by the
  /// coordinator's menu validation to enable the View > Edit command only
  /// from a preview pane.
  var isPreviewActive: Bool { handle?.is_preview_active() ?? false }

  /// Whether this window's active pane is an edit pane that edits in place. Read by the
  /// coordinator's menu validation for Edit, Edit in Another Pane and Edit in Place.
  var isEditInPlaceActive: Bool { paneContainer?.activePaneEditsInPlace ?? false }

  /// Whether this window's active buffer is in FULL-WIDTH mode. Read by the
  /// coordinator's menu validation to show the View > Use full width for content
  /// checkmark (the item is always enabled).
  var isFullWidthActive: Bool { handle?.is_full_width_active() ?? false }

  /// The nvim WINDOW handle addressed by the History menu and the Back / Forward
  /// toolbar buttons: this VIEW's active pane, falling back to core's global
  /// `active_win()` before the container has bound one. `0` when neither resolves.
  ///
  /// The container's own `activeWin` is PREFERRED because its active pane, core's, is the
  /// pane the user is looking at. The terminal drawer's pane IS in `panes`, but core never
  /// gives it history, so `historyCanBack` correctly reports `false` when it is
  /// focused.
  var historyWin: Int64 {
    let win = paneContainer?.activeWin ?? 0
    return win != 0 ? win : (handle?.active_win() ?? 0)
  }

  /// Whether the active pane has an older entry to go Back to. A cheap snapshot
  /// read (no RPC), safe to call on every render wake.
  var historyCanBack: Bool {
    let win = historyWin
    guard win != 0 else { return false }
    return handle?.history_can_back(win) ?? false
  }

  /// Whether the active pane has a newer entry to go Forward to. See
  /// ``historyCanBack``.
  var historyCanForward: Bool {
    let win = historyWin
    guard win != 0 else { return false }
    return handle?.history_can_forward(win) ?? false
  }

  /// Queues a move of the active pane one entry BACK in its navigation history, then returns
  /// focus to the editor (the click/menu activation moved it to the chrome).
  func historyBack() {
    let win = historyWin
    guard win != 0 else { return }
    handle?.history_back(win)
    refocusEditor()
  }

  /// Moves the active pane one entry FORWARD. See ``historyBack()``.
  func historyForward() {
    let win = historyWin
    guard win != 0 else { return }
    handle?.history_forward(win)
    refocusEditor()
  }

  /// Moves the active pane to the STACK index `index` (a `HistorySeam.Row.index`
  /// carried on the clicked menu item's `tag`). A negative index — or the
  /// checkmarked row's own index — is a no-op.
  ///
  /// The `UInt32` conversion is non-trapping (`exactly:`): every row index
  /// originates from a `u32` on the Rust side, so an out-of-range `Int` is
  /// unreachable today, but an `NSMenuItem.tag` is a plain `Int` that any future
  /// caller could set — a trap here would crash the app rather than no-op.
  func historyJump(index: Int) {
    let win = historyWin
    guard win != 0, index >= 0, let index32 = UInt32(exactly: index) else { return }
    handle?.history_jump(win, index32)
    refocusEditor()
  }

  /// The active pane's History-menu rows, NEWEST-FIRST with at most one checkmark.
  ///
  /// Wolf holds NO copy of the history: this pulls core's finished, disambiguated
  /// rows through the pure `HistorySeam.rows` zip on every `menuNeedsUpdate`.
  func historyRows() -> [HistorySeam.Row] {
    let win = historyWin
    guard win != 0, let handle else { return [] }
    let entries = handle.history_entries(win)
    return HistorySeam.rows(
      displays: entries.map { $0.display().toString() },
      indices: entries.map { Int($0.index()) },
      currentFlags: entries.map { $0.is_current() })
  }

  /// Previews the active source buffer in place: `PaneContainerView.openPreview()`.
  func openPreview() { paneContainer?.openPreview() }

  /// Returns the active preview pane to its source in place: `PaneContainerView.editSource()`.
  func editSource() { paneContainer?.editSource() }

  /// Sets the active pane's theme to Preview Theme command `kind`'s:
  /// `PaneContainerView.applyPreviewTheme(_:)`.
  func applyPreviewTheme(_ kind: CommandKind) { paneContainer?.applyPreviewTheme(kind) }

  /// Previews the active Markdown file in another pane:
  /// `PaneContainerView.previewInOtherPane()`.
  func previewInOtherPane() { paneContainer?.previewInOtherPane() }

  /// Edits the active preview's source in another pane: `PaneContainerView.editInOtherPane()`.
  func editInOtherPane() { paneContainer?.editInOtherPane() }

  /// Says why a user action did not happen, in this window's pane container:
  /// `PaneContainerView.refuse(_:)`. A no-op once the container is gone.
  func refuse(_ message: String) { paneContainer?.refuse(message) }

  /// Raises and activates this window, selecting its tab in its group (the Window menu, Switch
  /// to Window and Open Folder's focus). A minimized window is deminiaturized first, since
  /// ordering it front alone leaves it in the Dock.
  func raise() {
    if window?.isMiniaturized == true { window?.deminiaturize(nil) }
    window?.makeKeyAndOrderFront(nil)
    NSApp.activate(ignoringOtherApps: true)
  }

  // MARK: - NSWindowDelegate

  /// The should-close path of the tab's close button, the red close button and Close Tab,
  /// decided by `TabCloseGate`.
  func windowShouldClose(_ sender: NSWindow) -> Bool {
    closeGate.shouldClose(
      sender, coordinator: coordinator, liveness: liveness, detaches: tabCore.detaches,
      ask: askCloseTab)
  }

  /// Close Tab's ask of the tab's Neovim, after raising the tab so its refusal, or the key it
  /// waits on, shows; its drained `close_tab` then closes the window. A gone handle is
  /// `.noAnswer`, and an unknown discriminant `.refused`.
  private func askCloseTab() -> CloseTabAnswer {
    raise()
    guard let handle else { return .noAnswer }
    return CloseTabAnswer(ffi: handle.request_close_tab())
  }

  /// `CloseScopeSeam`'s `.tab` decision, one tab's own close in a group of several: Close Tab's
  /// check, and the window closes, confirmed, when it lets the close through.
  func closeTabChecked() {
    guard !isTornDown, let window else { return }
    closeGate.closeChecked(
      window, coordinator: coordinator, liveness: liveness, detaches: tabCore.detaches,
      ask: askCloseTab)
  }

  /// A `close-tab` command's Close Tab, as `closeTabChecked()`; `.kept` once torn down.
  func closeTabForCommand() -> TabCloseGate.CommandClose {
    guard !isTornDown, let window else { return .kept }
    return closeGate.closeForCommand(
      window, coordinator: coordinator, liveness: liveness, detaches: tabCore.detaches,
      ask: askCloseTab)
  }

  /// Holds `item`, a `close-tab` command whose close this tab's Neovim checks, to answer with
  /// `window` and this tab's ID at teardown.
  func answerOnClose(_ item: FfiOpenItem, window: String) {
    closeCommands.append((item, window))
  }

  /// This tab's answer to Close Window's and Quit's silent ask (`WindowCloseSeam.tabUnsaved`).
  /// A tab that detaches from its session is clean, unasked. A gone handle is `.noAnswer`, and
  /// an unknown discriminant `.unsaved`. An `.unreachable` answer marks the tab, so its teardown
  /// kills its Neovim; Close Window and Quit ask every tab they close whose Neovim ends with it.
  func unsavedAnswer() -> TabUnsaved {
    let handle = self.handle
    let answer = WindowCloseSeam.tabUnsaved(
      liveness: liveness(), detaches: tabCore.detaches,
      ask: {
        guard let handle else { return .noAnswer }
        return UnsavedAnswer(ffi: handle.request_unsaved())
      })
    closeGate.closeUnchecked = answer == .unreachable
    return answer
  }

  /// Shows a refused Close Window's or Quit's tab: raises it, which selects it and activates
  /// the app, and only then has its Neovim echo E37 or E162, so the message shows in this tab.
  /// A Neovim that waits on the user echoes nothing: core answers `false` at once, unsent.
  func showUnsaved() {
    raise()
    _ = handle?.show_unsaved()
  }

  /// The tab's Neovim liveness, `.dead` once the handle is gone.
  private func liveness() -> NvimLiveness {
    handle.map { NvimLiveness(ffi: $0.liveness()) } ?? .dead
  }

  func windowWillClose(_ notification: Notification) {
    teardown()
  }

  /// This view became key, which its container hears through `windowKeyChanged()`.
  func windowDidBecomeKey(_ notification: Notification) {
    paneContainer?.windowKeyChanged()
  }

  /// This view's window became main, so its tab may have gained focus: the coordinator
  /// recomputes which tab is focused and reports the edges to the tabs' Neovims.
  func windowDidBecomeMain(_ notification: Notification) {
    coordinator?.refreshTabFocus()
  }

  /// This view's window was minimized, which minimizes its whole tab group.
  func windowDidMiniaturize(_ notification: Notification) {
    coordinator?.windowMinimizedChanged(self, minimized: true)
  }

  /// This view's window was restored from the Dock.
  func windowDidDeminiaturize(_ notification: Notification) {
    coordinator?.windowMinimizedChanged(self, minimized: false)
  }

  /// This view stopped being key, which app deactivation also causes, and which its container
  /// hears through `windowKeyChanged()`.
  func windowDidResignKey(_ notification: Notification) {
    paneContainer?.windowKeyChanged()
  }

  /// Tears this VIEW down. It decides its close commit (`AppDelegate.closeCommit(for:)`)
  /// while it still counts as live, then drops the state writer, the sidebar's and
  /// picker's file-search sessions and the palette session. It shuts this tab's
  /// core down, which detaches a tab on a session, and asks the coordinator to drop this
  /// controller. Idempotent (windowWillClose + terminate-time backstop).
  func teardown() {
    guard !isTornDown else { return }
    // Decided while this view still counts as live, so the burst's read and the last-view
    // count include it.
    let commit = coordinator?.closeCommit(for: self) ?? .skip
    isTornDown = true

    if !closeCommands.isEmpty {
      // A snapshot mid-quit would write a tree that shrinks one view at a time.
      if coordinator?.isTerminating != true { coordinator?.snapshotNow() }
      for command in closeCommands { command.item.answer(command.window, tabCore.wolfTabId, "") }
      closeCommands = []
    }

    // The coalesced commit walks only live views, so it persists the tree without this one.
    if commit == .dropSubtree {
      coordinator?.scheduleStateSnapshot()
    }

    statePersistence = nil

    sidebarVisibilityObservation?.invalidate()
    sidebarVisibilityObservation = nil
    tabSelectionObserver?.invalidate()
    tabSelectionObserver = nil

    tree?.close()
    tree = nil
    search?.close()
    search = nil
    sidebarContainer = nil
    picker?.close()
    picker = nil
    palette?.close()
    palette = nil
    bufferPicker?.close()
    bufferPicker = nil
    showTerminalPicker?.close()
    showTerminalPicker = nil
    killTerminalPicker?.close()
    killTerminalPicker = nil
    renameTerminalPicker?.close()
    renameTerminalPicker = nil
    sessionPicker?.close()
    sessionPicker = nil
    // Each `close()` above already dismissed its panel (removing the child
    // window); drop the hosts so no dangling panel survives.
    pickerHost = nil
    paletteHost = nil
    bufferPickerHost = nil
    showTerminalPickerHost = nil
    killTerminalPickerHost = nil
    renameTerminalPickerHost = nil
    sessionPickerHost = nil

    if closeGate.closeUnchecked {
      tabCore.kill()
    } else {
      tabCore.shutdown()
    }
    handle = nil

    // Remove on the next runloop turn: the coordinator holds the last strong ref, and removing now
    // frees the `NSWindow` mid-close, a use-after-free. The strong `self` capture is intentional.
    DispatchQueue.main.async {
      self.coordinator?.removeController(self)
    }
  }
}

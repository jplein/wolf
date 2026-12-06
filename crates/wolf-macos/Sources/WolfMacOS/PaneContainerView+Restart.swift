// PaneContainerView's crash-restart: the overlays, the per-window reset, the terminal restore.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// `terminal_target::SPLIT_VERTICAL` (mirrors `wolf-ffi`).
  private static let terminalTargetSplitVertical: UInt8 = 2

  /// Shows the crash/stall overlay for `mode` ("Neovim crashed" / "Neovim stopped
  /// responding"). Kept ON TOP of the panes so a frozen last frame is covered.
  func showNvimOverlay(_ mode: NvimStatusMode) {
    nvimOverlay.removeFromSuperview()
    addSubview(nvimOverlay)
    nvimOverlay.show(mode: mode)
  }

  /// Hides the crash/stall overlay (liveness returned to `Alive`).
  func hideNvimOverlay() {
    nvimOverlay.hide()
  }

  /// Flashes the transient "Neovim was restarted" banner (auto-dismisses on its own
  /// timer). Independent of the liveness overlay — kept separate from
  /// `hideNvimOverlay()` so the Alive render wake never clears it.
  func flashRestartNotice() {
    restartBanner.flash()
  }

  /// Resets the view to the state before its first pane after a crash-restart, as
  /// wolf-gnome's `reset_after_restart` does.
  ///
  /// No pane may keep its window handle: a fresh nvim numbers its windows from
  /// 1000 again, so a kept binding paints a frozen grid, stays blank, or catches
  /// a later fresh window that reuses its handle. The tree, every pane including
  /// the drawer, a divider drag, and every preview web view and per-window
  /// preview map go. The core's restart empties its snapshot too, so the next
  /// render wake's `ensureInitialPane` binds the fresh window and nothing of the
  /// dead nvim. A zoom goes too, so a restart starts unzoomed.
  /// `pendingLayoutRebuild` is kept, and so is `drawerWeight`, the drawer's
  /// share, which belongs to the window and not to Neovim.
  func resetAfterRestart() {
    tree = PaneTree(root: Self.firstPaneId)
    activeDivider = nil
    draggingDrawerEdge = false
    panes.removeAll()
    nextPaneId = Self.firstPaneId
    activePane = nil
    pendingFocus = PendingFocus()
    lastEditorPane = nil
    drawerPaneId = nil
    pendingTerminalRestore = nil
    zoomedPane = nil
    pendingDrawerRestore = nil
    pendingRestoreZoom = nil
    paneViews.removeAll()
    pendingSavedScrolls.removeAll()
    for win in Array(previewWebViews.keys) {
      removePreviewWebView(win)
    }
    // Entries can outlive their web view, or precede it, so clear what the removal left.
    lastPreviewLoads.removeAll()
    previewNavDelegates.removeAll()
    previewFocusHandlers.removeAll()
    previewScrollHandlers.removeAll()
    previewSelectionHandlers.removeAll()
    lastPreviewCursors.removeAll()
    previewScrollStates.removeAll()
    previewSelections.removeAll()
    pendingPreviewRestores.removeAll()
    previewLoadsInFlight.removeAll()
    pendingPreviewDocuments.removeAll()
    previewLiveDocuments.removeAll()
    previewForcedReloads.removeAll()
    previewSourcePaths.removeAll()
    pendingPreviewFragments.removeAll()
    previewLoadedWins.removeAll()
    // Sessions outlive Neovim, but their panes went with its windows.
    for view in terminalViews.values {
      view.removeFromSuperview()
    }
    terminalViews.removeAll()
    terminalByPane.removeAll()
    terminalSizers.removeAll()
    sentTerminalSizes.removeAll()
    terminalDrag = nil
    // Reports the focus loss of the session whose pane the restart dropped, for core's rescan.
    // See specs/terminal-panes.md#the-file-tree-rescan
    syncTerminalFocus()
    needsDisplay = true
  }

  /// The terminals a crash-restart puts back: the sessions of the tree's terminal panes,
  /// in leaf order, and whether the drawer is open. Read before the restart, which drops
  /// every window binding from the snapshot.
  func capturedTerminals() -> (splits: [UInt64], drawerOpen: Bool) {
    let splits = tree.leaves().compactMap { id -> UInt64? in
      guard let win = panes[id]?.win, win != 0 else { return nil }
      let session = handle.win_buffer(win).terminal()
      return session == 0 ? nil : session
    }
    return (splits, drawerPaneId != nil)
  }

  /// Requests the terminal restore `steps` after a crash-restart, replacing any earlier
  /// request; `onRenderWake` runs it once this view's first pane binds.
  func requestTerminalRestore(_ steps: [LivenessSeam.TerminalRestoreStep]) {
    pendingTerminalRestore = steps
  }

  /// Runs a requested terminal restore once this view's first pane is bound and no layout
  /// rebuild waits.
  /// See notes/crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Restart.swift.md#terminal-restore
  func runPendingTerminalRestore() {
    guard let steps = pendingTerminalRestore, !panes.isEmpty, pendingLayoutRebuild == nil
    else { return }
    pendingTerminalRestore = nil
    for step in steps {
      switch step {
      case .split(let session):
        _ = handle.queue_bind_terminal(session, 0, Self.terminalTargetSplitVertical)
      case .drawer:
        handle.toggle_terminal()
      }
    }
  }
}

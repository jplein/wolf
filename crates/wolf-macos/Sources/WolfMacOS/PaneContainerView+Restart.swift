// PaneContainerView's crash-restart: the overlays and the per-window reset.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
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

  /// Resets the view after a crash-restart, as wolf-gnome's `reset_after_restart` does.
  ///
  /// Core's pane model starts over, its panes, zoom and focus included, and puts the tab's
  /// terminals and drawer back once a pane binds. The view drops what it keeps by window
  /// handle, since a fresh nvim numbers its windows from 1000 again: a divider drag, every
  /// saved scroll still waiting, every preview web view and per-window preview map, and every terminal
  /// view. It drops a pane drag, held press and all, and a held scrollbar thumb too, since the
  /// panes they name start over.
  /// `pendingRestoreViews` is kept, as core keeps a saved tab still waiting to be rebuilt, and
  /// so is `reportedArea`, which core keeps too.
  func resetAfterRestart() {
    activeDivider = nil
    draggingDrawerEdge = false
    resetPaneDrag()
    endScrollbarDrag()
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
    previewNavigations.removeAll()
    pendingPreviewDocuments.removeAll()
    previewLiveDocuments.removeAll()
    previewForcedReloads.removeAll()
    previewSourcePaths.removeAll()
    previewBaseURIs.removeAll()
    pendingPreviewFragments.removeAll()
    previewLoadedWins.removeAll()
    pageKinds.removeAll()
    pageBodyVersions.removeAll()
    pageBodies.removeAll()
    presentedFrames.removeAll()
    pagePaints.removeAll()
    rawQuestions.removeAll()
    pagerRawQuestions.removeAll()
    pageViews.removeAll()
    pageHits.removeAll()
    pageGridSizes.removeAll()
    pageShapesAsked.removeAll()
    cellAnchor.clear()
    // Sessions outlive Neovim, but their panes went with its windows.
    for view in terminalViews.values {
      view.removeFromSuperview()
    }
    terminalViews.removeAll()
    terminalByPane.removeAll()
    terminalSizers.removeAll()
    sentTerminalSizes.removeAll()
    terminalDrag = nil
    // The read starts core's model over, so the panes the restart dropped go.
    readLayout()
    // Reports the focus loss of the session whose pane the restart dropped, for core's rescan.
    // See specs/terminal-panes.md#the-file-tree-rescan
    syncTerminalFocus()
    needsDisplay = true
  }
}

// PaneContainerView's layout persistence: what the window state saves, and the launch rebuild.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  // MARK: - Layout persistence (save + restore)

  /// The tab's pane-split layout by leaf id (topology + per-child weights). The
  /// drawer lives outside `tree`, so it never appears here.
  var paneLayout: PaneLayout { tree.layout() }

  /// What each editor leaf's window shows, read by window handle. A leaf whose
  /// window is a preview maps to its source file, and a terminal pane to its shell's
  /// cwd; any other maps through `win_buffer`. A leaf with no window yet is omitted,
  /// which `SessionSeam.gatherTab` treats as unreported.
  func leafContents() -> [PaneId: SessionSeam.LeafContent] {
    // `previews()` yields borrowed refs valid only for this loop; snapshot the
    // preview-window → source-path map up front.
    var previewByWin: [Int64: String] = [:]
    for preview in handle.previews() {
      previewByWin[preview.win()] = preview.source_path().toString()
    }

    var contents: [PaneId: SessionSeam.LeafContent] = [:]
    for id in tree.leaves() {
      guard let win = panes[id]?.win, win != 0 else { continue }
      if let source = previewByWin[win] {
        contents[id] = .preview(source: source)
      } else {
        let buffer = handle.win_buffer(win)
        let session = buffer.terminal()
        if session != 0 {
          contents[id] = .terminal(cwd: handle.terminal_cwd(session).toString())
        } else {
          contents[id] =
            buffer.reported() ? .buffer(path: buffer.abs_path().toString()) : .unreported
        }
      }
    }
    return contents
  }

  /// Requests that this view's pane layout be rebuilt once its first pane binds
  /// (consumed once in `onRenderWake`). `tab` is the restored bridge tab the launch
  /// read returned (`WindowStateCodec.Rebuild`), which Rust renders and realizes;
  /// `saved` is the same tree projected for the Swift `PaneTree`, carrying each leaf's
  /// saved view. `focused` and `drawer` are the tab's: the rebuild restores the focused
  /// pane, and reopens an open drawer at its share with a fresh shell.
  func requestLayoutRebuild(
    _ saved: SavedPaneNode, tab: FfiAppTab, focused: RestoreSeam.SavedPaneRef? = nil,
    drawer: RestoreSeam.SavedDrawer? = nil
  ) {
    pendingLayoutRebuild = (saved, tab, focused, drawer)
  }

  /// Captures the cursor and top line of every edit leaf and the scroll of every loaded
  /// preview into `paneViews`, as the quit, a tab switch and a window close do (§4).
  func captureViewports() {
    for id in tree.leaves() {
      captureViewport(id)
    }
  }

  /// Captures leaf `id` into `paneViews`, overwriting it only with what could be read: an
  /// edit pane when `window_cursor` answers, and a loaded preview with no saved scroll still
  /// waiting to apply. A terminal pane persists nothing. The edit read runs only while the
  /// core is alive, so a stalled Neovim costs no RPC timeout.
  func captureViewport(_ id: PaneId) {
    guard tree.leaves().contains(id), let win = panes[id]?.win, win != 0,
      terminalByPane[id] == nil
    else { return }
    if previewWebViews[win] != nil {
      guard previewLoadedWins.contains(win), pendingSavedScrolls[win] == nil,
        let state = previewScrollStates[win]
      else { return }
      paneViews[id] = SavedPaneView(scroll: PreviewScrollSeam.scrollFraction(state))
      return
    }
    guard NvimLiveness(rawValue: handle.liveness()) == .alive else { return }
    let read = handle.window_cursor(win)
    guard read.found() else { return }
    paneViews[id] = SavedPaneView(
      cursor: SavedPaneView.Cursor(line: read.line(), col: read.col()), topLine: read.top_line())
  }

  /// Replaces the pure layout tree wholesale (launch restore only).
  private func replaceTree(_ newTree: PaneTree) {
    tree = newTree
  }

  /// Has Rust render and realize `tab` in nvim (its window topology), then rebuilds
  /// the pane bindings from the returned DFS-ordered handles, taking the tree's
  /// weights from `PaneTree.rebuilt(from: saved)`, `saved` being the same tree
  /// projected for Swift. It then re-zooms the leaf `saved` marks zoomed, and makes the
  /// zoomed leaf, else the `focused` one, active. A saved `drawer` sets the share, and an
  /// open one reopens, deferring the zoom and focus to its bind. It seeds `paneViews` and
  /// the pending saved scrolls from `saved`. On a handle-count mismatch it logs and falls
  /// back to the single already-bound pane (leaving `tree` untouched), unzoomed.
  func rebuildLayout(
    from saved: SavedPaneNode, tab: FfiAppTab, focused: RestoreSeam.SavedPaneRef?,
    drawer: RestoreSeam.SavedDrawer?
  ) {
    let handles = Array(handle.rebuild_tab(tab))
    guard handles.count == saved.leafCount else {
      NSLog(
        "wolf: layout rebuild handle count \(handles.count) != leaf count "
          + "\(saved.leafCount); falling back to a single pane")
      restoreFailed = true
      return
    }
    let (newTree, leafIds) = PaneTree.rebuilt(from: saved, firstLeafId: nextPaneId)
    replaceTree(newTree)
    nextPaneId += PaneId(leafIds.count)
    var rebound: [PaneId: PaneBinding] = [:]
    for (index, id) in leafIds.enumerated() {
      rebound[id] = PaneBinding(win: handles[index], boundGrid: nil)
    }
    panes = rebound
    drawerPaneId = nil
    let drawerOpen = drawer?.open == true
    if let drawer {
      drawerWeight = DrawerLayout.restoredWeight(drawer.share)
    }
    func target(_ ref: RestoreSeam.SavedPaneRef?) -> RestoreTarget? {
      switch ref {
      case .pane(let index): return index < leafIds.count ? .pane(leafIds[index]) : nil
      case .drawer: return drawerOpen ? .drawer : nil
      case nil: return nil
      }
    }
    let zoom =
      target(saved.zoomedLeafIndex.map { .pane($0) })
      ?? (drawer?.zoomed == true ? target(.drawer) : nil)
    let focus = zoom ?? target(focused)
    var focusedLeaf: PaneId?
    if case .pane(let id) = focus { focusedLeaf = id }
    // A drawer whose shell cannot start never binds, so it restores as if saved closed.
    if drawerOpen, handle.try_toggle_terminal() {
      // The open's DrawerOpen intent unzooms, so the zoom and focus wait for the drawer's bind.
      if let id = focusedLeaf, let win = panes[id]?.win { handle.focus_win(win) }
      pendingDrawerRestore = (zoom, focus)
    } else if case .pane(let id) = zoom {
      // The rebuild left Neovim's current window on the zoomed leaf, so no wake unzooms it.
      zoomedPane = PaneZoom.zoomed(after: .restore(id), zoomed: nil, active: nil, panes: viewPanes)
    }
    setActivePane(focusedLeaf ?? leafIds.first)
    paneViews = Dictionary(uniqueKeysWithValues: zip(leafIds, saved.leafViews))
    for (index, view) in saved.leafViews.enumerated() {
      if let scroll = view.scroll { pendingSavedScrolls[handles[index]] = scroll }
    }
    resolvePendingGrids()
    syncGridSizes()
    window?.invalidateCursorRects(for: self)
    needsDisplay = true
    onLayoutChanged?()
  }
}

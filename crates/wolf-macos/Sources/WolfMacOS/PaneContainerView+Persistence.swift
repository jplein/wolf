// PaneContainerView's layout persistence: what the window state saves, and the launch restore.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  // MARK: - Layout persistence (save + restore)

  /// The tab's pane-split layout by leaf id (topology + per-child weights), core's published
  /// tree; `nil` before the first pane binds. The drawer lives outside the tree, so it never
  /// appears here.
  var paneLayout: PaneLayout? { published.root }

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
    for id in published.leaves {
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

  /// Asks core's pane model to restore `tab`, the restored bridge tab the launch read returned
  /// (`WindowStateCodec.Rebuild`), once this view's first pane binds. `saved` is the same tree
  /// carrying each leaf's saved view, which `seedRestoredViews()` seeds once the restore leaves
  /// waiting.
  func requestLayoutRebuild(_ saved: SavedPaneNode, tab: FfiAppTab) {
    pendingRestoreViews = saved
    handle.restore_panes(tab)
    readLayout()
  }

  /// Seeds the views a launch restore saved, once core's restore of the tab is no longer
  /// waiting: each leaf's `paneViews` entry and each preview's saved scroll, by its window.
  /// A failed restore seeds nothing, and so does a tree whose leaves do not number the saved
  /// tab's, where a leaf Neovim could not make left it and the views would shift onto the
  /// wrong panes.
  func seedRestoredViews() {
    guard let saved = pendingRestoreViews, published.restore != .waiting else { return }
    pendingRestoreViews = nil
    let leaves = published.leaves
    if published.restore != .failed, leaves.count == saved.leafCount {
      for (leaf, view) in zip(leaves, saved.leafViews) {
        paneViews[leaf] = view
        if let scroll = view.scroll, let win = panes[leaf]?.win {
          pendingSavedScrolls[win] = scroll
        }
      }
    }
    onLayoutChanged?()
  }

  /// Captures the cursor and top line of every edit leaf and the scroll of every loaded
  /// preview into `paneViews`, as the quit, a tab switch and a window close do (§4).
  func captureViewports() {
    for id in published.leaves {
      captureViewport(id)
    }
  }

  /// Captures leaf `id` into `paneViews`, overwriting it only with what could be read: an
  /// edit pane when `window_cursor` answers, and a loaded preview with no saved scroll still
  /// waiting to apply. A terminal pane persists nothing. The edit read runs only while the
  /// core is alive, so a stalled Neovim costs no RPC timeout.
  func captureViewport(_ id: PaneId) {
    guard published.leaves.contains(id), let win = panes[id]?.win, win != 0,
      terminalByPane[id] == nil
    else { return }
    if previewWebViews[win] != nil {
      guard previewLoadedWins.contains(win), pendingSavedScrolls[win] == nil,
        let state = previewScrollStates[win]
      else { return }
      paneViews[id] = SavedPaneView(scroll: PreviewScrollSeam.scrollFraction(state))
      return
    }
    guard NvimLiveness(ffi: handle.liveness()) == .alive else { return }
    let read = handle.window_cursor(win)
    guard read.found() else { return }
    paneViews[id] = SavedPaneView(
      cursor: SavedPaneView.Cursor(line: read.line(), col: read.col()), topLine: read.top_line())
  }
}

// PaneContainerView's file opens: placing a file opened from outside Wolf or picked.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// Opens `path`, a file opened from outside Wolf or picked while the drawer is the active
  /// pane (`openPickedFile`), in the pane `specs/cli-and-file-open.md` §5.2 chooses:
  /// unzooming first, focusing an editor pane already on it, opening it in an editor or
  /// preview pane, or splitting the whole tab with a new editor pane on the left. A missing
  /// file opens as a new buffer. It waits in `pendingFileOpens` until the view is ready.
  /// `wait`, a drained item holding a `wolf --wait`, is handed to the core once the file is
  /// placed, so its command ends when the file's buffer closes. `cursor`, when set, is where
  /// the file opens, as `open_at` places it.
  func openFile(
    _ path: String, wait: FfiOpenItem? = nil, at cursor: (line: UInt64, col: UInt64)? = nil
  ) {
    pendingFileOpens.append((path, wait, cursor))
    runPendingFileOpens()
  }

  /// Opens `path`, chosen in the file picker, the sidebar or the Open dialog, at `cursor` when
  /// set. A preview pane previews it, falling back to an edit when it is not previewable. With
  /// the drawer active it goes where `openFile` places it, since Neovim's current window, which
  /// `open` edits in, is the drawer's. See specs/terminal-panes.md#the-drawer
  func openPickedFile(_ path: String, at cursor: (line: UInt64, col: UInt64)? = nil) {
    if drawerPaneId != nil && activePane == drawerPaneId {
      openFile(path, at: cursor)
      return
    }
    if activePaneIsPreview, handle.preview_file(activeWin, path) != 0 {
      onRenderWake()
      return
    }
    if let cursor {
      handle.open_at(path, cursor.line, cursor.col)
    } else {
      handle.open(path)
    }
  }

  /// Opens every waiting file in order once the view is ready, each choosing its pane from the
  /// live layout. A placement other than the split leaves the active pane to the next wake's
  /// `updateActivePane`, as `applyFocus` does.
  func runPendingFileOpens() {
    guard !pendingFileOpens.isEmpty, !panes.isEmpty, pendingLayoutRebuild == nil,
      pendingDrawerRestore == nil, pendingTerminalRestore == nil
    else { return }
    let opens = pendingFileOpens
    pendingFileOpens.removeAll()
    for (path, wait, cursor) in opens {
      placeFile(path, at: cursor)
      // Even after a placement that returned early: Neovim answers 1 when no buffer shows it.
      if let wait { handle.wait_on(wait) }
    }
    syncGridSizes()
    needsDisplay = true
    onLayoutChanged?()
  }

  /// Places one file by core's choice over the live layout, at `cursor` when set.
  private func placeFile(_ path: String, at cursor: (line: UInt64, col: UInt64)?) {
    let leaves = tree.leaves()
    var paths: [PaneId: String] = [:]
    var previews = Set<PaneId>()
    var terminals = Set<PaneId>()
    for (id, content) in leafContents() {
      switch content {
      case .buffer(let file): paths[id] = file
      case .preview(let source):
        paths[id] = source
        previews.insert(id)
      case .terminal(let cwd):
        paths[id] = cwd
        terminals.insert(id)
      case .unreported: paths[id] = ""
      }
    }
    let layout = PaneLayoutCodec.encode(
      tree.layout(), paths: paths, previews: previews, terminals: terminals, zoomed: zoomedPane)
    let choice = FileOpenSeam.choosePane(
      path, layout: layout, focused: activePane.flatMap { leaves.firstIndex(of: $0) },
      drawerZoomed: zoomedPane != nil && zoomedPane == drawerPaneId)
    if choice.unzoom {
      pendingRestoreZoom = nil
      applyZoom(.openFile)
    }
    func win(_ index: Int) -> Int64 {
      leaves.indices.contains(index) ? panes[leaves[index]]?.win ?? 0 : 0
    }
    func open() {
      if let cursor {
        handle.open_at(path, cursor.line, cursor.col)
      } else {
        handle.open(path)
      }
    }
    switch choice.placement {
    case .focus(let index):
      if win(index) != 0 { handle.focus_win(win(index)) }
      if cursor != nil { open() }
    case .open(let index), .convert(let index):
      if win(index) != 0 { handle.focus_win(win(index)) }
      open()
    case .splitLeft:
      let newWin = handle.open_split_left(path)
      if newWin != 0, cursor != nil { open() }
      guard newWin != 0, paneForWin(newWin) == nil else { return }
      let newId = allocPaneId()
      tree.splitRootLeft(newId)
      let grid = handle.grid_for_win(newWin)
      panes[newId] = PaneBinding(win: newWin, boundGrid: grid == 0 ? nil : grid)
      setActivePane(newId)
    }
  }
}

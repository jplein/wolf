// PaneContainerView's file opens: placing a file opened from outside Wolf or picked.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// Opens `path`, a file opened from outside Wolf or picked while the drawer is the active
  /// pane (`openPickedFile`), in the pane `specs/cli-and-file-open.md` §5.2 chooses, through
  /// core's pane model, which waits until the tab is ready to place it. A missing file opens as
  /// a new buffer. `wait`, a drained item holding a `wolf --wait`, goes to core with the file,
  /// so its command ends when the file's buffer closes. `cursor`, when set, is where the file
  /// opens, as `open_at` places it.
  func openFile(
    _ path: String, wait: FfiOpenItem? = nil, at cursor: (line: UInt64, col: UInt64)? = nil
  ) {
    let line = cursor?.line ?? 0
    let col = cursor?.col ?? 0
    if let wait {
      handle.place_file_waiting(path, line, col, wait)
    } else {
      handle.place_file(path, line, col)
    }
    applyLayout()
    onLayoutChanged?()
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
}

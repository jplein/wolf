// PaneContainerView's launch restore: core rebuilds the saved tab, and the view seeds its scrolls.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  // MARK: - Layout restore

  /// The tab's pane-split layout by leaf id (topology + per-child weights), core's published
  /// tree; `nil` before the first pane binds. The drawer lives outside the tree, so it never
  /// appears here.
  var paneLayout: PaneLayout? { published.root }

  /// Asks core's pane model to restore `tab`, the bridge tab as saved that the launch read
  /// returned (`WindowStateCodec.Rebuild`), once this view's first pane binds. `saved` is that
  /// tree as core's restore rewrites it, carrying each leaf's saved view, whose preview scrolls
  /// `seedRestoredViews()` seeds once the restore leaves waiting. Core seeds the views its saved
  /// tab writes.
  func requestLayoutRebuild(_ saved: SavedPaneNode, tab: FfiAppTab) {
    pendingRestoreViews = saved
    handle.restore_panes(tab)
    readLayout()
  }

  /// Seeds the scrolls a launch restore saved, once core's restore of the tab is no longer
  /// waiting: each preview's saved scroll, by its window, which its first load applies.
  /// A failed restore seeds nothing, and so does a tree whose leaves do not number the saved
  /// tab's, where a leaf Neovim could not make left it and the scrolls would shift onto the
  /// wrong panes.
  func seedRestoredViews() {
    guard let saved = pendingRestoreViews, published.restore != .waiting else { return }
    pendingRestoreViews = nil
    let leaves = published.leaves
    if published.restore != .failed, leaves.count == saved.leafCount {
      for (leaf, view) in zip(leaves, saved.leafViews) {
        if let scroll = view.scroll, let win = panes[leaf]?.win {
          pendingSavedScrolls[win] = scroll
        }
      }
    }
    onLayoutChanged?()
  }
}

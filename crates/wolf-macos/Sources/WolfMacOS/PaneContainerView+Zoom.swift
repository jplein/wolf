// PaneContainerView's Zoom Pane: one pane shown alone over the whole pane area.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// Every pane of this view, the tree's leaves plus the drawer when it is open: the
  /// panes Zoom Pane considers.
  var viewPanes: [PaneId] {
    tree.leaves() + (drawerPaneId.map { [$0] } ?? [])
  }

  /// Whether a pane is zoomed.
  var isZoomed: Bool { zoomedPane != nil }

  /// The zoomed pane's id, which the window state records by its leaf's index. A zoomed
  /// drawer is no leaf of `paneLayout`, so it marks none and persists as the drawer's zoom.
  var zoomedPaneId: PaneId? { zoomedPane }

  /// The frame of each pane this view shows, by its Neovim window handle: the zoomed
  /// pane alone while zoomed.
  var visiblePaneFrames: [Int64: CGRect] {
    var frames: [Int64: CGRect] = [:]
    for (id, rect) in paneRects() {
      guard let win = panes[id]?.win else { continue }
      frames[win] = rect
    }
    return frames
  }

  /// Zoom Pane: toggles the active pane between zoomed and not (`PaneZoom`); a lone pane
  /// with no drawer stays unzoomed. Zooming focuses the pane's window, as
  /// `closeActivePane()` does, so Neovim's current window is the pane the view shows.
  /// Unzooming sizes the hidden panes to the restored layout. It fires `onLayoutChanged`,
  /// since the window state records the zoom and this is the change no render wake makes.
  func toggleZoom() {
    zoomedPane = PaneZoom.zoomed(
      after: .toggle, zoomed: zoomedPane, active: activePane, panes: viewPanes)
    if let zoomed = zoomedPane, let win = panes[zoomed]?.win, win != 0 {
      handle.focus_win(win)
    }
    syncZoom()
    onLayoutChanged?()
  }

  /// Applies `event` to the zoom, re-syncing the panes as `toggleZoom()` does when the
  /// zoomed pane changes.
  func applyZoom(_ event: PaneZoom.Event) {
    let next = PaneZoom.zoomed(
      after: event, zoomed: zoomedPane, active: activePane, panes: viewPanes)
    guard next != zoomedPane else { return }
    zoomedPane = next
    syncZoom()
  }

  /// Sizes the panes and the preview web views to what the zoom shows, shows or hides the
  /// terminal sessions with it, and redraws.
  private func syncZoom() {
    syncGridSizes()
    syncPreviewWebViews()
    syncTerminalViews()
    needsDisplay = true
  }
}

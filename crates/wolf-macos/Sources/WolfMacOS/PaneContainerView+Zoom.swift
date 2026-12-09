// PaneContainerView's Zoom Pane: one pane shown alone over the whole pane area.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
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

  /// Zoom Pane: core's pane model zooms the active pane, or unzooms, and puts Neovim on the
  /// zoomed pane; a lone pane with no drawer stays unzoomed. Unzooming sizes the hidden panes
  /// to the restored layout. It fires `onLayoutChanged`, since the window state records the
  /// zoom and this is the change no render wake makes.
  func toggleZoom() {
    handle.pane_toggle_zoom()
    applyLayout()
    onLayoutChanged?()
  }
}

// PaneContainerView's terminal drawer: its split of the pane area, its top edge and its opening.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// One pane's minimum height, in points: `minPaneRows` rows plus the statusbar
  /// strip and both paddings, the floor a horizontal divider drag holds panes to, and
  /// the floor of both sides of the drawer's top edge.
  var minPaneHeight: Double {
    Double(Self.minPaneRows) * Double(metrics.cellHeight) + Double(statusbarHeight)
      + 2 * EditorInset.padding
  }

  /// The editor/drawer split of the pane area at `drawerWeight`, with both sides
  /// floored at `minPaneHeight`. Every caller reads this one value, so their geometry
  /// agrees.
  var drawerLayout: DrawerLayout {
    DrawerLayout(
      paneAreaHeight: Double(paneAreaHeight),
      hasDrawer: drawerPaneId != nil,
      weight: drawerWeight,
      minPaneHeight: minPaneHeight)
  }

  /// Whether `point` is within `dividerHitTolerance` of an open drawer's top edge; never
  /// while zoomed, since the edge is hidden.
  func isOnDrawerEdge(_ point: CGPoint) -> Bool {
    !PaneZoom.freezesLayout(zoomed: zoomedPane) && drawerPaneId != nil
      && abs(Double(point.y) - drawerLayout.editorHeight) <= Double(Self.dividerHitTolerance)
  }

  /// The open drawer's pane id, or `nil` while the drawer is closed.
  var drawerPane: PaneId? { drawerPaneId }

  /// The drawer's share of the pane area, kept while the drawer is closed.
  var drawerShare: Double { drawerWeight }

  /// Toggle Terminal: unzooms first, unless the drawer is the zoomed pane
  /// (`PaneZoom.Event.toggleTerminal`), then opens, focuses or closes the drawer as it would
  /// unzoomed. The helper decides by Neovim's current window, which `updateActivePane()`
  /// follows, so the view adds no check of its own.
  func toggleTerminal() {
    applyZoom(.toggleTerminal(drawer: drawerPaneId))
    handle.toggle_terminal()
  }

  /// Applies a terminal-drawer open intent: bind a new pane to the drawer `win`
  /// and record it in `drawerPaneId` (NOT in `tree` — the drawer is rendered as a
  /// full-width, root-bottom pane outside the pure tree). Idempotent: a no-op once
  /// a drawer is bound or a pane already follows `win`. A pane joining the layout
  /// unzooms, as a split does.
  func applyDrawerOpen(win: Int64) {
    if drawerPaneId != nil || paneForWin(win) != nil { return }
    zoomedPane = PaneZoom.zoomed(
      after: .drawerOpen, zoomed: zoomedPane, active: activePane, panes: viewPanes)
    let id = allocPaneId()
    drawerPaneId = id
    let grid = handle.grid_for_win(win)
    panes[id] = PaneBinding(win: win, boundGrid: grid == 0 ? nil : grid)
    setActivePane(id)
    guard let (zoom, focus) = pendingDrawerRestore else { return }
    pendingDrawerRestore = nil
    switch zoom {
    case .drawer:
      // The open left Neovim on the drawer, so no wake unzooms it.
      zoomedPane = PaneZoom.zoomed(after: .restore(id), zoomed: nil, active: nil, panes: viewPanes)
    case .pane(let leaf):
      pendingRestoreZoom = leaf
    case nil:
      break
    }
    if case .pane(let leaf) = focus, panes[leaf] != nil {
      setActivePane(leaf)
    }
  }
}

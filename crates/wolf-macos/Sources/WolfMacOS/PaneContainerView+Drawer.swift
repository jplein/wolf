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

  /// The editor/drawer split of the pane area at core's `drawerShare`, with both sides
  /// floored at `minPaneHeight`. Every caller reads this one value, so their geometry
  /// agrees.
  var drawerLayout: DrawerLayout {
    DrawerLayout(
      paneAreaHeight: Double(paneAreaHeight),
      hasDrawer: drawerPaneId != nil,
      weight: drawerShare,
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

  /// The drawer's share of the pane area's height, as core publishes it.
  var drawerShare: Double { published.drawerShare }

  /// Toggle Terminal: core's pane model opens, focuses or hides the drawer, unzooming first
  /// unless the drawer is the zoomed pane.
  func toggleTerminal() {
    handle.pane_toggle_drawer()
    applyLayout()
  }
}

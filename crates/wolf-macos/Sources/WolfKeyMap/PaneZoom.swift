// Pure Zoom Pane geometry: what a zoom freezes and which panes it shows.

import Foundation

/// The geometry of a pane zoom: what it freezes and which panes it shows. Core's pane model
/// decides which pane is zoomed (`specs/pane-model.md#zoom`), and the view applies this
/// geometry to it. A namespace (`enum` with only static members).
public enum PaneZoom {
  /// Whether a zoom freezes the tree dividers and the drawer's edge, which are then
  /// neither hit-tested nor given a cursor, since they are hidden. Focus moves are not
  /// frozen: core unzooms on them.
  public static func freezesLayout(zoomed: PaneId?) -> Bool {
    zoomed != nil
  }

  /// The panes a view shows and where: the zoomed pane alone over `bounds`, or
  /// `rects` unchanged when unzoomed. A zoomed id absent from `rects` shows every
  /// pane, so a missed unzoom never blanks the view.
  public static func visibleRects(
    zoomed: PaneId?, rects: [(PaneId, Rect)], bounds: Rect
  ) -> [(PaneId, Rect)] {
    guard let zoomed, rects.contains(where: { $0.0 == zoomed }) else { return rects }
    return [(zoomed, bounds)]
  }
}

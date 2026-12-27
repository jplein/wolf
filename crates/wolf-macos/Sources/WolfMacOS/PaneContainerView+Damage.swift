// What a render wake repaints of the container: each shown pane's sampled paint, and its damage.

import AppKit
import WolfFFI
import WolfKeyMap

/// What every pane's paint reads: the editor's default colours and the cell and view sizes.
struct ViewPaintKey: Equatable {
  let foreground: UInt32
  let background: UInt32
  let cellWidth: CGFloat
  let cellHeight: CGFloat
  let size: CGSize
}

/// Everything a pane's paint reads besides its rows and the cursor; a change repaints the
/// pane whole.
struct PanePaintKey: Equatable {
  /// The pane's rectangle, and the grid it shows with that grid's size.
  let rect: CGRect
  let grid: UInt64
  let cols: UInt16
  let rows: UInt16
  /// Whether `draw` paints the grid: neither a terminal pane's nor one a loaded page covers.
  let paintsGrid: Bool
  /// Whether the pane's window hosts a page, which hides its synthetic scrollbar.
  let hostsPage: Bool
  let fullWidth: Bool
  /// The statusbar strip's preview name, path and theme, its status lines, and whether it is
  /// active.
  let previewName: String?
  let previewPath: String?
  let previewTheme: String?
  let filename: String
  let path: String
  let active: Bool
  /// The rows the scrollbar projects, as `scrollbar(of:at:)` reads them.
  let scrollbar: [UInt64]
}

/// Where the cursor paints, and in what.
struct CursorPaintMark: Equatable {
  let grid: UInt64
  let row: Int
  let col: Int
  let shape: UInt8
  let cellPercentage: UInt32
  let fill: UInt32
  let glyph: UInt32
}

extension PaneContainerView {
  /// Invalidates what changed since the previous render wake sampled the panes, by
  /// `GridDamage`: the whole view, or per pane all of it or its changed rows, and the cells
  /// the cursor left and entered.
  func invalidateDamage() {
    let (view, cursor) = samplePaint()
    if let damage = GridDamage.damage(painted: paintedView, current: view) {
      for (id, region) in damage {
        guard let key = view.panes[id]?.key else { continue }
        switch region {
        case .pane:
          setNeedsDisplay(key.rect)
        case .rows(let rows):
          let origin = gridOrigin(ofPane: key.rect, grid: key.grid)
          let width = CGFloat(key.cols) * metrics.cellWidth
          for row in rows {
            let y = origin.y + CGFloat(row) * metrics.cellHeight
            setNeedsDisplay(CGRect(x: origin.x, y: y, width: width, height: metrics.cellHeight))
          }
        }
      }
      for mark in GridDamage.cursorMarks(previous: paintedCursor, current: cursor) {
        invalidateCursorCells(mark, in: view)
      }
    } else {
      needsDisplay = true
    }
    paintedView = view
    paintedCursor = cursor
  }

  /// Samples what each shown pane's paint reads, and the cursor where a shown pane's frame
  /// holds it.
  private func samplePaint() -> (GridDamage.View<ViewPaintKey, PanePaintKey>, CursorPaintMark?) {
    let viewKey = ViewPaintKey(
      foreground: WolfColor.packed(handle.default_fg(), fallback: WolfColor.fallbackFgRgb),
      background: WolfColor.packed(handle.default_bg(), fallback: WolfColor.fallbackBgRgb),
      cellWidth: metrics.cellWidth, cellHeight: metrics.cellHeight, size: bounds.size)
    var sampled: [PaneId: GridDamage.Pane<PanePaintKey>] = [:]
    var cursor: CursorPaintMark?
    for (id, paneRect) in paneRects() {
      let grid = panes[id]?.boundGrid ?? 0
      let frame = handle.grid_frame(grid)
      let key = paneKey(id: id, paneRect: paneRect, grid: grid, frame: frame)
      let stamp = frame.stamp()
      // An unmoved stamp on the same grid moved no row, so the sampled versions stand unread.
      let versions: [UInt64]
      if let previous = paintedView?.panes[id], previous.key.grid == grid,
        previous.stamp == stamp
      {
        versions = previous.rowVersions
      } else {
        versions = (0..<frame.rows()).map { frame.row_version($0) }
      }
      sampled[id] = GridDamage.Pane(key: key, stamp: stamp, rowVersions: versions)
      let shown = frame.cursor()
      if shown.visible {
        cursor = CursorPaintMark(
          grid: grid, row: Int(shown.row), col: Int(shown.col), shape: shown.shape,
          cellPercentage: shown.cell_percentage, fill: shown.fill, glyph: shown.glyph)
      }
    }
    return (GridDamage.View(key: viewKey, panes: sampled), cursor)
  }

  /// What pane `id` at `paneRect`, showing `grid` through `frame`, paints besides its rows
  /// and the cursor, read as `draw` reads it.
  private func paneKey(
    id: PaneId, paneRect: CGRect, grid: UInt64, frame: FfiGridFrame
  ) -> PanePaintKey {
    let session = terminalByPane[id]
    let status = handle.pane_status_for_grid(grid)
    let scrollbar: [UInt64]
    if let session {
      let terminal = handle.terminal_frame(session)
      scrollbar = [
        terminal.scrollbar_offset(), terminal.scrollbar_len(), terminal.scrollbar_total(),
      ]
    } else {
      let rows = handle.scroll_rows_for_win(panes[id]?.win ?? 0)
      scrollbar = [rows.total, rows.above, rows.height]
    }
    let occluded = isGridOccluded(paneRect: paneRect, grid: grid, win: panes[id]?.win ?? 0)
    return PanePaintKey(
      rect: paneRect, grid: grid, cols: frame.cols(), rows: frame.rows(),
      paintsGrid: session == nil && !occluded, hostsPage: pageKinds[panes[id]?.win ?? 0] != nil,
      fullWidth: fullWidth(forGrid: grid),
      previewName: previewNamesByGrid[grid], previewPath: previewDisplayPathsByGrid[grid],
      previewTheme: previewThemeTitlesByGrid[grid],
      filename: status.filename().toString(), path: status.display_path().toString(),
      active: id == activePane, scrollbar: scrollbar)
  }

  /// Invalidates the cell `mark` paints and the one after it, which a block cursor's glyph
  /// can reach, in the pane of `view` that shows its grid; nothing when no pane does.
  private func invalidateCursorCells(
    _ mark: CursorPaintMark, in view: GridDamage.View<ViewPaintKey, PanePaintKey>
  ) {
    guard let key = view.panes.values.first(where: { $0.key.grid == mark.grid })?.key else {
      return
    }
    let origin = gridOrigin(ofPane: key.rect, grid: mark.grid)
    setNeedsDisplay(
      CGRect(
        x: origin.x + CGFloat(mark.col) * metrics.cellWidth,
        y: origin.y + CGFloat(mark.row) * metrics.cellHeight,
        width: 2 * metrics.cellWidth, height: metrics.cellHeight))
  }
}

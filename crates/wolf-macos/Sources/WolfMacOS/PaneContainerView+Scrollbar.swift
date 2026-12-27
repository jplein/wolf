// PaneContainerView's scrollbars as controls: a press on one, a thumb drag and the hover.

import AppKit
import WolfFFI
import WolfKeyMap

/// What a pane's scrollbar scrolls: an editor pane's Neovim window or a terminal pane's session.
enum ScrollbarTarget: Equatable {
  /// Window `win`, through `scroll_to_row`.
  case window(Int64)
  /// Session `id`, through `terminal_scroll_to`.
  case session(UInt64)
}

extension PaneContainerView {
  /// Whether the pointer is over a scrollbar's strip or holds a thumb, which keeps an
  /// `.overlay` bar shown.
  var scrollbarHeld: Bool { scrollbarHovered || scrollbarDrag != nil }

  /// Pane `id`'s scrollbar at `paneRect` and what it scrolls; `nil` where none draws: a pane
  /// with no grid, a pane hosting a page, whose web view scrolls itself, or a document that fits.
  /// An editor pane's bar is measured in its window's screen rows, a terminal pane's in its
  /// session's scrollback rows.
  func scrollbar(of id: PaneId, at paneRect: CGRect) -> (
    bar: ScrollbarGeometry, target: ScrollbarTarget
  )? {
    guard let binding = panes[id], binding.boundGrid != nil, pageKinds[binding.win] == nil
    else { return nil }
    let rows: (total: UInt64, above: UInt64, height: UInt64)
    let target: ScrollbarTarget
    if let session = terminalByPane[id] {
      let frame = handle.terminal_frame(session)
      rows = (frame.scrollbar_total(), frame.scrollbar_offset(), frame.scrollbar_len())
      target = .session(session)
    } else {
      let editor = handle.scroll_rows_for_win(binding.win)
      rows = (editor.total, editor.above, editor.height)
      target = .window(binding.win)
    }
    guard
      let bar = ScrollbarGeometry(
        paneRect: rect(from: paneRect), gridRect: rect(from: gridRect(ofPane: paneRect)),
        total: rows.total, above: rows.above, height: rows.height)
    else { return nil }
    return (bar, target)
  }

  /// The shown pane whose scrollbar's strip holds `point`, with its bar and what it scrolls.
  func scrollbar(at point: CGPoint) -> (
    pane: PaneId, bar: ScrollbarGeometry, target: ScrollbarTarget
  )? {
    guard let (id, rect) = paneRects().first(where: { $0.1.contains(point) }),
      let found = scrollbar(of: id, at: rect),
      found.bar.isOnStrip(x: Double(point.x), y: Double(point.y))
    else { return nil }
    return (id, found.bar, found.target)
  }

  /// A left press at `point` on a scrollbar's strip, which no pane sees: a page or a jump by
  /// the system's "Click in the scroll bar to" setting, read now, or a held thumb. `false` off
  /// every strip.
  func pressScrollbar(at point: CGPoint) -> Bool {
    guard let hit = scrollbar(at: point) else { return false }
    let jumpsToSpot = UserDefaults.standard.bool(forKey: ScrollbarGeometry.jumpsToSpotKey)
    switch hit.bar.press(y: Double(point.y), jumpsToSpot: jumpsToSpot) {
    case .drag(let grab):
      holdThumb(of: hit.pane, target: hit.target, ScrollbarDrag(grab: grab))
    case .jump(let row, let grab):
      scroll(hit.target, to: row)
      holdThumb(of: hit.pane, target: hit.target, ScrollbarDrag(grab: grab, sent: row))
    case .page(let row):
      scroll(hit.target, to: row)
    case nil:
      break
    }
    scrollbarActivity()
    return true
  }

  /// Moves a held thumb's top to `grab` points above `point`, for the next frame to ask for;
  /// `false` when no thumb is held, so the motion is not the bar's.
  func dragScrollbar(to point: CGPoint) -> Bool {
    guard let held = scrollbarDrag else { return false }
    if let rect = paneRects().first(where: { $0.0 == held.pane })?.1,
      let bar = scrollbar(of: held.pane, at: rect)?.bar,
      let row = bar.row(thumbTop: Double(point.y) - held.drag.grab)
    {
      scrollbarDrag?.drag.move(to: row)
    }
    return true
  }

  /// Ends a held thumb's drag at its release, asking for the row its last move left waiting;
  /// `false` when no thumb is held.
  func releaseScrollbar() -> Bool {
    guard scrollbarDrag != nil else { return false }
    scrollbarFrame()
    endScrollbarDrag()
    scrollbarActivity()
    return true
  }

  /// A frame of a thumb drag: asks for the row its last move left waiting, if one does.
  func scrollbarFrame() {
    guard let target = scrollbarDrag?.target, let row = scrollbarDrag?.drag.frame() else {
      return
    }
    scroll(target, to: row)
  }

  /// Drops a held thumb with nothing more asked for, as its release and a crash-restart do.
  func endScrollbarDrag() {
    scrollbarFrameTimer?.invalidate()
    scrollbarFrameTimer = nil
    scrollbarDrag = nil
  }

  /// Follows the pointer to `point`, `nil` once it leaves the view, onto or off a scrollbar's
  /// strip: on one an `.overlay` bar shows, and off it the bar fades as after a scroll.
  func hoverScrollbar(at point: CGPoint?) {
    let hovered = point.map { scrollbar(at: $0) != nil } ?? false
    guard hovered != scrollbarHovered else { return }
    scrollbarHovered = hovered
    if hovered {
      needsDisplay = true
    } else {
      scrollbarActivity()
    }
  }

  /// Holds pane `pane`'s thumb for `drag`, and asks for its waiting row at each frame of the
  /// window's screen until the release.
  private func holdThumb(of pane: PaneId, target: ScrollbarTarget, _ drag: ScrollbarDrag) {
    endScrollbarDrag()
    scrollbarDrag = (pane, target, drag)
    scrollbarFrameTimer = Timer.scheduledTimer(
      withTimeInterval: ScrollbarDrag.frameInterval(screen: window?.screen?.minimumRefreshInterval),
      repeats: true
    ) { [weak self] _ in
      self?.scrollbarFrame()
    }
  }

  /// Asks core to make `row` the first visible row of what `target` names.
  private func scroll(_ target: ScrollbarTarget, to row: UInt64) {
    switch target {
    case .window(let win):
      handle.scroll_to_row(win, row)
    case .session(let id):
      handle.terminal_scroll_to(id, row)
    }
  }
}

// PaneContainerView's terminal panes: the hosted views, session sizes and focus reports.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// The session the ACTIVE pane shows, or `nil` when it is not a terminal pane. Input,
  /// Paste and Copy for that pane go to this session, never to Neovim.
  var activeTerminal: UInt64? { activePane.flatMap { terminalByPane[$0] } }

  /// The text of the active terminal pane's selection, `""` when nothing is selected,
  /// or `nil` when the active pane is not a terminal pane.
  var activeTerminalSelection: String? {
    guard let session = activeTerminal else { return nil }
    return handle.terminal_selection_text(session).toString()
  }

  /// Whether this view's window is a tab its group does not show. A window with no tab group,
  /// or none selected, counts as shown.
  var isBackgroundTab: Bool {
    guard let window, let selected = window.tabGroup?.selectedWindow else { return false }
    return selected !== window
  }

  /// Show Terminal's choice: shows terminal `id` in the active pane, the drawer included
  /// (`specs/terminal-panes.md#the-drawer`), and refuses when core reports it exited. It focuses
  /// the active pane's window first, as core's pane model does for a close, because core binds
  /// into Neovim's current window, and a focus move may still be in flight.
  func showTerminal(_ id: UInt64) {
    focusActiveWindow()
    if !handle.show_terminal(id) {
      refuse(RefusalSeam.terminalNotShown)
    }
  }

  /// Rename Terminal's choice: asks for terminal `id`'s new name in a sheet on this view's
  /// window, its field holding the current name, and renames it through `rename_terminal`
  /// (`specs/terminal-panes.md#terminal-names`). It refuses when core no longer lists the
  /// terminal, or answers `false`.
  func renameTerminal(_ id: UInt64) {
    // Copies the rows out in the call, since dropping the vec frees every row still in it.
    // See crates/wolf-ffi/src/README.md#crossing-the-boundary
    let listed = handle.terminal_list().map { TerminalPickerSeam.Terminal($0) }
    guard let current = listed.first(where: { $0.id == id })?.name else {
      refuse(RefusalSeam.terminalNotRenamed)
      return
    }
    TextDialogs.askTerminalName(on: window, current: current) { [weak self] name in
      guard let self else { return }
      if !handle.rename_terminal(id, name) {
        refuse(RefusalSeam.terminalNotRenamed)
      }
    }
  }

  /// New Terminal: opens a new terminal in the active pane, the drawer included
  /// (`specs/terminal-panes.md#the-drawer`), as `:terminal` does there. It focuses the active
  /// pane's window first, as core's pane model does for a close, because core opens the
  /// terminal in Neovim's current window, and a focus move may still be in flight.
  func newTerminal() {
    focusActiveWindow()
    handle.new_terminal()
  }

  /// Queues focus on the active pane's window, so core's next ordered call acts on the pane this
  /// view shows active.
  private func focusActiveWindow() {
    let win = activeWin
    if win != 0 {
      handle.focus_win(win)
    }
  }

  /// Gives every terminal pane a `TerminalPaneView` over its content area, fed its
  /// session's latest frame, and drops the view of a pane that closed or whose window
  /// no longer shows that session. Then marks every live session shown or not, by
  /// `WakePass.shownSessions`, sizes the sessions and reports focus.
  /// Idempotent, so every wake and resize runs it.
  ///
  /// The view of a pane hidden by zoom is kept with `isHidden` set, never removed: a
  /// subview draws above the container's own paint, so a shown one covers the zoomed pane.
  func syncTerminalViews() {
    terminalByPane.removeAll(keepingCapacity: true)
    for (id, binding) in panes {
      let session = handle.win_buffer(binding.win).terminal()
      if session != 0 { terminalByPane[id] = session }
    }
    for (id, view) in terminalViews where terminalByPane[id] != view.session {
      view.removeFromSuperview()
      terminalViews.removeValue(forKey: id)
    }
    let scale = window?.backingScaleFactor ?? 1
    let rects = paneRects()
    let shown = Set(rects.map { $0.0 })
    for (id, view) in terminalViews {
      view.isHidden = !shown.contains(id)
    }
    let shownSessions = WakePass.shownSessions(
      sessions: terminalByPane, onScreen: rects.map { $0.0 }, backgroundTab: isBackgroundTab)
    for session in Array(handle.live_terminals()) {
      handle.set_terminal_shown(session, shownSessions.contains(session))
    }
    for (id, rect) in rects {
      guard let session = terminalByPane[id], let win = panes[id]?.win else { continue }
      let view: TerminalPaneView
      if let existing = terminalViews[id] {
        view = existing
      } else {
        view = TerminalPaneView(session: session, metrics: metrics)
        view.markedText = id == activePane ? markedText : ""
        // Below the overlays, so the cmdline, toast, crash overlay and banner stay on top.
        addSubview(view, positioned: .below, relativeTo: overlayFloor)
        terminalViews[id] = view
      }
      let g = geometry(for: gridRect(ofPane: rect), fullWidth: fullWidth(forWin: win)).gridRect
      view.frame = backingAlignedRect(
        CGRect(x: g.x, y: g.y, width: g.w, height: g.h), options: .alignAllEdgesNearest)
      view.update(handle.terminal_frame(session), scale: scale)
    }
    syncTerminalSizes()
    syncTerminalFocus()
  }

  /// A render wake that changed nothing the snapshot holds and queued no intent, in a tab its
  /// window shows: the terminal views take their sessions' frames and the container repaints
  /// what it paints of their panes (their scrollbars and statusbars, whose name a rename moves).
  /// An editor pane's sample is unchanged, so it repaints nothing.
  func onTerminalWake() {
    syncTerminalViews()
    invalidateDamage()
  }

  /// Sizes each session from the content area of the pane `TerminalGeometry.sizer` picks
  /// among this view's panes showing it, sending `resize_terminal` when that size or the
  /// frame's differs from what was sent, which makes the most recently focused pane the
  /// sizer.
  private func syncTerminalSizes() {
    var showing: [UInt64: [PaneId]] = [:]
    for (pane, session) in terminalByPane {
      showing[session, default: []].append(pane)
    }
    let rects = Dictionary(paneRects(), uniquingKeysWith: { first, _ in first })
    let scale = Double(window?.backingScaleFactor ?? 1)
    for (session, shown) in showing {
      guard
        let sizer = TerminalGeometry.sizer(
          showing: shown, active: activePane, previous: terminalSizers[session]),
        let rect = rects[sizer], let win = panes[sizer]?.win
      else { continue }
      terminalSizers[session] = sizer
      let geo = geometry(for: gridRect(ofPane: rect), fullWidth: fullWidth(forWin: win))
      let size = TerminalGeometry.size(
        cols: geo.cols, rows: geo.rows, cellWidth: Double(metrics.cellWidth),
        cellHeight: Double(metrics.cellHeight), scale: scale)
      let frame = handle.terminal_frame(session)
      // An exited session publishes no resize, so its frame is never compared.
      let frameDiffers =
        !frame.has_exited() && (frame.cols() != size.cols || frame.rows() != size.rows)
      if sentTerminalSizes[session] != size || frameDiffers {
        handle.resize_terminal(
          session, size.cols, size.rows, size.cellWidthPx, size.cellHeightPx)
        sentTerminalSizes[session] = size
      }
    }
  }

  /// Reports terminal focus: the active pane's session holds it while this window is
  /// key, and a change reports the loss and then the gain through `terminal_focus`. Also
  /// tells each terminal view whether its pane is that focused pane, which picks the
  /// cursor's shape. Run on every active-pane change, every sync, and on the window's key
  /// changes.
  func syncTerminalFocus() {
    let isKey = window?.isKeyWindow == true
    let current = isKey ? activeTerminal : nil
    for report in TerminalInputSeam.focusReports(previous: reportedTerminalFocus, current: current)
    {
      handle.terminal_focus(report.session, report.gained)
    }
    reportedTerminalFocus = current
    for (pane, view) in terminalViews {
      view.focused = isKey && pane == activePane
    }
  }
}

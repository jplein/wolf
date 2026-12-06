// PaneContainerView's input: key, mouse and scroll events, and the text-input client.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  // -- Mouse / scroll FFI discriminants (mirror `wolf-ffi`'s `mod mouse_button`
  //    / `mod mouse_action` / `mod scroll_dir`) ------------------------------
  /// `mouse_button::LEFT`.
  private static let mouseButtonLeft: UInt8 = 0
  /// `mouse_action::PRESS`.
  private static let mouseActionPress: UInt8 = 0
  /// `mouse_action::RELEASE`.
  private static let mouseActionRelease: UInt8 = 1
  /// `mouse_action::DRAG`.
  private static let mouseActionDrag: UInt8 = 2
  /// `scroll_dir::UP` (decreases the viewport topline).
  private static let scrollDirUp: UInt8 = 0
  /// `scroll_dir::DOWN` (increases the viewport topline).
  private static let scrollDirDown: UInt8 = 1
  /// `mouse_button::RIGHT`.
  private static let mouseButtonRight: UInt8 = 1
  /// `mouse_button::MIDDLE`.
  private static let mouseButtonMiddle: UInt8 = 2
  /// `mouse_button::NONE`, motion with no button held (terminal panes only).
  private static let mouseButtonNone: UInt8 = 3
  /// `NSEvent.buttonNumber` of the middle button.
  private static let middleButtonNumber = 2
  /// `terminal_mouse_kind::PRESS`.
  private static let terminalMousePress: UInt8 = 0
  /// `terminal_mouse_kind::RELEASE`.
  private static let terminalMouseRelease: UInt8 = 1
  /// `terminal_mouse_kind::MOTION`.
  private static let terminalMouseMotion: UInt8 = 2
  /// `terminal_mods::SHIFT`.
  private static let terminalModShift: UInt8 = 1 << 0
  /// `terminal_mods::CTRL`.
  private static let terminalModCtrl: UInt8 = 1 << 1
  /// `terminal_mods::ALT`.
  private static let terminalModAlt: UInt8 = 1 << 2

  /// The minimum columns a pane may shrink to when dragging a vertical divider.
  private static let minPaneCols = 10

  // MARK: - Input

  override func keyDown(with event: NSEvent) {
    let flags = event.modifierFlags

    // Command+O is intercepted before translation so Neovim never sees it; while the picker is
    // open its search field is first responder, so this stops firing.
    if PickerSeam.isPickerTrigger(
      charactersIgnoringModifiers: event.charactersIgnoringModifiers ?? "",
      command: flags.contains(.command)
    ) {
      onPickerTrigger?()
      return
    }

    if let session = activeTerminal {
      terminalKeyDown(event, session: session)
      return
    }

    // Option-as-option: route printable candidates through the dead-key composer (Option-u, u → ü);
    // named keys, ctrl/meta combos and option-as-alt fall through to `translate`.
    if KeyComposition.routesThroughComposer(
      keyCode: event.keyCode,
      ctrl: flags.contains(.control),
      meta: flags.contains(.command),
      optionAsAlt: optionAsAlt
    ) {
      let composed = keyComposer.compose(
        keyCode: event.keyCode,
        shift: flags.contains(.shift),
        option: flags.contains(.option),
        capsLock: flags.contains(.capsLock))
      let events = KeyComposition.charEvents(for: composed)
      // An empty result means a dead key is still pending (e.g. the first press of
      // Option-u): consume the event WITHOUT sending or counting a keystroke.
      if !events.isEmpty {
        FrameMetrics.noteKeystroke()
        for ev in events {
          handle.send_key(ev)
        }
      }
      return
    }

    guard
      let ev = WolfKeyMap.translate(
        keyCode: event.keyCode,
        characters: event.characters ?? "",
        charactersIgnoringModifiers: event.charactersIgnoringModifiers ?? "",
        ctrl: flags.contains(.control),
        shift: flags.contains(.shift),
        alt: flags.contains(.option),
        meta: flags.contains(.command)
      )
    else { return }
    // Counted here, after the picker-trigger return and the translate guard, so
    // it reflects only keys actually delivered to Neovim.
    FrameMetrics.noteKeystroke()
    handle.send_key(ev)
  }

  /// Clears any pending dead-key composition when this pane loses first-responder
  /// status (a focus/window change). Without this a half-typed dead key (e.g. the
  /// first press of Option-u) would survive the focus switch and unexpectedly
  /// commit an accent on the NEXT keystroke after refocus.
  override func resignFirstResponder() -> Bool {
    let resigned = super.resignFirstResponder()
    keyComposer.reset()
    inputContext?.discardMarkedText()
    showMarkedText("")
    return resigned
  }

  /// A key down in a terminal pane: through the input method for printable candidates,
  /// so dead keys and input methods compose, else straight to the session.
  private func terminalKeyDown(_ event: NSEvent, session: UInt64) {
    let flags = event.modifierFlags
    if TerminalInputSeam.routesThroughInputContext(
      keyCode: event.keyCode, ctrl: flags.contains(.control), meta: flags.contains(.command),
      alt: flags.contains(.option), optionAsAlt: optionAsAlt, hasMarkedText: !markedText.isEmpty)
    {
      pendingTerminalKey = event
      interpretKeyEvents([event])
      pendingTerminalKey = nil
      return
    }
    sendTerminalKey(event, session: session)
  }

  /// Translates `event` as the Neovim path does and sends it to `session`.
  private func sendTerminalKey(_ event: NSEvent, session: UInt64) {
    let flags = event.modifierFlags
    guard
      let ev = WolfKeyMap.translate(
        keyCode: event.keyCode,
        characters: event.characters ?? "",
        charactersIgnoringModifiers: event.charactersIgnoringModifiers ?? "",
        ctrl: flags.contains(.control),
        shift: flags.contains(.shift),
        alt: flags.contains(.option),
        meta: flags.contains(.command)
      )
    else { return }
    FrameMetrics.noteKeystroke()
    handle.terminal_key(session, ev)
  }

  /// Keeps `text` as the marked text and shows it in the active terminal pane.
  private func showMarkedText(_ text: String) {
    markedText = text
    for (pane, view) in terminalViews {
      view.markedText = pane == activePane ? text : ""
    }
  }

  /// The `terminal_mods` bits of `event`'s Shift, Control and Option.
  private func terminalMods(_ event: NSEvent) -> UInt8 {
    let flags = event.modifierFlags
    var mods: UInt8 = 0
    if flags.contains(.shift) { mods |= Self.terminalModShift }
    if flags.contains(.control) { mods |= Self.terminalModCtrl }
    if flags.contains(.option) { mods |= Self.terminalModAlt }
    return mods
  }

  /// `event`'s pointer as pixels from terminal pane `pane`'s content origin, in the cell
  /// pixels its session was last sized in; `nil` when the pane has no terminal view.
  private func terminalPointer(_ event: NSEvent, pane: PaneId) -> (x: Double, y: Double)? {
    guard let session = terminalByPane[pane], let view = terminalViews[pane] else { return nil }
    let point = convert(event.locationInWindow, from: nil)
    let size =
      sentTerminalSizes[session]
      ?? TerminalGeometry.size(
        cols: 1, rows: 1, cellWidth: Double(metrics.cellWidth),
        cellHeight: Double(metrics.cellHeight), scale: Double(window?.backingScaleFactor ?? 1))
    return TerminalGeometry.pointerPixels(
      x: Double(point.x), y: Double(point.y), originX: Double(view.frame.minX),
      originY: Double(view.frame.minY), cellWidth: Double(metrics.cellWidth),
      cellHeight: Double(metrics.cellHeight), size: size)
  }

  /// Sends a `terminal_mouse` of `kind` and `button` at `event`'s pointer to the session
  /// terminal pane `pane` shows.
  private func sendTerminalMouse(_ kind: UInt8, button: UInt8, pane: PaneId, event: NSEvent) {
    guard let session = terminalByPane[pane], let px = terminalPointer(event, pane: pane)
    else { return }
    handle.terminal_mouse(session, kind, button, px.x, px.y, terminalMods(event))
  }

  /// The terminal pane under `event`'s pointer, if the pane there is one.
  private func terminalPane(at event: NSEvent) -> PaneId? {
    let point = convert(event.locationInWindow, from: nil)
    guard let pane = paneRects().first(where: { $0.1.contains(point) })?.0,
      terminalByPane[pane] != nil
    else { return nil }
    return pane
  }

  /// Starts a non-left drag over a terminal pane; `false` when the pointer is elsewhere.
  private func terminalPress(_ event: NSEvent, button: UInt8) -> Bool {
    guard let pane = terminalPane(at: event) else { return false }
    sendTerminalMouse(Self.terminalMousePress, button: button, pane: pane, event: event)
    terminalDrag = (pane, button)
    return true
  }

  /// Continues a terminal drag of `button`; `false` when none is in progress.
  private func terminalMotion(_ event: NSEvent, button: UInt8) -> Bool {
    guard let drag = terminalDrag, drag.button == button else { return false }
    sendTerminalMouse(Self.terminalMouseMotion, button: button, pane: drag.pane, event: event)
    return true
  }

  /// Ends a terminal drag of `button`; `false` when none is in progress.
  private func terminalRelease(_ event: NSEvent, button: UInt8) -> Bool {
    guard let drag = terminalDrag, drag.button == button else { return false }
    sendTerminalMouse(Self.terminalMouseRelease, button: button, pane: drag.pane, event: event)
    terminalDrag = nil
    return true
  }

  override func rightMouseDown(with event: NSEvent) {
    if !terminalPress(event, button: Self.mouseButtonRight) { super.rightMouseDown(with: event) }
  }

  override func rightMouseDragged(with event: NSEvent) {
    if !terminalMotion(event, button: Self.mouseButtonRight) {
      super.rightMouseDragged(with: event)
    }
  }

  override func rightMouseUp(with event: NSEvent) {
    if !terminalRelease(event, button: Self.mouseButtonRight) { super.rightMouseUp(with: event) }
  }

  override func otherMouseDown(with event: NSEvent) {
    guard event.buttonNumber == Self.middleButtonNumber,
      terminalPress(event, button: Self.mouseButtonMiddle)
    else { return super.otherMouseDown(with: event) }
  }

  override func otherMouseDragged(with event: NSEvent) {
    guard event.buttonNumber == Self.middleButtonNumber,
      terminalMotion(event, button: Self.mouseButtonMiddle)
    else { return super.otherMouseDragged(with: event) }
  }

  override func otherMouseUp(with event: NSEvent) {
    guard event.buttonNumber == Self.middleButtonNumber,
      terminalRelease(event, button: Self.mouseButtonMiddle)
    else { return super.otherMouseUp(with: event) }
  }

  override func updateTrackingAreas() {
    super.updateTrackingAreas()
    if let area = motionTrackingArea { removeTrackingArea(area) }
    let area = NSTrackingArea(
      rect: .zero, options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect], owner: self,
      userInfo: nil)
    addTrackingArea(area)
    motionTrackingArea = area
  }

  /// Reports pointer motion with no button held to a terminal pane's program that tracks
  /// the mouse.
  override func mouseMoved(with event: NSEvent) {
    guard let pane = terminalPane(at: event), let session = terminalByPane[pane],
      handle.terminal_frame(session).mouse_tracking()
    else { return }
    sendTerminalMouse(
      Self.terminalMouseMotion, button: Self.mouseButtonNone, pane: pane, event: event)
  }

  /// Click-to-focus AND position the cursor: focus the window of the pane under
  /// the click, then send a LEFT/PRESS at the clicked grid cell (under nvim's
  /// `mouse=a` this positions the cursor; a following drag extends a selection).
  override func mouseDown(with event: NSEvent) {
    let point = convert(event.locationInWindow, from: nil)

    // A press near an interior divider grabs it to resize, and is NOT forwarded to
    // nvim as a cursor/selection event. Hit-tested BEFORE the pane-forward loop.
    if let divider = DividerHitTest.hit(
      editorDividers(),
      point: (x: Double(point.x), y: Double(point.y)),
      tolerance: Double(Self.dividerHitTolerance))
    {
      activeDivider = divider
      return
    }
    // The drawer's top edge is not a tree divider, so it is hit-tested on its own.
    if isOnDrawerEdge(point) {
      draggingDrawerEdge = true
      return
    }

    for (id, rect) in paneRects() where rect.contains(point) {
      guard let binding = panes[id] else { return }
      handle.focus_win(binding.win)
      setActivePane(id)
      needsDisplay = true
      if terminalByPane[id] != nil {
        sendTerminalMouse(
          Self.terminalMousePress, button: Self.mouseButtonLeft, pane: id, event: event)
        terminalDrag = (id, Self.mouseButtonLeft)
        return
      }
      if let grid = binding.boundGrid {
        let cell = geometry(for: gridRect(ofPane: rect), fullWidth: fullWidth(forGrid: grid))
          .cellAt(x: Double(point.x), y: Double(point.y))
        handle.send_mouse(
          mouseEvent(Self.mouseActionPress, grid: grid, cell: cell, event: event))
        mouseDragGrid = grid
      }
      return
    }
  }

  /// Extends the press into a drag (visual selection under `mouse=a`), keeping the
  /// target on the pane the press started in even when the pointer leaves it.
  override func mouseDragged(with event: NSEvent) {
    let point = convert(event.locationInWindow, from: nil)

    // A divider drag reweights the two adjacent panes (clamped so neither drops
    // below the min grid size) and converges the grids; it is NOT a nvim drag.
    if let divider = activeDivider {
      let pointerPos =
        divider.orientation == .vertical ? Double(point.x) : Double(point.y)
      let overhead: Double =
        divider.orientation == .vertical
        ? 2 * EditorInset.padding
        : Double(statusbarHeight) + 2 * EditorInset.padding
      let fraction = DividerDragSeam.clampedLeftFraction(
        pairStart: divider.pairStart,
        pairSpan: divider.pairSpan,
        pointerPos: pointerPos,
        orientation: divider.orientation,
        cellWidth: Double(metrics.cellWidth),
        cellHeight: Double(metrics.cellHeight),
        minCols: Self.minPaneCols,
        minRows: Self.minPaneRows,
        leadingOverhead: overhead,
        trailingOverhead: overhead)
      tree.setPairFraction(
        path: divider.path, boundary: divider.boundary, leftFraction: fraction)
      syncGridSizes()
      window?.invalidateCursorRects(for: self)
      needsDisplay = true
      return
    }

    // A drawer-edge drag sets the share; a `nil` weight keeps it.
    if draggingDrawerEdge {
      if drawerPaneId != nil,
        let weight = DrawerLayout.draggedWeight(
          pointerY: Double(point.y), paneAreaHeight: Double(paneAreaHeight),
          minPaneHeight: minPaneHeight)
      {
        drawerWeight = weight
        syncGridSizes()
        needsDisplay = true
      }
      return
    }

    if terminalMotion(event, button: Self.mouseButtonLeft) { return }
    guard let grid = mouseDragGrid, let rect = paneRect(forGrid: grid) else { return }
    let cell = geometry(for: gridRect(ofPane: rect), fullWidth: fullWidth(forGrid: grid))
      .cellAt(x: Double(point.x), y: Double(point.y))
    handle.send_mouse(mouseEvent(Self.mouseActionDrag, grid: grid, cell: cell, event: event))
  }

  /// Ends the press/drag (RELEASE), then clears the drag target.
  override func mouseUp(with event: NSEvent) {
    // Finish a divider drag: clear it and persist the resized layout.
    if activeDivider != nil {
      activeDivider = nil
      onLayoutChanged?()
      return
    }
    // Finish a drawer drag: the window state records the share.
    if draggingDrawerEdge {
      draggingDrawerEdge = false
      onLayoutChanged?()
      return
    }

    if terminalRelease(event, button: Self.mouseButtonLeft) { return }
    guard let grid = mouseDragGrid else { return }
    if let rect = paneRect(forGrid: grid) {
      let point = convert(event.locationInWindow, from: nil)
      let cell = geometry(for: gridRect(ofPane: rect), fullWidth: fullWidth(forGrid: grid))
        .cellAt(x: Double(point.x), y: Double(point.y))
      handle.send_mouse(
        mouseEvent(Self.mouseActionRelease, grid: grid, cell: cell, event: event))
    }
    mouseDragGrid = nil
  }

  /// Forwards trackpad / wheel scrolling to the pane under the pointer.
  ///
  /// Hit-tests from the whole PANE rect (so scrolling in a future side margin
  /// still scrolls the pane), accumulates the fractional delta into whole-cell
  /// line steps, and emits that many discrete scroll events to Neovim.
  override func scrollWheel(with event: NSEvent) {
    let point = convert(event.locationInWindow, from: nil)

    // A wheel over the visible toast scrolls the toast and is not forwarded, so it stays shown;
    // any other scroll goes to Neovim or a terminal session, either of which dismisses it.
    if !toastView.isHidden, toastView.frame.contains(point) {
      let cellH = CGFloat(metrics.cellHeight)
      let dy =
        event.hasPreciseScrollingDeltas
        ? CGFloat(event.scrollingDeltaY)
        : CGFloat(event.scrollingDeltaY) * cellH
      toastView.scrollBy(deltaY: dy)
      return
    }

    var hit: (pane: PaneId, grid: UInt64, rect: CGRect)?
    for (id, rect) in paneRects() where rect.contains(point) {
      if let grid = panes[id]?.boundGrid {
        hit = (id, grid, rect)
      }
      break
    }
    guard let (pane, grid, rect) = hit else { return }

    if grid != lastScrollGrid {
      scrollAccumulator.reset()
      lastScrollGrid = grid
    }

    let cellH = Double(metrics.cellHeight)
    // Trackpad deltas are points; mouse-wheel deltas are lines, so scale those by the cell height.
    let dy =
      event.hasPreciseScrollingDeltas
      ? Double(event.scrollingDeltaY)
      : Double(event.scrollingDeltaY) * cellH
    let steps = scrollAccumulator.consume(deltaY: dy, cellHeight: cellH)
    guard steps != 0 else { return }

    // The single flip point. `scrollingDeltaY` already honors natural scrolling; also consulting
    // `isDirectionInvertedFromDevice` double-corrects. A positive delta moves the viewport up.
    let direction = steps > 0 ? Self.scrollDirUp : Self.scrollDirDown

    // A terminal pane takes the whole step count in one call, at the pointer's pixels.
    if let session = terminalByPane[pane], let px = terminalPointer(event, pane: pane) {
      handle.terminal_scroll(
        session, direction, UInt16(clamping: abs(steps)), px.x, px.y, terminalMods(event))
      scrollbarActivity()
      return
    }

    let cell = geometry(for: gridRect(ofPane: rect), fullWidth: fullWidth(forGrid: grid))
      .cellAt(x: Double(point.x), y: Double(point.y))
    for _ in 0..<abs(steps) {
      handle.send_scroll(
        FfiScrollEvent(
          direction: direction, grid: grid,
          row: UInt32(cell.row), col: UInt32(cell.col)))
    }
    scrollbarActivity()
  }

  /// Builds a LEFT-button `FfiMouseEvent` for `action` at grid cell `cell`,
  /// carrying the event's ctrl/shift/alt modifiers (no meta — nvim has no meta
  /// mouse modifier).
  private func mouseEvent(
    _ action: UInt8, grid: UInt64, cell: (row: Int, col: Int), event: NSEvent
  ) -> FfiMouseEvent {
    let flags = event.modifierFlags
    return FfiMouseEvent(
      button: Self.mouseButtonLeft,
      action: action,
      grid: grid,
      row: UInt32(cell.row),
      col: UInt32(cell.col),
      ctrl: flags.contains(.control),
      shift: flags.contains(.shift),
      alt: flags.contains(.option))
  }
}

// MARK: - NSTextInputClient

/// The text-input client. Only `terminalKeyDown` calls `interpretKeyEvents`, so an editor
/// pane's keys never reach the input method. Text inserted with no keystroke, from the emoji
/// picker or dictation, reaches `insertText` whichever pane is active.
///
/// `doCommand(by:)` is also reached as the next responder of a preview's `WKWebView`, and
/// passes those commands on.
/// See notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#key-equivalents-over-a-preview
extension PaneContainerView: NSTextInputClient {
  func insertText(_ string: Any, replacementRange: NSRange) {
    let text = (string as? NSAttributedString)?.string ?? (string as? String) ?? ""
    showMarkedText("")
    guard let session = activeTerminal else {
      insertEditorText(text)
      return
    }
    switch TerminalInputSeam.committedText(text) {
    case .none:
      return
    case .key(let scalar):
      // One printable ASCII character is a key, so core's `<C-w>` router sees it.
      guard let char = Unicode.Scalar(scalar) else { return }
      FrameMetrics.noteKeystroke()
      for ev in KeyComposition.charEvents(for: String(Character(char))) {
        handle.terminal_key(session, ev)
      }
    case .text(let committed):
      FrameMetrics.noteKeystroke()
      handle.terminal_text(session, committed)
    }
  }

  /// Types `text` into Neovim as one modifier-free key per scalar, control scalars dropped:
  /// typed rather than pasted, so abbreviations, `textwidth` and Replace mode act on it.
  /// See notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input
  private func insertEditorText(_ text: String) {
    let events = KeyComposition.charEvents(for: text)
    guard !events.isEmpty else { return }
    FrameMetrics.noteKeystroke()
    for ev in events {
      handle.send_key(ev)
    }
  }

  /// Sends the key being composed to the active terminal, and passes every other command on
  /// to the next responder.
  ///
  /// The container is the next responder of a preview's `WKWebView`. WebKit resends a key
  /// equivalent the page leaves unhandled to the menu, and an unbound ⌃ chord to `keyDown`,
  /// only when the binding's command reaches the end of the web view's responder chain.
  /// Swallowing it here drops every shortcut over a clicked preview.
  override func doCommand(by selector: Selector) {
    guard let event = pendingTerminalKey, let session = activeTerminal else {
      super.doCommand(by: selector)
      return
    }
    sendTerminalKey(event, session: session)
  }

  func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
    showMarkedText((string as? NSAttributedString)?.string ?? (string as? String) ?? "")
  }

  func unmarkText() {
    showMarkedText("")
  }

  func selectedRange() -> NSRange {
    markedText.isEmpty
      ? NSRange(location: NSNotFound, length: 0)
      : NSRange(location: markedText.utf16.count, length: 0)
  }

  func markedRange() -> NSRange {
    markedText.isEmpty
      ? NSRange(location: NSNotFound, length: 0)
      : NSRange(location: 0, length: markedText.utf16.count)
  }

  func hasMarkedText() -> Bool {
    !markedText.isEmpty
  }

  func attributedSubstring(forProposedRange range: NSRange, actualRange: NSRangePointer?)
    -> NSAttributedString?
  {
    nil
  }

  func validAttributesForMarkedText() -> [NSAttributedString.Key] {
    []
  }

  /// The active terminal pane's cursor cell in screen coordinates, where the input
  /// method places its candidate window.
  func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer?) -> NSRect {
    guard let pane = activePane, let view = terminalViews[pane], let cursor = view.cursorRect,
      let window
    else { return .zero }
    return window.convertToScreen(view.convert(cursor, to: nil))
  }

  func characterIndex(for point: NSPoint) -> Int {
    NSNotFound
  }
}

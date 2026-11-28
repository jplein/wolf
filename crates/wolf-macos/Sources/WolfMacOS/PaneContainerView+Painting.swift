// PaneContainerView's painting: statusbar strips, grids, cursor, dividers and scrollbars.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  // -- Synthetic scrollbar appearance / fade tuning -------------------------
  /// Track opacity (`.legacy` only).
  private static let scrollbarTrackAlpha: CGFloat = 0.12
  /// Thumb opacity at full visibility.
  private static let scrollbarThumbAlpha: CGFloat = 0.45
  /// How long an `.overlay` scrollbar stays fully visible after a scroll (s).
  private static let scrollbarOverlayFadeDelay: TimeInterval = 0.9
  /// How long an `.overlay` scrollbar takes to fade out after the delay (s).
  private static let scrollbarOverlayFadeDuration: TimeInterval = 0.4
  /// Repaint cadence while an `.overlay` scrollbar is fading (s).
  private static let scrollbarOverlayFadeTick: TimeInterval = 1.0 / 30.0

  // MARK: - Painting

  override func draw(_ dirtyRect: NSRect) {
    // Placed BEFORE the context guard so a no-context early return is still
    // counted; a near-zero sample is itself informative.
    let frameStart = FrameMetrics.begin()
    defer { FrameMetrics.end(.draw, frameStart) }

    guard let ctx = NSGraphicsContext.current?.cgContext else { return }

    // No font smoothing: on dark backgrounds it thickens light text until a regular weight reads as
    // bold. Plain grayscale antialiasing keeps the weight accurate.
    ctx.setShouldAntialias(true)
    ctx.setShouldSmoothFonts(false)

    // Grid 1's live defaults fill the padding, untiled gaps and every statusbar strip, so all match
    // the text area; the static fallback reads darker under a themed background.
    let outer = handle.read_frame_for_grid(Self.cmdlineGridId)
    let editorFg = WolfColor.packed(outer.default_fg(), fallback: WolfColor.fallbackFgRgb)
    let editorBg = WolfColor.packed(outer.default_bg(), fallback: WolfColor.fallbackBgRgb)
    ctx.setFillColor(WolfColor.cgColor(packed: editorBg))
    ctx.fill(bounds)

    let rects = paneRects()
    for (id, paneRect) in rects {
      guard let binding = panes[id], let grid = binding.boundGrid else { continue }
      // Skip the grid paint and its FFI frame read when a loaded preview web view fully covers the
      // grid rect. The statusbar is outside `gridRect` and always paints; see `PaneOcclusion`.
      let occluded = PaneOcclusion.isFullyOccluded(
        gridRect: geometry(
          for: gridRect(ofPane: paneRect), fullWidth: fullWidth(forGrid: grid)
        ).gridRect,
        by: previewOccluder(forWin: binding.win))
      // Explicit begin/end rather than `defer`, so the sample covers exactly the `paintPane` call.
      let paneStart = FrameMetrics.begin()
      // A terminal pane's view paints its content, so the placeholder's grid is never read.
      paintPane(
        grid: grid, paneRect: paneRect, active: id == activePane,
        paintsGrid: !occluded && terminalByPane[id] == nil, editorFg: editorFg,
        editorBg: editorBg, ctx: ctx)
      FrameMetrics.end(
        previewNamesByGrid[grid] != nil ? .drawPanePreview : .drawPaneEditor, paneStart)
    }
    drawDividers(rects, ctx: ctx)
    // The cmdline, completion popup and toast are overlay subviews that paint themselves.
    drawScrollbars(rects, ctx: ctx)
  }

  /// Paints one whole pane: the top statusbar strip, then the window grid below
  /// it. The pane body is painted the SAME whether active or not — the only
  /// active/inactive treatment is in the statusbar text (bold + full-strength
  /// filename on the active pane, regular-weight + dimmed on an inactive one).
  ///
  /// `paintsGrid == false` means the grid rect is fully occluded by an opaque
  /// preview web view: the statusbar still paints (it sits OUTSIDE the grid rect
  /// and is never covered), but the grid is skipped entirely.
  ///
  /// Sub-buckets recorded here: `pane.status` (the statusbar strip, recorded even
  /// for an occluded pane) and `pane.read` (the `read_frame_for_grid` FFI call,
  /// deliberately BELOW the `paintsGrid` guard so an occluded pane records none).
  ///
  /// `editorFg` and `editorBg` are the packed editor defaults `draw` read from grid 1,
  /// for the statusbar strip.
  private func paintPane(
    grid: UInt64, paneRect: CGRect, active: Bool, paintsGrid: Bool, editorFg: UInt32,
    editorBg: UInt32, ctx: CGContext
  ) {
    ctx.saveGState()
    ctx.clip(to: paneRect)

    let statusbarStart = FrameMetrics.begin()
    paintStatusbar(
      into: statusbarRect(ofPane: paneRect), grid: grid, paneRect: paneRect,
      active: active, fg: editorFg, bg: editorBg, ctx: ctx)
    FrameMetrics.end(.paneStatusbar, statusbarStart)

    // Return before `read_frame_for_grid`, whose per-cell clone is much of the saving. Skipping
    // `drawCursor` too is correct: an occluded pane's cursor is hidden under the web view.
    guard paintsGrid else {
      ctx.restoreGState()
      return
    }

    // Below the guard on purpose: an occluded pane records no `pane.read` sample, so
    // `count(pane.read) == count(draw.pane)` stays a meaningful check.
    let frameReadStart = FrameMetrics.begin()
    let frame = handle.read_frame_for_grid(grid)
    FrameMetrics.end(.paneFrameRead, frameReadStart)

    paintGrid(
      frame, into: gridRect(ofPane: paneRect), fullWidth: fullWidth(forGrid: grid), ctx: ctx)

    ctx.restoreGState()
  }

  /// Paints one window grid into the GRID rect `rect` (the pane minus its top
  /// statusbar strip).
  ///
  /// When the grid is capped narrower than the rect (`maxGridCols`, the ~90-char
  /// default) it is CENTERED via the geometry's paint offset; a `fullWidth` pane
  /// lifts the cap so the grid fills the rect. The whole grid rect is first filled
  /// with the grid's default background so the side margins blend with the grid.
  private func paintGrid(_ frame: FfiFrame, into rect: CGRect, fullWidth: Bool, ctx: CGContext) {
    let geo = geometry(for: rect, fullWidth: fullWidth)
    ctx.saveGState()
    ctx.clip(to: rect)

    // Fill the whole grid rect (including the side margins around a centered
    // grid) with the grid's default background, so the margins are seamless.
    ctx.setFillColor(WolfColor.cgColor(frame.default_bg(), fallback: WolfColor.fallbackBg))
    ctx.fill(rect)

    // Paint the (possibly centered) grid at its paint offset.
    ctx.saveGState()
    ctx.translateBy(
      x: rect.minX + CGFloat(geo.paintOffsetX),
      y: rect.minY + CGFloat(geo.paintOffsetY))
    // Timed at the call site: `defer` order against ARC release of locals is unspecified in Swift,
    // and this bucket exists to capture the `RustVec<FfiCell>` teardown at that release.
    let cellsStart = FrameMetrics.begin()
    paintCells(frame, ctx: ctx)
    FrameMetrics.end(.paneCells, cellsStart)

    if frame.cursor_visible() {
      // `begin()` must precede the whole statement: the `frame.cells()` argument is a deep clone
      // evaluated here, which a `defer` inside `drawCursor` would silently miss.
      let cursorStart = FrameMetrics.begin()
      drawCursor(ctx, frame: frame, cells: frame.cells(), cols: Int(frame.cols()))
      FrameMetrics.end(.paneCursor, cursorStart)
    }
    ctx.restoreGState()
    ctx.restoreGState()
  }

  /// Paints the per-pane statusbar strip: the background, the pane's base filename
  /// (primary line), and its display path (secondary line).
  ///
  /// The fill and the text take `fg` and `bg`, the editor defaults (`Normal`) that
  /// `draw` reads from grid 1 once per draw: the same value the grid and the padding
  /// fill with. The text colours and the filename's weight come from
  /// `WolfKeyMap.StatusbarText`.
  ///
  /// - Not the titlebar colour: a set `WolfTitlebar` colours the titlebar and never
  ///   the grid, and the strip must match the grid it sits on.
  /// - Not the pane's own frame: an occluded preview and a terminal pane never read
  ///   theirs, and their strips must still follow the theme.
  ///
  /// The text span comes from `WolfKeyMap.StatusbarTextSpan`, which aligns the text
  /// with the pane's CONTENT:
  ///
  /// - EDITOR panes: the grid is painted at `gRect.minX + PaneGeometry.paintOffsetX`
  ///   (the 90-column centering inset), so the text is indented by the same offset
  ///   and its right edge stays at `gRect.maxX`.
  /// - PREVIEW panes: the page's root style centres its content on the SAME
  ///   capped+CENTERED `geometry(…, fullWidth:).gridRect`, so a preview's statusbar is
  ///   indented by `paintOffsetX` exactly like an editor's. In full-width mode
  ///   `paintOffsetX == 0`, so the text lands flush at `gRect.minX`. The root style,
  ///   this span, and the draw loop's occlusion test all derive from the same
  ///   `geometry(…, fullWidth:)` cap and must change together.
  ///
  /// The kind comes from `previewNamesByGrid` (looked up ONCE, and reused for the
  /// filename/path override below) — the same predicate `drawScrollbars` uses.
  /// Text is truncated with a tail ellipsis; an unnamed buffer shows `[No Name]`
  /// with no path line.
  private func paintStatusbar(
    into strip: CGRect, grid: UInt64, paneRect: CGRect, active: Bool, fg: UInt32, bg: UInt32,
    ctx: CGContext
  ) {
    ctx.saveGState()
    ctx.clip(to: strip)

    ctx.setFillColor(WolfColor.cgColor(packed: bg))
    ctx.fill(strip)

    // One preview lookup decides both the span's pane kind and the name source, so "is this a
    // preview" has one source of truth per paint.
    let previewName = previewNamesByGrid[grid]

    // The span uses the inset grid rect, so the text sits inside the padding flush with the pane's
    // content; `StatusbarTextSpan` owns that arithmetic.
    let gRect = gridRect(ofPane: paneRect)
    let geo = geometry(for: gRect, fullWidth: fullWidth(forGrid: grid))
    let span = StatusbarTextSpan(
      gridLeft: Double(gRect.minX), gridWidth: Double(gRect.width),
      paintOffsetX: geo.paintOffsetX, kind: previewName != nil ? .preview : .editor)
    let textLeft = CGFloat(span.left)
    let textWidth = CGFloat(span.width)

    let layout = statusbarLayout
    // Path trackers skip a preview's scratch buffer, so its pane_status is "[No Name]"; show
    // `Preview: <basename>` and the source's display path instead.
    let filename: String
    let displayPath: String
    if let name = previewName {
      filename = "Preview: \(name)"
      // Show the source's cwd/home-relative path on the secondary line,
      // mirroring editor panes (empty → no path line via the guard below).
      displayPath = previewDisplayPathsByGrid[grid] ?? ""
    } else {
      let status = handle.pane_status_for_grid(grid)
      filename = status.filename().toString()
      displayPath = status.display_path().toString()
    }

    let text = StatusbarText(fg: fg, bg: bg, active: active)
    let primaryFont: NSFont =
      text.primaryBold
      ? .boldSystemFont(ofSize: CGFloat(statusbarPrimaryFontSize))
      : .systemFont(ofSize: CGFloat(statusbarPrimaryFontSize))

    let primaryRect = CGRect(
      x: textLeft, y: strip.minY + CGFloat(layout.primaryLineTop),
      width: textWidth, height: CGFloat(layout.primaryLineHeight))
    drawStatusbarText(
      filename, in: primaryRect, font: primaryFont, color: nsColor(packed: text.primary))

    if !displayPath.isEmpty {
      let secondaryRect = CGRect(
        x: textLeft, y: strip.minY + CGFloat(layout.secondaryLineTop),
        width: textWidth, height: CGFloat(layout.secondaryLineHeight))
      drawStatusbarText(
        displayPath, in: secondaryRect,
        font: .systemFont(ofSize: CGFloat(statusbarSecondaryFontSize)),
        color: nsColor(packed: text.secondary))
    }

    ctx.restoreGState()
  }

  /// The opaque sRGB `NSColor` of a packed `StatusbarText` colour, in the colour space
  /// the strip fill uses (see `WolfColor`).
  private func nsColor(packed: UInt32) -> NSColor {
    NSColor(
      srgbRed: CGFloat((packed >> 16) & 0xFF) / 255, green: CGFloat((packed >> 8) & 0xFF) / 255,
      blue: CGFloat(packed & 0xFF) / 255, alpha: 1)
  }

  /// Draws one line of statusbar `text` clipped to `rect`, tail-truncated in
  /// `font`/`color` (the view is flipped, so the top-left NSString draw is
  /// upright).
  private func drawStatusbarText(_ text: String, in rect: CGRect, font: NSFont, color: NSColor) {
    let paragraph = NSMutableParagraphStyle()
    paragraph.lineBreakMode = .byTruncatingTail
    let attrs: [NSAttributedString.Key: Any] = [
      .font: font,
      .foregroundColor: color,
      .paragraphStyle: paragraph,
    ]
    (text as NSString).draw(in: rect, withAttributes: attrs)
  }

  /// Paints all cells of `frame` at grid-local coordinates (the caller has already
  /// translated/clipped the context to the target rect). Each row fills every cell's
  /// background before it draws any glyph, so a glyph reaching past its cell (a
  /// symbols-face icon is about one em wide) is not overpainted by the next cell's fill.
  ///
  /// Records two sub-buckets: `pane.vec` (the `frame.cells()` deep clone alone)
  /// and `pane.glyphs` (the row loop, both passes). Both are nested INSIDE the
  /// caller's `pane.cells` bucket and do not account for all of it — the
  /// difference is the `RustVec<FfiCell>` teardown at ARC release.
  private func paintCells(_ frame: FfiFrame, ctx: CGContext) {
    let cols = Int(frame.cols())
    let rows = Int(frame.rows())
    let cellsVecStart = FrameMetrics.begin()
    let cells = frame.cells()
    FrameMetrics.end(.paneCellsVec, cellsVecStart)
    let cellW = metrics.cellWidth
    let cellH = metrics.cellHeight
    let glyphPainter = GlyphPainter(metrics: metrics)
    var glyphs: [(text: String, x: CGFloat, fg: CGColor, style: GlyphStyle)] = []

    // Not a `defer`: one registered here fires at function exit and swallows part of the teardown
    // that `pane.cells` exists to separate out. No timer goes inside a loop body.
    let glyphLoopStart = FrameMetrics.begin()
    for row in 0..<rows {
      let y = CGFloat(row) * cellH
      glyphs.removeAll(keepingCapacity: true)
      for col in 0..<cols {
        let index = row * cols + col
        guard index < cells.len() else { continue }
        let cell = cells[index]
        let x = CGFloat(col) * cellW

        let bg = WolfColor.cgColor(cell.bg(), fallback: WolfColor.fallbackBg)
        ctx.setFillColor(bg)
        ctx.fill(CGRect(x: x, y: y, width: cellW, height: cellH))

        let text = cell.text().toString()
        if !text.isEmpty {
          let fg = WolfColor.cgColor(cell.fg(), fallback: WolfColor.fallbackFg)
          let style = GlyphStyleResolver.resolve(
            flags: cell.flags(), fg: cell.fg(), special: cell.special())
          glyphs.append((text, x, fg, style))
        }
      }
      for glyph in glyphs {
        glyphPainter.drawGlyph(
          ctx, text: glyph.text, x: glyph.x, y: y, fg: glyph.fg, style: glyph.style)
      }
    }
    FrameMetrics.end(.paneGlyphLoop, glyphLoopStart)
  }

  /// Strokes a thin separator between adjacent panes (along each pane rect's
  /// interior right/bottom edge).
  private func drawDividers(_ rects: [(PaneId, CGRect)], ctx: CGContext) {
    // Compare against the pane-area edges, so the outermost panes' edges are not taken for
    // interior dividers.
    let areaW = bounds.width
    let areaH = paneAreaHeight
    ctx.setStrokeColor(NSColor.separatorColor.cgColor)
    ctx.setLineWidth(1)
    for (_, rect) in rects {
      if rect.maxX < areaW - 0.5 {
        ctx.stroke(CGRect(x: rect.maxX - 0.5, y: rect.minY, width: 0, height: rect.height))
      }
      if rect.maxY < areaH - 0.5 {
        ctx.stroke(CGRect(x: rect.minX, y: rect.maxY - 0.5, width: rect.width, height: 0))
      }
    }
  }

  // MARK: - Synthetic scrollbars

  /// Draws a synthetic, non-interactive scrollbar in each pane's right padding
  /// gutter, driven by that grid's `win_viewport` (topline/botline/linecount).
  ///
  /// Custom-drawn (not `NSScroller` subviews) so it composites cleanly into the
  /// single flat painting view. The track and thumb rectangles come from
  /// `WolfKeyMap.ScrollbarGeometry`; the visibility, fade and colours stay here,
  /// because they read AppKit state. It follows the system "Show scroll bars"
  /// setting: `.legacy` is always visible (with a faint track); `.overlay` fades in
  /// on scroll and out after a delay. The bar is position-only, with no thumb-drag.
  private func drawScrollbars(_ rects: [(PaneId, CGRect)], ctx: CGContext) {
    let alpha = currentScrollbarAlpha()
    guard alpha > 0 else { return }

    for (id, paneRect) in rects {
      guard let grid = panes[id]?.boundGrid else { continue }
      // A preview pane hosts a WKWebView (with its own scrolling), so suppress
      // the synthetic scrollbar over it.
      if previewNamesByGrid[grid] != nil { continue }
      let viewport: (top: UInt64, bottom: UInt64, count: UInt64)
      if let session = terminalByPane[id] {
        let frame = handle.terminal_frame(session)
        let offset = frame.scrollbar_offset()
        viewport = (offset, offset + frame.scrollbar_len(), frame.scrollbar_total())
      } else {
        let frame = handle.read_frame_for_grid(grid)
        viewport = (frame.topline(), frame.botline(), frame.linecount())
      }
      guard
        let bar = ScrollbarGeometry(
          paneRect: rect(from: paneRect), gridRect: rect(from: gridRect(ofPane: paneRect)),
          topline: viewport.top, botline: viewport.bottom, linecount: viewport.count)
      else { continue }

      let radius = CGFloat(ScrollbarGeometry.thickness / 2)
      if scrollerStyle == .legacy {
        let track = CGRect(x: bar.track.x, y: bar.track.y, width: bar.track.w, height: bar.track.h)
        ctx.setFillColor(CGColor(gray: 0.5, alpha: Self.scrollbarTrackAlpha * alpha))
        fillRounded(track, radius: radius, ctx: ctx)
      }
      let thumb = CGRect(x: bar.thumb.x, y: bar.thumb.y, width: bar.thumb.w, height: bar.thumb.h)
      ctx.setFillColor(CGColor(gray: 0.5, alpha: Self.scrollbarThumbAlpha * alpha))
      fillRounded(thumb, radius: radius, ctx: ctx)
    }
  }

  /// Fills `rect` as a rounded rectangle of the given corner `radius`.
  private func fillRounded(_ rect: CGRect, radius: CGFloat, ctx: CGContext) {
    let path = CGPath(
      roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
    ctx.addPath(path)
    ctx.fillPath()
  }

  /// The current scrollbar opacity: 1 always for `.legacy`; for `.overlay`, 1
  /// while within the fade delay after the last scroll, then ramping to 0 over the
  /// fade duration.
  private func currentScrollbarAlpha() -> CGFloat {
    guard scrollerStyle == .overlay else { return 1.0 }
    let elapsed = Date().timeIntervalSince(lastScrollTime)
    if elapsed < Self.scrollbarOverlayFadeDelay {
      return 1.0
    }
    let fade = (elapsed - Self.scrollbarOverlayFadeDelay) / Self.scrollbarOverlayFadeDuration
    return CGFloat(max(0.0, 1.0 - fade))
  }

  /// Marks scroll activity (so the `.overlay` scrollbar shows) and arms the fade
  /// tick timer; a no-op repaint trigger for `.legacy` (always visible).
  func scrollbarActivity() {
    lastScrollTime = Date()
    needsDisplay = true
    guard scrollerStyle == .overlay, scrollbarFadeTimer == nil else { return }
    scrollbarFadeTimer = Timer.scheduledTimer(
      withTimeInterval: Self.scrollbarOverlayFadeTick, repeats: true
    ) { [weak self] _ in
      self?.scrollbarFadeTick()
    }
  }

  /// One `.overlay` fade tick: repaint, and stop the timer once fully faded.
  private func scrollbarFadeTick() {
    needsDisplay = true
    if currentScrollbarAlpha() <= 0 {
      scrollbarFadeTimer?.invalidate()
      scrollbarFadeTimer = nil
    }
  }

  /// Reacts to a live "Show scroll bars" system setting change.
  @objc func scrollerStyleChanged() {
    scrollerStyle = NSScroller.preferredScrollerStyle
    needsDisplay = true
  }

  /// Overlays the mode-aware cursor (reverse-video colors resolved in Rust) at
  /// grid-local coordinates.
  private func drawCursor(
    _ ctx: CGContext, frame: FfiFrame, cells: RustVec<FfiCell>, cols: Int
  ) {
    let row = Int(frame.cursor_row())
    let col = Int(frame.cursor_col())
    let shape = CursorShape(rawValue: frame.cursor_shape()) ?? .block
    let rect = Cursor.rect(
      shape: shape,
      cellX: CGFloat(col) * metrics.cellWidth,
      cellY: CGFloat(row) * metrics.cellHeight,
      cellW: metrics.cellWidth,
      cellH: metrics.cellHeight,
      cellPercentage: frame.cursor_cell_percentage()
    )

    let fill = WolfColor.cgColor(frame.cursor_fill(), fallback: WolfColor.fallbackFg)
    ctx.setFillColor(fill)
    ctx.fill(rect)

    // Redraw the glyph under a block cursor in the readable (glyph) color.
    let index = row * cols + col
    if shape == .block, index >= 0, index < cells.len() {
      let text = cells[index].text().toString()
      if !text.isEmpty {
        let glyph = WolfColor.cgColor(frame.cursor_glyph(), fallback: WolfColor.fallbackBg)
        GlyphPainter(metrics: metrics).drawGlyph(
          ctx, text: text,
          x: CGFloat(col) * metrics.cellWidth,
          y: CGFloat(row) * metrics.cellHeight,
          fg: glyph,
          style: GlyphPainter.plainStyle)
      }
    }
  }
}

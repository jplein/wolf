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
  /// Repaint cadence while an `.overlay` scrollbar is fading (s).
  private static let scrollbarOverlayFadeTick: TimeInterval = 1.0 / 30.0
  /// The stroke width of a preview's theme chevron (pt).
  private static let themeChevronLineWidth: CGFloat = 1.25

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

    // The editor's live defaults fill the padding, untiled gaps and every statusbar strip, so all
    // match the text area; the static fallback reads darker under a themed background.
    let editorFg = WolfColor.packed(handle.default_fg(), fallback: WolfColor.fallbackFgRgb)
    let editorBg = WolfColor.packed(handle.default_bg(), fallback: WolfColor.fallbackBgRgb)
    // AppKit clips this fill, and every paint below, to the dirty rects; it is also each grid's
    // background, so a cell on it and a grid's margins need no fill of their own.
    ctx.setFillColor(WolfColor.cgColor(packed: editorBg))
    ctx.fill(bounds)

    let rects = paneRects()
    for (id, paneRect) in rects {
      // A pane no dirty rect reaches keeps its pixels, so its paint and its reads are skipped.
      guard needsToDraw(paneRect), let binding = panes[id], let grid = binding.boundGrid else {
        continue
      }
      let occluded = isGridOccluded(paneRect: paneRect, grid: grid, win: binding.win)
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
  /// Sub-buckets recorded here: `pane.status` (the statusbar strip, when it needs drawing,
  /// occluded pane or not) and `pane.read` (the `grid_frame` read, deliberately BELOW the
  /// `paintsGrid` guard so an occluded or clean grid records none).
  ///
  /// `editorFg` and `editorBg` are the packed editor defaults `draw` read through
  /// `default_fg()` and `default_bg()`, for the statusbar strip.
  private func paintPane(
    grid: UInt64, paneRect: CGRect, active: Bool, paintsGrid: Bool, editorFg: UInt32,
    editorBg: UInt32, ctx: CGContext
  ) {
    ctx.saveGState()
    ctx.clip(to: paneRect)

    let strip = statusbarRect(ofPane: paneRect)
    if needsToDraw(strip) {
      let statusbarStart = FrameMetrics.begin()
      paintStatusbar(
        into: strip, grid: grid, paneRect: paneRect, active: active, fg: editorFg, bg: editorBg,
        ctx: ctx)
      FrameMetrics.end(.paneStatusbar, statusbarStart)
    }

    // Return before the frame read when the grid is covered or clean. Skipping the cursor too is
    // correct: an occluded pane's cursor is hidden under the web view.
    let gRect = gridRect(ofPane: paneRect)
    guard paintsGrid, needsToDraw(gRect) else {
      ctx.restoreGState()
      return
    }

    let frameReadStart = FrameMetrics.begin()
    let frame = handle.grid_frame(grid)
    FrameMetrics.end(.paneFrameRead, frameReadStart)

    paintGrid(
      frame, into: gRect, fullWidth: fullWidth(forGrid: grid), background: editorBg, ctx: ctx)

    ctx.restoreGState()
  }

  /// Paints the rows of `frame` a dirty rect reaches into the GRID rect `rect` (the pane
  /// minus its top statusbar strip), and the cursor when its row is among them.
  ///
  /// When the grid is capped narrower than the rect (at `maxGridCols`, the default),
  /// it is CENTERED via the geometry's paint offset; a `fullWidth` pane
  /// lifts the cap so the grid fills the rect. `draw` has already filled the rect,
  /// margins included, with `background`, the grid's default background.
  private func paintGrid(
    _ frame: FfiGridFrame, into rect: CGRect, fullWidth: Bool, background: UInt32,
    ctx: CGContext
  ) {
    let geo = geometry(for: rect, fullWidth: fullWidth)
    let originX = rect.minX + CGFloat(geo.paintOffsetX)
    let originY = rect.minY + CGFloat(geo.paintOffsetY)
    let width = CGFloat(frame.cols()) * metrics.cellWidth
    // AppKit unions a wake's dirty rects into one, so rows between two dirty ones test true too.
    let rows = (0..<Int(frame.rows())).filter { row in
      needsToDraw(
        CGRect(
          x: originX, y: originY + CGFloat(row) * metrics.cellHeight, width: width,
          height: metrics.cellHeight))
    }
    ctx.saveGState()
    ctx.clip(to: rect)
    ctx.translateBy(x: originX, y: originY)
    let cellsStart = FrameMetrics.begin()
    let painted = paintRows(frame, rows: rows, background: background, ctx: ctx)
    FrameMetrics.end(.paneCells, cellsStart)

    // The block cursor's glyph is its row's decoded cell, so the cursor copies no grid.
    let cursor = frame.cursor()
    if cursor.visible, let paint = painted[Int(cursor.row)] {
      let cursorStart = FrameMetrics.begin()
      drawCursor(cursor, text: paint.inkedText(at: Int(cursor.col)), ctx: ctx)
      FrameMetrics.end(.paneCursor, cursorStart)
    }
    ctx.restoreGState()
  }

  /// Whether a loaded preview web view fully covers the grid of the pane at `paneRect`, so
  /// `draw` skips the grid with its frame read; see `PaneOcclusion`.
  func isGridOccluded(paneRect: CGRect, grid: UInt64, win: Int64) -> Bool {
    let geo = geometry(for: gridRect(ofPane: paneRect), fullWidth: fullWidth(forGrid: grid))
    return PaneOcclusion.isFullyOccluded(gridRect: geo.gridRect, by: previewOccluder(forWin: win))
  }

  /// Where `grid`, painted in the pane at `paneRect`, puts its first cell, in this view's
  /// coordinates: the grid rect's origin plus the geometry's paint offset.
  func gridOrigin(ofPane paneRect: CGRect, grid: UInt64) -> CGPoint {
    let rect = gridRect(ofPane: paneRect)
    let geo = geometry(for: rect, fullWidth: fullWidth(forGrid: grid))
    return CGPoint(
      x: rect.minX + CGFloat(geo.paintOffsetX), y: rect.minY + CGFloat(geo.paintOffsetY))
  }

  /// Paints the per-pane statusbar strip: the background, the pane's base filename
  /// (primary line), its display path (secondary line) and, on a preview, its theme label
  /// at the primary line's right end, where `previewThemeLabel(grid:paneRect:)` places it.
  ///
  /// The fill and the text take `fg` and `bg`, the editor defaults (`Normal`) that
  /// `draw` reads once per draw: the same value the grid and the padding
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
  ///   (the inset that centers a grid capped at `maxGridCols`), so the text is
  ///   indented by the same offset and its right edge stays at `gRect.maxX`.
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

    // A preview's theme label takes the line's right end, and the file name what it leaves.
    let theme = previewThemeLabel(grid: grid, paneRect: paneRect)
    let primaryRect = CGRect(
      x: textLeft, y: strip.minY + CGFloat(layout.primaryLineTop),
      width: theme.map { CGFloat($0.layout.nameWidth) } ?? textWidth,
      height: CGFloat(layout.primaryLineHeight))
    drawStatusbarText(
      filename, in: primaryRect, font: primaryFont, color: nsColor(packed: text.primary))
    if let theme {
      paintThemeLabel(theme.title, theme.layout, color: nsColor(packed: text.secondary), ctx: ctx)
    }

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

  /// Paints a preview's theme label `title` where `label` places it, in the strip's font at the
  /// file name's size and in `color`, and the chevron after it, a "v" stroked from code across
  /// the chevron's box, centred on the label's x-height.
  private func paintThemeLabel(
    _ title: String, _ label: PreviewThemeLabel, color: NSColor, ctx: CGContext
  ) {
    guard let box = label.label, let chevron = label.chevron else { return }
    let font = themeLabelFont
    drawStatusbarText(
      title, in: CGRect(x: box.x, y: box.y, width: box.w, height: box.h), font: font,
      color: color)
    // The view is flipped: the x-height's middle is half of it above the baseline.
    let middle =
      CGFloat(box.y) + NSLayoutManager().defaultBaselineOffset(for: font)
      - font.xHeight / 2
    let left = CGFloat(chevron.x)
    let width = CGFloat(chevron.w)
    ctx.saveGState()
    ctx.setStrokeColor(color.cgColor)
    ctx.setLineWidth(Self.themeChevronLineWidth)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.move(to: CGPoint(x: left, y: middle - width / 4))
    ctx.addLine(to: CGPoint(x: left + width / 2, y: middle + width / 4))
    ctx.addLine(to: CGPoint(x: left + width, y: middle - width / 4))
    ctx.strokePath()
    ctx.restoreGState()
  }

  /// Paints pane `pane`'s statusbar strip as `draw` paints it, with its top-left corner at
  /// `origin` in `ctx`, for a pane drag's ghost; nothing when the pane shows no grid.
  func paintStrip(of pane: PaneId, at origin: CGPoint, ctx: CGContext) {
    guard let paneRect = paneRects().first(where: { $0.0 == pane })?.1,
      let grid = panes[pane]?.boundGrid
    else { return }
    let strip = statusbarRect(ofPane: paneRect)
    ctx.saveGState()
    // `draw`'s text settings, so the copy's text keeps the strip's weight.
    ctx.setShouldAntialias(true)
    ctx.setShouldSmoothFonts(false)
    ctx.translateBy(x: origin.x - strip.minX, y: origin.y - strip.minY)
    paintStatusbar(
      into: strip, grid: grid, paneRect: paneRect, active: pane == activePane,
      fg: WolfColor.packed(handle.default_fg(), fallback: WolfColor.fallbackFgRgb),
      bg: WolfColor.packed(handle.default_bg(), fallback: WolfColor.fallbackBgRgb), ctx: ctx)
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

  /// Paints `rows` of `frame`, ascending, at grid-local coordinates over rows `draw` filled
  /// with `background`, and returns each painted row's decoding, for the cursor's glyph.
  /// Each row fills its cells' backgrounds before it draws any glyph, so a glyph reaching
  /// past its cell (a symbols-face icon is about one em wide) is not overpainted.
  ///
  /// Records two sub-buckets nested INSIDE the caller's `pane.cells`: `pane.vec`, the rows'
  /// reads across the bridge and their decoding, and `pane.glyphs`, their fills and glyphs.
  private func paintRows(
    _ frame: FfiGridFrame, rows: [Int], background: UInt32, ctx: CGContext
  ) -> [Int: GridRowPaint] {
    let cellW = metrics.cellWidth
    let cellH = metrics.cellHeight
    // A read pass and a paint pass, so no timer goes inside a loop body.
    let readStart = FrameMetrics.begin()
    var painted: [Int: GridRowPaint] = [:]
    for row in rows {
      painted[row] = GridRowPaint(
        Self.columns(of: frame.row(UInt16(row))), background: background,
        unsetBackground: WolfColor.fallbackBgRgb)
    }
    FrameMetrics.end(.paneCellsVec, readStart)

    let glyphPainter = GlyphPainter(metrics: metrics)
    let glyphStart = FrameMetrics.begin()
    for row in rows {
      guard let paint = painted[row] else { continue }
      let y = CGFloat(row) * cellH
      for fill in paint.fills {
        ctx.setFillColor(WolfColor.cgColor(packed: fill.rgb))
        ctx.fill(CGRect(x: CGFloat(fill.col) * cellW, y: y, width: cellW, height: cellH))
      }
      for glyph in paint.glyphs {
        let x = CGFloat(glyph.col) * cellW
        if let text = glyph.text {
          let fg = WolfColor.cgColor(glyph.fg, fallback: WolfColor.fallbackFg)
          glyphPainter.drawGlyph(ctx, text: text, x: x, y: y, fg: fg, style: glyph.style)
        } else {
          glyphPainter.drawDecorations(ctx, x: x, y: y, style: glyph.style)
        }
      }
    }
    FrameMetrics.end(.paneGlyphLoop, glyphStart)
    return painted
  }

  /// Row `row`'s columns, each vector copied once through `as_ptr()` inside
  /// `withExtendedLifetime`: iterating a `RustVec` crosses the bridge once per element.
  private static func columns(of row: FfiGridRowRef) -> GridRowPaint.Columns {
    GridRowPaint.Columns(
      text: Array(row.text().toString().utf8), ends: copy(row.text_ends()), fg: copy(row.fg()),
      bg: copy(row.bg()), special: copy(row.special()), flags: copy(row.flags()))
  }

  /// `vec`'s elements, copied through its buffer before Swift may release it.
  private static func copy<T>(_ vec: RustVec<T>) -> [T.SelfRef] {
    withExtendedLifetime(vec) {
      Array(UnsafeBufferPointer(start: vec.as_ptr(), count: vec.len()))
    }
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

  /// Draws each pane's scrollbar in its right padding gutter, where `scrollbar(of:at:)` places
  /// it.
  ///
  /// Custom-drawn (not `NSScroller` subviews) so it composites cleanly into the
  /// single flat painting view. The track and thumb rectangles come from
  /// `WolfKeyMap.ScrollbarGeometry`; the colours stay here, and the opacity follows
  /// `WolfKeyMap.ScrollbarFade` by the system "Show scroll bars" setting: `.legacy` is always
  /// visible (with a faint track); `.overlay` shows while the pointer is over a bar or holds
  /// a thumb, and after a scroll, then fades out after a delay.
  private func drawScrollbars(_ rects: [(PaneId, CGRect)], ctx: CGContext) {
    let alpha = currentScrollbarAlpha()
    guard alpha > 0 else { return }

    for (id, paneRect) in rects {
      guard needsToDraw(paneRect), let bar = scrollbar(of: id, at: paneRect)?.bar else {
        continue
      }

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

  /// The current scrollbar opacity, by `ScrollbarFade`.
  func currentScrollbarAlpha() -> CGFloat {
    CGFloat(
      ScrollbarFade.alpha(
        overlay: scrollerStyle == .overlay, held: scrollbarHeld,
        elapsed: Date().timeIntervalSince(lastScrollbarActivity)))
  }

  /// Marks scroll activity (so the `.overlay` scrollbar shows) and arms the fade
  /// tick timer unless a bar is held; a no-op repaint trigger for `.legacy` (always visible).
  func scrollbarActivity() {
    lastScrollbarActivity = Date()
    needsDisplay = true
    guard scrollerStyle == .overlay, !scrollbarHeld, scrollbarFadeTimer == nil else { return }
    scrollbarFadeTimer = Timer.scheduledTimer(
      withTimeInterval: Self.scrollbarOverlayFadeTick, repeats: true
    ) { [weak self] _ in
      self?.scrollbarFadeTick()
    }
  }

  /// One `.overlay` fade tick: repaint, and stop the timer once fully faded, or once a bar is
  /// held, whose end arms it again.
  private func scrollbarFadeTick() {
    needsDisplay = true
    if scrollbarHeld || currentScrollbarAlpha() <= 0 {
      scrollbarFadeTimer?.invalidate()
      scrollbarFadeTimer = nil
    }
  }

  /// Reacts to a live "Show scroll bars" system setting change.
  @objc func scrollerStyleChanged() {
    scrollerStyle = NSScroller.preferredScrollerStyle
    needsDisplay = true
  }

  /// Overlays the mode-aware cursor at grid-local coordinates, its colours resolved in Rust,
  /// a block redrawing `text`, the glyph of the cell under it, in the cursor's glyph colour.
  private func drawCursor(_ cursor: FfiGridCursor, text: String?, ctx: CGContext) {
    let shape = CursorShape(ffi: cursor.shape)
    let x = CGFloat(cursor.col) * metrics.cellWidth
    let y = CGFloat(cursor.row) * metrics.cellHeight
    let rect = Cursor.rect(
      shape: shape, cellX: x, cellY: y, cellW: metrics.cellWidth, cellH: metrics.cellHeight,
      cellPercentage: cursor.cell_percentage)
    let fill = GridRowPaint.color(packed: cursor.fill)
    ctx.setFillColor(WolfColor.cgColor(fill, fallback: WolfColor.fallbackFg))
    ctx.fill(rect)

    guard shape == .block, let text else { return }
    let glyph = WolfColor.cgColor(
      GridRowPaint.color(packed: cursor.glyph), fallback: WolfColor.fallbackBg)
    GlyphPainter(metrics: metrics).drawGlyph(
      ctx, text: text, x: x, y: y, fg: glyph, style: GlyphPainter.plainStyle)
  }
}

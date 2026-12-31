// PaneContainerView's pages, a preview's or an edit-in-place pane's: web views, loads and links.

import AppKit
import CoreText
import WebKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// The private content world every preview user script, script message handler and script
  /// evaluation runs in, which a previewed document's own script cannot reach.
  static let previewWorld = WKContentWorld.world(name: PreviewSeam.contentWorldName)

  /// Evaluates the app's own `js` in `web`'s main frame, in `previewWorld`.
  private func evaluatePreviewJS(_ js: String, in web: WKWebView?) {
    web?.evaluateJavaScript(js, in: nil, in: Self.previewWorld, completionHandler: nil)
  }

  /// Loads core's `html` into preview window `win`'s `web`, recording the load first so that
  /// `admitPreviewNavigation` lets WebKit's navigation for it through, once, and journaling it,
  /// and returns the navigation `loadHTMLString` started.
  @discardableResult
  func loadPreviewDocument(_ html: String, into web: WKWebView, win: Int64, baseURL: URL?)
    -> WKNavigation?
  {
    previewAppLoads[win, default: PreviewSeam.AppLoads()].issue(baseURL: baseURL)
    recordPreviewLoad(.issued(baseURL?.absoluteString), win: win)
    return web.loadHTMLString(html, baseURL: baseURL)
  }

  /// Whether a main-frame navigation of preview window `win` to `url` answers a load
  /// `loadPreviewDocument` issued, consuming it; `isOther` is whether its type is `.other`. The
  /// window's load journal records the answer.
  func admitPreviewNavigation(win: Int64, url: URL?, isOther: Bool) -> Bool {
    let admitted = previewAppLoads[win]?.admit(url: url, isOther: isOther) ?? false
    recordPreviewLoad(
      .policy(admitted: admitted, url: url?.absoluteString, isOther: isOther), win: win)
    return admitted
  }

  /// Records `event` in window `win`'s load journal at the current uptime, while the window has
  /// a web view, so a late callback for a removed one leaves no journal behind.
  func recordPreviewLoad(_ event: PreviewSeam.LoadJournal.Event, win: Int64) {
    guard previewWebViews[win] != nil else { return }
    previewLoadJournals[win, default: PreviewSeam.LoadJournal()].record(
      event, at: ProcessInfo.processInfo.systemUptime)
  }

  /// Which of window `win`'s navigations `navigation` is, by the identity that
  /// `previewLoadSettled(win:navigation:succeeded:)` compares: the latest,
  /// `previewNavigations[win]`, one it superseded, or one arriving while the window awaits none.
  func previewNavigationKind(win: Int64, _ navigation: WKNavigation?)
    -> PreviewSeam.LoadJournal.Navigation
  {
    guard let latest = previewNavigations[win] else { return .unawaited }
    return latest === navigation ? .latest : .superseded
  }

  /// The root style preview window `win`'s page carries or has last been sent, or `nil` when
  /// it has none: `PreviewWidthSeam.rootStyle` for the pane's placement and source width.
  func previewRootStyle(forWin win: Int64) -> String? {
    previewRootStyles[win]
  }

  /// The curtain over preview window `win`'s web view, or `nil` when it has no web view.
  func previewCurtain(forWin win: Int64) -> PreviewCurtainView? {
    previewCurtains[win]
  }

  /// Whether the ACTIVE pane is in PREVIEW mode: its window carries a preview in
  /// the live `previews()` snapshot (`PaneModeSeam` — derived, never stored).
  /// Read by the window controller / picker to route a file or buffer activation
  /// (preview mode → `preview_file` / `preview_buffer`; edit mode → `open` /
  /// `switch_buffer`).
  var activePaneIsPreview: Bool {
    // `previews()` yields borrowed refs valid only in the loop body, so copy `win()` out inside it.
    var previewWins = Set<Int64>()
    for preview in handle.previews() {
      previewWins.insert(preview.win())
    }
    return PaneModeSeam.mode(activeWin: activeWin, previewWins: previewWins) == .preview
  }

  /// The absolute path of the SOURCE Markdown file the ACTIVE pane is previewing,
  /// or `nil` when that pane is in edit mode. Read by the sidebar, which marks
  /// what the active pane SHOWS — a preview scratch buffer is unnamed, so
  /// `WolfCoreHandle.current_file` reports "" for it.
  ///
  /// Identity is `activeWin` — the per-VIEW active pane — for the same reason
  /// spelled out on `activePaneSelection`.
  var activePreviewSourcePath: String? {
    let win = activeWin
    guard win != 0 else { return nil }
    // `previews()` yields borrowed `FfiPreviewRef`s valid only for the loop body,
    // so the path is copied out INSIDE the iteration.
    for preview in handle.previews() where preview.win() == win {
      return preview.source_path().toString()
    }
    return nil
  }

  /// The copyable selection the ACTIVE pane's page last pushed, or `nil` when the active
  /// pane hosts no page (no entry exists for its window) or its page reported no selection.
  ///
  /// Identity is `activeWin`, the pane this view shows as active, and never
  /// `handle.active_win()`. Unlike `WolfWindowController.historyWin` there is NO
  /// `active_win()` fallback here; a `0` (unbound) active pane simply has nothing
  /// to copy.
  var activePaneSelection: PreviewCopySeam.Selection? {
    let win = activeWin
    guard win != 0 else { return nil }
    return previewSelections[win]
  }

  /// The page each window hosts, from core's `previews()` and `in_place()` rows joined by
  /// `PageHostSeam.pages`.
  func hostedPages() -> [Int64: PageHostSeam.Page] {
    // Both calls yield borrowed refs valid only in the loop body, so copy each row out inside it.
    var previews: [Int64: PageHostSeam.PreviewRow] = [:]
    for preview in handle.previews() {
      let document = PageHostSeam.Document(
        sourceBufnr: preview.source_bufnr(), bodyVersion: preview.body_version(),
        sourcePath: preview.source_path().toString(), baseURI: preview.base_uri().toString(),
        fullWidth: preview.source_full_width(),
        cursor: PreviewScrollSeam.CursorPos(
          line: preview.source_cursor_line(), col: preview.source_cursor_col()))
      previews[preview.win()] = PageHostSeam.PreviewRow(
        document: document, name: preview.source_name().toString(),
        displayPath: preview.source_display_path().toString(),
        historyScroll: preview.has_history_scroll() ? preview.history_scroll() : nil)
    }
    var inPlace: [Int64: PageHostSeam.Document] = [:]
    for row in handle.in_place() {
      inPlace[row.win()] = PageHostSeam.Document(
        sourceBufnr: row.source_bufnr(), bodyVersion: row.body_version(),
        sourcePath: row.source_path().toString(), baseURI: row.base_uri().toString(),
        fullWidth: row.source_full_width(),
        cursor: PreviewScrollSeam.CursorPos(line: row.cursor_line(), col: row.cursor_col()))
    }
    return PageHostSeam.pages(previews: previews, inPlace: inPlace)
  }

  /// Reconciles the hosted `WKWebView`s with `hostedPages()`, every page a preview's or an
  /// edit-in-place pane's.
  ///
  /// For every pane bound to a window that hosts a page, ensure a `WKWebView` spanning the
  /// pane below its statusbar strip, and reload it with the body core pushed for its document
  /// whenever its body version moves or its pane's theme changes (the live-on-change gate; core
  /// renders a keystroke burst on its own cadence). Every such window is recorded in `pageKinds`,
  /// so `scrollbar(of:at:)` gives the pane no scrollbar, and a preview's grid in
  /// `previewNamesByGrid`, so `paintStatusbar` shows `Preview: <name>`. Web views for windows
  /// that no longer host a page (or closed) are removed.
  ///
  /// A preview whose pane zoom hides stays live: its web view is kept, or created,
  /// with `isHidden` set, and it keeps reloading. A removed one would reload and lose
  /// its scroll state on unzoom; a shown one would paint over the zoomed pane. Only
  /// windows bound to no pane of this view reach the removal.
  ///
  /// `web.frame` is `PreviewWidthSeam.placement`'s: the pane below its strip, stopping
  /// `dividerHitTolerance` short of a bordering divider so its line and drag stay the
  /// container's. The page caps its own content through `PreviewWidthSeam.rootStyle`,
  /// sent when it changes, which lands the content on the capped+CENTERED
  /// `geometry(…, fullWidth: source_full_width()).gridRect`. `paintStatusbar`'s
  /// `.preview` span and the draw loop's occlusion test read that same rect, which
  /// `web.frame` contains, so the style and those two must change together.
  ///
  /// The same style carries the editor's cells for a theme that reads them, as
  /// `wolf_ffi_editor_cell_properties` writes them from the pane's theme and the grid's
  /// metrics, and the page's colours, `preview_colour_properties()`. The web view's `pageZoom`
  /// is `wolf_ffi_page_zoom` for the pane's theme at `fontScale`, set before the style, whose
  /// lengths are the view's points over it (`specs/preview.md#font-size`). The web view's
  /// `underPageBackgroundColor` takes `Normal`'s background, `default_bg()`, and the window's
  /// `PreviewCurtainView` covers the web view in it until the page first finishes loading.
  ///
  /// ATOMICITY, LOAD-BEARING: this one function both rebuilds `previewNamesByGrid` and
  /// `pageKinds` (cleared and repopulated below) and sets the webview frames, in the SAME
  /// pass, and it runs BEFORE `invalidateDamage()`, the wake's last step, which samples
  /// both maps into each pane's `PanePaintKey` and invalidates — AppKit's
  /// `draw(_:)` runs later in the run loop, never synchronously inside the wake. So every
  /// painted frame sees a map and a webview SET written together: a pane can never
  /// be drawn with `.preview` alignment while it has no webview. Do NOT move the map
  /// rebuild out of this function, do NOT reorder the call after
  /// `invalidateDamage()`, and do NOT convert the `removeAll`-then-rebuild pattern
  /// to an incremental update.
  ///
  /// The guarantee covers the map and the webview set, NOT frame freshness. A repaint
  /// that does not run through a wake — `setFrameSize`, which sets `needsDisplay = true`
  /// without calling this function — recomputes the statusbar span from LIVE geometry on
  /// every `draw(_:)` while `web.frame` and the page's style still hold the previous ones.
  /// So the statusbar is never stale; only the web view lags, and it converges on the next
  /// wake via `syncGridSizes` → `handle.resize`. `applyMetrics` calls this function, since a
  /// font-size change moves `cellWidth` (hence the style's `max-width`), `statusbarHeight`
  /// (hence the frame's top), the editor's cells a Manuscript page sets its text on and the
  /// font scale another theme's page is zoomed by.
  ///
  /// Each edit-in-place page is then presented its window's frame (`presentPageFrames(_:)`), and
  /// asked its grid when its shape changed (`askPageGrid(win:)`); a present that changes the
  /// columns that fit its slot has the page post it (`pageGridPosted(win:answer:)`). A window
  /// whose page stops being an edit-in-place page drops its grid record, and the pass then ends
  /// with `syncGridSizes()`, so its pane takes the native cells' size in the same wake, and
  /// forgets what it recorded as handed to the page (`forgetPageRecords(win:)`).
  func syncPreviewWebViews() {
    let wasInPlace = Set(pageKinds.filter { $0.value == .editInPlace }.keys)
    pageKinds.removeAll(keepingCapacity: true)
    previewNamesByGrid.removeAll(keepingCapacity: true)
    previewDisplayPathsByGrid.removeAll(keepingCapacity: true)
    previewFullWidthByGrid.removeAll(keepingCapacity: true)
    var liveWins = Set<Int64>()
    var current: [Int64: PreviewSeam.PreviewLoad] = [:]
    var currentCursors: [Int64: PreviewScrollSeam.CursorPos] = [:]
    let rects = paneRects()
    // Neovim always reports a `Normal` background, so `nil` is only the moment before it does.
    let normal = handle.default_bg()
    let background: UInt32? = normal.set ? normal.rgb : nil
    let colours = handle.preview_colour_properties().toString()

    let pages = hostedPages()
    for (win, page) in pages {
      guard let pane = paneForWin(win), let grid = panes[pane]?.boundGrid else { continue }
      liveWins.insert(win)
      pageKinds[win] = page.kind
      // A page that comes back sends its answer again, though it equals the size last sent.
      if page.kind != .editInPlace {
        pageGridSizes.removeValue(forKey: win)
        pageShapesAsked[win] = nil
        forgetPageRecords(win: win)
      } else {
        // A preview's string can name the body a frame names, so it goes before the frame.
        // See specs/preview-navigation.md#a-previews-page
        if pagerPaints[win] != nil, let web = previewWebViews[win] {
          handPaint("", to: web)
        }
        forgetPagerRecords(win: win)
      }
      if let name = page.statusbarName {
        previewNamesByGrid[grid] = name
      }
      if let path = page.statusbarPath {
        previewDisplayPathsByGrid[grid] = path
      }
      let document = page.document
      let sourceFullWidth = document.fullWidth
      previewFullWidthByGrid[grid] = sourceFullWidth
      let paneTheme = published.paneThemes[pane]

      // `PreviewLoad` keeps the cursor out, so a cursor-only change cannot arm the reload. Version 0
      // is no body yet, and a pane with no theme yet has no load either.
      if document.bodyVersion > 0, let theme = paneTheme {
        current[win] = PreviewSeam.PreviewLoad(
          sourceBufnr: document.sourceBufnr, bodyVersion: document.bodyVersion, theme: theme)
      }
      // The PARALLEL cursor map, feeding the independent (cheap, JS-only) scroll
      // gate below.
      currentCursors[win] = document.cursor

      let web = ensurePreviewWebView(for: win)
      let curtain = previewCurtains[win]
      guard let paneRect = rects.first(where: { $0.0 == pane })?.1 else {
        web.isHidden = true
        curtain?.isHidden = true
        continue
      }
      // The page centres its content on the capped `geometry(…, fullWidth:)` rect that the occlusion
      // test and the statusbar span read, so the style and those two must change together.
      let placement = PreviewWidthSeam.placement(
        pane: rect(from: paneRect),
        area: Rect(x: 0, y: 0, w: Double(bounds.width), h: Double(paneAreaHeight)),
        statusbarHeight: Double(statusbarHeight), dividerBand: Double(Self.dividerHitTolerance))
      web.frame = CGRect(
        x: placement.frame.x, y: placement.frame.y, width: placement.frame.w,
        height: placement.frame.h)
      web.isHidden = false
      let zoom = wolf_ffi_page_zoom(paneTheme ?? "", fontScale)
      if web.pageZoom != CGFloat(zoom) {
        web.pageZoom = CGFloat(zoom)
      }
      let cells = wolf_ffi_editor_cell_properties(
        paneTheme ?? "", Double(CTFontGetSize(metrics.font)), Double(metrics.cellHeight)
      ).toString()
      let style = PreviewWidthSeam.rootStyle(
        maxCols: sourceFullWidth ? nil : Self.maxGridCols, cellWidth: Double(metrics.cellWidth),
        padding: EditorInset.padding, placement: placement, colours: colours, cells: cells,
        zoom: zoom)
      if let script = PreviewWidthSeam.styleUpdate(applied: previewRootStyles[win], wanted: style) {
        previewRootStyles[win] = style
        evaluatePreviewJS(script, in: web)
        web.underPageBackgroundColor = background.flatMap {
          NSColor(cgColor: WolfColor.cgColor(packed: $0))
        }
      }
      if let curtain {
        curtain.frame = web.frame
        curtain.layer?.backgroundColor = background.map { WolfColor.cgColor(packed: $0) }
        curtain.isHidden = background == nil || previewLoadedWins.contains(win)
      }
      if page.kind == .editInPlace {
        askPageGrid(win: win)
      }
    }
    presentPageFrames(pages)

    // Only cheap layout runs per wake; the reload is debounced. `lastPreviewLoads` updates
    // in the coalesced `perform`, not here, so the gate survives the debounce.
    if !PreviewSeam.winsNeedingReload(current: current, loaded: lastPreviewLoads).isEmpty {
      previewReloadCoalescer.request()
    }

    // The independent cursor-follow gate: no RPC or reload, one `evaluateJavaScript` per window.
    // `lastPreviewCursors` updates in the coalesced `perform`, so the gate survives the debounce.
    if !PreviewScrollSeam.winsNeedingScroll(current: currentCursors, applied: lastPreviewCursors)
      .isEmpty
    {
      previewScrollCoalescer.request()
    }

    for win in Array(previewWebViews.keys) where !liveWins.contains(win) {
      removePreviewWebView(win)
    }
    if !wasInPlace.subtracting(pageKinds.filter { $0.value == .editInPlace }.keys).isEmpty {
      syncGridSizes()
    }

    // A preview's web view that a call made first responder stays so when Edit turns it in place.
    for win in liveWins {
      reclaimKeyboard(fromPageOf: win)
    }
  }

  /// The coalesced preview-reload pass (the `previewReloadCoalescer`'s `perform`,
  /// run once per debounce window on the main thread). Re-reads the hosted pages
  /// (`hostedPages()`) into a win → `PreviewLoad` map, then for each window whose bound
  /// source BUFFER or pane's theme changed or whose `bodyVersion` moved past
  /// `lastPreviewLoads` (via `winsNeedingReload`) and whose hosted web view still exists, reads
  /// the pushed body (`pushed_body`) and patches it into a preview's page or swaps it into an
  /// edit-in-place one, or loads its page in its theme. The per-window bufnr, version or theme
  /// gate here is the redundant-reload guard; the coalescer bounds the rate.
  ///
  /// Once a window has a frame, no body is swapped into its edit-in-place page here: the page
  /// takes only a body a frame names, in the script that presents that frame
  /// (`presentPageFrames(_:)`), and `lastPreviewLoads` keeps the load the page holds. The pass
  /// decides so before it reads the body, so it reads none for such a page and keeps the selection
  /// cached for it. Before its first frame the page takes the newest body with nothing active
  /// (`PagePresentationSeam.swapJS`). A full load records no frame, and its finish presents one.
  func reloadDirtyPreviews() {
    let reloadStart = FrameMetrics.begin()
    defer { FrameMetrics.end(.previewReload, reloadStart) }

    var current: [Int64: PreviewSeam.PreviewLoad] = [:]
    var currentCursors: [Int64: PreviewScrollSeam.CursorPos] = [:]
    var historyScrolls: [Int64: Double] = [:]
    var kinds: [Int64: PageHostSeam.Kind] = [:]
    for (win, page) in hostedPages() {
      let document = page.document
      kinds[win] = page.kind
      let theme = paneForWin(win).flatMap { published.paneThemes[$0] }
      // CRITICAL INVARIANT (see `syncPreviewWebViews`): `PreviewLoad` keeps the cursor out, so a
      // cursor-only change can never arm a reload.
      if document.bodyVersion > 0, let theme {
        current[win] = PreviewSeam.PreviewLoad(
          sourceBufnr: document.sourceBufnr, bodyVersion: document.bodyVersion, theme: theme)
      }
      currentCursors[win] = document.cursor
      if let scroll = page.historyScroll {
        historyScrolls[win] = scroll
      }
      // The source path classifies a clicked link same-vs-cross file (PreviewLinkSeam); the base
      // resolves relative links and images.
      previewSourcePaths[win] = document.sourcePath
      previewBaseURIs[win] = document.baseURI
    }
    var needing = PreviewSeam.winsNeedingReload(current: current, loaded: lastPreviewLoads)
    // Windows re-armed by a failed in-place update (see `previewForcedReloads`): their load is
    // unchanged, so `winsNeedingReload` misses them. Removed below once actually handled.
    needing.append(contentsOf: previewForcedReloads.subtracting(needing).sorted())
    for win in needing {
      // Skip a preview whose web view does not exist yet WITHOUT updating the
      // map, so the next sync re-requests once the web view exists.
      guard let web = previewWebViews[win], let load = current[win] else { continue }
      previewForcedReloads.remove(win)
      let liveDocument = previewLiveDocuments[win]
      // The latest navigation alone, since WebKit can send a superseded one no callback.
      let loadInFlight = previewNavigations[win] != nil
      let hasPendingFragment = pendingPreviewFragments[win] != nil
      let swaps = PreviewScrollSeam.swapsInPlace(
        currentLoad: load, liveDocument: liveDocument, loadInFlight: loadInFlight,
        hasPendingFragment: hasPendingFragment)
      // A framed page takes only the body a frame names, so it keeps its load and its selection.
      if swaps, kinds[win] == .editInPlace, handle.in_place_frame(win, false).body_version() > 0 {
        continue
      }
      // Ordering hazard: read the previous load before reassigning it, since the capture decision
      // needs it to see a switch to another source file.
      let previousLoad = lastPreviewLoads[win]
      lastPreviewLoads[win] = load
      // One sample per preview (explicit start/stop, not `defer`). Deliberately
      // includes the `.toString()` bridge copy — part of the read's cost.
      let renderStart = FrameMetrics.begin()
      let pushed = handle.pushed_body(load.sourceBufnr)
      pushedBodyReads += 1
      let body = pushed.html().toString()
      FrameMetrics.end(.previewRender, renderStart)
      // The `wolf-preview:` base lets relative links and #fragments resolve against the file and
      // relative images reach `PreviewAssetHandler`; with no source path it is nil.
      let base = URL(string: previewBaseURIs[win] ?? "")
      // `updateStrategy` picks how the render reaches the page; both paths clear the cached selection.
      // See notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view
      previewSelections[win] = nil
      switch PreviewScrollSeam.updateStrategy(
        body: body, currentLoad: load, liveDocument: liveDocument, loadInFlight: loadInFlight,
        hasPendingFragment: hasPendingFragment)
      {
      case .inPlace(let body):
        pageBodyVersions[win] = load.bodyVersion
        // Neither update records a version, so the page takes no patch from the body it brings in.
        pageBodies[win] = nil
        let cursor = currentCursors[win] ?? PreviewScrollSeam.CursorPos(line: 0, col: 0)
        // `__wolfUpdate` ends with `__wolfFollow`, so record the cursor as applied, as
        // `previewDidFinishLoad`'s restore branch does, to avoid a redundant `followJS`.
        lastPreviewCursors[win] = cursor
        // Touches none of the capture/restore state: strategy rule 2 makes an in-place update and a
        // pending restore mutually exclusive. Timed in `prev.html`, like the full-load dispatch.
        let updateStart = FrameMetrics.begin()
        let settled = inPlaceUpdateSettled(win: win)
        if kinds[win] == .editInPlace {
          web.callAsyncJavaScript(
            PagePresentationSeam.swapJS, arguments: [PagePresentationSeam.htmlArgumentName: body],
            in: nil, in: Self.previewWorld, completionHandler: settled)
        } else {
          web.callAsyncJavaScript(
            PreviewScrollSeam.inPlaceUpdateJS(),
            arguments: [
              PreviewScrollSeam.inPlaceUpdateArgumentNames.html: body,
              PreviewScrollSeam.inPlaceUpdateArgumentNames.line: Int(cursor.line),
              PreviewScrollSeam.inPlaceUpdateArgumentNames.col: Int(cursor.col),
            ],
            in: nil,
            // Must be `previewWorld`, where `addUserScript` put `__wolfUpdate`. Another world
            // returns the 0 sentinel every call and silently pins every window on full reloads.
            in: Self.previewWorld,
            completionHandler: settled)
        }
        FrameMetrics.end(.previewLoadHTML, updateStart)
        continue
      case .fullLoad:
        break
      }
      // Capture the restore synchronously from the pushed cache just before the load.
      // Two reloads can straddle one load, so the rules live in `captureDecision`.
      switch PreviewScrollSeam.captureDecision(
        previousLoad: previousLoad,
        currentLoad: load,
        cursor: currentCursors[win] ?? PreviewScrollSeam.CursorPos(line: 0, col: 0),
        cachedState: previewScrollStates[win],
        pendingRestore: pendingPreviewRestores[win])
      {
      case .drop:
        // Another file: clearing the cache, pending restore and applied cursor is mandatory, so
        // the new document opens at its top or own cursor, and an equal-valued cursor follows.
        previewScrollStates[win] = nil
        pendingPreviewRestores[win] = nil
        lastPreviewCursors[win] = nil
        // Same reasoning: what is committed belongs to the OLD file, so it must
        // not be the basis of any strategy decision for the new one.
        previewLiveDocuments[win] = nil
      case .keepPending:
        // An in-flight restore holds the only real position; leave it alone.
        break
      case .capture(let request):
        pendingPreviewRestores[win] = request
      }
      // An arrival restores the scroll the pane's history recorded, the way a launch restore's
      // saved scroll is restored, so the cursor does not move it on arrival.
      if PreviewScrollSeam.arrives(
        previousLoad: previousLoad, currentLoad: load,
        hasPendingFragment: pendingPreviewFragments[win] != nil),
        let scroll = historyScrolls[win]
      {
        pendingSavedScrolls[win] = scroll
      }
      pendingPreviewDocuments[win] = PreviewScrollSeam.LiveDocument(
        sourceBufnr: load.sourceBufnr, theme: load.theme)
      // The load's finish presents the window's frame afresh, on the body loaded here.
      pageBodyVersions[win] = load.bodyVersion
      presentedFrames[win] = nil
      forgetPageRecords(win: win)
      forgetPagerRecords(win: win)
      let htmlStart = FrameMetrics.begin()
      // Core's page carries the root style on its `<html>` tag, so the load never paints uncapped.
      let page = pushed.page(load.theme, previewRootStyles[win] ?? "").toString()
      // It supersedes any navigation still in flight, so only its own callback settles the window.
      previewNavigations[win] = loadPreviewDocument(page, into: web, win: win, baseURL: base)
      FrameMetrics.end(.previewLoadHTML, htmlStart)
    }
  }

  /// Returns the preview `WKWebView` for window `win`, creating and adding it as a
  /// subview on first use.
  private func ensurePreviewWebView(for win: Int64) -> WKWebView {
    if let existing = previewWebViews[win] { return existing }

    // Install the click-to-focus script and handler before the web view exists: the web view
    // swallows mouse events. The controller retains the proxy, so the proxy holds `self` weakly.
    let config = WKWebViewConfiguration()
    // A previewed document's own script never runs; the app's runs in `previewWorld`.
    // See specs/preview-trust.md
    config.defaultWebpagePreferences.allowsContentJavaScript = false
    // A persistent store can leave an admitted load unstarted while other processes load pages.
    // See notes/crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift.md#a-pages-data-store
    config.websiteDataStore = .nonPersistent()
    let proxy = PreviewClickFocusHandler(win: win, container: self)
    previewFocusHandlers[win] = proxy
    config.userContentController.add(
      proxy, contentWorld: Self.previewWorld, name: PreviewSeam.clickFocusHandlerName)
    config.userContentController.addUserScript(
      WKUserScript(
        source: PreviewSeam.clickFocusJS(),
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: Self.previewWorld))

    // The scroll-state channel, on the same content controller under its own name; its cache is
    // the race-free source for the pre-reload capture. `removePreviewWebView` removes them all.
    let scrollProxy = PreviewScrollStateHandler(win: win, container: self)
    previewScrollHandlers[win] = scrollProxy
    config.userContentController.add(
      scrollProxy, contentWorld: Self.previewWorld, name: PreviewScrollSeam.stateHandlerName)
    config.userContentController.addUserScript(
      WKUserScript(
        source: PreviewScrollSeam.stateScriptJS(),
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: Self.previewWorld))

    // The selection channel, on this controller under its own name. A push, because
    // `validateMenuItem` is synchronous and cannot await `evaluateJavaScript`.
    let selectionProxy = PreviewSelectionHandler(win: win, container: self)
    previewSelectionHandlers[win] = selectionProxy
    config.userContentController.add(
      selectionProxy, contentWorld: Self.previewWorld, name: PreviewCopySeam.selectionHandlerName)
    config.userContentController.addUserScript(
      WKUserScript(
        source: PreviewCopySeam.selectionScriptJS(),
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: Self.previewWorld))

    // The page's scroll, posted at once, which asks the page its view (`askPageView(win:)`).
    config.userContentController.add(
      PageScrollHandler(win: win, container: self), contentWorld: Self.previewWorld,
      name: PagePresentationSeam.scrollHandlerName)
    config.userContentController.addUserScript(
      WKUserScript(
        source: PagePresentationSeam.scrollScriptJS,
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: Self.previewWorld))

    // The page's grid, posted when the columns that fit its slot change (`pageGridPosted`).
    config.userContentController.add(
      PageGridHandler(win: win, container: self), contentWorld: Self.previewWorld,
      name: PagePresentationSeam.gridHandlerName)
    config.userContentController.addUserScript(
      WKUserScript(
        source: PagePresentationSeam.gridScriptJS,
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: Self.previewWorld))

    // The page's presses, drags and releases, posted at once, which an edit-in-place page asks
    // `hit()` about and a preview's ignores (`pageMouse(win:_:)`).
    config.userContentController.add(
      PageMouseHandler(win: win, container: self), contentWorld: Self.previewWorld,
      name: PagePresentationSeam.mouseHandlerName)
    config.userContentController.addUserScript(
      WKUserScript(
        source: PagePresentationSeam.mouseScriptJS,
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: Self.previewWorld))

    // Core's page logic, on every page since Edit and Preview keep the web view; only an
    // edit-in-place page is presented a frame (`presentPageFrames(_:)`).
    config.userContentController.addUserScript(
      WKUserScript(
        source: wolf_ffi_active_range_script().toString(),
        injectionTime: .atDocumentStart,
        forMainFrameOnly: true, in: Self.previewWorld))

    // Relative images reach core's guarded asset server through the page's `wolf-preview:` base.
    config.setURLSchemeHandler(
      PreviewAssetHandler(win: win, container: self),
      forURLScheme: wolf_ffi_preview_scheme().toString())

    let web = PreviewWebView(frame: .zero, configuration: config)
    web.container = self
    previewWebViews[win] = web
    recordPreviewLoad(.created, win: win)
    // The web view holds `navigationDelegate` weakly, so retain it here; it holds `self` weakly.
    let delegate = PreviewNavigationDelegate(win: win, container: self)
    web.navigationDelegate = delegate
    previewNavDelegates[win] = delegate
    // Below the toast, as terminal views are, so the command line and every overlay stay above it.
    addSubview(web, positioned: .below, relativeTo: overlayFloor)
    // Hidden until `syncPreviewWebViews` frames and colours it.
    let curtain = PreviewCurtainView(frame: .zero)
    curtain.isHidden = true
    addSubview(curtain, positioned: .above, relativeTo: web)
    previewCurtains[win] = curtain
    return web
  }

  /// Focuses the pane whose page is hosted in window `win` (invoked by that pane's
  /// `PreviewClickFocusHandler` when the user clicks anywhere in the page's web
  /// view, which swallows AppKit clicks so the container's `mouseDown` never
  /// fires there). Mirrors `pressPane`'s focus path, `focusClickedPane`, WITHOUT synthesizing a
  /// mouse event, then takes the keyboard back from a page that does not keep it
  /// (`reclaimKeyboard(fromPageOf:)`).
  func focusPreviewPane(win: Int64) {
    guard let id = paneForWin(win) else { return }
    focusClickedPane(id)
    reclaimKeyboard(fromPageOf: win)
    needsDisplay = true
  }

  /// Makes the container first responder when window `win`'s page is of a kind that does not
  /// keep the keyboard (`PageHostSeam.Kind.keepsKeyboard`) and its web view is first responder.
  /// No click makes a page's `PreviewWebView` first responder, but an explicit call can, which
  /// would send the keys of an edit pane to the page rather than to Neovim.
  func reclaimKeyboard(fromPageOf win: Int64) {
    guard let kind = pageKinds[win], !kind.keepsKeyboard, let web = previewWebViews[win],
      let window, window.firstResponder === web
    else { return }
    window.makeFirstResponder(self)
  }

  /// Caches the scroll state a preview page pushed out (invoked by that pane's
  /// `PreviewScrollStateHandler` on every cursor follow, every rAF-throttled user
  /// scroll, and once at document start), and reports its scroll fraction to core
  /// (`set_preview_scroll`), which the saved tab's next capture takes for a preview pane only;
  /// an edit-in-place pane's capture is its cursor and top line.
  ///
  /// Deliberately does NOTHING else — no repaint, no wake, no reload — but ask the page again
  /// for the completion popup's cell when the popup is anchored in `win`
  /// (`askMenuCellAgain(win:)`). It is a cache write
  /// on the main thread, at most once per animation frame per preview, read by the
  /// synchronous capture in `reloadDirtyPreviews`. Nothing is reported before the page has
  /// loaded or while its saved scroll still waits to apply, since the page then shows a scroll
  /// the user never chose. A late message for an already-removed window writes a dead entry,
  /// which the next `syncPreviewWebViews` prune drops; that is benign.
  func recordPreviewScrollState(win: Int64, state: PreviewScrollSeam.ScrollState) {
    askMenuCellAgain(win: win)
    previewScrollStates[win] = state
    if previewLoadedWins.contains(win), pendingSavedScrolls[win] == nil {
      handle.set_preview_scroll(win, PreviewScrollSeam.scrollFraction(state))
    }
  }

  /// Caches — or, with a `nil` selection, CLEARS — the selection a preview page
  /// pushed out (invoked by that pane's `PreviewSelectionHandler` on every selection
  /// change and mouse-up, and once at document start).
  ///
  /// Deliberately does NOTHING else — no repaint, no wake, no reload. It is a pure
  /// cache write on the main thread, at most once per animation frame per preview,
  /// whose only reader is the synchronous `activePaneSelection`.
  ///
  /// A message that arrives AFTER `removePreviewWebView` is DROPPED rather than
  /// cached, and that guard is load-bearing: nothing prunes a late entry later. The
  /// `syncPreviewWebViews` prune iterates `previewWebViews.keys`, and teardown has
  /// already removed this win's key, so the win is never revisited and an entry
  /// written here would live as long as the container. That is what would break the
  /// bound `previewSelections` documents — at most a whole document's text, dropped
  /// on pane close.
  func recordPreviewSelection(win: Int64, selection: PreviewCopySeam.Selection?) {
    guard previewWebViews[win] != nil else { return }
    previewSelections[win] = selection
  }

  /// The coalesced cursor-follow pass (the `previewScrollCoalescer`'s `perform`, run
  /// once per debounce window on the main thread), mirroring `reloadDirtyPreviews`'
  /// shape. Re-reads the hosted pages into a fresh win → `CursorPos` map and,
  /// for each window whose cursor moved past `lastPreviewCursors`, evaluates the
  /// pure `PreviewScrollSeam.followJS`. No RPC and no `loadHTMLString` — the injected
  /// script decides in-page whether the anchor actually left the comfort band, so a
  /// cursor move that stays mid-viewport costs one no-op JS call and nothing more.
  ///
  /// Only a preview follows. An edit-in-place page's cursor is recorded unfollowed, since its page
  /// shows its window's frames (`presentPageFrames(_:)`) and scrolls by the page logic's rules.
  func followDirtyPreviewCursors() {
    let pages = hostedPages()
    let current = pages.filter { $0.value.kind == .preview }.mapValues { $0.document.cursor }
    for win in PreviewScrollSeam.winsNeedingScroll(current: current, applied: lastPreviewCursors) {
      // Skip without updating `lastPreviewCursors` until the web view exists, has finished a load
      // (so `__wolfFollow` is defined) and the cursor is known; the next sync re-requests.
      guard let web = previewWebViews[win], let cursor = current[win], cursor.isKnown,
        previewLoadedWins.contains(win)
      else { continue }
      lastPreviewCursors[win] = cursor
      evaluatePreviewJS(PreviewScrollSeam.followJS(line: cursor.line, col: cursor.col), in: web)
    }
    for (win, page) in pages where page.kind == .editInPlace {
      lastPreviewCursors[win] = page.document.cursor
    }
  }

  /// Presents each of `pages` of kind `.editInPlace` that has loaded, with no full load in flight,
  /// its window's frame, when the frame's presentation differs from the one it was last given
  /// (`presentedFrames`), in the script that patches or swaps in the body the frame names when the
  /// page shows another (`PagePresentationSeam.step`). A preview page that was presented one is
  /// deactivated, which also clears the ranges its match string painted, and each preview page
  /// is then handed its pager's presentation (`presentPager(win:in:)`).
  ///
  /// The presentation's focus is `PagePresentationSeam.isFocused`'s: the pane is the active pane
  /// of a key window.
  func presentPageFrames(_ pages: [Int64: PageHostSeam.Page]) {
    let windowIsKey = window?.isKeyWindow == true
    for (win, page) in pages {
      guard let web = previewWebViews[win], previewLoadedWins.contains(win),
        previewNavigations[win] == nil
      else { continue }
      switch page.kind {
      case .editInPlace:
        let focused = PagePresentationSeam.isFocused(
          windowIsKey: windowIsKey, pane: paneForWin(win), activePane: activePane)
        presentPageFrame(win: win, page: page, focused: focused, in: web)
      case .preview:
        if presentedFrames.removeValue(forKey: win) != nil {
          evaluatePreviewJS(PagePresentationSeam.deactivateJS, in: web)
        }
        presentPager(win: win, in: web)
      }
    }
  }

  /// Hands window `win`'s loaded preview page `web` its pager's presentation
  /// (`PagePresentationSeam.pagerJS`) when core answers one that differs from the one last handed
  /// (`pagerPresentations`), then asks the page its view (`askPageView(win:)`), as
  /// `specs/preview-navigation.md#the-cursor-and-the-page` says.
  ///
  /// Before it, it hands the page its window's match string with the version of the body it
  /// shows (`handPagerPaint(win:to:)`), then core's question about its raw-markup blocks
  /// (`handRawQuestion(win:question:preview:to:)`).
  private func presentPager(win: Int64, in web: WKWebView) {
    handPagerPaint(win: win, to: web)
    handRawQuestion(win: win, question: handle.raw_question(win).toString(), preview: true, to: web)
    let presentation = handle.preview_pager(win).toString()
    guard !presentation.isEmpty, presentation != pagerPresentations[win] else { return }
    pagerPresentations[win] = presentation
    evaluatePreviewJS(PagePresentationSeam.pagerJS(presentation), in: web)
    askPageView(win: win)
  }

  /// Presents window `win`'s frame, with `focused` its pane's focus, to its loaded `web` showing
  /// `page`, unless the page shows it already, then asks the page its view
  /// (`askPageView(win:)`). Does nothing while the window has no frame.
  ///
  /// It hands the page core's match string when `PagePresentationSeam.paintDue` says so against
  /// the one last handed (`pagePaints`), in the patch's or the swap's script when one runs. The
  /// body comes by core's patch from the one the page holds (`pageBodies`) where
  /// `PagePresentationSeam.delivery(kept:patch:)` says so, and by a swap with its version
  /// otherwise. Then the page is handed core's question about its raw-markup blocks from the same
  /// read (`handRawQuestion(win:question:preview:to:)`).
  private func presentPageFrame(
    win: Int64, page: PageHostSeam.Page, focused: Bool, in web: WKWebView
  ) {
    let frame = handle.in_place_frame(win, focused)
    let presentation = frame.presentation().toString()
    guard !presentation.isEmpty else { return }
    let named = frame.body_version()
    let paint = frame.paint().toString()
    let paints = PagePresentationSeam.paintDue(held: pagePaints[win], answer: paint)
    if paints {
      pagePaints[win] = paint
    }
    switch PagePresentationSeam.step(
      shownVersion: pageBodyVersions[win], presented: presentedFrames[win], namedVersion: named,
      presentation: presentation)
    {
    case .none:
      if paints {
        handPaint(paint, to: web)
      }
      handRawQuestion(win: win, question: frame.question().toString(), preview: false, to: web)
      return
    case .present:
      presentedFrames[win] = presentation
      evaluatePreviewJS(PagePresentationSeam.presentJS(presentation), in: web)
      if paints {
        handPaint(paint, to: web)
      }
      askMenuCellAgain(win: win)
    case .swapAndPresent:
      presentedFrames[win] = presentation
      pageBodyVersions[win] = named
      // The page holds the named body in its own load's theme, so the reload gate compares the
      // newest against it, and a theme change still finds the load it replaces.
      if let theme = lastPreviewLoads[win]?.theme {
        lastPreviewLoads[win] = PreviewSeam.PreviewLoad(
          sourceBufnr: page.document.sourceBufnr, bodyVersion: named, theme: theme)
      }
      previewSelections[win] = nil
      let body = frame.body()
      let kept = pageBodies[win]
      let patch = kept.map { frame.patch($0).toString() } ?? ""
      pageBodies[win] = body
      switch PagePresentationSeam.delivery(kept: kept != nil, patch: patch) {
      case .patch(let patch):
        web.callAsyncJavaScript(
          PagePresentationSeam.patchAndPresentJS(presentation, painting: paints),
          arguments: [
            PagePresentationSeam.patchArgumentName: patch,
            PagePresentationSeam.paintArgumentName: paint,
          ],
          in: nil, in: Self.previewWorld, completionHandler: patchSettled(win: win))
      case .swap:
        web.callAsyncJavaScript(
          PagePresentationSeam.swapAndPresentJS(presentation, painting: paints),
          arguments: [
            PagePresentationSeam.htmlArgumentName: frame.html().toString(),
            PagePresentationSeam.versionArgumentName: NSNumber(value: named),
            PagePresentationSeam.paintArgumentName: paint,
          ],
          in: nil, in: Self.previewWorld, completionHandler: inPlaceUpdateSettled(win: win))
      }
      askMenuCellAgain(win: win)
    }
    handRawQuestion(win: win, question: frame.question().toString(), preview: false, to: web)
    askPageView(win: win)
  }

  /// Hands window `win`'s page `web`, a preview's when `preview`, `question`, core's question
  /// about its raw-markup blocks, `""` for none, with the version of the body the page shows
  /// (`pageBodyVersions`), through `PagePresentationSeam.readJS`, when the pair differs from the
  /// one last handed (`rawQuestions`, `pagerRawQuestions`). A string answer goes to core unread
  /// (`handle.raw_text`), as `specs/raw-markup-text.md#front-ends` says.
  private func handRawQuestion(win: Int64, question: String, preview: Bool, to web: WKWebView) {
    guard !question.isEmpty, let version = pageBodyVersions[win] else { return }
    let held = preview ? pagerRawQuestions[win] : rawQuestions[win]
    guard held?.question != question || held?.version != version else { return }
    if preview {
      pagerRawQuestions[win] = (question, version)
    } else {
      rawQuestions[win] = (question, version)
    }
    web.callAsyncJavaScript(
      PagePresentationSeam.readJS,
      arguments: [
        PagePresentationSeam.questionArgumentName: question,
        PagePresentationSeam.versionArgumentName: NSNumber(value: version),
      ],
      in: nil, in: Self.previewWorld
    ) { [weak self, weak web] result in
      // A record goes with its web view, so a late answer for one that went is dropped.
      guard let self, let web, self.previewWebViews[win] === web else { return }
      if case .success(let value) = result, let answer = value as? String {
        self.handle.raw_text(win, answer)
      }
    }
  }

  /// Hands window `win`'s preview page `web` core's match string for the window with the version
  /// of the body the page shows (`pageBodyVersions`), through `PagePresentationSeam.pagerPaintJS`,
  /// when the pair differs from the one last handed (`pagerPaints`), the string being the one last
  /// handed while core answers none, as `specs/preview-navigation.md#a-previews-page` says.
  private func handPagerPaint(win: Int64, to web: WKWebView) {
    guard let version = pageBodyVersions[win] else { return }
    let answer = handle.preview_paint(win).toString()
    let held = pagerPaints[win]
    guard let paint = answer.isEmpty ? held?.paint : answer,
      held?.paint != paint || held?.version != version
    else { return }
    pagerPaints[win] = (paint, version)
    web.callAsyncJavaScript(
      PagePresentationSeam.pagerPaintJS,
      arguments: [
        PagePresentationSeam.paintArgumentName: paint,
        PagePresentationSeam.versionArgumentName: NSNumber(value: version),
      ],
      in: nil, in: Self.previewWorld, completionHandler: nil)
  }

  /// Hands `paint`, core's match string, to `web`'s page logic's `paint()` unread.
  private func handPaint(_ paint: String, to web: WKWebView) {
    web.callAsyncJavaScript(
      PagePresentationSeam.paintJS, arguments: [PagePresentationSeam.paintArgumentName: paint],
      in: nil, in: Self.previewWorld, completionHandler: nil)
  }

  /// Forgets what window `win`'s page was handed beside its presentation: the match string
  /// (`pagePaints`), the raw-markup question (`rawQuestions`), the body it holds (`pageBodies`)
  /// and the asks of its view with the view last forwarded (`pageViews`). A kind change, a full
  /// load and the web view's teardown call it, so a page that comes back is handed each string
  /// again (`specs/edit-in-place.md#presenting-frames`).
  func forgetPageRecords(win: Int64) {
    pagePaints[win] = nil
    rawQuestions[win] = nil
    pageBodies[win] = nil
    pageViews[win] = nil
  }

  /// Forgets what window `win`'s preview page was handed for its pager: the presentation
  /// (`pagerPresentations`), the match string (`pagerPaints`), the raw-markup question
  /// (`pagerRawQuestions`) and the asks of its view with the view last forwarded (`pagerViews`). A
  /// full load, the web view's teardown and a wake that finds an edit-in-place page call it, so a
  /// preview page that comes back is handed each string again.
  func forgetPagerRecords(win: Int64) {
    pagerPresentations[win] = nil
    pagerPaints[win] = nil
    pagerRawQuestions[win] = nil
    pagerViews[win] = nil
  }

  /// Asks window `win`'s page the box of the completion popup's cell (`PagePresentationSeam.cellJS`)
  /// as the ask `token` of `cellAnchor`, in the web view's points at the zoom it is asked at, and
  /// re-places the popup when the anchor takes the answer.
  /// A failed ask answers none, which hides the popup until a later ask answers a box.
  func askMenuCell(win: Int64, token: UInt64) {
    guard let web = previewWebViews[win], let cell = cellAnchor.cell, cell.win == win else {
      return
    }
    let arguments: [String: Any] = [
      PagePresentationSeam.rowArgumentName: NSNumber(value: cell.row),
      PagePresentationSeam.colArgumentName: NSNumber(value: cell.col),
    ]
    let zoom = Double(web.pageZoom)
    web.callAsyncJavaScript(
      PagePresentationSeam.cellJS, arguments: arguments, in: nil, in: Self.previewWorld
    ) { [weak self] result in
      guard let self else { return }
      var answer: Any?
      if case .success(let value) = result { answer = value }
      let box = PagePresentationSeam.cellBox(answer: answer, zoom: zoom)
      if self.cellAnchor.answered(token: token, answer: box) {
        self.refreshOverlays()
      }
    }
  }

  /// Asks window `win`'s page again for the completion popup's cell, when the popup is anchored to
  /// a cell of that window's grid: its page was presented a frame or scrolled.
  func askMenuCellAgain(win: Int64) {
    guard let token = cellAnchor.again(win: win) else { return }
    askMenuCell(win: win, token: token)
  }

  /// Asks window `win`'s loaded edit-in-place page, with no full load in flight, the grid that
  /// fits it, when its shape differs from the one it was last asked at (`pageShapesAsked`), and
  /// takes the answer (`pageGridAnswered(win:web:answer:)`). Until the page answers, the grid
  /// keeps the size it had. A page whose shape stands posts its grid itself when the columns that
  /// fit its slot change (`pageGridPosted(win:answer:)`).
  func askPageGrid(win: Int64) {
    guard let web = previewWebViews[win], previewLoadedWins.contains(win),
      previewNavigations[win] == nil
    else { return }
    let shape = PagePresentationSeam.PageShape(
      width: Double(web.frame.width), height: Double(web.frame.height),
      rootStyle: previewRootStyles[win] ?? "")
    guard PagePresentationSeam.needsAsk(shape, asked: pageShapesAsked[win]) else { return }
    pageShapesAsked[win] = shape
    web.callAsyncJavaScript(
      PagePresentationSeam.metricsJS, arguments: [:], in: nil, in: Self.previewWorld
    ) { [weak self, weak web] result in
      guard let self, let web else { return }
      var answer: Any?
      if case .success(let value) = result { answer = value }
      self.pageGridAnswered(win: win, web: web, answer: answer)
    }
  }

  /// Takes the grid that window `win`'s page `web` posted, `answer`, as an asked one, while that
  /// page is the window's, has loaded and has no full load in flight.
  func pageGridPosted(win: Int64, answer: Any?) {
    guard let web = previewWebViews[win], previewLoadedWins.contains(win),
      previewNavigations[win] == nil
    else { return }
    pageGridAnswered(win: win, web: web, answer: answer)
  }

  /// Resizes window `win`'s pane's grid to `answer`, the grid its page `web` answered or posted,
  /// when that differs from the size last sent (`pageGridSizes`). A grid that keeps its size has
  /// the page asked its view (`askPageView(win:)`); a resized one has it asked by the present of
  /// the frame the resize brings.
  private func pageGridAnswered(win: Int64, web: WKWebView, answer: Any?) {
    // The answer is stale once the web view went or its page stopped being an edit-in-place one.
    guard previewWebViews[win] === web, pageKinds[win] == .editInPlace else { return }
    // Core may read a view sent with a resize before Neovim reports the resized grid.
    // See notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-pages-view
    guard
      let size = PagePresentationSeam.resize(
        answer: PagePresentationSeam.gridSize(answer: answer), lastSent: pageGridSizes[win]),
      let pane = paneForWin(win), let grid = panes[pane]?.boundGrid
    else {
      askPageView(win: win)
      return
    }
    pageGridSizes[win] = size
    handle.resize_grid(grid, size.cols, size.rows)
  }

  /// The completion of a body swapped into window `win`'s page in place, which recovers through
  /// `previewInPlaceUpdateFailed(win:)` when the script failed or answered falsy.
  private func inPlaceUpdateSettled(win: Int64) -> (Result<Any, Error>) -> Void {
    { [weak self] result in
      guard let self else { return }
      switch result {
      case .failure:
        // A JS exception, an invalid frame, or a web-process crash.
        self.previewInPlaceUpdateFailed(win: win)
      case .success(let value):
        // `__wolfUpdate` returns 1 on success and 0 on refusal; anything not bridging to
        // a non-zero number, such as NSNull or undefined, is a refusal too.
        if ((value as? NSNumber)?.intValue ?? 0) == 0 {
          self.previewInPlaceUpdateFailed(win: win)
        }
      }
    }
  }

  /// The completion of a patch handed window `win`'s page with its frame: a patch the page took
  /// (`1`) needs nothing, and one it refused (`-1`), which changed nothing, presents the window's
  /// frame again with no kept body and no version, so the named body is swapped in. A refusal
  /// does nothing while the page has not loaded or a full load is in flight, as
  /// `presentPageFrames` skips such a page: the load's finish presents the frame on the body it
  /// loaded. A failure, or any other answer, recovers as `inPlaceUpdateSettled(win:)` does.
  private func patchSettled(win: Int64) -> (Result<Any, Error>) -> Void {
    { [weak self] result in
      guard let self else { return }
      guard case .success(let value) = result else {
        self.previewInPlaceUpdateFailed(win: win)
        return
      }
      switch (value as? NSNumber)?.intValue {
      case 1:
        break
      case -1:
        guard self.previewLoadedWins.contains(win), self.previewNavigations[win] == nil
        else { return }
        self.pageBodies[win] = nil
        self.pageBodyVersions[win] = nil
        self.rawQuestions[win] = nil
        self.presentPageFrames(self.hostedPages().filter { $0.key == win })
      default:
        self.previewInPlaceUpdateFailed(win: win)
      }
    }
  }

  /// Tears down the hosted web view + last-load entry for window
  /// `win` (it is no longer a preview, or its pane closed).
  func removePreviewWebView(_ win: Int64) {
    // Remove every handler on the still-live controller before dropping the web view, so it
    // releases its strong refs to the proxies. A per-name removal clears only the page world.
    previewWebViews[win]?.configuration.userContentController.removeAllScriptMessageHandlers()
    previewWebViews[win]?.removeFromSuperview()
    previewWebViews[win] = nil
    previewCurtains[win]?.removeFromSuperview()
    previewCurtains[win] = nil
    lastPreviewLoads[win] = nil
    previewNavDelegates[win] = nil
    previewFocusHandlers[win] = nil
    previewScrollHandlers[win] = nil
    previewSelectionHandlers[win] = nil
    previewScrollStates[win] = nil
    // A surviving entry would keep Edit > Copy enabled — and copying stale text — for
    // a window that no longer has a preview at all.
    previewSelections[win] = nil
    lastPreviewCursors[win] = nil
    pageBodyVersions[win] = nil
    presentedFrames[win] = nil
    // A page that comes back sends its answer again, though it equals the size last sent.
    pageGridSizes[win] = nil
    pageShapesAsked[win] = nil
    forgetPageRecords(win: win)
    forgetPagerRecords(win: win)
    pageHits[win] = nil
    if cellAnchor.cell?.win == win {
      cellAnchor.clear()
    }
    pendingPreviewRestores[win] = nil
    pendingSavedScrolls[win] = nil
    previewSourcePaths[win] = nil
    previewBaseURIs[win] = nil
    pendingPreviewFragments[win] = nil
    // Leftover in-place bookkeeping would pin a recreated window on the full path, judge it against
    // a document it never committed, or arm a reload for a window that no longer exists.
    previewNavigations[win] = nil
    previewAppLoads[win] = nil
    previewLoadJournals[win] = nil
    pendingPreviewDocuments[win] = nil
    previewLiveDocuments[win] = nil
    previewForcedReloads.remove(win)
    previewRootStyles[win] = nil
    // Dropping this restores grid painting on the very next frame when a preview closes.
    previewLoadedWins.remove(win)
  }

  /// Samples the live preview web view for `win` into the headless
  /// `OccluderGeometry` the pure `PaneOcclusion` seam consumes, or `nil` when no
  /// web view exists for that window yet (the documented "web view does not exist
  /// yet" path — that pane's grid must paint).
  func previewOccluder(forWin win: Int64) -> OccluderGeometry? {
    guard let web = previewWebViews[win] else { return nil }
    return OccluderGeometry(
      frame: rect(from: web.frame),
      // `isHiddenOrHasHiddenAncestor`, NOT the bare `isHidden`: a visible web
      // view inside a hidden ancestor covers nothing.
      isHidden: web.isHiddenOrHasHiddenAncestor,
      isAttached: web.superview === self && web.window != nil,
      alpha: Double(web.alphaValue),
      hasLoadedContent: previewLoadedWins.contains(win))
  }

  // -- Preview link handling (called by PreviewNavigationDelegate) ----------

  /// The absolute source path currently previewed in `win`, for
  /// `PreviewLinkSeam.classify`'s same-vs-cross-file comparison. Falls back to the
  /// live `hostedPages()` when the cache has no entry yet.
  func previewSourcePath(forWin win: Int64) -> String {
    if let path = previewSourcePaths[win] { return path }
    return hostedPages()[win]?.document.sourcePath ?? ""
  }

  /// Scrolls the preview web view for `win` to the `#fragment` anchor (the
  /// same-file `[x](#anchor)` case, and the post-load scroll of a cross-file
  /// `other.md#anchor`). Runs the pure `PreviewLinkSeam.scrollIntoViewJS`.
  func scrollPreview(win: Int64, toFragment fragment: String) {
    evaluatePreviewJS(
      PreviewLinkSeam.scrollIntoViewJS(fragmentId: fragment), in: previewWebViews[win])
  }

  /// Repoints the preview `win` at the linked file `path` (a clicked local
  /// link, `file:` or `wolf-preview:`, as core classifies it). Asks core to
  /// `preview_file`; on success (`src > 0`) stashes any `fragment` to scroll
  /// after the reload and requests a coalesced reload. On `0`
  /// the file goes to `openDeclinedFile(_:inPane:)`, which never hands it to its
  /// default application (specs/preview-trust.md#4-following-a-clicked-link).
  ///
  /// A page whose kind does not preview linked files (`PageHostSeam.Kind.previewsLinkedFiles`),
  /// an edit-in-place pane's, never calls `preview_file`, which would make its pane a preview
  /// pane: the file goes straight to `openDeclinedFile(_:inPane:)`, and `fragment` is dropped.
  func previewFile(win: Int64, path: String, fragment: String?) {
    if let kind = pageKinds[win], !kind.previewsLinkedFiles {
      openDeclinedFile(path, inPane: win)
      return
    }
    let src = handle.preview_file(win, path)
    if src == 0 {
      openDeclinedFile(path, inPane: win)
      return
    }
    if let fragment {
      pendingPreviewFragments[win] = fragment
    }
    previewReloadCoalescer.request()
  }

  /// Opens a local file core declined to preview, or one clicked in an edit-in-place page, as
  /// `PreviewLinkSeam.declinedFile(exists:isRegularFile:prefix:)` decides: a text file
  /// is edited in the clicked pane `paneWin`, anything else is revealed in Finder, and a
  /// missing file is a no-op. Only a regular file is read, so a FIFO or a tty never blocks.
  func openDeclinedFile(_ path: String, inPane paneWin: Int64) {
    let resolved = URL(fileURLWithPath: path).resolvingSymlinksInPath()
    let exists = FileManager.default.fileExists(atPath: resolved.path)
    let isRegularFile =
      (try? resolved.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile ?? false
    var prefix = Data()
    if isRegularFile, let file = try? FileHandle(forReadingFrom: resolved) {
      prefix = (try? file.read(upToCount: PreviewLinkSeam.textSniffLength)) ?? Data()
      try? file.close()
    }
    switch PreviewLinkSeam.declinedFile(
      exists: exists, isRegularFile: isRegularFile, prefix: prefix)
    {
    case .openInEditor:
      handle.focus_win(paneWin)
      handle.open(path)
    case .revealInFinder:
      NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    case .ignore:
      break
    }
  }

  /// Previews the active source buffer IN PLACE: the active pane becomes the
  /// preview pane (core's `open_preview()`, no placement decision).
  ///
  /// The front-end learns the source↔preview mapping on the next wake (via
  /// `previews()`), so no synchronous window handle is needed here; a repaint is
  /// requested so the web view surfaces promptly. Core's `0` is refused, saying why.
  func openPreview() {
    if handle.open_preview() == 0 {
      refuse(RefusalSeam.previewNotOpened)
    }
    onRenderWake()
  }

  /// Navigates from the active PREVIEW pane back to its source file IN PLACE:
  /// the active pane becomes an edit pane (core's `edit_source()`, no placement
  /// decision — the inverse of `openPreview`). From a pane that edits in place it
  /// makes the pane a plain edit pane where it stands.
  ///
  /// The front-end learns the updated snapshot on the next wake (via
  /// `previews()` / the current-file notification), so no synchronous window
  /// handle is needed here; a repaint is requested so the editor surfaces
  /// promptly. Core's `0` is refused, saying why.
  func editSource() {
    if handle.edit_source() == 0 {
      refuse(RefusalSeam.sourceNotEdited)
    }
    onRenderWake()
  }

  /// Sets the active pane's theme to Preview Theme command `kind`'s, and the default, as core's
  /// pane model decides, which does nothing for a pane that shows no page; then
  /// follows the layout it publishes, whose theme change reloads the page.
  func applyPreviewTheme(_ kind: CommandKind) {
    handle.apply_preview_theme_command(kind.ffi)
    applyLayout()
  }

  /// Previews the active pane's Markdown file in ANOTHER pane
  /// (`:WolfPreviewInOtherPane`): core's pane model resolves the target — prefer the
  /// pane to the RIGHT, else any other pane, else a split (`0`) — and core
  /// performs the bind (or the atomic split+bind) via `preview_in_other`. Focus
  /// stays in the source-editing pane. A `nil` resolution (the drawer is focused)
  /// and core's `0` are refused, saying why.
  func previewInOtherPane() {
    guard let target = otherPaneTarget(prefer: .right) else {
      refuse(RefusalSeam.previewNoOtherPane)
      return
    }
    if handle.preview_in_other(target) == 0 {
      refuse(RefusalSeam.previewNotOpenedInOtherPane)
    }
    onRenderWake()
  }

  /// Edits the active pane's document in ANOTHER pane (`:WolfEditInOtherPane`), from a preview
  /// pane, its source, or from a pane that edits in place, its own buffer: core's pane model
  /// resolves the target — prefer the pane to the LEFT, else any other pane, else a split (`0`)
  /// — and core performs the bind (or the atomic split+bind) via `edit_in_other`, focusing the
  /// pane now editing the document, a plain edit pane. A `nil` resolution (the drawer is
  /// focused) and core's `0` are refused, saying why.
  func editInOtherPane() {
    guard let target = otherPaneTarget(prefer: .left) else {
      refuse(RefusalSeam.sourceNoOtherPane)
      return
    }
    if handle.edit_in_other(target) == 0 {
      refuse(RefusalSeam.sourceNotEditedInOtherPane)
    }
    onRenderWake()
  }

  /// Shows why a clicked preview link was refused in the message toast, where
  /// `reason` is a `PreviewLinkSeam.Action.refuse` payload.
  func refusePreviewLink(reason: String) {
    refuse(PreviewLinkSeam.refusalMessage(reason))
  }

  /// A preview web view finished loading: mark the window as having loaded content
  /// (so its pane's grid may be skipped as occluded), then apply exactly ONE of the
  /// post-load scroll actions, in strict precedence order.
  ///
  ///  1. **A queued fragment wins** (a cross-file `other.md#anchor` navigation).
  ///     That is a deliberate USER jump, so any pending scroll restore is DROPPED
  ///     rather than fought — otherwise the restore would immediately undo the
  ///     anchor jump.
  ///  2. **Otherwise a saved scroll** in `pendingSavedScrolls`: a launch restore's, or the one
  ///     the pane's history recorded for the preview it arrived at. The live cursor is recorded
  ///     as followed, so the cursor does not move the page until the cursor itself moves.
  ///  3. **Otherwise a pending restore** (an ordinary edit-driven reload): put the
  ///     edited region back exactly where it visually was, then let the restore's
  ///     composed follow pull the cursor in if the user typed past an edge. The
  ///     restore already applied the follow, so `lastPreviewCursors` is recorded
  ///     here to keep the coalescer from immediately re-applying it.
  ///  4. **Otherwise a first-ever load**: follow the current cursor, if core reports one, which
  ///     a preview's is only while an editor pane shows the source. This is what makes the
  ///     first paint of a freshly opened page land where the user is instead of at the top.
  ///
  /// An edit-in-place page takes none of the four after a fragment: it drops any saved scroll
  /// and restore, is presented its window's frame (`presentPageFrames(_:)`), which scrolls only
  /// by the page logic's rules, and is asked its grid afresh (`askPageGrid(win:)`).
  ///
  /// This is reached ONLY on the navigating paths (first bind, a source switch, a pending
  /// cross-file fragment and a load already in flight) plus recovery after a failed
  /// in-place update — an ordinary keystroke never gets here. `pendingPreviewRestores`
  /// and `PreviewScrollSeam.restoreJS` therefore remain load-bearing for exactly those.
  ///
  /// `navigation` is the one that finished. A caller that has none, such as a test that marks
  /// the page loaded, passes `nil`, which settles no navigation.
  func previewDidFinishLoad(win: Int64, navigation: WKNavigation? = nil) {
    // FIRST — the branches below can return early, and the occlusion test depends
    // on this flag being set on every finished load.
    previewLoadedWins.insert(win)
    previewCurtains[win]?.isHidden = true

    // Also before the branches, for the same early-return reason: this navigation is over, and if
    // it was the window's latest its document becomes live.
    previewLoadSettled(win: win, navigation: navigation, succeeded: true)

    // Also before the branches: a style changed while this load was in flight is not in its
    // `<html>` tag, and it must land before any restore measures the page.
    if let style = previewRootStyles[win] {
      evaluatePreviewJS(PreviewWidthSeam.applyRootStyleJS(style), in: previewWebViews[win])
    }

    // After whatever branch below runs: a preview page records its first presentation.
    defer {
      if pageKinds[win] == .preview, let web = previewWebViews[win], previewNavigations[win] == nil
      {
        presentPager(win: win, in: web)
      }
    }

    if let fragment = pendingPreviewFragments.removeValue(forKey: win) {
      pendingPreviewRestores[win] = nil
      pendingSavedScrolls[win] = nil
      evaluatePreviewJS(
        PreviewLinkSeam.scrollIntoViewJS(fragmentId: fragment), in: previewWebViews[win])
      return
    }

    if pageKinds[win] == .editInPlace {
      pendingPreviewRestores[win] = nil
      pendingSavedScrolls[win] = nil
      if let page = hostedPages()[win] {
        lastPreviewCursors[win] = page.document.cursor
        presentPageFrames([win: page])
      }
      pageShapesAsked[win] = nil
      askPageGrid(win: win)
      return
    }

    // A saved scroll, a launch restore's or a history arrival's, wins over a reload's restore, and
    // the live cursor is recorded so the follow coalescer does not re-follow over it.
    if let fraction = pendingSavedScrolls.removeValue(forKey: win) {
      pendingPreviewRestores[win] = nil
      evaluatePreviewJS(PreviewScrollSeam.scrollFractionJS(fraction), in: previewWebViews[win])
      if let cursor = hostedPages()[win]?.document.cursor, cursor.isKnown {
        lastPreviewCursors[win] = cursor
      }
      return
    }

    if let restore = pendingPreviewRestores.removeValue(forKey: win) {
      evaluatePreviewJS(PreviewScrollSeam.restoreJS(restore), in: previewWebViews[win])
      lastPreviewCursors[win] = restore.cursor
      return
    }

    // A first-ever load with nothing captured: read the live cursor and follow it.
    if let cursor = hostedPages()[win]?.document.cursor, cursor.isKnown {
      lastPreviewCursors[win] = cursor
      evaluatePreviewJS(
        PreviewScrollSeam.followJS(line: cursor.line, col: cursor.col), in: previewWebViews[win])
    }
  }

  /// A preview web view's navigation FAILED (provisionally or after commit), called
  /// from `PreviewNavigationDelegate`'s two `didFail…` callbacks, with the navigation that
  /// failed. WebKit can also report a SUPERSEDED load this way, which settles nothing.
  ///
  /// Mostly bookkeeping: without it a failed latest navigation would stay the window's
  /// navigation in flight, and `PreviewScrollSeam.updateStrategy` rule 2 would pin that
  /// window on the full-load path forever — a SAFE degradation, but a silent one, and
  /// cheap to close. `previewLiveDocuments[win]` is deliberately left alone (the seam's
  /// `.discard`): a failed navigation never commits, so the web view is still showing
  /// the previous document and the previous descriptor is still accurate.
  ///
  /// A `.discard` ALSO drops any pending scroll restore, because only
  /// `previewDidFinishLoad` consumes one and no navigation will now reach it: the
  /// stale offset would otherwise survive until some later `.capture` overwrote it,
  /// and a `.keepPending` decision (an empty cache after a `.drop`) would leave it to
  /// be applied to an unrelated document. The clear is gated on `.discard` rather than
  /// unconditional precisely because of the straddling case — while a later navigation
  /// is still outstanding, THAT load's `didFinish` is still going to consume the
  /// restore, and dropping it here would make a superseded load's failure lose a good
  /// restore.
  func previewDidFailLoad(win: Int64, navigation: WKNavigation?) {
    if case .discard = previewLoadSettled(win: win, navigation: navigation, succeeded: false) {
      pendingPreviewRestores[win] = nil
    }
  }

  /// The shared terminal-callback bookkeeping for one preview navigation: compare it with
  /// the window's latest, `previewNavigations[win]`, which is no longer awaited when they are
  /// one, then apply `PreviewScrollSeam.loadCommitOutcome`'s answer to the live and pending
  /// document descriptors. A mechanical switch — the whole decision is in the pure seam,
  /// because this bookkeeping is compile + manual-smoke only, which is exactly where
  /// the straddling-load defect hid.
  ///
  /// A callback arriving while the window awaits NO navigation belongs to one this view
  /// never issued, or to one a later load superseded, and it decides nothing:
  /// `decidePolicyFor` `.cancel`s every clicked link and every navigation the container did
  /// not issue, and WebKit reports at least some of those cancellations as a
  /// `didFailProvisionalNavigation`. Without the guard such a callback could present as a
  /// `.discard` and drop a scroll restore belonging to a real reload.
  ///
  /// - Returns: the outcome, for callers that have their own work to gate on it.
  @discardableResult
  private func previewLoadSettled(win: Int64, navigation: WKNavigation?, succeeded: Bool)
    -> PreviewScrollSeam.LoadCommitOutcome
  {
    guard let latest = previewNavigations[win] else { return .stillOutstanding }
    let superseded = latest !== navigation
    if !superseded { previewNavigations[win] = nil }
    let outcome = PreviewScrollSeam.loadCommitOutcome(
      superseded: superseded, pending: pendingPreviewDocuments[win], succeeded: succeeded)
    switch outcome {
    case .stillOutstanding:
      // The latest navigation is still on its way and this descriptor is ITS descriptor.
      // Touch nothing.
      break
    case .commit(let document):
      previewLiveDocuments[win] = document
      pendingPreviewDocuments[win] = nil
    case .discard:
      // The live descriptor stays: nothing replaced what is on screen.
      pendingPreviewDocuments[win] = nil
    }
    return outcome
  }

  /// Recovery after an in-place `__wolfUpdate` did not apply — the call failed, or
  /// the page returned the falsy sentinel (no `__wolfUpdate`, no `document.body`, or
  /// a swap the page logic refused).
  ///
  /// TERMINATION ARGUMENT: inserting into `previewForcedReloads` is what re-arms this
  /// window for the next coalesced pass (its `(sourceBufnr, bodyVersion, theme)` did not
  /// change, so `PreviewSeam.winsNeedingReload` alone would never revisit it);
  /// clearing `previewLiveDocuments[win]` is what forces that re-armed pass onto the
  /// FULL path (`updateStrategy` rule 3). The full path never calls this function, so
  /// a failure costs at most ONE extra full reload — there is no loop.
  ///
  /// The re-arm goes through its own set rather than through `lastPreviewLoads[win] =
  /// nil`. `lastPreviewLoads` is ALSO `captureDecision`'s `previousLoad`, and rule 1 —
  /// the source-switch reset, which DROPS the previous file's offsets when the source
  /// buffer switches — requires a non-nil `previousLoad`. Nil'ing it would disable that
  /// guard on the recovery reload, and in the persistent failure mode below on EVERY
  /// reload; a fragment-less cross-file link landing in that state would then open the
  /// new file at the old file's scroll offset, the exact bug the source-switch reset
  /// prevents.
  ///
  /// A PERSISTENTLY failing in-place update (a wrong `callAsyncJavaScript` content
  /// world is the way to get one) therefore degrades to one full load per tick, with
  /// every guard still armed — one wasted async call per tick, and nothing else
  /// weakened. It recovers automatically the moment a load commits, which is why there
  /// is no "stop trying" latch.
  private func previewInPlaceUpdateFailed(win: Int64) {
    previewLiveDocuments[win] = nil
    previewForcedReloads.insert(win)
    previewReloadCoalescer.request()
  }
}

/// A plain view in `Normal`'s background over a preview's web view until its page first finishes
/// loading. WebKit paints its own white or dark grey there until then, and no public API sets it:
/// `underPageBackgroundColor` reaches only the area past the page's edges. It takes no click, so a
/// press reaches the web view under it.
final class PreviewCurtainView: NSView {
  override init(frame frameRect: NSRect) {
    super.init(frame: frameRect)
    wantsLayer = true
  }

  required init?(coder: NSCoder) {
    fatalError("PreviewCurtainView is not constructed from a nib")
  }

  override func hitTest(_ point: NSPoint) -> NSView? {
    nil
  }
}

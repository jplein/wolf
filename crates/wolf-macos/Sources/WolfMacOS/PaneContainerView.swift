// The editor area: one flat `NSView` that paints every split pane itself.

import AppKit
import CoreGraphics
import CoreText
import WebKit
import WolfFFI
import WolfKeyMap

/// The split-panes editor container: a single painting view.
final class PaneContainerView: NSView {
  /// The outer/global grid id (cmdline + messages).
  static let cmdlineGridId: UInt64 = 1
  /// Maximum Neovim grid width, in cells. A pane wider than this many columns caps
  /// its grid at `maxGridCols` and CENTERS it horizontally, leaving side margins
  /// (painted in the grid's background); a narrower pane is unaffected. All pixel↔
  /// cell mapping routes through `PaneGeometry`, which owns the cap + centering.
  static let maxGridCols = 90

  // -- Divider drag-to-resize tuning ----------------------------------------
  /// The clickable half-width around a divider line, in points: a `mouseDown`
  /// within this distance of a divider grabs it instead of forwarding to nvim, and
  /// the resize-cursor rect is this wide on each side of the line.
  static let dividerHitTolerance: CGFloat = 4
  /// The minimum rows a pane may shrink to when dragging a horizontal divider or the drawer's
  /// edge: core's floor, `MIN_PANE_ROWS`.
  static var minPaneRows: Int { Int(wolf_ffi_min_pane_rows()) }

  // -- Per-pane statusbar tuning --------------------------------------------
  /// Vertical padding above the first and below the last statusbar line (px).
  private static let statusbarVerticalPadding: Double = 3
  /// Gap between the primary (filename) and secondary (path) statusbar lines (px).
  private static let statusbarLineGap: Double = 1
  /// Floor for the secondary (path) statusbar font size (px), so a tiny grid
  /// font still leaves the path legible.
  private static let statusbarMinSecondaryFontSize: Double = 9
  /// The secondary (path) statusbar font size as a fraction of the primary size.
  private static let statusbarSecondaryFontScale: Double = 0.8

  let handle: WolfCoreHandle
  /// The cell geometry driving all pixel↔cell mapping and painting. A `var` so a
  /// per-window font-size change can re-measure and reflow via `applyMetrics`.
  private(set) var metrics: CellMetrics

  /// Whether the Option key acts as Alt (`<M-…>` mappings) rather than composing
  /// accented characters. When `false` (the default, option-as-option),
  /// printable-candidate key presses route through `keyComposer` so dead-key
  /// sequences (Option-u then u → ü) compose; when `true` (legacy option-as-alt)
  /// they always take the existing `WolfKeyMap.translate` path.
  let optionAsAlt: Bool

  /// The dead-key / Option-character composer (Carbon `UCKeyTranslate` with
  /// persisted dead-key state). Used only in option-as-option mode.
  let keyComposer = KeyComposer()

  /// The crash/stall overlay ("Neovim crashed" / "Neovim stopped responding" +
  /// "Restart Neovim"). A subview of this container (mirroring the empty-state
  /// overlay on the controller), shown via `showNvimOverlay(_:)` when the tab's
  /// core reads a non-`Alive` liveness and hidden via `hideNvimOverlay()`.
  let nvimOverlay = NvimStatusOverlayView()

  /// The transient post-restart banner ("Neovim was restarted"). A SMALL top-center
  /// banner over the WORKING editor, flashed via `flashRestartNotice()` from a
  /// successful restart and auto-dismissed on its own timer — INDEPENDENT of the
  /// liveness-driven `nvimOverlay` (so `hideNvimOverlay()` never clears it).
  let restartBanner = NvimRestartedBannerView()

  /// Invoked when the overlay's "Restart Neovim" button is clicked. The controller
  /// wires this to `tabCore.restartNeovim()`.
  var onRestart: (() -> Void)? {
    didSet { nvimOverlay.onRestart = onRestart }
  }

  /// The pane layout core's pane model last published, as `readLayout()` read it. The view
  /// keeps no pane state of its own: it paints this layout and sends core every operation.
  private(set) var published = PublishedLayout.empty

  /// The interior divider a `mouseDown` grabbed, held across the drag so
  /// `mouseDragged` reweights the two adjacent panes; cleared on `mouseUp`.
  var activeDivider: PaneLayout.Divider?
  /// Whether a `mouseDown` grabbed the drawer's top edge, held across the drag so
  /// `mouseDragged` sets the drawer's share; cleared on `mouseUp`.
  var draggingDrawerEdge = false
  /// The pane drag a left press armed, until its release or Escape.
  var paneDrag = PaneDragSeam()
  /// The press `paneDrag` holds back, the preview web view it came through, if any, and where it
  /// landed. A release short of the threshold delivers it as a click, and a drag's ghost keeps
  /// the point it grabbed under the pointer.
  var heldPanePress: (event: NSEvent, web: PreviewWebView?, point: CGPoint)?
  /// The fill over a pane drag's drop target.
  let dropOverlay = PaneDropOverlayView(frame: .zero)
  /// A pane drag's ghost of the dragged pane's title strip, under the pointer.
  let dragGhost = PaneDragGhostView(frame: .zero)

  /// The saved tab a launch restore asked core to rebuild, whose saved preview scrolls
  /// `seedRestoredViews()` seeds once core's restore leaves waiting.
  var pendingRestoreViews: SavedPaneNode?

  /// The pane area's size in cells as last reported to core through `pane_set_area`.
  var reportedArea: (cols: Int, rows: Int)?

  /// Whether core's restore of this view's saved tab failed, leaving the panes as they were.
  /// Its live layout is then not the saved one, so the saved tab keeps persisting.
  var restoreFailed: Bool { published.restore == .failed }

  /// The saved scroll fraction each preview window applies at its next finished load in
  /// `previewDidFinishLoad`: a restored preview's, or the one the pane's history recorded for the
  /// preview it arrived at (`PreviewScrollSeam.arrives`). A window here reports no scroll to core.
  var pendingSavedScrolls: [Int64: Double] = [:]

  /// Invoked whenever the pane layout changes in a way that must be persisted (a
  /// divider drag ends, or a restore rebuild completes). Set by the window
  /// controller to `coordinator.scheduleStateSnapshot()`.
  var onLayoutChanged: (() -> Void)?
  /// The bound panes' bindings, keyed by `PaneId`, the drawer's included.
  var panes: [PaneId: PaneBinding] { published.bindings }
  /// The active pane (cursor target + the one whose statusbar filename is bold at full
  /// strength), if any.
  var activePane: PaneId? { published.active }
  /// The terminal-drawer pane, if open: in `panes`, so it paints, hit-tests and sizes via
  /// `paneRects()`, but outside the published tree, a full-width strip below it.
  var drawerPaneId: PaneId? { published.drawer }
  /// The pane Zoom Pane shows alone over the whole pane area, or `nil`.
  var zoomedPane: PaneId? { published.zoomed }

  // -- Page hosting. Maps are keyed by window handle, which survives grid-id churn.
  // See notes/crates/wolf-macos/Sources/WolfMacOS/PaneContainerView.swift.md#preview-scratch-grid
  /// The hosted `WKWebView`s, one per window that hosts a page, a preview's or an edit-in-place
  /// pane's.
  var previewWebViews: [Int64: WKWebView] = [:]
  /// The kind of page each window hosts, rebuilt every wake by `syncPreviewWebViews` with
  /// `previewNamesByGrid`. Read by `drawScrollbars` and the paint key to hide the synthetic
  /// scrollbar beside a page, and by the wheel, press, click-focus and link paths.
  var pageKinds: [Int64: PageHostSeam.Kind] = [:]
  /// The version of the body each window's page was last handed, by a swap or a full load.
  var pageBodyVersions: [Int64: UInt64] = [:]
  /// The body each edit-in-place page holds, as the last swap of a frame's body with its version,
  /// or the last patch it took, gave it, from which the next frame's body is patched.
  var pageBodies: [Int64: FfiPushedBody] = [:]
  /// The presentation each edit-in-place page was last given, which a kind change and a full load
  /// drop.
  var presentedFrames: [Int64: String] = [:]
  /// The match string each edit-in-place page was last handed for its `paint()`, which a kind
  /// change and a full load drop.
  var pagePaints: [Int64: String] = [:]
  /// The grid each edit-in-place page's pane was last sent, in the page's cells.
  var pageGridSizes: [Int64: PagePresentationSeam.GridSize] = [:]
  /// The shape each edit-in-place page was last asked its grid at, which its load's finish drops.
  var pageShapesAsked: [Int64: PagePresentationSeam.PageShape] = [:]
  /// The asks of each edit-in-place page's view and the answer last forwarded to core, which a
  /// kind change and a full load drop.
  var pageViews: [Int64: PagePresentationSeam.ViewAsks] = [:]
  /// The pager presentation each preview page was last handed (`PagePresentationSeam.pagerJS`),
  /// which a full load, the web view's teardown and a wake that finds an edit-in-place page drop
  /// (`forgetPagerRecords(win:)`).
  var pagerPresentations: [Int64: String] = [:]
  /// The asks of each preview page's view (`PagePresentationSeam.pagerViewJS`) and the answer
  /// last forwarded to core, which `forgetPagerRecords(win:)` drops with the presentation.
  var pagerViews: [Int64: PagePresentationSeam.ViewAsks] = [:]
  /// The match string and body version each preview page was last handed
  /// (`PagePresentationSeam.pagerPaintJS`), which `forgetPagerRecords(win:)` drops with the
  /// presentation.
  var pagerPaints: [Int64: (paint: String, version: UInt64)] = [:]
  /// Core's question about its raw-markup blocks and the body version each edit-in-place page was
  /// last handed with it (`PagePresentationSeam.readJS`), which `forgetPageRecords(win:)` drops.
  var rawQuestions: [Int64: (question: String, version: UInt64)] = [:]
  /// The same for each preview page, which `forgetPagerRecords(win:)` drops.
  var pagerRawQuestions: [Int64: (question: String, version: UInt64)] = [:]
  /// The asks of each edit-in-place page's `hit()` and the presses, drags and releases that wait
  /// for them, which the web view's teardown drops.
  var pageHits: [Int64: PagePresentationSeam.HitAsks] = [:]
  /// The completion popup's anchor to a cell of an edit-in-place page's grid and the page's
  /// answers for it, anchored nowhere while the popup is hidden or placed above the command line.
  var cellAnchor = PagePresentationSeam.CellAnchor()
  /// The `(sourceBufnr, bodyVersion, theme)` each preview window's web view was last loaded
  /// at, so a reload (a pushed body swapped in, or core's page loaded) fires when the
  /// window's bound source BUFFER changed (a reused preview pane switching sources), its
  /// pane's theme changed, OR core pushed a new body (or on first bind) — the live-on-change
  /// gate.
  var lastPreviewLoads: [Int64: PreviewSeam.PreviewLoad] = [:]
  /// The `WKNavigationDelegate` for each preview web view — retained here because a
  /// web view holds its `navigationDelegate` WEAKLY. Each routes a clicked link
  /// (`.linkActivated`) through `PreviewLinkSeam.classify`, which decodes core's
  /// classification, back into this container
  /// (held weakly by the delegate — no retain cycle).
  var previewNavDelegates: [Int64: PreviewNavigationDelegate] = [:]
  /// The click-to-focus script-message handler for each preview web view —
  /// retained here because `WKUserContentController` holds its handlers STRONGLY
  /// (so the proxy holds the container only WEAKLY, breaking the retain cycle).
  /// A click anywhere in the preview's `WKWebView` (which swallows AppKit mouse
  /// events, so the container's `mouseDown` never fires there) posts through the
  /// injected `PreviewSeam.clickFocusJS` user script to this proxy, which calls
  /// `focusPreviewPane(win:)`.
  var previewFocusHandlers: [Int64: PreviewClickFocusHandler] = [:]
  /// The scroll-state script-message handler for each preview web view — retained
  /// for the same reason as `previewFocusHandlers` (the `WKUserContentController`
  /// holds it STRONGLY; the proxy holds this container WEAKLY). Every page handler is
  /// registered on the SAME content controller under a DIFFERENT name, and every one
  /// must be removed in `removePreviewWebView` or the controller leaks the proxy.
  var previewScrollHandlers: [Int64: PreviewScrollStateHandler] = [:]
  /// The SELECTION script-message handler for each preview web view — retained for
  /// the same reason as `previewScrollHandlers` (the `WKUserContentController` holds
  /// it STRONGLY; the proxy holds this container WEAKLY). It shares that one content
  /// controller with the other handlers, so its name must differ from theirs and it
  /// must be removed in `removePreviewWebView` or the controller leaks the proxy.
  var previewSelectionHandlers: [Int64: PreviewSelectionHandler] = [:]
  /// The last cursor a `PreviewScrollSeam.followJS` was evaluated for, per preview
  /// window — the `winsNeedingScroll` gate's `applied` side. Deliberately SEPARATE
  /// from `lastPreviewLoads`: a cursor move must arm only the cheap scroll pass,
  /// never the page reload.
  var lastPreviewCursors: [Int64: PreviewScrollSeam.CursorPos] = [:]
  /// The live scroll state of each preview page, PUSHED out by the injected
  /// document-start script (via `PreviewScrollStateHandler`) on every cursor follow,
  /// every rAF-throttled user scroll, and once at document start.
  ///
  /// This cache is what makes the pre-reload capture race-free: a full
  /// `loadHTMLString` destroys `window`, and `evaluateJavaScript` is async, so the
  /// anchor offset can be neither stashed in the page nor pulled synchronously.
  /// Reading a dictionary entry immediately before the reload is instead free.
  var previewScrollStates: [Int64: PreviewScrollSeam.ScrollState] = [:]
  /// The live COPYABLE selection of each preview page, PUSHED out by the injected
  /// document-start selection script (via `PreviewSelectionHandler`) on every
  /// selection change and mouse-up, and once at document start.
  ///
  /// A cache for the same reason `previewScrollStates` is one: its only reader is the
  /// SYNCHRONOUS menu-validation / Copy path (`activePaneSelection`), and menu
  /// validation cannot await an `evaluateJavaScript` round trip. The text itself
  /// rides in the entry so the enable decision and the copied bytes come from ONE
  /// snapshot; that is at most the whole document's text, which is bounded and
  /// dropped where a page's body is replaced, by `reloadDirtyPreviews` or by the swap that
  /// presents a frame (`presentPageFrames(_:)`), and on pane close (`removePreviewWebView`).
  var previewSelections: [Int64: PreviewCopySeam.Selection] = [:]
  /// How many bodies `reloadDirtyPreviews` has read across the bridge, which a test counts to
  /// tell a pass that swaps no body into a page from one that copies the body for nothing.
  var pushedBodyReads = 0
  /// The scroll restore awaiting the next `didFinish` for each preview window,
  /// captured synchronously immediately BEFORE `loadHTMLString` replaces the
  /// document. Consumed (and cleared) in `previewDidFinishLoad` — this is what keeps
  /// the edited region visually stationary across a reload instead of jumping to the
  /// top on every keystroke.
  ///
  /// Whether a capture overwrites an entry here, leaves it alone, or drops it
  /// entirely is decided by the pure `PreviewScrollSeam.captureDecision` — never
  /// unconditionally. Reloads can straddle one page load, and a window that switched
  /// SOURCE FILES must not inherit the previous file's offset.
  var pendingPreviewRestores: [Int64: PreviewScrollSeam.RestoreRequest] = [:]
  /// The latest `loadHTMLString` navigation issued for each preview window, while it has not
  /// yet had its terminal callback (`didFinish` or either `didFail…`).
  ///
  /// The LATEST, by identity, and never a count, which is load-bearing. Two navigations can
  /// STRADDLE one page load: the coalescer serializes reloads to one per debounce window but
  /// does NOT wait for `didFinish`, so load N+1 can be issued while N is still navigating,
  /// and WebKit can then send N no terminal callback at all. A count of the issued
  /// navigations would stay above zero for good after one such straddle, and rule 2 would
  /// then send every later body of the window down the full-load path, reloading the page
  /// on every keystroke.
  ///
  /// Feeds `PreviewScrollSeam.updateStrategy`'s rule 2 as `previewNavigations[win] != nil`.
  /// Set at issue time, replacing any navigation it supersedes; removed by
  /// `previewLoadSettled(win:navigation:succeeded:)` on this navigation's own callback, which
  /// then routes `superseded: false` through `PreviewScrollSeam.loadCommitOutcome`.
  var previewNavigations: [Int64: WKNavigation] = [:]
  /// The loads issued into each preview web view that WebKit has not yet asked about, recorded
  /// by `loadPreviewDocument` and consumed by `admitPreviewNavigation`.
  var previewAppLoads: [Int64: PreviewSeam.AppLoads] = [:]
  /// What each page web view's loads did, as `recordPreviewLoad(_:win:)` records them from its
  /// making to its removal, for a test to print when a page does not finish loading.
  var previewLoadJournals: [Int64: PreviewSeam.LoadJournal] = [:]
  /// What the MOST RECENTLY issued `loadHTMLString` for each preview window will
  /// commit.
  ///
  /// Consumed ONLY by `previewLoadSettled(win:navigation:succeeded:)`, and only on the
  /// callback of the window's latest navigation: a superseded load's callback must not take
  /// this descriptor, because it belongs to the load that is still navigating.
  var pendingPreviewDocuments: [Int64: PreviewScrollSeam.LiveDocument] = [:]
  /// What is COMMITTED in each preview web view right now: the sole input to
  /// `PreviewScrollSeam.updateStrategy`'s rules 3, 4 and 5.
  ///
  /// Deliberately distinct from `lastPreviewLoads` (what was last DISPATCHED, keyed
  /// `(sourceBufnr, bodyVersion, theme)`): the strategy gate has to know what the page
  /// actually shows, because that is what the in-place patch mutates. Written ONLY by
  /// `previewLoadSettled(win:navigation:succeeded:)`'s `.commit` case, and cleared by
  /// `previewInPlaceUpdateFailed` (to force rule 3) and by the capture `.drop` branch
  /// (everything it touches is stale). A FAILED navigation deliberately leaves it
  /// alone — the web view is still displaying the previous document, so the previous
  /// descriptor is still accurate.
  var previewLiveDocuments: [Int64: PreviewScrollSeam.LiveDocument] = [:]
  /// Preview windows whose next coalesced pass must reload even though their
  /// `(sourceBufnr, bodyVersion, theme)` is unchanged, unioned into `winsNeedingReload`'s
  /// result by `reloadDirtyPreviews` and removed as each is consumed.
  ///
  /// Set only by `previewInPlaceUpdateFailed`. Re-arming through a dedicated set
  /// rather than by nil'ing `lastPreviewLoads[win]` is deliberate: `lastPreviewLoads`
  /// is also `captureDecision`'s `previousLoad`, and rule 1 (the source-switch
  /// reset — a source switch must DROP the previous file's offsets) requires it to be
  /// non-nil.
  /// Destroying it to force a reload would disable that guard on exactly the recovery
  /// reload, and in the persistent-failure mode permanently.
  var previewForcedReloads: Set<Int64> = []
  /// The absolute source path currently previewed in each preview window, captured
  /// from `FfiPreview.source_path()` in `reloadDirtyPreviews`: the same-file comparison
  /// basis of `PreviewLinkSeam.classify`.
  var previewSourcePaths: [Int64: String] = [:]
  /// The base URI each preview window's page loads against, `FfiPreview.base_uri()`, a
  /// `wolf-preview:` URI naming the source, captured beside `previewSourcePaths`: relative
  /// links resolve against it, and relative images reach `PreviewAssetHandler`.
  var previewBaseURIs: [Int64: String] = [:]
  /// A fragment id awaiting the next `didFinish` load for each preview window: set
  /// when `previewFile` repoints a pane at a cross-file `other.md#anchor` link, then
  /// scrolled-to (and cleared) once that file's HTML has loaded.
  var pendingPreviewFragments: [Int64: String] = [:]
  /// The preview windows whose web view has EVER finished loading a document —
  /// the `hasLoadedContent` input to `PaneOcclusion.isFullyOccluded`. A web view
  /// that exists but has loaded nothing is blank/white, so its pane's grid must
  /// still paint underneath.
  ///
  /// Set on the first `didFinish` for a window and deliberately NOT cleared on a
  /// subsequent reload: WebKit keeps displaying the PREVIOUS document while the
  /// next one loads, so the pane stays opaquely covered throughout. Clearing it
  /// per reload would resume painting the pane's grid under an
  /// already-opaque web view on every keystroke — pure paint/unpaint flicker.
  /// It IS cleared in `removePreviewWebView`, which is what makes a closed
  /// preview restore painting immediately.
  var previewLoadedWins: Set<Int64> = []
  /// The source basename of each preview pane, keyed by the pane's bound GRID,
  /// rebuilt every wake by `syncPreviewWebViews`. Consulted by `paintStatusbar`
  /// to show `Preview: <name>`. An edit-in-place pane has no entry.
  var previewNamesByGrid: [UInt64: String] = [:]
  /// The cwd/home-relative source display path of each preview pane, keyed by the
  /// pane's bound GRID, rebuilt every wake by `syncPreviewWebViews` from
  /// `FfiPreview.source_display_path()`. Consulted by `paintStatusbar` to show the
  /// path on the preview pane's secondary statusbar line (mirroring editor panes).
  var previewDisplayPathsByGrid: [UInt64: String] = [:]
  /// The page's full-width flag of each pane that hosts a page, keyed by the pane's
  /// bound GRID, rebuilt every wake by `syncPreviewWebViews` from
  /// `FfiPreview.source_full_width()` or `FfiInPlace.source_full_width()`. Consulted by
  /// `fullWidth(forGrid:)` so the page's occlusion test and statusbar span resolve the same
  /// capped-vs-full geometry as its root style.
  var previewFullWidthByGrid: [UInt64: Bool] = [:]
  /// The display name of the theme of each pane that shows a page, keyed by its bound GRID, rebuilt
  /// every wake by `syncPreviewWebViews` from the published layout. Consulted by
  /// `previewThemeLabel(grid:paneRect:)`, which `paintStatusbar` and a press on the strip read.
  var previewThemeTitlesByGrid: [UInt64: String] = [:]
  /// Shows a theme menu with its top-left at a point in a view, through AppKit's menu
  /// tracking. A test stands in for it: with no screen, `popUp` raises and ends the process.
  var presentThemeMenu: (NSMenu, CGPoint, NSView) -> Void = { menu, point, view in
    _ = menu.popUp(positioning: nil, at: point, in: view)
  }
  /// The root style each preview window's page carries or has been sent
  /// (`PreviewWidthSeam.rootStyle`), set by `syncPreviewWebViews` when it changes. A full
  /// load writes it into the document's `<html>` tag, and `previewDidFinishLoad` sends it
  /// again, so a change made while that load was in flight still lands.
  var previewRootStyles: [Int64: String] = [:]
  /// The curtain over each preview window's web view, shown in `Normal`'s background by
  /// `syncPreviewWebViews` until the page first finishes loading, and hidden from then on.
  var previewCurtains: [Int64: PreviewCurtainView] = [:]
  /// Debounces the preview reload (a pushed body read across the bridge and swapped in,
  /// or core's page loaded) to one trailing pass per ~30fps window rather than one per
  /// wake. There is no RPC: core renders on its own cadence and pushes the body. The
  /// per-window load gate (`lastPreviewLoads`, keyed by win → last-loaded
  /// `(sourceBufnr, bodyVersion, theme)`) stays the redundant-reload guard; the coalescer
  /// bounds the RATE of the reload.
  private(set) lazy var previewReloadCoalescer = PickerRefreshCoalescer(
    schedule: { work in
      DispatchQueue.main.asyncAfter(
        deadline: .now() + PickerRefreshCoalescer.refreshInterval, execute: work)
    },
    perform: { [weak self] in self?.reloadDirtyPreviews() })

  /// Debounces the CURSOR-FOLLOW `evaluateJavaScript` pass at the same ~30fps as
  /// `previewReloadCoalescer`, so an insert-mode keystroke burst (which fires a
  /// `wolf_markdown_cursor` per keystroke) yields ONE trailing follow per window per
  /// debounce window rather than one per wake. Deliberately a SECOND, independent
  /// coalescer:
  /// the follow is cheap JS, so it must not be serialized behind — nor able to
  /// trigger — the page reload.
  private(set) lazy var previewScrollCoalescer = PickerRefreshCoalescer(
    schedule: { work in
      DispatchQueue.main.asyncAfter(
        deadline: .now() + PickerRefreshCoalescer.refreshInterval, execute: work)
    },
    perform: { [weak self] in self?.followDirtyPreviewCursors() })

  // -- Terminal panes: a pane whose window shows a session gets a `TerminalPaneView`.
  /// The terminal view of each terminal pane, kept by `syncTerminalViews`.
  var terminalViews: [PaneId: TerminalPaneView] = [:]
  /// The session each terminal pane shows, rebuilt by `syncTerminalViews`.
  var terminalByPane: [PaneId: UInt64] = [:]
  /// The pane that last sized each session, the `previous` of `TerminalGeometry.sizer`.
  var terminalSizers: [UInt64: PaneId] = [:]
  /// The size last sent to each session through `resize_terminal`.
  var sentTerminalSizes: [UInt64: TerminalSize] = [:]
  /// The session last reported focused through `terminal_focus`; `nil` for none.
  var reportedTerminalFocus: UInt64?
  /// The input method's uncommitted text in the active terminal pane.
  var markedText = ""
  /// The key down `interpretKeyEvents` is handling, which `doCommand(by:)` sends on.
  var pendingTerminalKey: NSEvent?
  /// The terminal pane and button a press started a drag with, until its release.
  var terminalDrag: (pane: PaneId, button: UInt8)?
  /// The area that reports pointer motion and the pointer's leaving the view, for a program
  /// tracking the mouse and the scrollbars' hover.
  var motionTrackingArea: NSTrackingArea?

  /// The grid a press/drag is targeting, set by `pressPane` and cleared by
  /// `releasePane`, so a drag keeps targeting the pane the press started in even when
  /// the pointer leaves that pane's rect.
  var mouseDragGrid: UInt64?

  /// Accumulates fractional scroll deltas into discrete whole-cell line steps.
  var scrollAccumulator = ScrollAccumulator()
  /// The grid the last scroll targeted; a change resets `scrollAccumulator`.
  var lastScrollGrid: UInt64?

  /// The live "Show scroll bars" system setting (`.legacy` = always visible;
  /// `.overlay` = while held or after a scroll, then fade). Updated via the system notification.
  var scrollerStyle: NSScroller.Style = NSScroller.preferredScrollerStyle
  /// When the last scroll, press or release on a scrollbar, or the pointer's leaving one's strip
  /// happened, driving the `.overlay` fade.
  var lastScrollbarActivity: Date = .distantPast
  /// The scrollbar thumb a press holds, until its release: its pane, what the bar scrolls, and
  /// the drag.
  var scrollbarDrag: (pane: PaneId, target: ScrollbarTarget, drag: ScrollbarDrag)?
  /// Runs `scrollbarFrame()` at the screen's frame interval while a thumb is held.
  var scrollbarFrameTimer: Timer?
  /// Whether the pointer is over a scrollbar's strip.
  var scrollbarHovered = false
  /// What each shown pane's paint read, and the view's key, as the last render wake sampled
  /// them; `nil` before the first. `invalidateDamage()` compares the next sample with it.
  var paintedView: GridDamage.View<ViewPaintKey, PanePaintKey>?
  /// Where the cursor painted, as the last render wake sampled it.
  var paintedCursor: CursorPaintMark?
  /// The repeating repaint timer that animates the `.overlay` fade; nil when idle.
  var scrollbarFadeTimer: Timer?

  /// Invoked when the picker trigger chord (Command+O) is pressed, BEFORE any
  /// key is translated/forwarded to Neovim. Set by `AppDelegate` to open the
  /// picker.
  var onPickerTrigger: (() -> Void)?

  /// The last titlebar background applied to the window, so a render wake only
  /// touches AppKit when it actually changed (`nil` until the first wake reads it).
  private var lastTitlebarBackground: TitlebarBackground?

  // -- Native cmdline, completion and toast overlays, shown only while active --
  // No reserved band, so the editor grid keeps its full cols×rows when nothing is showing.
  /// The native command line (`ext_cmdline`).
  private let cmdlineView: CmdlineView
  /// The completion popup (`ext_popupmenu`), rendered above the command line, or under its cell
  /// in a pane that shows its edit-in-place page.
  private let completionPopupView: CompletionPopupView
  /// The message toast (`ext_messages`), pinned bottom-left.
  let toastView: ToastView
  /// An empty tab's "no folder open" view, which `addEmptyState(_:)` added.
  private weak var emptyState: NSView?

  /// The view each terminal and preview view is added below: an empty tab's empty state, else
  /// the toast, so the empty state covers them and the toast and every overlay stay above them.
  var overlayFloor: NSView { emptyState ?? toastView }

  /// Adds `view`, an empty tab's empty state, below the toast, so a refusal's toast, the command
  /// line, the completion popup and the crash overlay draw above it.
  func addEmptyState(_ view: NSView) {
    addSubview(view, positioned: .below, relativeTo: toastView)
    emptyState = view
  }

  /// Builds the container bound to its tab's live core `handle` and measured
  /// `metrics`. No panes exist until the first window grid appears on a wake.
  init(handle: WolfCoreHandle, metrics: CellMetrics, optionAsAlt: Bool) {
    self.handle = handle
    self.metrics = metrics
    self.optionAsAlt = optionAsAlt
    self.cmdlineView = CmdlineView(metrics: metrics)
    self.completionPopupView = CompletionPopupView(metrics: metrics)
    self.toastView = ToastView(metrics: metrics)
    super.init(frame: .zero)
    // The bottom overlays composite ON TOP of the flat pane painting; the
    // completion popup is added LAST so it sits above the command line.
    addSubview(toastView)
    addSubview(cmdlineView)
    addSubview(completionPopupView)
    // The crash/stall overlay composites ON TOP of everything (added last, starts
    // hidden); it is revealed only when the tab's core reads a non-Alive liveness.
    addSubview(nvimOverlay)
    // Added once: `flash()` only toggles `isHidden`, since re-adding duplicates its constraints.
    // `showNvimOverlay` re-raises the crash overlay above this banner on purpose.
    addSubview(restartBanner)
    // Follow the live "Show scroll bars" setting (`.legacy` or `.overlay`) without a relaunch.
    NotificationCenter.default.addObserver(
      self,
      selector: #selector(scrollerStyleChanged),
      name: NSScroller.preferredScrollerStyleDidChangeNotification,
      object: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("PaneContainerView is not constructed from a nib")
  }

  deinit {
    NotificationCenter.default.removeObserver(self)
    scrollbarFadeTimer?.invalidate()
    scrollbarFrameTimer?.invalidate()
  }

  /// Top-left origin so grid row/col map directly to (x, y) in points.
  override var isFlipped: Bool { true }

  /// The container is the single key sink for the editor area.
  override var acceptsFirstResponder: Bool { true }

  // MARK: - Geometry

  /// The height of the pane area. The native command line + toast are
  /// OVERLAY subviews shown only while active (not a permanently-reserved band),
  /// so the pane area — and hence each pane grid — occupies the FULL view height
  /// (matching Neovim's `cmdheight=0`). The overlays composite over the bottom of
  /// this area when they appear.
  var paneAreaHeight: CGFloat { bounds.height }

  /// Maps a pixel size to a grid `(cols, rows)`, each at least 1.
  private func gridCells(width: CGFloat, height: CGFloat) -> (cols: Int, rows: Int) {
    (max(1, Int(width / metrics.cellWidth)), max(1, Int(height / metrics.cellHeight)))
  }

  /// The rectangles of the panes this view shows, in this view's (flipped) coordinates:
  /// `layoutRects()`, or the zoomed pane alone over the whole pane area while zoomed
  /// (`PaneZoom.visibleRects`). Painting, hit tests, grid and session sizing and the
  /// hosted views all read this, so a pane hidden by zoom is neither shown nor resized.
  func paneRects() -> [(PaneId, CGRect)] {
    let area = Rect(x: 0, y: 0, w: Double(bounds.width), h: Double(paneAreaHeight))
    let layout = layoutRects().map { ($0.0, rect(from: $0.1)) }
    return PaneZoom.visibleRects(zoomed: zoomedPane, rects: layout, bounds: area).map {
      ($0.0, CGRect(x: $0.1.x, y: $0.1.y, width: $0.1.w, height: $0.1.h))
    }
  }

  /// Every pane's rectangle in the unzoomed layout, in this view's (flipped)
  /// coordinates, spanning the FULL bounds (origin `(0, 0)`): the panes tile the
  /// whole `paneAreaHeight` (the full view height; the command line /
  /// toast are bottom overlays that composite over it). The per-pane 20pt inset is
  /// NOT applied here — it is applied around each pane's grid in `gridRect(ofPane:)`,
  /// so these rects are the full pane rectangles.
  ///
  /// When the terminal drawer is open the editor tree tiles over the reduced
  /// `DrawerLayout.editorHeight` and the full-width drawer strip is appended below
  /// it (`DrawerLayout.drawerRect`). The drawer pane lives outside the published tree, so it
  /// is appended here rather than produced by `paneRects(width:height:)`.
  private func layoutRects() -> [(PaneId, CGRect)] {
    let dl = drawerLayout
    let tree = published.root?.paneRects(width: Double(bounds.width), height: dl.editorHeight)
    var rects = (tree ?? [])
      .map {
        ($0.0, CGRect(x: $0.1.x, y: $0.1.y, width: $0.1.w, height: $0.1.h))
      }
    if let drawer = drawerPaneId, let r = dl.drawerRect(width: Double(bounds.width)) {
      rects.append((drawer, CGRect(x: r.x, y: r.y, width: r.w, height: r.h)))
    }
    return rects
  }

  /// The editor tree's interior dividers, in this view's (flipped) coordinates,
  /// over the SAME `DrawerLayout.editorHeight` as `layoutRects()`. The drawer lives
  /// outside the tree, so its top edge is not here: `isOnDrawerEdge(_:)` hit-tests it.
  /// None while zoomed, since the dividers are hidden.
  func editorDividers() -> [PaneLayout.Divider] {
    guard !PaneZoom.freezesLayout(zoomed: zoomedPane) else { return [] }
    let dl = drawerLayout
    return published.root?.dividers(width: Double(bounds.width), height: dl.editorHeight) ?? []
  }

  /// The per-pane GRID-RECT-inside-PANE-RECT geometry for `rect` (the pure seam
  /// that owns all pixel<->cell mapping). When `fullWidth` is `false`, the default,
  /// the grid width is capped at `maxGridCols` and CENTERED when the pane is
  /// wider than that; when `fullWidth` is `true` the cap is lifted (`maxCols: nil`)
  /// so the grid fills the whole pane rect (`gridRect == rect`, `paintOffsetX == 0`).
  /// A pane narrower than the cap keeps `gridRect == rect` regardless.
  func geometry(for rect: CGRect, fullWidth: Bool) -> PaneGeometry {
    PaneGeometry(
      paneRect: Rect(
        x: Double(rect.minX), y: Double(rect.minY),
        w: Double(rect.width), h: Double(rect.height)),
      cellWidth: Double(metrics.cellWidth),
      cellHeight: Double(metrics.cellHeight),
      maxCols: fullWidth ? nil : Self.maxGridCols)
  }

  /// Whether window `win` is in FULL-WIDTH mode (core's per-window `full_width`
  /// map). `false` when `win` is absent from the map or the core is gone.
  func fullWidth(forWin win: Int64) -> Bool {
    handle.full_width_for_win(win)
  }

  /// Whether the pane bound to `grid` is in FULL-WIDTH mode. A pane that hosts a page follows
  /// its page's flag (cached per wake in `previewFullWidthByGrid` from
  /// `FfiPreview.source_full_width()` or `FfiInPlace.source_full_width()`), so its page's root
  /// style, occlusion test, and statusbar span all agree; any other pane follows the
  /// per-window `full_width` map via its bound window handle. `false` when the grid has no
  /// bound pane.
  func fullWidth(forGrid grid: UInt64) -> Bool {
    if let cached = previewFullWidthByGrid[grid] { return cached }
    for binding in panes.values where binding.boundGrid == grid {
      return handle.full_width_for_win(binding.win)
    }
    return false
  }

  /// The pane rectangle currently bound to `grid`, if any (used to re-resolve a
  /// drag/scroll target by grid after the press).
  func paneRect(forGrid grid: UInt64) -> CGRect? {
    for (id, rect) in paneRects() where panes[id]?.boundGrid == grid {
      return rect
    }
    return nil
  }

  /// The primary (filename) statusbar font size — the grid's base point size.
  var statusbarPrimaryFontSize: Double { Double(CTFontGetSize(metrics.font)) }

  /// The secondary (path) statusbar font size — a fraction of the primary size,
  /// floored so it stays legible.
  var statusbarSecondaryFontSize: Double {
    max(
      Self.statusbarMinSecondaryFontSize,
      statusbarPrimaryFontSize * Self.statusbarSecondaryFontScale)
  }

  /// The pure vertical layout of the statusbar strip (line tops/heights + total
  /// height), from the current metrics-derived font sizes.
  var statusbarLayout: StatusbarLayout {
    StatusbarLayout(
      primaryFontSize: statusbarPrimaryFontSize,
      secondaryFontSize: statusbarSecondaryFontSize,
      verticalPadding: Self.statusbarVerticalPadding,
      lineGap: Self.statusbarLineGap)
  }

  /// The height (px) of the per-pane statusbar strip reserved at the top of every
  /// pane; the grid gets the remaining pane height below it.
  var statusbarHeight: CGFloat { CGFloat(statusbarLayout.height) }

  /// The statusbar strip rectangle at the TOP of pane `rect` (full pane width,
  /// `statusbarHeight` tall).
  func statusbarRect(ofPane rect: CGRect) -> CGRect {
    CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: statusbarHeight)
  }

  /// The GRID rectangle inside pane `rect`: the pane inset by `EditorInset.padding`
  /// on the left/right and bottom, and by `statusbarHeight + padding` on top (so the
  /// grid clears the top statusbar strip and the per-pane padding). All pixel<->cell
  /// mapping and grid painting route through this pure `WolfKeyMap.EditorInset` seam,
  /// so the grid never draws under the strip or into the padding.
  func gridRect(ofPane rect: CGRect) -> CGRect {
    let inset = EditorInset(
      paneWidth: Double(rect.width), paneHeight: Double(rect.height),
      statusbarHeight: Double(statusbarHeight), padding: EditorInset.padding)
    return CGRect(
      x: rect.minX + inset.gridRect.x, y: rect.minY + inset.gridRect.y,
      width: inset.gridRect.w, height: inset.gridRect.h)
  }

  /// Converts a `CGRect` into the pure seam's `WolfKeyMap.Rect` (the inverse of
  /// the mapping `paneRects()` does inline).
  func rect(from cgRect: CGRect) -> Rect {
    Rect(
      x: Double(cgRect.origin.x), y: Double(cgRect.origin.y),
      w: Double(cgRect.width), h: Double(cgRect.height))
  }

  /// The number of editor panes, the published tree's leaves; 1 for a single unsplit window
  /// and 0 before the first binds. The drawer is outside the tree and never counted.
  var paneCount: Int { published.leaves.count }

  /// The active pane's id, the drawer's included, or `nil` before the first pane binds.
  var activePaneId: PaneId? { activePane }

  /// Close Pane: closes the active pane through core's pane model, which focuses its window
  /// first, so the close acts on the pane the view shows active even while a focus move is
  /// still in flight. On the tree's last leaf, even beside the drawer, core closes the tab as
  /// `:q` does there or refuses unsaved changes.
  func closeActivePane() {
    handle.pane_close()
  }

  /// Split Horizontal or Split Vertical: splits the active pane through core's pane model,
  /// which focuses its window first, as for Close Pane. Core decides the new pane's kind from
  /// Neovim's current window, and refuses the drawer.
  func splitActivePane(_ orientation: Orientation) {
    handle.pane_split(orientation.rawValue)
  }

  /// The nvim WINDOW handle of the ACTIVE pane, or `0` when there is none (or it
  /// is not bound yet).
  ///
  /// The window controller reads this accessor to address the per-pane navigation
  /// history. Preferred over `WolfCoreHandle.active_win()` because `activePane` is the
  /// pane this view shows as active, which core makes active before Neovim moves there.
  var activeWin: Int64 { activePane.flatMap { panes[$0]?.win } ?? 0 }

  /// Re-measures against `newMetrics` (a per-window font-size change): swaps the
  /// cell geometry, re-syncs every grid's cell size to the new metrics, sends each
  /// preview's page the root style the new cells give, and repaints. The OS window
  /// frame is deliberately UNCHANGED — the grid reflows its cols/rows to fit.
  func applyMetrics(_ newMetrics: CellMetrics) {
    metrics = newMetrics
    cmdlineView.applyMetrics(newMetrics)
    completionPopupView.applyMetrics(newMetrics)
    toastView.applyMetrics(newMetrics)
    for view in terminalViews.values {
      view.applyMetrics(newMetrics)
    }
    syncGridSizes()
    syncPreviewWebViews()  // a page's root style carries the cells, so it follows them at once
    refreshOverlays()
    needsDisplay = true
  }

  // MARK: - Resize

  override func setFrameSize(_ newSize: NSSize) {
    super.setFrameSize(newSize)
    syncGridSizes()
    refreshOverlays()
    needsDisplay = true
  }

  override func viewDidEndLiveResize() {
    super.viewDidEndLiveResize()
    syncGridSizes()
    refreshOverlays()
    needsDisplay = true
  }

  /// Resizes the outer grid (grid 1) to the whole view and each bound pane's grid
  /// to its current rectangle — but only when a size actually differs from what
  /// Neovim currently has, so this converges (no resize feedback loop). The
  /// authoritative sizes still come back via core's `grid_resize`. It reports grid 1's
  /// cells to core as the pane area, which a resize keeps the smallest pane in, when they
  /// differ from the last report.
  ///
  /// A pane hidden by zoom is not in `paneRects()` and keeps its last size: Neovim
  /// re-divides only the grids the front-end has not sized, so the grid holds with no
  /// request, and an unzoom needs no reflow.
  ///
  /// A pane that shows an edit-in-place page is left to its page, which sizes its grid in the
  /// page's cells (`askPageGrid(win:)`).
  func syncGridSizes() {
    guard bounds.width > 0, bounds.height > 0 else { return }

    // Grid 1 is the outer UI and covers the whole view; under `ext_messages` it holds no text.
    let global = gridCells(width: bounds.width, height: bounds.height)
    let outer = handle.grid_size(Self.cmdlineGridId)
    if Int(outer.cols) != global.cols || Int(outer.rows) != global.rows {
      handle.resize(
        UInt16(truncatingIfNeeded: global.cols),
        UInt16(truncatingIfNeeded: global.rows))
    }
    if reportedArea?.cols != global.cols || reportedArea?.rows != global.rows {
      reportedArea = global
      handle.pane_set_area(
        UInt16(clamping: global.cols), UInt16(clamping: global.rows))
    }

    for (id, rect) in paneRects() {
      guard let grid = panes[id]?.boundGrid else { continue }
      // An edit-in-place page sizes its pane's grid in its own cells, through `askPageGrid(win:)`.
      if let win = panes[id]?.win, pageKinds[win] == .editInPlace { continue }
      // Size from the grid rect, the pane minus its statusbar, so nvim sees the rows actually
      // painted. Full-width panes lift the `maxGridCols` cap.
      let geo = geometry(for: gridRect(ofPane: rect), fullWidth: fullWidth(forGrid: grid))
      let size = handle.grid_size(grid)
      if Int(size.cols) != geo.cols || Int(size.rows) != geo.rows {
        handle.resize_grid(
          grid,
          UInt16(truncatingIfNeeded: geo.cols),
          UInt16(truncatingIfNeeded: geo.rows))
      }
    }

    // The divider lines moved with the panes, so the hover resize-cursor rects are
    // now stale — rebuild them on the next tracking pass.
    window?.invalidateCursorRects(for: self)
    syncTerminalViews()
  }

  override func viewDidChangeBackingProperties() {
    super.viewDidChangeBackingProperties()
    syncGridSizes()
  }

  /// Registers a resize-cursor rect around each interior divider line so hovering
  /// a divider shows `.resizeLeftRight` (vertical divider) / `.resizeUpDown`
  /// (horizontal divider), and a `.resizeUpDown` one around an open drawer's top
  /// edge; none while zoomed, which hides both. Invalidated on every layout mutation (via
  /// `invalidateCursorRects(for:)` in `syncGridSizes`).
  override func resetCursorRects() {
    let tol = Self.dividerHitTolerance
    for divider in editorDividers() {
      let line = divider.lineRect
      let rect: CGRect
      let cursor: NSCursor
      switch divider.orientation {
      case .vertical:
        rect = CGRect(
          x: CGFloat(line.x) - tol, y: CGFloat(line.y),
          width: tol * 2, height: CGFloat(line.h))
        cursor = .resizeLeftRight
      case .horizontal:
        rect = CGRect(
          x: CGFloat(line.x), y: CGFloat(line.y) - tol,
          width: CGFloat(line.w), height: tol * 2)
        cursor = .resizeUpDown
      }
      addCursorRect(rect, cursor: cursor)
    }
    if drawerPaneId != nil, !PaneZoom.freezesLayout(zoomed: zoomedPane) {
      let edge = CGFloat(drawerLayout.editorHeight)
      addCursorRect(
        CGRect(x: 0, y: edge - tol, width: bounds.width, height: tol * 2),
        cursor: .resizeUpDown)
    }
  }

  // MARK: - Render-wake orchestration

  /// Orchestrates a render wake: advances core's pane model, reads the layout it published,
  /// syncs grid sizes, then invalidates what changed (`invalidateDamage()`).
  func onRenderWake() {
    let frameStart = FrameMetrics.begin()
    defer { FrameMetrics.end(.containerWake, frameStart) }
    // Terminal views follow the wake and the damage is sampled after them.
    defer {
      syncTerminalViews()
      invalidateDamage()
    }

    _ = handle.sync_panes()
    readLayout()
    syncGridSizes()
    applyTitlebarTheme()
    syncPreviewWebViews()
    refreshOverlays()
  }

  /// The window's key state changed, which brings no wake: the active terminal pane's focus
  /// report goes out, and each edit-in-place page is presented its frame with its pane's focus,
  /// both from the window's `isKeyWindow`. `WolfWindowController`'s `windowDidBecomeKey` and
  /// `windowDidResignKey` call it.
  func windowKeyChanged() {
    syncTerminalFocus()
    presentPageFrames(hostedPages())
  }

  /// Reads the layout core published and, when its version moved, stores it and acts on what
  /// changed: a new active pane reports the terminal focus, and a launch restore's saved
  /// scrolls are seeded. Answers whether the version moved.
  @discardableResult
  func readLayout() -> Bool {
    let next = PublishedLayout(ffi: handle.pane_layout())
    guard next.version != published.version else { return false }
    let previous = published
    published = next
    if previous.active != next.active {
      syncTerminalFocus()
    }
    seedRestoredViews()
    window?.invalidateCursorRects(for: self)
    needsDisplay = true
    return true
  }

  /// Follows an operation that changed the layout outside a render wake at once: reads the
  /// layout and, when it moved, resizes the grids and the preview web views to it.
  func applyLayout() {
    guard readLayout() else { return }
    syncGridSizes()
    syncPreviewWebViews()
  }

  /// Refreshes the three bottom overlays from the live snapshot and lays them
  /// out (overlay when active). Reads `handle.cmdline()` / `handle.pum()` /
  /// `handle.toast()` (the toast's colors are already resolved in Rust),
  /// updates each subview, then positions the visible ones along the bottom of
  /// the editor area: the command line spans the bottom row, the completion popup
  /// sits directly above it anchored at the cmdline byte column, and the toast is
  /// pinned bottom-left (above the command line when it is active).
  ///
  /// A completion popup anchored to a cell of a pane that shows its edit-in-place page opens
  /// under the box the page answers for that cell (`placePagePopup(win:width:height:)`).
  func refreshOverlays() {
    let defaultFg = WolfColor.cgColor(handle.default_fg(), fallback: WolfColor.fallbackFg)
    let defaultBg = WolfColor.cgColor(handle.default_bg(), fallback: WolfColor.fallbackBg)

    let cmdline = handle.cmdline()
    let pum = handle.pum()
    let cmdlineActive = cmdlineView.update(cmdline, defaultFg: defaultFg, defaultBg: defaultBg)
    let pumVisible = completionPopupView.update(pum)
    let toastVisible = toastView.update(handle.toast())

    guard bounds.width > 0, bounds.height > 0 else { return }

    // Command line: the bottom row, full width.
    let cmdlineHeight = cmdlineView.preferredHeight
    if cmdlineActive {
      cmdlineView.frame = CGRect(
        x: 0, y: bounds.height - cmdlineHeight, width: bounds.width, height: cmdlineHeight)
    }
    let cmdlineTop = cmdlineActive ? bounds.height - cmdlineHeight : bounds.height

    // Completion popup: under its cell in an edit-in-place page, else directly ABOVE the command
    // line, anchored at the byte column when it is cmdline-anchored (`anchor_grid == -1`).
    if pumVisible {
      let popupHeight = completionPopupView.preferredHeight
      let popupWidth = min(completionPopupView.preferredWidth, bounds.width)
      if let win = pageCellWin(pum: pum) {
        let token = cellAnchor.place(win: win, row: pum.anchor_row(), col: pum.anchor_col())
        if let token { askMenuCell(win: win, token: token) }
        placePagePopup(win: win, width: popupWidth, height: popupHeight)
      } else {
        cellAnchor.clear()
        // Shift the box left by its own text inset so the item text column lands
        // on the completed word's glyph in the command line, not the box border.
        let anchorX =
          pumAnchorX(pum: pum, cmdline: cmdline) - completionPopupView.leadingTextInset
        let x = max(0, min(anchorX, max(0, bounds.width - popupWidth)))
        completionPopupView.frame = CGRect(
          x: x, y: max(0, cmdlineTop - popupHeight), width: popupWidth, height: popupHeight)
      }
    } else {
      cellAnchor.clear()
    }

    // Toast: bottom-left, above the command line when it is active.
    if toastVisible {
      let toastHeight = toastView.preferredHeight
      let toastWidth = min(toastView.preferredWidth, bounds.width)
      toastView.frame = CGRect(
        x: 0, y: max(0, cmdlineTop - toastHeight), width: toastWidth, height: toastHeight)
    }
  }

  /// The window of the pane whose bound grid the popup `pum` is anchored to, when that pane shows
  /// its edit-in-place page in a web view; `nil` for any other popup.
  private func pageCellWin(pum: FfiPum) -> Int64? {
    guard pum.anchor_grid() >= 0 else { return nil }
    let grid = UInt64(pum.anchor_grid())
    guard let binding = panes.values.first(where: { $0.boundGrid == grid }),
      pageKinds[binding.win] == .editInPlace, previewWebViews[binding.win] != nil
    else { return nil }
    return binding.win
  }

  /// Places the completion popup, `width` by `height`, under the box window `win`'s page last
  /// answered for its cell, by `PagePresentationSeam.menuOrigin` in the web view's frame, or hides
  /// it while no answer for the cell gives a box.
  private func placePagePopup(win: Int64, width: CGFloat, height: CGFloat) {
    guard let web = previewWebViews[win], let cell = cellAnchor.held else {
      completionPopupView.isHidden = true
      return
    }
    let origin = PagePresentationSeam.menuOrigin(cell: cell, viewHeight: Double(web.frame.height))
    // As above the command line, the item text column lands on the cell, not the box border.
    let anchorX = web.frame.minX + CGFloat(origin.x) - completionPopupView.leadingTextInset
    let x = max(0, min(anchorX, max(0, bounds.width - width)))
    completionPopupView.frame = CGRect(
      x: x, y: web.frame.minY + CGFloat(origin.y), width: width, height: height)
  }

  /// The x origin (points) for the completion popup placed above the command line: for a
  /// cmdline-anchored popup (`anchor_grid == -1`) it is the per-pane padding plus the rendered
  /// width of the `firstc` + the cmdline text up to the popup's byte column; otherwise it falls
  /// back to the padding, so a popup anchored to a cell of a plain grid sits above the command
  /// line at the left edge. One anchored to a cell of an edit-in-place page is placed by
  /// `placePagePopup(win:width:height:)` instead.
  ///
  /// The BARE `EditorInset.padding` is correct here and must NOT acquire a
  /// `PaneGeometry.paintOffsetX` term by analogy with `paintStatusbar`: the popup is
  /// positioned in the container view's own `bounds` against the CMDLINE — a
  /// bottom-spanning overlay across the whole view, not inside any pane — so there
  /// is no pane rect, grid rect or centering offset in scope. It already agrees with
  /// `CmdlineView`, which uses the same bare padding; adding an offset would BREAK
  /// that agreement rather than fix one.
  private func pumAnchorX(pum: FfiPum, cmdline: FfiCmdline) -> CGFloat {
    let padding = CGFloat(EditorInset.padding)
    guard pum.anchor_grid() == -1 else { return padding }
    let col = Int(pum.anchor_col())
    let prefix =
      cmdline.firstc().toString()
      + CmdlineSeam.bytePrefix(of: cmdline.text().toString(), byteCount: col)
    let attrs: [NSAttributedString.Key: Any] = [.font: overlayFont(metrics: metrics)]
    return padding + (prefix as NSString).size(withAttributes: attrs).width
  }

  /// Applies the titlebar background to the window when it changed since the
  /// last wake (cached in `lastTitlebarBackground`, so there is no per-wake
  /// AppKit churn). `TitlebarBackground` picks a set `WolfTitlebar` background,
  /// else `Normal`'s, read through `default_bg()` as the grid fill and the statusbar
  /// strips read it, so a live `:colorscheme` or `:set background` reaches the titlebar.
  /// The cursor needs no equivalent here: its themed colors arrive pre-resolved
  /// as `FfiGridCursor`'s `fill` and `glyph`.
  private func applyTitlebarTheme() {
    guard let win = window as? MainWindow else { return }
    let current = TitlebarBackground(
      titlebar: handle.theme_titlebar_bg(),
      normal: handle.default_bg())
    if current == lastTitlebarBackground { return }
    lastTitlebarBackground = current
    win.applyTitlebarBackground(current)
  }

  /// The side Preview or Edit in Another Pane prefers.
  enum OtherSide {
    case left, right
  }

  /// Resolves the OTHER pane for an other-pane bind ("Preview in Another Pane" /
  /// "Edit in Another Pane") through core's pane model: `nil` when the command must no-op
  /// (from the drawer, or with no pane), `0` when core should split, as with a lone pane or
  /// while zoomed, and the target pane's window handle otherwise.
  func otherPaneTarget(prefer: OtherSide) -> Int64? {
    handle.other_pane_window(prefer == .right)
  }

  /// Says why a user action did not happen: logs `message`, and shows it in this tab's message
  /// toast through core's `echo_error` while its Neovim is alive (`RefusalSeam.showsInToast`).
  ///
  /// Every site that refuses or fails a user action reports through here; a programming error or
  /// a developer diagnostic keeps `NSLog` alone. The message goes as a `%@` argument because it
  /// can hold a path, and a `%` in it would be read as a format directive.
  func refuse(_ message: String) {
    NSLog("wolf: %@", message)
    guard RefusalSeam.showsInToast(NvimLiveness(ffi: handle.liveness())) else {
      return
    }
    handle.echo_error(message)
  }

  // MARK: - Helpers

  /// Returns the pane bound to window handle `win`, if any.
  func paneForWin(_ win: Int64) -> PaneId? {
    panes.first(where: { $0.value.win == win })?.key
  }

  /// Click-to-focus: makes pane `id` active at once through core's pane model, which moves
  /// Neovim to its window, so keys typed before Neovim applies the move reach it, a terminal's
  /// session among them. Core holds the pane active against wakes that still read Neovim's
  /// earlier window.
  func focusClickedPane(_ id: PaneId) {
    handle.pane_focus(id)
    applyLayout()
  }
}

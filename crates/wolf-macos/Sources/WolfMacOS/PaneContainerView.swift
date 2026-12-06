// The editor area: one flat `NSView` that paints every split pane itself.

import AppKit
import CoreGraphics
import CoreText
import WebKit
import WolfFFI
import WolfKeyMap

/// One pane's binding: the Neovim window it follows and the grid it paints
/// (`nil` until resolved via `grid_for_win`).
struct PaneBinding {
  let win: Int64
  var boundGrid: UInt64?
}

/// The split-panes editor container: a single painting view.
final class PaneContainerView: NSView {
  /// The id of the first (root) pane: the `PaneTree` is constructed with this as
  /// its root leaf, so the first bound pane reuses it (no `split` needed).
  static let firstPaneId: PaneId = 1
  /// The lowest grid id that is an editor WINDOW grid (grid 1 is the outer/global
  /// grid; window content lives on grids `>= 2`).
  private static let minWindowGrid: UInt64 = 2
  /// The outer/global grid id (cmdline + messages).
  static let cmdlineGridId: UInt64 = 1
  /// `FfiLayoutIntent.kind()` for a window SPLIT (mirrors `wolf-ffi`).
  private static let intentKindSplit: UInt8 = 0
  /// `FfiLayoutIntent.kind()` for a focus-direction move (mirrors `wolf-ffi`).
  private static let intentKindFocusDir: UInt8 = 1
  /// `FfiLayoutIntent.kind()` for a terminal-DRAWER open (mirrors `wolf-ffi`).
  private static let intentKindDrawerOpen: UInt8 = 2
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
  /// The minimum rows a pane may shrink to when dragging a horizontal divider.
  static let minPaneRows = 3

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

  /// The pure pane-layout tree (split/remove/neighbour/divider geometry). A `var`
  /// so `requestLayoutRebuild` can replace it wholesale on launch restore via
  /// `replaceTree(_:)`.
  var tree = PaneTree(root: PaneContainerView.firstPaneId)

  /// The interior divider a `mouseDown` grabbed, held across the drag so
  /// `mouseDragged` reweights the two adjacent panes; cleared on `mouseUp`.
  var activeDivider: PaneTree.Divider?
  /// Whether a `mouseDown` grabbed the drawer's top edge, held across the drag so
  /// `mouseDragged` sets `drawerWeight`; cleared on `mouseUp`.
  var draggingDrawerEdge = false
  /// The drawer's share of the pane area, set by a drag on its top edge. The view holds
  /// it, outside `tree`, for this window's session: closing the drawer and a restart
  /// keep it, a new view starts at `DrawerLayout.defaultWeight`, and a launch restore
  /// sets the tab's saved share. The window state records it through `drawerShare`.
  var drawerWeight: Double = DrawerLayout.defaultWeight
  /// The pane Zoom Pane shows alone over the whole pane area, or `nil`. `PaneZoom` owns
  /// every rule that sets it. Zoom is front-end geometry: it never touches `tree`, its
  /// weights or `drawerWeight`, so an unzoom restores them exactly. It belongs to this
  /// view; the window state records it through `zoomedPaneId`, and a launch restore re-zooms it.
  var zoomedPane: PaneId?

  /// A saved pane-split layout awaiting rebuild once this view's first pane binds
  /// (consumed once in `onRenderWake`): Rust renders and realizes `tab`, and
  /// `saved` is the same tree projected for the Swift `PaneTree`. `focused` and `drawer`
  /// are the restored tab's.
  var pendingLayoutRebuild:
    (
      saved: SavedPaneNode, tab: FfiAppTab, focused: RestoreSeam.SavedPaneRef?,
      drawer: RestoreSeam.SavedDrawer?
    )?

  /// A pane a launch restore zooms or focuses, resolved to its id.
  enum RestoreTarget: Equatable {
    case pane(PaneId)
    case drawer
  }

  /// The zoom and focus a restore applies once its reopened drawer binds, in `applyDrawerOpen`.
  /// They wait because the open's `DrawerOpen` intent unzooms, and because Neovim reports the
  /// drawer current before it emits that intent, so once it is drained `active_win` is the
  /// drawer or the queued focus target, never an earlier pane.
  var pendingDrawerRestore: (zoom: RestoreTarget?, focus: RestoreTarget?)?

  /// The leaf a restore re-zooms once Neovim's current window is on it, in `updateActivePane`.
  var pendingRestoreZoom: PaneId?

  /// The last captured cursor, top line or scroll of each tree leaf (§4 "Cursor and scroll
  /// capture"), which the window state writes. `captureViewports()` and a focus change fill it.
  var paneViews: [PaneId: SavedPaneView] = [:]

  /// Whether this view's restore rebuild failed and it fell back to one pane. Its
  /// live layout is then not the saved one, so the saved tab keeps persisting.
  var restoreFailed = false

  /// The saved scroll fraction of each restored preview window, applied at its first
  /// finished load in `previewDidFinishLoad`. A capture leaves a window here untouched.
  var pendingSavedScrolls: [Int64: Double] = [:]

  /// The terminal restore a crash-restart requested (`requestTerminalRestore`), run once
  /// by `onRenderWake` after the first pane binds and no layout rebuild waits. See
  /// `runPendingTerminalRestore`.
  var pendingTerminalRestore: [LivenessSeam.TerminalRestoreStep]?

  /// Files opened from outside Wolf (`openFile`), and files picked while the drawer is the
  /// active pane (`openPickedFile`), in arrival order, waiting for the view to be ready: a
  /// bound first pane, and no layout rebuild, drawer restore or terminal restore pending, any
  /// of which would replace the pane a file lands in. A restart reset keeps them.
  /// Each keeps the drained item holding its `wolf --wait`, if any, and the cursor to open at.
  var pendingFileOpens: [(path: String, wait: FfiOpenItem?, cursor: (line: UInt64, col: UInt64)?)] =
    []

  /// Invoked whenever the pane layout changes in a way that must be persisted (a
  /// divider drag ends, or a restore rebuild completes). Set by the window
  /// controller to `coordinator.scheduleStateSnapshot()`.
  var onLayoutChanged: (() -> Void)?
  /// The per-pane bindings, keyed by `PaneId`.
  var panes: [PaneId: PaneBinding] = [:]
  /// The next pane id to allocate (starts at `firstPaneId`).
  var nextPaneId: PaneId = PaneContainerView.firstPaneId
  /// The currently active pane (cursor target + the one whose statusbar filename
  /// is bold at full strength), if any.
  var activePane: PaneId?
  /// The pane a click made active before Neovim's current window moved there, which
  /// `updateActivePane` keeps active until Neovim reports a move (`PendingFocus`).
  var pendingFocus = PendingFocus()
  /// The terminal-drawer pane, if open. Held in `panes` (so it paints /
  /// hit-tests / sizes via `paneRects()`) but deliberately NOT in `tree` — it is a
  /// full-width, root-bottom pane rendered OUTSIDE the pure `PaneTree` (preserving
  /// its 1:1 parity with wolf-gnome). Bound on a `DrawerOpen` intent; cleared when
  /// its window closes, on a layout rebuild, and on a restart reset
  /// (`resetAfterRestart()`).
  var drawerPaneId: PaneId?
  /// The most-recently-active EDITOR pane (a live tree leaf, never the drawer).
  /// The `<C-w>k` (drawer -> up) bridge targets this when it is still a leaf; it is
  /// updated only in `setActivePane`.
  var lastEditorPane: PaneId?

  // -- Markdown-preview hosting. Maps are keyed by window handle, which survives grid-id churn.
  // See notes/crates/wolf-macos/Sources/WolfMacOS/PaneContainerView.swift.md#preview-scratch-grid
  /// The hosted `WKWebView`s, one per preview window.
  var previewWebViews: [Int64: WKWebView] = [:]
  /// The `(sourceBufnr, sourceTick)` each preview window's web view was last loaded
  /// at, so a reload (`render_preview` + `loadHTMLString`) fires when the window's
  /// bound source BUFFER changed (a reused preview pane switching sources, even at
  /// an equal tick) OR its tick advanced (or on first bind) — the
  /// live-on-change gate, plus the reused-preview-pane fix.
  var lastPreviewLoads: [Int64: PreviewSeam.PreviewLoad] = [:]
  /// The `WKNavigationDelegate` for each preview web view — retained here because a
  /// web view holds its `navigationDelegate` WEAKLY. Each routes a clicked link
  /// (`.linkActivated`) through `PreviewLinkSeam.classify` back into this container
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
  /// holds it STRONGLY; the proxy holds this container WEAKLY). All three preview
  /// handlers are registered on the SAME content controller under DIFFERENT names,
  /// and every one must be removed in `removePreviewWebView` or the controller leaks
  /// the proxy.
  var previewScrollHandlers: [Int64: PreviewScrollStateHandler] = [:]
  /// The SELECTION script-message handler for each preview web view — retained for
  /// the same reason as `previewScrollHandlers` (the `WKUserContentController` holds
  /// it STRONGLY; the proxy holds this container WEAKLY). It is the THIRD handler on
  /// that one content controller, so its name must differ from the other two and it
  /// must be removed in `removePreviewWebView` or the controller leaks the proxy.
  var previewSelectionHandlers: [Int64: PreviewSelectionHandler] = [:]
  /// The last cursor a `PreviewScrollSeam.followJS` was evaluated for, per preview
  /// window — the `winsNeedingScroll` gate's `applied` side. Deliberately SEPARATE
  /// from `lastPreviewLoads`: a cursor move must arm only the cheap scroll pass,
  /// never the blocking HTML reload.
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
  /// selection change, mouse-up and key-up, and once at document start.
  ///
  /// A cache for the same reason `previewScrollStates` is one: its only reader is the
  /// SYNCHRONOUS menu-validation / Copy path (`activePaneSelection`), and menu
  /// validation cannot await an `evaluateJavaScript` round trip. The text itself
  /// rides in the entry so the enable decision and the copied bytes come from ONE
  /// snapshot; after ⌘A that is the whole document's text, which is bounded and
  /// dropped on document replacement (`reloadDirtyPreviews`) and on pane close
  /// (`removePreviewWebView`).
  var previewSelections: [Int64: PreviewCopySeam.Selection] = [:]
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
  /// How many `loadHTMLString` navigations have been issued for each preview window
  /// and have not yet had a terminal callback (`didFinish` or either `didFail…`).
  ///
  /// A COUNT, never a `Set`, and that is load-bearing. Two navigations can STRADDLE
  /// one page load: the coalescer serializes reloads to one per debounce window but
  /// does NOT wait for `didFinish`, so load N+1 is routinely issued while N is still
  /// navigating. With a set, N's
  /// callback — very often a `didFail`, since WebKit reports a superseded load as a
  /// failure — cleared the flag while N+1 was still outstanding, the next coalescer
  /// tick read rule 2 as all-clear, and the resulting body swap was discarded by
  /// N+1's commit: a visible flicker, the exact symptom the in-place path removes.
  ///
  /// Feeds `PreviewScrollSeam.updateStrategy`'s rule 2 as
  /// `(previewLoadsInFlight[win] ?? 0) > 0`. Incremented at issue time; decremented by
  /// `previewLoadSettled(win:succeeded:)`, which then routes the REMAINING count
  /// through `PreviewScrollSeam.loadCommitOutcome`. Reaching zero drops the entry
  /// entirely, so an absent key and a zero count are the same thing.
  var previewLoadsInFlight: [Int64: Int] = [:]
  /// The loads issued into each preview web view that WebKit has not yet asked about, recorded
  /// by `loadPreviewDocument` and consumed by `admitPreviewNavigation`.
  var previewAppLoads: [Int64: PreviewSeam.AppLoads] = [:]
  /// What the MOST RECENTLY issued `loadHTMLString` for each preview window will
  /// commit. Absent when the HTML could not be split — an unsplittable document must
  /// never become a live one.
  ///
  /// Consumed ONLY by `previewLoadSettled(win:succeeded:)`, and only on the callback
  /// of the LAST outstanding navigation: a superseded load's callback must not take
  /// this descriptor, because it belongs to the load that is still navigating.
  var pendingPreviewDocuments: [Int64: PreviewScrollSeam.LiveDocument] = [:]
  /// What is COMMITTED in each preview web view right now: the sole input to
  /// `PreviewScrollSeam.updateStrategy`'s rules 3, 4 and 6.
  ///
  /// Deliberately distinct from `lastPreviewLoads` (what was last DISPATCHED, keyed
  /// `(sourceBufnr, sourceTick)`): the strategy gate has to know what the page
  /// actually shows, because that is what a body-only swap mutates. Written ONLY by
  /// `previewLoadSettled(win:succeeded:)`'s `.commit` case, and cleared by
  /// `previewInPlaceUpdateFailed` (to force rule 3) and by the capture `.drop` branch
  /// (everything it touches is stale). A FAILED navigation deliberately leaves it
  /// alone — the web view is still displaying the previous document, so the previous
  /// descriptor is still accurate.
  var previewLiveDocuments: [Int64: PreviewScrollSeam.LiveDocument] = [:]
  /// Preview windows whose next coalesced pass must reload even though their
  /// `(sourceBufnr, sourceTick)` is unchanged, unioned into `winsNeedingReload`'s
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
  /// from `FfiPreview.source_path()` in `reloadDirtyPreviews`. Used as the
  /// `loadHTMLString` `baseURL` (so relative links resolve) and as the same-file
  /// comparison basis in `PreviewLinkSeam.classify`.
  var previewSourcePaths: [Int64: String] = [:]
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
  /// per reload would resume painting the scratch grid under an
  /// already-opaque web view on every keystroke — pure paint/unpaint flicker.
  /// It IS cleared in `removePreviewWebView`, which is what makes a closed
  /// preview restore painting immediately.
  var previewLoadedWins: Set<Int64> = []
  /// The source basename of each preview pane, keyed by the pane's bound GRID,
  /// rebuilt every wake by `syncPreviewWebViews`. Consulted by `paintStatusbar`
  /// (to show `Preview: <name>`) and `drawScrollbars` (to suppress the synthetic
  /// scrollbar over a web-view pane).
  var previewNamesByGrid: [UInt64: String] = [:]
  /// The cwd/home-relative source display path of each preview pane, keyed by the
  /// pane's bound GRID, rebuilt every wake by `syncPreviewWebViews` from
  /// `FfiPreview.source_display_path()`. Consulted by `paintStatusbar` to show the
  /// path on the preview pane's secondary statusbar line (mirroring editor panes).
  var previewDisplayPathsByGrid: [UInt64: String] = [:]
  /// The SOURCE buffer's full-width flag of each preview pane, keyed by the pane's
  /// bound GRID, rebuilt every wake by `syncPreviewWebViews` from
  /// `FfiPreview.source_full_width()`. Consulted by `fullWidth(forGrid:)` so the
  /// preview's occlusion test and statusbar span resolve the same capped-vs-full
  /// geometry as its page's root style.
  var previewFullWidthByGrid: [UInt64: Bool] = [:]
  /// The root style each preview window's page carries or has been sent
  /// (`PreviewWidthSeam.rootStyle`), set by `syncPreviewWebViews` when it changes. A full
  /// load writes it into the document's `<html>` tag, and `previewDidFinishLoad` sends it
  /// again, so a change made while that load was in flight still lands.
  var previewRootStyles: [Int64: String] = [:]
  /// Debounces the BLOCKING preview reload (`render_preview` + `loadHTMLString`)
  /// so a fast-typing burst — which fires many render wakes, each advancing the
  /// source `changedtick` — yields ONE trailing main-thread `render_preview`
  /// round-trip per ~30fps window rather than one per wake. The
  /// per-window load gate (`lastPreviewLoads`, keyed by win → last-loaded
  /// `(sourceBufnr, sourceTick)`) stays the redundant-reload guard (same source
  /// buffer AND tick → still no reload); the coalescer bounds the RATE of the
  /// actual RPC + reload.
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
  /// the follow is cheap JS with no RPC, so it must not be serialized behind — nor
  /// able to trigger — the blocking `render_preview` reload.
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
  /// The area that reports pointer motion, for a program tracking the mouse.
  var motionTrackingArea: NSTrackingArea?

  /// The grid a press/drag is targeting, set on `mouseDown` and cleared on
  /// `mouseUp`, so a drag keeps targeting the pane the press started in even when
  /// the pointer leaves that pane's rect.
  var mouseDragGrid: UInt64?

  /// Accumulates fractional scroll deltas into discrete whole-cell line steps.
  var scrollAccumulator = ScrollAccumulator()
  /// The grid the last scroll targeted; a change resets `scrollAccumulator`.
  var lastScrollGrid: UInt64?

  /// The live "Show scroll bars" system setting (`.legacy` = always visible;
  /// `.overlay` = on-scroll then fade). Updated via the system notification.
  var scrollerStyle: NSScroller.Style = NSScroller.preferredScrollerStyle
  /// When the most recent scroll happened, driving the `.overlay` fade.
  var lastScrollTime: Date = .distantPast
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
  /// The completion popup (`ext_popupmenu`), rendered above the command line.
  private let completionPopupView: CompletionPopupView
  /// The message toast (`ext_messages`), pinned bottom-left.
  let toastView: ToastView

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
  /// it (`DrawerLayout.drawerRect`). The drawer pane lives OUTSIDE `tree`, so it is
  /// appended here rather than produced by `tree.paneRects`.
  private func layoutRects() -> [(PaneId, CGRect)] {
    let dl = drawerLayout
    var rects = tree.paneRects(width: Double(bounds.width), height: dl.editorHeight)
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
  /// outside `tree`, so its top edge is not here: `isOnDrawerEdge(_:)` hit-tests it.
  /// None while zoomed, since the dividers are hidden.
  func editorDividers() -> [PaneTree.Divider] {
    guard !PaneZoom.freezesLayout(zoomed: zoomedPane) else { return [] }
    let dl = drawerLayout
    return tree.dividers(width: Double(bounds.width), height: dl.editorHeight)
  }

  /// The per-pane GRID-RECT-inside-PANE-RECT geometry for `rect` (the pure seam
  /// that owns all pixel<->cell mapping). When `fullWidth` is `false` (the ~90-char
  /// default) the grid width is capped at `maxGridCols` and CENTERED when the pane is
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

  /// Whether the pane bound to `grid` is in FULL-WIDTH mode. A PREVIEW pane follows
  /// its SOURCE buffer's flag (cached per wake in `previewFullWidthByGrid` from
  /// `FfiPreview.source_full_width()`), so its page's root style, occlusion test, and
  /// statusbar span all agree; an EDITOR pane follows the per-window `full_width` map
  /// via its bound window handle. `false` when the grid has no bound pane.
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

  /// The number of live panes (`PaneTree` leaf count); 1 for a single unsplit
  /// window. The drawer is outside `tree` and never counted.
  var paneCount: Int { tree.leaves().count }

  /// The active pane's id, the drawer's included, or `nil` before the first pane binds.
  var activePaneId: PaneId? { activePane }

  /// Close Pane: closes the active pane through `close_pane`. On the tree's last leaf, even
  /// beside the drawer, core closes the tab as `:q` does there or refuses unsaved changes, so
  /// the view drops no close itself. It focuses the active pane's window first, on core's
  /// ordered input channel, so the close acts on the pane the view shows active even while a
  /// focus move is still in flight.
  func closeActivePane() {
    let win = activeWin
    if win != 0 {
      handle.focus_win(win)
    }
    handle.close_pane()
  }

  /// Split Horizontal or Split Vertical: splits the active pane. It focuses the active pane's
  /// window first, as `closeActivePane()` does, so the split acts on this view's active pane
  /// even while a focus move is still in flight. Core decides the new pane's kind from
  /// Neovim's current window, and refuses the drawer.
  func splitActivePane(_ orientation: Orientation) {
    let win = activeWin
    if win != 0 {
      handle.focus_win(win)
    }
    switch orientation {
    case .horizontal: handle.split_horizontal()
    case .vertical: handle.split_vertical()
    }
  }

  /// The nvim WINDOW handle of the ACTIVE pane, or `0` when there is none (or it
  /// is not bound yet).
  ///
  /// The window controller reads this accessor to address the per-pane navigation
  /// history. Preferred over `WolfCoreHandle.active_win()` because `activePane` is the
  /// pane this view shows as active, which the container reconciles on each wake.
  var activeWin: Int64 { activePane.flatMap { panes[$0]?.win } ?? 0 }

  /// Re-measures against `newMetrics` (a per-window font-size change): swaps the
  /// cell geometry, re-syncs every grid's cell size to the new metrics, and
  /// repaints. The OS window frame is deliberately UNCHANGED — the grid reflows
  /// its cols/rows to fit.
  func applyMetrics(_ newMetrics: CellMetrics) {
    metrics = newMetrics
    cmdlineView.applyMetrics(newMetrics)
    completionPopupView.applyMetrics(newMetrics)
    toastView.applyMetrics(newMetrics)
    for view in terminalViews.values {
      view.applyMetrics(newMetrics)
    }
    syncGridSizes()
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
  /// authoritative sizes still come back via core's `grid_resize`.
  ///
  /// A pane hidden by zoom is not in `paneRects()` and keeps its last size: Neovim
  /// re-divides only the grids the front-end has not sized, so the grid holds with no
  /// request, and an unzoom needs no reflow.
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

    for (id, rect) in paneRects() {
      guard let grid = panes[id]?.boundGrid else { continue }
      // Size from the grid rect, the pane minus its statusbar, so nvim sees the rows actually
      // painted. Full-width panes lift the 90-column cap.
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

  /// Orchestrates a render wake (port of `PaneInner::on_render_wake`): ensure a
  /// first pane exists, apply layout intents, collapse closed panes, resolve
  /// pending grids, refresh the active pane, sync grid sizes, then invalidate what changed
  /// (`invalidateDamage()`).
  func onRenderWake() {
    let frameStart = FrameMetrics.begin()
    defer { FrameMetrics.end(.containerWake, frameStart) }
    // Every path below ends here, the early returns included, so terminal views follow the wake
    // and the damage is sampled after them.
    defer {
      syncTerminalViews()
      invalidateDamage()
    }

    // One-shot launch restore: once the first pane is bound, realize the saved split tree in nvim
    // and rebind the panes.
    if let (saved, tab, focused, drawer) = pendingLayoutRebuild {
      ensureInitialPane()
      if panes.isEmpty { return }  // no window grid yet; retry on the next wake.
      pendingLayoutRebuild = nil
      rebuildLayout(from: saved, tab: tab, focused: focused, drawer: drawer)
      applyTitlebarTheme()
      syncPreviewWebViews()
      refreshOverlays()
      return
    }

    ensureInitialPane()
    runPendingTerminalRestore()
    runPendingFileOpens()
    applyIntents()
    detectCloses()
    zoomedPane = PaneZoom.zoomed(
      after: .panesChanged, zoomed: zoomedPane, active: activePane, panes: viewPanes)
    resolvePendingGrids()
    updateActivePane()
    syncGridSizes()
    applyTitlebarTheme()
    syncPreviewWebViews()
    refreshOverlays()
  }

  /// Refreshes the three bottom overlays from the live snapshot and lays them
  /// out (overlay when active). Reads `handle.cmdline()` / `handle.pum()` /
  /// `handle.toast()` (the toast's chunk colors are already resolved in Rust),
  /// updates each subview, then positions the visible ones along the bottom of
  /// the editor area: the command line spans the bottom row, the completion popup
  /// sits directly above it anchored at the cmdline byte column, and the toast is
  /// pinned bottom-left (above the command line when it is active).
  private func refreshOverlays() {
    let defaultFg = WolfColor.cgColor(handle.default_fg(), fallback: WolfColor.fallbackFg)
    let defaultBg = WolfColor.cgColor(handle.default_bg(), fallback: WolfColor.fallbackBg)

    let cmdline = handle.cmdline()
    let pum = handle.pum()
    let cmdlineActive = cmdlineView.update(cmdline, defaultFg: defaultFg, defaultBg: defaultBg)
    let pumVisible = completionPopupView.update(pum)
    let toastVisible = toastView.update(handle.toast(), defaultBg: defaultBg)

    guard bounds.width > 0, bounds.height > 0 else { return }

    // Command line: the bottom row, full width.
    let cmdlineHeight = cmdlineView.preferredHeight
    if cmdlineActive {
      cmdlineView.frame = CGRect(
        x: 0, y: bounds.height - cmdlineHeight, width: bounds.width, height: cmdlineHeight)
    }
    let cmdlineTop = cmdlineActive ? bounds.height - cmdlineHeight : bounds.height

    // Completion popup: directly ABOVE the command line, anchored at the byte
    // column when it is cmdline-anchored (`anchor_grid == -1`).
    if pumVisible {
      let popupHeight = completionPopupView.preferredHeight
      let popupWidth = min(completionPopupView.preferredWidth, bounds.width)
      // Shift the box left by its own text inset so the item text column lands
      // on the completed word's glyph in the command line, not the box border.
      let anchorX = pumAnchorX(pum: pum, cmdline: cmdline) - completionPopupView.leadingTextInset
      let x = max(0, min(anchorX, max(0, bounds.width - popupWidth)))
      completionPopupView.frame = CGRect(
        x: x, y: max(0, cmdlineTop - popupHeight), width: popupWidth, height: popupHeight)
    }

    // Toast: bottom-left, above the command line when it is active.
    if toastVisible {
      let toastHeight = toastView.preferredHeight
      let toastWidth = min(toastView.preferredWidth, bounds.width)
      toastView.frame = CGRect(
        x: 0, y: max(0, cmdlineTop - toastHeight), width: toastWidth, height: toastHeight)
    }
  }

  /// The x origin (points) for the completion popup: for a cmdline-anchored popup
  /// (`anchor_grid == -1`) it is the per-pane padding plus the rendered width of
  /// the `firstc` + the cmdline text up to the popup's byte column; otherwise it
  /// falls back to the padding (a window-grid-anchored popup is placed above the
  /// command line at the left edge in v1).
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

  /// Creates the first pane (reusing `firstPaneId`, the tree root) once a window
  /// grid (`>= 2`) appears. No-op once any pane exists.
  private func ensureInitialPane() {
    guard panes.isEmpty else { return }
    guard let (win, grid) = pickInitialWindow() else { return }
    let id = allocPaneId()
    panes[id] = PaneBinding(win: win, boundGrid: grid)
    setActivePane(id)
  }

  /// Drains and applies all pending layout intents (splits + focus moves).
  private func applyIntents() {
    for intent in handle.drain_intents() {
      switch intent.kind() {
      case Self.intentKindSplit:
        guard let orientation = Orientation(ffi: intent.orientation()) else { continue }
        applySplit(orientation: orientation, from: intent.from(), win: intent.win())
      case Self.intentKindFocusDir:
        guard let dir = FocusDir(ffi: intent.dir()) else { continue }
        applyFocus(dir: dir, from: intent.from())
      case Self.intentKindDrawerOpen:
        applyDrawerOpen(win: intent.win())
      default:
        continue
      }
    }
  }

  /// Applies a split intent: split the `from` pane (fallback: active pane), then
  /// bind a new pane to `win` (grid resolved now or pending). Idempotent if a pane
  /// already exists for `win`. A split this applies unzooms first, whatever made it, so
  /// the new pane shows.
  private func applySplit(orientation: Orientation, from: Int64, win: Int64) {
    if paneForWin(win) != nil { return }
    guard let target = paneForWin(from) ?? activePane else { return }
    // A split fired from within the drawer is dropped front-end-side: the
    // drawer is not a tree leaf, so it cannot host an editor split.
    guard target != drawerPaneId else { return }
    zoomedPane = PaneZoom.zoomed(
      after: .split, zoomed: zoomedPane, active: activePane, panes: viewPanes)
    let newId = allocPaneId()
    tree.split(target, newId, orientation)
    let grid = handle.grid_for_win(win)
    panes[newId] = PaneBinding(win: win, boundGrid: grid == 0 ? nil : grid)
    setActivePane(newId)
  }

  /// Applies a focus-direction intent, bridging editor <-> drawer since the drawer
  /// lives outside `tree`.
  ///
  /// - From the DRAWER: `.up` bridges to an editor pane via
  ///   `DrawerFocusSeam.drawerUpTarget` (the MRU editor leaf, else the bottom-most
  ///   leaf); the other directions are no-ops (the drawer is full-width).
  /// - From an EDITOR pane: resolve the `tree.neighbor`; on a nil neighbour going
  ///   `.down` into an open drawer, focus the drawer (bottom-edge bridge).
  ///
  /// Only `focus_win` is called — `updateActivePane` reconciles `activePane` on the
  /// next wake. The neighbour geometry MUST match `layoutRects()`, i.e. it resolves
  /// over `DrawerLayout.editorHeight`, not the raw pane-area height.
  ///
  /// While zoomed the move starts from the zoomed pane and resolves in the unzoomed
  /// layout (`PaneZoom.focusOrigin`): a target unzooms, and no target keeps the zoom.
  private func applyFocus(dir: FocusDir, from: Int64) {
    guard
      let origin = PaneZoom.focusOrigin(zoomed: zoomedPane, from: paneForWin(from) ?? activePane)
    else { return }
    let target = DrawerFocusSeam.focusTarget(
      from: origin, dir: dir, tree: tree, drawer: drawerPaneId, lastEditorPane: lastEditorPane,
      width: Double(bounds.width), editorHeight: drawerLayout.editorHeight)
    applyZoom(.focusMove(target: target))
    if let target, let win = panes[target]?.win {
      handle.focus_win(win)
    }
  }

  /// Resolves the OTHER pane for an other-pane bind ("Preview in Another Pane" /
  /// "Edit in Another Pane"): the pure `OtherPaneSeam.target` over the live
  /// tree, resolved with the SAME width/height pair `applyFocus` uses (the
  /// drawer-reduced `DrawerLayout.editorHeight`, so the geometry matches what
  /// the user sees), then mapped to the target pane's nvim window handle.
  ///
  /// Returns `nil` when the command must no-op (no active pane, the active pane
  /// is not a tree leaf — the drawer — or the resolved pane has no bound window
  /// yet); `0` when core should split; the target pane's window handle
  /// otherwise. While zoomed the zoomed pane is the only pane, so a tree pane gets
  /// `0`, whose split unzooms, and the drawer `nil` (`PaneZoom.otherPaneTarget`).
  func otherPaneTarget(prefer: OtherPaneSeam.Side) -> Int64? {
    guard let active = activePane else { return nil }
    let dl = drawerLayout
    let resolved: OtherPaneSeam.Target?
    if let zoomed = zoomedPane {
      resolved = PaneZoom.otherPaneTarget(zoomed: zoomed, drawer: drawerPaneId)
    } else {
      resolved = OtherPaneSeam.target(
        active: active, prefer: prefer, tree: tree,
        width: Double(bounds.width), height: dl.editorHeight)
    }
    guard let target = resolved else { return nil }
    switch target {
    case .split:
      return 0
    case .existing(let pane):
      guard let win = panes[pane]?.win, win != 0 else { return nil }
      return win
    }
  }

  /// Says why a user action did not happen: logs `message`, and shows it in this tab's message
  /// toast through core's `echo_error` while its Neovim is alive (`RefusalSeam.showsInToast`).
  ///
  /// Every site that refuses or fails a user action reports through here; a programming error or
  /// a developer diagnostic keeps `NSLog` alone. The message goes as a `%@` argument because it
  /// can hold a path, and a `%` in it would be read as a format directive.
  func refuse(_ message: String) {
    NSLog("wolf: %@", message)
    guard RefusalSeam.showsInToast(NvimLiveness(rawValue: handle.liveness()) ?? .alive) else {
      return
    }
    handle.echo_error(message)
  }

  /// Detects panes whose bound grid has vanished (a window close) and collapses
  /// them from the tree, never emptying the tree.
  private func detectCloses() {
    let liveGrids = Set(handle.windows().map { $0.grid() })
    let closed = panes.compactMap { id, binding -> PaneId? in
      if let grid = binding.boundGrid, !liveGrids.contains(grid) { return id }
      return nil
    }
    if closed.isEmpty { return }

    // The drawer is not a tree leaf: when its grid dies, drop it from `panes` and clear
    // `drawerPaneId` without the last-leaf guard or `tree.remove`.
    var closedDrawer: PaneId?
    if let drawer = drawerPaneId, closed.contains(drawer) {
      closedDrawer = drawer
      panes.removeValue(forKey: drawer)
      drawerPaneId = nil
    }

    for id in closed where id != closedDrawer {
      // Never empty the tree (nvim guards last-window close, but be safe).
      if tree.leaves().count <= 1 { break }
      tree.remove(id)
      panes.removeValue(forKey: id)
      paneViews.removeValue(forKey: id)
    }
    if let active = activePane, panes[active] == nil {
      setActivePane(tree.leaves().first)
    }
  }

  /// Resolves any pane whose grid is still pending via `grid_for_win`.
  func resolvePendingGrids() {
    for (id, binding) in panes where binding.boundGrid == nil {
      let grid = handle.grid_for_win(binding.win)
      if grid != 0 {
        panes[id]?.boundGrid = grid
      }
    }
  }

  /// Refreshes the active pane from `active_win` (fallback: the pane owning the
  /// cursor's grid).
  ///
  /// Neovim's current window is trusted: on another pane than the zoomed one, left by a
  /// path the view does not intercept (`<C-w>w`, `:wincmd`), it is a focus move, which
  /// unzooms (`PaneZoom.Event.focusMove`), and the view follows it. Nothing changes while
  /// `pendingFocus` holds a click's pane, before Neovim reports a move from the window it was on.
  private func updateActivePane() {
    var target: PaneId?
    let active = handle.active_win()
    if pendingFocus.holds(activeWin: active, isBound: { panes[$0] != nil }) { return }
    if active != 0 {
      target = paneForWin(active)
    }
    if target == nil {
      let cursorGrid = handle.cursor_grid()
      target = panes.first(where: { $0.value.boundGrid == cursorGrid })?.key
    }
    if let leaf = pendingRestoreZoom, target == leaf {
      pendingRestoreZoom = nil
      zoomedPane = PaneZoom.zoomed(
        after: .restore(leaf), zoomed: nil, active: nil, panes: viewPanes)
    }
    applyZoom(.focusMove(target: target))
    if let id = target, activePane != id {
      setActivePane(id)
    }
  }

  // MARK: - Helpers

  /// Allocates the next pane id.
  func allocPaneId() -> PaneId {
    let id = nextPaneId
    nextPaneId += 1
    return id
  }

  /// Returns the pane bound to window handle `win`, if any.
  func paneForWin(_ win: Int64) -> PaneId? {
    panes.first(where: { $0.value.win == win })?.key
  }

  /// Sets the active pane (the one with the bold statusbar filename) and requests a
  /// redraw.
  ///
  /// Also records the most-recently-active EDITOR pane (a live tree leaf, never the
  /// drawer) into `lastEditorPane`, which the `<C-w>k` drawer -> up bridge targets.
  /// All focus changes funnel through here, so this one update covers them, and so does
  /// the capture of the pane focus leaves (§4), when that pane is still bound.
  func setActivePane(_ pane: PaneId?) {
    if let previous = activePane, previous != pane, panes[previous] != nil {
      captureViewport(previous)
    }
    if let pane, pane != drawerPaneId, tree.leaves().contains(pane) {
      lastEditorPane = pane
    }
    if activePane != pane {
      activePane = pane
      needsDisplay = true
    }
    syncTerminalFocus()
  }

  /// Click-to-focus: queues `focus_win` for pane `id`'s window `win` and makes the pane active at
  /// once, so keys typed before Neovim applies the move reach it, a terminal's session among them.
  /// `pendingFocus` keeps `updateActivePane` from reading Neovim's earlier window back meanwhile.
  func focusClickedPane(_ id: PaneId, win: Int64) {
    pendingFocus.request(pane: id, win: win, current: handle.active_win())
    handle.focus_win(win)
    setActivePane(id)
  }

  /// Picks the window to bind the first pane to: the active window if it is a
  /// real, visible window grid (`>= 2`), else the lowest visible window grid.
  private func pickInitialWindow() -> (win: Int64, grid: UInt64)? {
    let windows = handle.windows()
    let active = handle.active_win()
    if active != 0 {
      for w in windows
      where w.win() == active && w.grid() >= Self.minWindowGrid && !w.hidden() {
        return (active, w.grid())
      }
    }
    var best: (win: Int64, grid: UInt64)?
    for w in windows where w.grid() >= Self.minWindowGrid && !w.hidden() {
      if best == nil || w.grid() < best!.grid {
        best = (w.win(), w.grid())
      }
    }
    return best
  }
}

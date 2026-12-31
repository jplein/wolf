# wolf-macos/Sources/WolfMacOS decisions

Last verified at commit `804ada5fe0004cde5f56e68a35687d0eec563cfc`.

The rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md).

Parts hold sections of their own: [the coordinator's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md), on closing a tab, a window and the app, the window state and the per-tab extras, Open Folder, files from outside Wolf and new windows; [the sessions' decisions](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md), on tabs attached to session servers; and [the scrollbar's](crates-wolf-macos-Sources-WolfMacOS-decisions-scrollbar.md), on a pane's scrollbar as a control.

[The edit-in-place page's part](crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md) holds the sections on an edit-in-place pane's page. The pickers' are [their own](crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md).

[The page cells' part](crates-wolf-macos-Sources-WolfMacOS-decisions-page-cells.md) holds the section on a page following the editor's cells, [the terminal panes' part](crates-wolf-macos-Sources-WolfMacOS-decisions-terminal-panes.md) the macOS choices behind terminal panes and the drawer, and [the limitations' part](crates-wolf-macos-Sources-WolfMacOS-decisions-present-limitations.md) the module's present limitations.

## Text input

An editor pane's keys go to Neovim through `KeyComposer` or `WolfKeyMap.translate`, never through the input context. Only a terminal pane's keys go through `interpretKeyEvents`, by [`TerminalInputSeam`](../crates/wolf-macos/Sources/WolfKeyMap/Terminal/TerminalInputSeam.swift)'s rules. Neovim's normal-mode keys are commands, so an input method in front of every key would compose them. Routing insert-mode keys alone through it would also need marked text drawn over a Neovim pane, which only a terminal pane's view draws.

Text inserted with no keystroke, from the emoji picker (the Character Viewer) or dictation, reaches `insertText` in either pane. With no terminal active it is typed into Neovim as one modifier-free `Char` per scalar, control scalars dropped (`KeyComposition.charEvents`), as GNOME types its input method's commit.

It is typed, not pasted. On the pinned Neovim, `nvim_paste` in insert mode skips abbreviations and `textwidth` wrapping, and in Replace mode it replaces the rest of the line, where typed keys act as typing does. Undo and `.` measured the same either way. In normal mode the text runs as the commands typing it would.

## Threading

`wolf-core` runs tokio on its own threads and fires a wake on `flush` and on each terminal session's frame publish. The wake is the registered `extern "C"` callback (see [`wolf-ffi`](../crates/wolf-ffi/README.md)). `WakeBridge` hands it, on the AppKit main thread, to the token's `TabCore`, whose view runs the pass `WakePass` picks and invalidates what changed.

Wakes coalesce per core: `WakeBridge` hands each to a [`WakeCoalescer`](../crates/wolf-macos/Sources/WolfKeyMap/Render/WakeCoalescer.swift), which keeps a pending bit per core. A burst before the main thread runs the core's pass runs it once, and a wake after the pass started schedules another, since the pass may have read the snapshot before that wake's change. No time passes before a pass, because this wake is the frame.

`WolfCoreHandle` is not `Send` and is used only on the main thread, while the `FfiSessionEnder` it hands out may be used on any.

A call that can wait past a frame on `ssh` or on a wedged server, the [session picker's listing](crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#the-session-picker), End Session's end through the tab's `FfiSessionEnder`, which waits up to the client's request timeout, and a broker call of a tab of another machine, runs on a global queue and hands its answer to the main thread. Launch makes its broker calls on the main thread, before any window shows ([why](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#tabs-of-another-machine)).

## One Neovim per tab

[The model and its cost](../specs/application-state.md#8-one-neovim-per-tab) are the spec's, and so is why tabs on one directory never share a Neovim. On macOS every tab owns a `TabCore`: one captive Neovim, its wake token and its crash restart, serving that tab's view alone. When tabs attach to sessions, a folder tab's Neovim is its session's: it runs in a session server and outlives the tab, which detaches from it at teardown. Any other tab's core is shut down there ([Modes](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#modes)).

Wakes route through the core's `wakeToken`, looked up in `WindowRegistry`, because one process-global callback per channel serves every core. That indirection is why two tabs never clobber each other's redraws. `TabCore` reaches its tab through the `TabCoreView` protocol, so a live test can stand a recording view in for `WolfWindowController`, which cannot be built offscreen.

## One flat pane view, not nested split views

`PaneContainerView` paints every pane itself, computing each pane's rectangle from the tree core publishes, through `PaneLayout`'s geometry. It is deliberately not a tree of nested `NSSplitView`s. Divider drag is done by hit-testing the pure `dividers()` list inside the flat view, and the terminal drawer's top edge beside it.

The weights are core's, by [Sizes](../specs/pane-model.md#sizes), so the view keeps no weight policy of its own.

Every pane's body paints identically whether active or inactive. The only active/inactive treatment is statusbar text weight and dimming, because that distinction is awkward to express inside Neovim itself.

The statusbar strip takes the editor's default colours, `Normal`, as wolf-gnome's does, and never the titlebar colour. A colorscheme's `WolfTitlebar` colours the titlebar and never the grid, and the strip must match the grid it sits on. `PaneContainerView.draw` reads them through the handle's `default_fg()` and `default_bg()` once per draw, not from each pane's frame, because a pane whose page occludes its grid and a terminal pane never read their own.

## The view renders core's layout

`PaneContainerView` keeps no pane model: it paints the layout [core's pane model](../specs/pane-model.md) publishes and sends core every operation. Binding a tree to Neovim is glue that a view class gives no headless test ([A5](recommendations-2026-11-27/structure.md#a5-the-pane-model-is-written-on-both-platforms-and-tested-in-none-of-its-glue)), where core's model is tested against a real Neovim. Core also holds the layout beside Neovim, where [the session plan](session-implementation-plan.md#why-the-editor-goes-through-the-server) needs it.

An operation the view sends outside a render wake, such as a click's focus, a drag, a zoom or the drawer's toggle, is read back at once through `applyLayout()`, since every operation but a split or a close is in the published layout when it returns. Read only on a render wake, a clicked pane would not show active, nor a dragged divider move, until a wake came.

`WolfWindowController.onRenderWake()` passes `sync_panes()`'s answer to `WakePass.decide` as `layoutChanged`, never `has_pending_intents()`. The model drains the intents, so that would read empty, and a refused focus wakes with no `generation` move, so only the sync's answer sees the active pane given back.

A drag's floor is the view's, in points: `MIN_PANE_COLS` columns or `MIN_PANE_ROWS` rows plus the pane's paddings, and for rows its statusbar. Core floors a resize in cells of the pane area alone, so the view's floor is the stricter, and core's never moves a drag the view clamped.

## What a render wake repaints

A render wake invalidates only what changed since the previous wake's sample, as [WolfKeyMap's](../crates/wolf-macos/Sources/WolfKeyMap/README.md) [`GridDamage`](../crates/wolf-macos/Sources/WolfKeyMap/Render/GridDamage.swift) decides. New default colours, cell geometry, view size or set of shown panes repaint the whole view. A change to what a pane's paint reads besides its cells, such as its rectangle, statusbar text or scrollbar's rows, repaints that pane.

Otherwise a pane repaints the rows whose version changed, compared by inequality ([why](../crates/wolf-macos/Sources/WolfKeyMap/Render/GridDamage.swift)), and none when its stamp did not move. The cursor's old and new cells repaint on their own, because a cursor move stamps no grid.

AppKit unions a layer-backed view's invalidations into one rect per display, so a cursor jump repaints the rows between too. `draw` tests each pane, statusbar strip and row with `needsToDraw(_:)`, and paints over its bounds fill, which is every grid's background. Which rects a wake repaints is [a person's check](../crates/wolf-macos/Tests/README.md#unproven-on-screen).

## The titlebar

The window's `backgroundColor` shows through its transparent titlebar, by the rule of [`TitlebarBackground`](../crates/wolf-macos/Sources/WolfKeyMap/TitlebarBackground.swift). Its colour is read through `default_bg()` once per full pass, as the statusbar strip reads it, and built in sRGB as the grid is, so the titlebar matches the grid below it.

The title text is AppKit's, drawn in the title colours of the window's effective appearance, active or inactive. It follows Wolf's resolved appearance and not the OS's, because an OS in light mode under `appearance: dark` would otherwise draw the light-mode title, nearly invisible on the dark titlebar. It takes no colour from the colorscheme, by the user's decision.

So no window or view sets its own `appearance`: every window inherits the `NSApp.appearance` that `AppDelegate` forces from Wolf's resolved appearance, which in `auto` is the OS's. Setting one per window, whether from `Normal`'s luminance as Ghostty does or by pinning Aqua as the tests' `OffscreenRenderer` does, would let the title and Neovim's `background` disagree.

## The toolbar

The toolbar's order is [`HistorySeam.itemIdentifiers`](../crates/wolf-macos/Sources/WolfKeyMap/HistorySeam.swift), with the window title after its items, then a flexible space, the preview theme control and the pane mode control, which `MainWindow` appends so that the pane mode control stands at the trailing edge and the theme's control left of it.

Each control's selection is derived in one place from the state it shows: the sidebar control's in [`SidebarToolbarSeam`](../crates/wolf-macos/Sources/WolfKeyMap/Sidebar/SidebarToolbarSeam.swift) from the sidebar's visibility and mode, and the pane mode control's in [`PaneModeToolbarSeam`](../crates/wolf-macos/Sources/WolfKeyMap/PaneModeToolbarSeam.swift) from the active pane. No path that changes what a control shows sets it: set from each path, the control goes stale after any path that forgets, a later one included, while reading the state misses none.

`MainWindow` applies the sidebar control's selection whenever the split item's `isCollapsed` changes and at the end of `showSidebar(panel:)` and `restoreSidebar(_:)`, and the pane mode and preview theme controls' after every full render wake and every click or choice on them.

A click on the pane mode control puts it back on the pane's kind before it switches the pane, since a `.selectOne` click has already selected the clicked segment, and then shows what the switch reads back. So a refused command, or a pane that changed under the click, leaves the pane's kind selected at once, and a change on its way shows the kind before it until the wake that brings it. Nothing waits on a timer: a click that changes nothing brings no wake, and a timed refresh would show the clicked kind, one the pane is not in, until it fired.

The pane mode control's reading holds the control while its reads describe no one moment of the pane. A snapshot that moved after the sync the layout came from can hold a window report the layout has not taken, as of a preview's window that now shows its source on its way to edit in place.

Neovim's current-file report, which tells whether the buffer is Markdown, describes another buffer than the active pane's while a focus request is in flight, and after `nvim_buf_set_name` renames a buffer that is not current, as a preview's new scratch buffer is named, since Neovim runs the rename's `BufFilePost` with that buffer current. Each hold ends at a wake, since every change of the snapshot fires one and its full pass reads the pane again.

A click reaches the pane container `MainWindow` is built around, not the window controller: the View menu's Edit, Edit in Place and Preview end in the same container methods, through `CommandDispatcher` and the controller's forwarders, and a test can build the container and the window offscreen, where it cannot build the controller.

The preview theme control's selection is derived in [`PreviewThemeToolbarSeam`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewThemeToolbarSeam.swift) from the active pane's theme and the layout's default, and whether it is enabled from `pageKinds`, the windows the last wake hosted a page in. Those follow core's preview and in-place rows, the windows Set Theme acts on, where the pane mode control's reading would count an Edit in place pane whose page has not come yet, and holds over a focus in flight.

A choice on it reaches the pane container, as a click on the pane mode control does, and the control is then set from the pane again rather than left on the item chosen: core's Set Theme does nothing for a pane that shows no page by its own reports, so that item can name a theme the pane is not in. Through a session server the layout with the new theme comes a state later, so until that wake the control shows the old one.

Each tab is its own `MainWindow`, with its own toolbar and observer, so a tab switch needs no refresh of its own.

## How a preview reaches its web view

These files jointly honor one model, so do not change any of them without reading this section: `WolfKeyMap/PageHostSeam` decides which windows host a page, `WolfKeyMap/PreviewScrollSeam` owns the rules, `PaneContainerView+Preview.swift` the bookkeeping, `PreviewScrollStateHandler` the state channel, `PreviewNavigationDelegate` the navigation callbacks, and `WolfKeyMap/PreviewCopySeam` the selection push the patch makes.

The page of an edit pane that edits in place reaches its web view by the same path ([why](crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#one-hosting-for-both-kinds-of-page)).

A body core pushes reaches a preview's page by an in-place patch or a full load, chosen per window by `PreviewScrollSeam.updateStrategy`. The typing path patches the body in place, so a keystroke never re-ships the head's inlined base64 fonts across the WebKit boundary, and it replaces only the top-level nodes that differ from core's, so an unchanged block keeps its node, images and selection ([why](preview-typing-path.md)).

An edit-in-place page's script hands `__wolfUpdate` a version, a number or `null`, and the update then swaps the body in through the page logic's `swap()` ([Presenting frames](../specs/edit-in-place.md#presenting-frames)).

Every other case navigates with `loadHTMLString` of core's page around the pushed body, `FfiPushedBody.page`, in the pane's theme. An in-place update compares no heads: a theme's pages share its head, and a theme change takes the full load.

The in-place body travels as a real `callAsyncJavaScript` argument, never interpolated into JavaScript source, and it must run in `PaneContainerView.previewWorld`, the private world every user script and handler of a preview lives in. A wrong world returns the falsy sentinel on every call, pinning every window on the full-load path silently. `PreviewTrustTests` checks the user scripts' world, and `PreviewPatchTests` take the typing path through this call, so a wrong world fails them.

Scroll state is pushed out of the page, never pulled. A full load destroys `window`, so nothing can be stashed in the page across a reload, and `evaluateJavaScript` is asynchronous, so state cannot be read in the instant before one. A continuously refreshed Swift-side cache makes the pre-reload capture a plain dictionary read with no race.

The script-message handlers of click-to-focus, scroll state, selection, the page's scroll and its presses ride on one page web view's content controller, under names that must differ, as `PreviewCopySeam.selectionHandlerName`'s doc comment says. Every one of them must be removed at teardown, or the controller keeps the container alive. They live in the preview world, and `removeScriptMessageHandler(forName:)` clears only the page world, so teardown calls `removeAllScriptMessageHandlers()`.

Edit > Copy reads the pushed selection cache for the same reason the pre-reload capture reads the scroll cache ([why synchronous](crates/wolf-macos/Sources/WolfKeyMap/PreviewCopySeam.swift.md#synchronous-copy)). That cache is cleared synchronously before every update, wherever a page's document or body is replaced, rather than trusting the page to report the collapse, and the update then posts the selection its patch or swap leaves. A push landing before WebKit commits a full load can still re-populate it, which is benign because such a push reads the live selection.

The rules behind the channel and the copy-source decision are [`PreviewCopySeam`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewCopySeam.swift)'s.

Only a window's latest navigation is waited for, by identity. Two can straddle one page load, because the reload coalescer does not wait for `didFinish`, and WebKit can send the superseded one no callback at all. A count of the issued navigations would then never return to zero and would pin the window on full loads, reloading the page on every keystroke ([measured](preview-typing-path.md#a-superseded-navigation-gets-no-callback)). A per-load flag would let a superseded callback that does arrive clear the gate under the latest navigation.

Recovery is one step and self-limiting. A failed in-place update clears that window's live-document descriptor and re-arms the reload gate, so the next pass takes the full path: at most one extra load, no loop, and normal service resumes as soon as one commits.

A page's web view keeps its website data in memory, on a store of its own ([why](crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift.md#a-pages-data-store)). `PreviewSeam.LoadJournal` records each window's web view's making, its loads, the decision on each navigation that is not a link and the delegate's callbacks. A test prints it when a page does not finish loading, and nothing in the app reads it.

## A preview's content width

A preview's `WKWebView` spans its pane below the statusbar strip, and the page caps its own content. A view framed to the capped grid rect puts the page's scrollbar beside the content and leaves the margins and padding gutters to the container, dead to the wheel. The page instead carries an inline style on its root element, [`PreviewWidthSeam`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewWidthSeam.swift)'s: the pane padding, plus a `max-width` of the column cap centred by auto side margins unless the source is full width, so the content lands where an editor's capped grid paints.

The style goes on `<html>`, never `<body>`, because `base.css` owns the body's box: its zero padding is what the first-block margin rules and the baseline grid rest on. Every full load carries it in the `<html>` tag of the page core composes around the body, so a load never paints uncapped, and a script sets it on each change and after each finished load. It stays out of a theme's head, so the in-place swap above stays sound.

The statusbar strip stays chrome rather than a margin: the view starts below it, so a wheel or press there never reaches the page. Two consequences are accepted. Content wider than the cap, such as a wide table, spills into the right margin instead of scrolling inside the cap, and scrolled content passes under the top padding gutter up to the strip.

## Keys over a preview

A preview's `WKWebView` never takes the keys: `PreviewWebView.acceptsFirstResponder` is `false`, so no click makes it first responder, and `PreviewWebView.mouseDown(with:)` makes `PaneContainerView` first responder at the press, as AppKit does for a press in an editor pane. Every key typed in a preview pane then reaches `PaneContainerView.keyDown` and Neovim as an editor pane's does, after the menu has seen the chords it binds, and keys follow the active pane wherever a chord, a click or a placed file moves it.

The press takes the keys from any view that holds them, such as the sidebar's search field or file tree: measured offscreen, a click in a refusing web view alone left them with a text field. It takes them before WebKit's own `mouseDown(with:)` sees the press, and not on the page's click-focus message, which comes back from the page's process after it. The refusal keeps the press from moving first responder at all while the container holds it, since the container's resign resets its dead-key composer.

A first-responder `WKWebView` offers every key to its page. Measured offscreen, with the web view first responder, space, the down arrow, ⌃W and ⌘W all reached the page and none reached the container, and the web view's `performKeyEquivalent(with:)` claimed ⌃W and ⌘W. WebKit hands the window back only a key its page leaves unhandled, so such a web view passes printable keys on and keeps space and the arrows, which scroll its page.

Taking first responder back after the click would cost the selection Edit > Copy reads: measured, a `WKWebView` that resigns first responder clears its page's selection. A `WKWebView` that never took first responder, as a `PreviewWebView` never does, still selects text under a drag, keeps that selection while another view holds the keys, follows a clicked link and scrolls on the wheel, all measured offscreen.

Should an explicit `makeFirstResponder(_:)` make the web view first responder all the same, WebKit claims every key equivalent and sends the binding's command up the web view's responder chain to its own sink, `WKResponderChainSink`, resending the event through `NSApp.sendEvent` only when the sink receives it. So `PaneContainerView`, the web view's next responder, and any responder placed between it and the window pass every command they do not handle on to `super`.

## Zoom Pane

[The pane model's zoom](../specs/pane-model.md#zoom) owns what Zoom Pane does, and core's model decides which pane is zoomed. The view applies [`PaneZoom`](../crates/wolf-macos/Sources/WolfKeyMap/PaneZoom.swift)'s geometry to it: the dividers freeze, and the zoomed pane alone fills the pane area.

Hidden terminal views and preview web views are kept with `isHidden` set, never removed. A removed web view reloads and loses its scroll state on unzoom, and one left shown paints over the zoomed pane, since a subview draws above the container's own paint.

The view never sends `pane_focus` for a pane the zoom hides, which core would answer by unzooming ([Zoom](../specs/pane-model.md#zoom)). `mouseDown` hit-tests `paneRects()`, which holds only the shown panes, and `focusPreviewPane(win:)` answers a click in a preview web view, which AppKit never delivers to a hidden view.

## A pane drag

A drag's decisions are `PaneDragSeam`'s ([why](crates-wolf-macos-Sources-WolfKeyMap-decisions.md#a-pane-drag-holds-its-press)). While it holds a press or drags a pane, the wheel and a right or middle press do nothing, so no mouse event reaches Neovim or a terminal until the drag ends.

A preview's `WKWebView` takes AppKit's mouse events itself, so `PreviewWebView` asks its container to hold a left press, passes on the motion and release of one it holds, and takes back through `super` a press the container finds to be a click. Measured in a scratch program, `mouseDown(with:)` and `mouseUp(with:)` called on a `WKWebView` deliver `mousedown` and `click` to its page. A Command-click on a link reaches the navigation delegate as `.linkActivated` with the main frame its target, which `PreviewNavigationDelegate` follows as it follows a plain click.

## Nerd Font icons

Every grid face, in the Neovim grid and the terminal panes alike, falls back to the bundled [Symbols Nerd Font Mono](../bazel/nerd-fonts-symbols/README.md) for a glyph it lacks, so the Private Use Area icons that prompts, `ls` replacements and Neovim plugins print render under any configured family, as in Ghostty. The cascade list is built in [`CellMetrics`](../crates/wolf-macos/Sources/WolfMacOS/CellMetrics.swift).

`CellMetrics` measures the cell from the regular face before its cascade, so every face paints into the same fixed-cell slot and a fallback glyph never moves a row. It cascades each face after deriving the variant, since nothing documents whether `CTFontCreateCopyWithSymbolicTraits` keeps the cascade attribute.

The symbols face sits behind the configured face, not ahead of it, so a family that carries its own icons keeps them: a patched Nerd Font the user configured, or JetBrains Mono's Powerline glyphs. It sits ahead of CoreText's system list because the system fallback does not reach the registered face for these code points, which `SymbolsFallbackTests` checks as a premise. The system list follows it, so emoji and other scripts still fall back to the system's faces.

The Mono face is the one cascaded because it is drawn unscaled, and every Mono glyph advances one em, where the proportional face's advances vary and run wider ([measurements](bazel-nerd-fonts-symbols-decisions.md#the-mono-face)). One em is still wider than a text cell, which is why both painters fill a row's backgrounds before its glyphs ([`GlyphPainter`](../crates/wolf-macos/Sources/WolfMacOS/Terminal/GlyphPainter.swift)).

## Cells drawn from code

The hook for [the characters drawn from code](../specs/architecture.md#cells-drawn-from-code) is at the top of `GlyphPainter.drawGlyph`, because every cell of the editor grid and of a terminal pane passes there, and so does the glyph redrawn under a block cursor. Core's rationale for drawing them at all is [its own](crates-wolf-core-src-decisions.md#cells-drawn-from-code).

The command line, the toast and the completion popup draw their text as one `NSString` run (`CmdlineView.draw`), not cell by cell, so they never reach `GlyphPainter` and keep the font's glyphs for these characters. Drawing them from shapes there means painting those overlays cell by cell first.

`CellShapePainter` caches each answer by scalar and device-pixel cell size, "the font draws it" included, so a frame crosses the bridge only for a character or size it has not met. A scalar below `wolf_ffi_cell_shapes_first()` never reaches the cache, but every other scalar a session paints adds an entry per cell size, and nothing evicts one.

The painter reads the device scale from the context, as `abs(convertToDeviceSpace(CGSize(width: 1, height: 1)).width)`. Measured on macOS: inside `cacheDisplay` it gives `(1, 1)` at backing scale 1 and `(2, 2)` at 2, and `(1, -1)` in a window's own context, hence the `abs`. Shades fill snapped and unantialiased like rects, so neighbouring shaded cells show no seam; an offscreen capture blends white at alpha 0.25, 0.5 and 0.75 over black to sRGB 0.251, 0.502 and 0.749 at both scales.

## The empty state below the toast

An empty tab's empty state covers the whole editor area, and a refusal of a route that acted in that tab, such as Open Recent whose session cannot be opened, shows in that tab's toast. So `PaneContainerView.addEmptyState(_:)` inserts the empty state below `toastView`, and the stacking runs panes, terminal and web views, empty state, toast, command line, completion popup, crash overlay, as GNOME's does.

Terminal and preview web views then go below `overlayFloor`, the empty state when there is one, and not below the toast. AppKit puts a view inserted below a sibling directly under it: in a scratch program, after the toast, the empty state below it, a terminal below the empty state and a web view below the toast, `subviews` read `terminal, empty, web, toast`, a web view over the empty state.

A pane drag's fill, `PaneDropOverlayView`, is inserted below `overlayFloor` each time it shows, so it lies above every terminal and web view, one added since the last drag included. Its ghost, `PaneDragGhostView`, is inserted below `overlayFloor` after the fill at each motion, so it lies above the fill too. AppKit moves a subview inserted again to directly under the sibling it names: in a scratch program, the fill and then the ghost inserted again below the floor read `fill, ghost, floor`.

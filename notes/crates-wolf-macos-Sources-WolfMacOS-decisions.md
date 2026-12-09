# wolf-macos/Sources/WolfMacOS decisions

Last verified at commit `3a62e0a429331b259be6cf829d920fdd22556c56`.

The rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md). The coordinator's sections are a part of their own, [the coordinator's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md): closing a tab, a window and the app; the window state and the per-tab extras; Open Folder, files from outside Wolf and new windows.

## Text input

An editor pane's keys go to Neovim through `KeyComposer` or `WolfKeyMap.translate`, never through the input context. Only a terminal pane's keys go through `interpretKeyEvents`, by [`TerminalInputSeam`](../crates/wolf-macos/Sources/WolfKeyMap/Terminal/TerminalInputSeam.swift)'s rules. Neovim's normal-mode keys are commands, so an input method in front of every key would compose them. Routing insert-mode keys alone through it would also need marked text drawn over a Neovim pane, which only a terminal pane's view draws.

Text inserted with no keystroke, from the emoji picker (the Character Viewer) or dictation, reaches `insertText` in either pane. With no terminal active it is typed into Neovim as one modifier-free `Char` per scalar, control scalars dropped (`KeyComposition.charEvents`), as GNOME types its input method's commit.

It is typed, not pasted. On the pinned Neovim, `nvim_paste` in insert mode skips abbreviations and `textwidth` wrapping, and in Replace mode it replaces the rest of the line, where typed keys act as typing does. Undo and `.` measured the same either way. In normal mode the text runs as the commands typing it would.

## Threading

`wolf-core` runs tokio on its own threads and fires a wake on `flush` and on each terminal session's frame publish. The wake is the registered `extern "C"` callback (see [`wolf-ffi`](../crates/wolf-ffi/README.md)). `WakeBridge` hands it, on the AppKit main thread, to the token's `TabCore`, whose view runs the pass `WakePass` picks and invalidates what changed.

Wakes coalesce per core: `WakeBridge` hands each to a [`WakeCoalescer`](../crates/wolf-macos/Sources/WolfKeyMap/Render/WakeCoalescer.swift), which keeps a pending bit per core. A burst before the main thread runs the core's pass runs it once, and a wake after the pass started schedules another, since the pass may have read the snapshot before that wake's change. No time passes before a pass, because this wake is the frame.

`WolfCoreHandle` is not `Send` and is used only on the main thread.

## One Neovim per tab

[The model and its cost](../specs/application-state.md#8-one-neovim-per-tab) are the spec's, and so is why tabs on one directory never share a Neovim. On macOS every tab owns a `TabCore`: one captive Neovim, its wake token and its crash restart, serving that tab's view alone, and shut down in the tab's teardown.

Wakes route through the core's `wakeToken`, looked up in `WindowRegistry`, because one process-global callback per channel serves every core. That indirection is why two tabs never clobber each other's redraws. `TabCore` reaches its tab through the `TabCoreView` protocol, so a live test can stand a recording view in for `WolfWindowController`, which cannot be built offscreen.

## One flat pane view, not nested split views

`PaneContainerView` paints every pane itself, computing each pane's rectangle from the tree core publishes, through `PaneLayout`'s geometry. It is deliberately not a tree of nested `NSSplitView`s. Divider drag is done by hit-testing the pure `dividers()` list inside the flat view, and the terminal drawer's top edge beside it.

The weights are core's, by [Sizes](../specs/pane-model.md#sizes), so the view keeps no weight policy of its own.

Every pane's body paints identically whether active or inactive. The only active/inactive treatment is statusbar text weight and dimming, because that distinction is awkward to express inside Neovim itself.

The statusbar strip takes the editor's default colours, `Normal`, as wolf-gnome's does, and never the titlebar colour. A colorscheme's `WolfTitlebar` colours the titlebar and never the grid, and the strip must match the grid it sits on. `PaneContainerView.draw` reads them through the handle's `default_fg()` and `default_bg()` once per draw, not from each pane's frame, because an occluded preview and a terminal pane never read their own.

## The view renders core's layout

`PaneContainerView` keeps no pane model: it paints the layout [core's pane model](../specs/pane-model.md) publishes and sends core every operation. Binding a tree to Neovim is glue that a view class gives no headless test ([A5](recommendations-2026-11-27/structure.md#a5-the-pane-model-is-written-on-both-platforms-and-tested-in-none-of-its-glue)), where core's model is tested against a real Neovim. Core also holds the layout beside Neovim, where [the session plan](session-implementation-plan.md#why-the-editor-goes-through-the-server) needs it.

An operation the view sends outside a render wake, such as a click's focus, a drag, a zoom or the drawer's toggle, is read back at once through `applyLayout()`, since every operation but a split or a close is in the published layout when it returns. Read only on a render wake, a clicked pane would not show active, nor a dragged divider move, until a wake came.

`WolfWindowController.onRenderWake()` passes `sync_panes()`'s answer to `WakePass.decide` as `layoutChanged`, never `has_pending_intents()`. The model drains the intents, so that would read empty, and a refused focus wakes with no `generation` move, so only the sync's answer sees the active pane given back.

A drag's floor is the view's, in points: `MIN_PANE_COLS` columns or `MIN_PANE_ROWS` rows plus the pane's paddings, and for rows its statusbar. Core floors a resize in cells of the pane area alone, so the view's floor is the stricter, and core's never moves a drag the view clamped.

## What a render wake repaints

A render wake invalidates only what changed since the previous wake's sample, as [WolfKeyMap's](../crates/wolf-macos/Sources/WolfKeyMap/README.md) [`GridDamage`](../crates/wolf-macos/Sources/WolfKeyMap/Render/GridDamage.swift) decides. New default colours, cell geometry, view size or set of shown panes repaint the whole view. A change to what a pane's paint reads besides its cells, such as its rectangle, statusbar text or scrollbar viewport, repaints that pane.

Otherwise a pane repaints the rows whose version changed, compared by inequality ([why](../crates/wolf-macos/Sources/WolfKeyMap/Render/GridDamage.swift)), and none when its stamp did not move. The cursor's old and new cells repaint on their own, because a cursor move stamps no grid.

AppKit unions a layer-backed view's invalidations into one rect per display, so a cursor jump repaints the rows between too. `draw` tests each pane, statusbar strip and row with `needsToDraw(_:)`, and paints over its bounds fill, which is every grid's background. Which rects a wake repaints is [a person's check](../crates/wolf-macos/Tests/README.md#unproven-on-screen).

## The titlebar

The window's `backgroundColor` shows through its transparent titlebar, by the rule of [`TitlebarBackground`](../crates/wolf-macos/Sources/WolfKeyMap/TitlebarBackground.swift). Its colour is read through `default_bg()` once per full pass, as the statusbar strip reads it, and built in sRGB as the grid is, so the titlebar matches the grid below it.

The title text is AppKit's, drawn in the title colours of the window's effective appearance, active or inactive. It follows Wolf's resolved appearance and not the OS's, because an OS in light mode under `appearance: dark` would otherwise draw the light-mode title, nearly invisible on the dark titlebar. It takes no colour from the colorscheme, by the user's decision.

So no window or view sets its own `appearance`: every window inherits the `NSApp.appearance` that `AppDelegate` forces from Wolf's resolved appearance, which in `auto` is the OS's. Setting one per window, whether from `Normal`'s luminance as Ghostty does or by pinning Aqua as the tests' `OffscreenRenderer` does, would let the title and Neovim's `background` disagree.

## The toolbar

The toolbar's order is [`HistorySeam.itemIdentifiers`](../crates/wolf-macos/Sources/WolfKeyMap/HistorySeam.swift), with the window title after its items.

The control's selected segment is derived in one place, [`SidebarToolbarSeam`](../crates/wolf-macos/Sources/WolfKeyMap/Sidebar/SidebarToolbarSeam.swift), from the sidebar's visibility and mode. `MainWindow` applies it whenever the split item's `isCollapsed` changes and at the end of `showSidebar(panel:)` and `restoreSidebar(_:)`. No path that changes the sidebar sets it: set from each path, the control goes stale after any path that forgets, a later one included, while observing the state misses none.

Each tab is its own `MainWindow`, with its own toolbar and observer, so a tab switch needs no refresh of its own.

## How a preview reaches its web view

Four files jointly honor one model, so do not change any of them without reading this section: `WolfKeyMap/PreviewScrollSeam` owns the rules, `PaneContainerView+Preview.swift` the bookkeeping, `PreviewScrollStateHandler` the state channel, and `PreviewNavigationDelegate` the navigation count.

A rendered document reaches the page one of two ways, chosen per preview window by `PreviewScrollSeam.updateStrategy`. The typing path swaps only the body in place, which is what stops the inlined base64 font CSS in the head from being re-shipped across the WebKit boundary and re-parsed on every keystroke. Every other case navigates with `loadHTMLString`. The swap is sound only because the in-app render pins one theme and one width, so the head is byte-identical every time; the strategy compares head lengths so that premise is self-enforcing rather than a comment.

The in-place body travels as a real `callAsyncJavaScript` argument, never interpolated into JavaScript source, and it must run in `PaneContainerView.previewWorld`, the private world every user script and handler of a preview lives in. A wrong world returns the falsy sentinel on every call, pinning every window on the full-load path silently and with a green suite. `PreviewTrustTests` checks the user scripts' world but nothing checks this call's, so it is what the manual smoke check is for.

Scroll state is pushed out of the page, never pulled. A full load destroys `window`, so nothing can be stashed in the page across a reload, and `evaluateJavaScript` is asynchronous, so state cannot be read in the instant before one. A continuously refreshed Swift-side cache makes the pre-reload capture a plain dictionary read with no race.

Three script-message handlers ride on one preview web view's content controller — click-to-focus, scroll state, and selection — under three names that must differ, as `PreviewCopySeam.selectionHandlerName`'s doc comment says. Every one of them must be removed at teardown, or the controller keeps the container alive. They live in the preview world, and `removeScriptMessageHandler(forName:)` clears only the page world, so teardown calls `removeAllScriptMessageHandlers()`.

Edit > Copy reads the pushed selection cache for the same reason the pre-reload capture reads the scroll cache ([why synchronous](crates/wolf-macos/Sources/WolfKeyMap/PreviewCopySeam.swift.md#synchronous-copy)). That cache is cleared synchronously on both document-replacement paths rather than trusting the page to report the collapse; a push landing before WebKit commits the replacement can still re-populate it, which is benign because such a push reads the live selection. The rules behind the channel and the copy-source decision are [`PreviewCopySeam`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewCopySeam.swift)'s.

Navigations are counted, not flagged. Two can straddle one page load, because the reload coalescer does not wait for `didFinish`, and WebKit reports the superseded one as a failure — so a failure callback is a routine part of the typing path, not an error path. A count lets a superseded callback decline to commit anything; a flag would let one clear the gate out from under a still-navigating load, which flickers the pane.

Recovery is one step and self-limiting. A failed in-place update clears that window's live-document descriptor and re-arms the reload gate, so the next pass takes the full path: at most one extra load, no loop, and normal service resumes as soon as one commits.

## A preview's content width

A preview's `WKWebView` spans its pane below the statusbar strip, and the page caps its own content. A view framed to the capped grid rect puts the page's scrollbar beside the content and leaves the margins and padding gutters to the container, dead to the wheel. The page instead carries an inline style on its root element, [`PreviewWidthSeam`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewWidthSeam.swift)'s: the pane padding, plus a `max-width` of the column cap centred by auto side margins unless the source is full width, so the content lands where an editor's capped grid paints.

The style goes on `<html>`, never `<body>`, because `base.css` owns the body's box: its zero padding is what the first-block margin rules and the baseline grid rest on. Every full load carries it in the document's `<html>` tag, so a load never paints uncapped, and a script sets it on each change and after each finished load. Core's render is untouched, so the head stays byte-identical and the body swap above stays sound.

The statusbar strip stays chrome rather than a margin: the view starts below it, so a wheel or press there never reaches the page. Two consequences are accepted. Content wider than the cap, such as a wide table, spills into the right margin instead of scrolling inside the cap, and scrolled content passes under the top padding gutter up to the strip.

## Key equivalents over a preview

A click in a preview leaves its `WKWebView` the window's first responder, and while it is, WebKit claims every key equivalent and sends it to the page. When the page leaves the key unhandled, WebKit sends the binding's command up the web view's responder chain with its own sink, `WKResponderChainSink`, at the end. An unbound ⌘ or ⌃ chord's command is `noop:`. Only when the sink receives the command does WebKit resend the event through `NSApp.sendEvent`, where the main menu sees a ⌘ chord and `PaneContainerView.keyDown` passes an unbound ⌃ chord to Neovim.

So `PaneContainerView`, the web view's next responder, and any responder placed between the web view and the window must pass every command it does not handle on to `super`. One that returns without passing it on drops every shortcut over a clicked preview, Close Pane and Command Palette… among them, while a preview made active with `<C-w>l` keeps them, because the container stays first responder.

Arrow keys and space scroll the page through WebCore's own key handlers and never reach the chain, so the preview keeps them whatever the chain does. ⌘C is not among them: Edit > Copy is a menu item, and over a clicked preview ⌘C reaches it only through the same resend, so Copy depends on this rule as Close Pane and Command Palette… do.

## Pickers are child windows

A picker is hosted in `PickerPanel`, a borderless child window of its main window, rather than as a `PaneContainerView` subview. That is what puts it above a Markdown preview's `WKWebView`, which otherwise draws over sibling views regardless of subview order, since the window server always composites a child window in front of its parent's content.

## One list for every overlay

The file picker, the buffer picker, the command palette and the terminal pickers are each an `NSView` that embeds a [`PickerListView`](../crates/wolf-macos/Sources/WolfMacOS/Pickers/PickerListView.swift) and owns what its rows come from, a core session or a list taken at open. Overlays written separately repeat their layout constants, search bar, key handling and selection verbatim, so a fix has to land in each copy, and a new overlay, such as the session work's session picker, copies them again. Each overlay keeps its own class and entry points, which `WolfWindowController`, the menus and the key bindings call, and the list stays behind them.

The list is generic over its row type, so an activation receives the row it was given rather than a string token to decode. Its layout constants live in the non-generic `PickerList`, because a generic type cannot hold a stored static.

## Row icons by type, for the shown rows

A refresh maps every ranked row the row source returns, while the table asks for a cell only for the rows it lays out. So the file picker resolves an icon in the display closure, never in the row source, and a refresh resolves none for rows off screen.

A Finder icon follows the file's type, so [`PickerIconCache`](../crates/wolf-macos/Sources/WolfKeyMap/PickerIconCache.swift) resolves one per lowercased extension and every row of that type shares it. The cost is that a file with a custom icon of its own shows its type's icon instead, and a file with no extension, an executable included, the generic data file's.

## Terminal panes

[Terminal panes](../specs/terminal-panes.md) owns the contract. These are the macOS choices behind it that reach past one site in `PaneContainerView` and the seams it calls.

A terminal pane's content is painted by its own [`TerminalPaneView`](../crates/wolf-macos/Sources/WolfMacOS/Terminal/TerminalPaneView.swift) subview, so a terminal publish, which shares the render wake, repaints only the rows its session frame's versions name, through `TerminalDamage`: the container damages by Neovim's grid frames, which a publish leaves unchanged. The container still paints the pane's statusbar and scrollbar and never reads its placeholder grid.

Any drawing subview of `PaneContainerView` must clip to its bounds or fill only its bounds: under the SDK's default `clipsToBounds == false` a dirty-rect fill reaches past the view and covers the panes the container painted, so an unclipped terminal pane blanks every Neovim pane beside it.

A terminal pane's keys reach the input method by `TerminalInputSeam`'s rules, and an editor pane's do not ([Text input](#text-input)). A terminal's size takes `fullWidth(forWin:)` rather than `fullWidth(forGrid:)`, because the pane's grid may still be pending. `syncTerminalSizes` resends a session's size while its frame shows another, by [Sizing a session](../specs/terminal-panes.md#sizing-a-session), so a program's `DECCOLM` grid lasts only until the next render wake.

`syncTerminalFocus` sets each `TerminalPaneView`'s `focused`, which picks the cursor's shape under [the render contract](../specs/terminal-panes.md#the-render-contract). The painter decides rather than core, because focus belongs to a pane and a frame to a session, and the container knows its active pane at once, where core would learn it a wake late and publish a frame although no cell changed.

A terminal pane's focus loss is what makes core rescan the project ([The file-tree rescan](../specs/terminal-panes.md#the-file-tree-rescan)), so `resetAfterRestart()` ends with `syncTerminalFocus()`, though no terminal view is left: it reports the loss of the session whose pane the restart dropped.

Close Pane's menu item is always enabled, because on the tree's last leaf, even beside the drawer, only Neovim knows whether to close the tab or refuse unsaved changes ([`wolf_close_pane`](../specs/init-lua-contract.md#wolf_close_pane)). `closeActivePane()` and `splitActivePane(_:)` send no `focus_win` of their own: core's pane model queues a focus of the active pane's window first ([Layout operations](../specs/pane-model.md#layout-operations)), so they act on the pane the view shows active even while a focus move is in flight.

A picked file goes through `openPickedFile`, which sends it to `openFile` while the drawer is active, because `open` edits in Neovim's current window, the drawer's ([The drawer](../specs/terminal-panes.md#the-drawer)).

The drawer is outside core's tree, so the container hit-tests its top edge itself and lays it out with `DrawerLayout` at the share core publishes. Core keeps the share across a restart and puts the tab's terminals and drawer back after one ([After a Neovim restart](../specs/pane-model.md#after-a-neovim-restart)), so the view captures nothing for it.

## The terminal pickers

Kill Terminal is its own picker rather than a second action in Show Terminal's. `PickerListView` has one activation, Enter or a double click, shared by every overlay, and a second action key would be new list behaviour for each of them and for the GTK overlay list. Kill Terminal is a command with its own menu item and palette row in any case, and a destructive choice behind its own placeholder means Enter in Show Terminal never hangs a shell up. One `TerminalPickerView` class serves both, its `mode` fixed at construction.

Each picker lists `terminal_list()` once, at open, as the buffer picker takes its rows, and filters that list per keystroke with no wake bridge. A terminal that exits while the picker is open stays listed: Show Terminal refuses it with `RefusalSeam.terminalNotShown`, since `show_terminal` answers `false`, and Kill Terminal's `close_terminal` forgets it. A tab with no terminal refuses through the toast and opens nothing, because an empty list would say nothing the refusal does not.

Show Terminal's choice and New Terminal's terminal go where core binds them, Neovim's current window, which is the active pane on both front-ends, the drawer included ([The drawer](../specs/terminal-panes.md#the-drawer)). So `showTerminal(_:)` and `newTerminal()` send `focus_win` for the active pane's window first, as core's pane model does for Close Pane and the splits, and the terminal lands in the pane the view shows active even while a focus move is in flight. macOS makes no routing decision of its own, which is why no `WolfKeyMap` seam holds one: `WolfMacOSTests` tests the routing over a real core.

## Zoom Pane

[The pane model's zoom](../specs/pane-model.md#zoom) owns what Zoom Pane does, and core's model decides which pane is zoomed. The view applies [`PaneZoom`](../crates/wolf-macos/Sources/WolfKeyMap/PaneZoom.swift)'s geometry to it: the dividers freeze, and the zoomed pane alone fills the pane area.

Hidden terminal views and preview web views are kept with `isHidden` set, never removed. A removed web view reloads and loses its scroll state on unzoom, and one left shown paints over the zoomed pane, since a subview draws above the container's own paint.

The view never sends `pane_focus` for a pane the zoom hides, so core's focus needs no guard against one. `mouseDown` hit-tests `paneRects()`, which holds only the shown panes, and `focusPreviewPane(win:)` answers a click in a preview web view, which AppKit never delivers to a hidden view.

## Nerd Font icons

Every grid face, in the Neovim grid and the terminal panes alike, falls back to the bundled [Symbols Nerd Font Mono](../bazel/nerd-fonts-symbols/README.md) for a glyph it lacks, so the Private Use Area icons that prompts, `ls` replacements and Neovim plugins print render under any configured family, as in Ghostty. The cascade list is built in [`CellMetrics`](../crates/wolf-macos/Sources/WolfMacOS/CellMetrics.swift).

`CellMetrics` measures the cell from the regular face before its cascade, so every face paints into the same fixed-cell slot and a fallback glyph never moves a row. It cascades each face after deriving the variant, since nothing documents whether `CTFontCreateCopyWithSymbolicTraits` keeps the cascade attribute.

The symbols face sits behind the configured face, not ahead of it, so a family that carries its own icons keeps them: a patched Nerd Font the user configured, or JetBrains Mono's Powerline glyphs. It sits ahead of CoreText's system list because the system fallback does not reach the registered face for these code points, which `SymbolsFallbackTests` checks as a premise. The system list follows it, so emoji and other scripts still fall back to the system's faces.

The Mono face is the one cascaded because it is drawn unscaled, and every Mono glyph advances one em, where the proportional face's advances vary and run wider ([measurements](bazel-nerd-fonts-symbols-decisions.md#the-mono-face)). One em is still wider than a text cell, which is why both painters fill a row's backgrounds before its glyphs ([`GlyphPainter`](../crates/wolf-macos/Sources/WolfMacOS/Terminal/GlyphPainter.swift)).

## Present limitations

- Only windows Wolf opens itself become panes, as [Split panes — present limitations](../specs/architecture.md#split-panes--present-limitations) says.
- Content is capped at `PaneContainerView.maxGridCols` columns and centered in a wider pane, with an editor's margins painted in the grid's own background and a preview's in the page's.
- Scrollbar thumbs are non-interactive; thumb-drag is deferred.
- Appearance flows one way only: the colorscheme reaches the cursor and the titlebar, but no OS colour reaches Neovim's highlight groups, and the OS reaches Neovim only as the resolved `background` ([Theming](../specs/architecture.md#theming)).
- After an appearance flip in `auto` mode, only the preview reload coalescer's debounce orders a preview's re-render after the new `background`: `set_background` is queued on core's input channel, and `render_preview` reaches Neovim ahead of queued input. A render that runs before Neovim re-sources its colorscheme and core drops its code-block highlight cache draws the old colours until its source changes; whether one can, under load, is unmeasured.
- Markdown preview ships one theme. Cursor-follow anchors to the containing block's top inside a fenced code block, an HTML block or a table, and inside a paragraph hard-wrapped across several short source lines; an image's alt text collapses to a single anchor just after the image. The marker rules are in [the preview position-marker contract](wolf-core/preview.md#the-preview-position-marker-contract).
- A symbols-face icon draws unscaled, about one em wide, over part of the cell after it, rather than fitted to its own cell as Ghostty fits it.
- The command line, the completion popup and the toasts draw a Private Use Area icon from `LastResort`, not the symbols face. `overlayFont(metrics:)` builds a plain `NSFont` of the grid's family, without the symbols cascade `CellMetrics` gives the grid's faces, and AppKit's fallback does not reach the process-registered face.
- An input method cannot compose in an editor pane, because its keys never reach the input context ([Text input](#text-input)), so Chinese, Japanese and Korean input work only in a terminal pane. Dead keys are not part of the gap in the default option-as-option mode: they compose there through `KeyComposer`.
- In a terminal pane, the cursor and blinking text draw steady, and double, dotted and dashed underlines draw as the single straight line.
- The empty state's "no folder open" view (`EmptyStateView`) draws in the window background colour, where `wolf-gnome`'s takes its tab's `Normal` background ([its limitations](wolf-gnome/present-limitations.md)), so the colorscheme does not reach it.
- `gtk-titlebar-style` is a configured key this front-end ignores, as the GNOME front-end ignores `macos-option-as-alt`: one config file is shared across both, and the key's name says which platform it is for.
- A Neovim crash restart reopens the tab's open files into one pane, so its splits collapse and its zoom is dropped, and the next commit records that. Restoring the pane topology across a restart would change the restart model.
- Only what a pane shows persists: the window state carries buffer paths only as panes, so a file the user switched away from in its pane is not reopened at launch.
- The toolbar's search segment seeds the search toggles from Neovim each time it shows the search panel, replacing restored or user-set toggles, while the sidebar commands do not seed. Seeding once would save a never-seeded panel's all-off toggles as if chosen, which needs a design of its own.
- A fill discards an unsaved buffer typed into the empty tab.
- A file opened into an empty tab is not restored at launch: the tab has no folder, so it persists as an empty tab.
- A crash restart drops every capture with its panes, beyond the movement since the last capture that [§4](../specs/application-state.md#cursor-and-scroll-capture) gives up.
- Per-pane navigation history is not persisted across launches, and is not cursor-position history — Neovim's own jumplist (`<C-o>` / `<C-i>`) is untouched. Navigating back to a file deleted from disk opens an empty `[New]` buffer, exactly as `:e missing.md` would.

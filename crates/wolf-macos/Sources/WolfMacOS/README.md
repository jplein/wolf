# wolf-macos/Sources/WolfMacOS

The AppKit application: windows, views, menus, and the coordinator that owns the tabs, each with its own captive Neovim. It holds only what genuinely needs a window; the decisions it acts on live in the pure [`WolfKeyMap/`](../WolfKeyMap/README.md) seam.

[`WolfMacOSTests`](../../Tests/WolfMacOSTests/README.md) renders this module's views offscreen and calls some of their responder, menu and mouse paths directly; AppKit's own event delivery, key-window routing and menu validation have no automated coverage ([why](../../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture)). The rationale for the decisions below is in [WolfMacOS's decisions](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md) and its part, [the coordinator's decisions](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md).

## Layout

The subdirectories are folders of this module, not modules of their own, and this README covers them. Each type's doc comment carries its contract.

- `AppDelegate` is the coordinator: launch and restore, the live tabs, the window state, tab focus, the menus' actions, Open Folder and the files opened from outside Wolf.
- `WolfWindowController` is a tab's UI stack in its own `NSWindow`, and `TabCore` its captive Neovim.
- `PaneContainerView` is the editor area, and each `PaneContainerView+*.swift` extension a concern of it.
- `AppMenu` and `CommandDispatcher` follow [the command lifecycle](../../../../specs/command-lifecycle.md), which says how a command reaches the dispatcher and how a menu item carries its `command_kind`.
- `Pickers/` holds the file picker, the buffer picker, the command palette and the terminal pickers, the `PickerListView` each is built on, the panel, chrome and rows they share, and the file picker's wake bridge.
- `Sidebar/` holds the file tree, the content search, the view that shows one of them, and their wake bridges.
- `Preview/` holds a preview web view's navigation delegate and script-message handlers.
- `Terminal/` holds the terminal pane view and the glyph painter it shares with the editor grid.

## Tabs and threads

- Each tab is its own `NSWindow`, whose `WolfWindowController` owns a `TabCore`: its captive Neovim, wake token and crash restart, shut down in the tab's teardown ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-neovim-per-tab)).
- Everything here but a wake callback runs on the main thread, every `WolfCoreHandle` call included, so `WindowRegistry` and `FrameMetrics` take no lock ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#threading)).
- Each `*WakeBridge` registers a process-global `extern "C"` callback at launch, whose closure captures no state, so that it converts to a `@convention(c)` function pointer. The callback runs on whichever thread fired the wake, the main thread inside a core call included, and defers what it triggers to the main queue ([why](../../../wolf-ffi/src/README.md#wakes)).
- A per-core wake resolves its token through `WindowRegistry`, and one whose tab has closed finds no `TabCore` and does nothing. The render wake goes through `WakeBridge`'s `WakeCoalescer`, so a burst of a core's wakes runs its pass once ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#threading)).
- Tab focus and the stacking order follow the main window, not the key one ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#tab-focus-follows-the-main-window)).

## Closing tabs and windows

- Close Tab dispatches `performClose(_:)`, so the tab's `windowShouldClose(_:)` decides through `TabCloseGate` whether its Neovim is asked, and a drained `close_tab` arrives confirmed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-tab-asks-its-neovim)).
- Close Window and Quit ask every tab they would close, and Close Window then closes the tab group with `close()`, which calls no `windowShouldClose(_:)` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-window-and-quitting-ask-every-tab)).
- A tab that closes without its Neovim's check is killed at teardown rather than quit with `qa!`, so its swap files survive.

## The editor area

- `PaneContainerView` is a flat view that paints every pane itself, never a tree of nested split views ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-flat-pane-view-not-nested-split-views)).
- Every instance stored property of `PaneContainerView` is declared in `PaneContainerView.swift`: one another file reads is internal, or `private(set)` when only `PaneContainerView.swift` writes it. A static constant read only within an extension is declared in it.
- A per-window map survives a crash-restart unless `resetAfterRestart()` clears it, by name or, for a preview's, through `removePreviewWebView`, so a new map is cleared in one of them.
- A new input to `draw` joins `PanePaintKey` or `ViewPaintKey` in `PaneContainerView+Damage.swift`, or a render wake leaves it stale on screen ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#what-a-render-wake-repaints)).
- A painter fills a whole row's backgrounds before it draws the row's glyphs ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons)), and a drawing subview of `PaneContainerView` clips to its bounds ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#terminal-panes)).
- Zoom Pane is the view's geometry alone, and Neovim is never told. A terminal view or a preview web view the zoom hides is kept with `isHidden` set, never removed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#zoom-pane)).
- A click that focuses a pane goes through `focusClickedPane`, which makes the pane active at once and records the request in `PendingFocus`, so `updateActivePane` follows Neovim's current window again only once Neovim reports a window other than the one it was on at the click ([why](../../../../notes/crates-wolf-gnome-src-decisions.md#a-requested-pane-is-active-at-once)).
- A site that refuses or fails a user action says why through `PaneContainerView.refuse(_:)`, which logs it and, while the tab's Neovim is alive, shows it in the toast. A programming error or a developer diagnostic keeps `NSLog` alone.

## Terminal panes

- A terminal pane's content is painted by its own `TerminalPaneView`, a subview of `PaneContainerView`, which still paints the pane's statusbar and scrollbar ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#terminal-panes)).
- A terminal pane's keys go through the input method, and an editor pane's never do ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input)).
- The terminal drawer is a pane outside `tree`: it is no leaf, no neighbour and no split ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#terminal-panes)).
- Show Terminal and Kill Terminal each open their own `TerminalPickerView`, never one picker with a second action, over `terminal_list()` as it stands at open ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-terminal-pickers)).
- Show Terminal's choice and New Terminal's terminal go into the active pane, the drawer included, unlike a picked file. `PaneContainerView.showTerminal(_:)` and `newTerminal()` focus that pane's window first ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-terminal-pickers)).

## Previews

- A preview's web view follows [Preview trust](../../../../specs/preview-trust.md), through `PaneContainerView.previewWorld` and `loadPreviewDocument`.
- `WolfKeyMap`'s `PreviewScrollSeam`, `PaneContainerView+Preview.swift`, `PreviewScrollStateHandler` and `PreviewNavigationDelegate` share a model of how a document reaches its web view; read [it](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view) before changing any of them.
- A preview's web view spans its pane below the statusbar strip, and its page caps its own content ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width)).
- A responder between a preview's web view and the window passes every command it does not handle on to `super` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#key-equivalents-over-a-preview)).

## Overlays and chrome

- A picker is hosted in `PickerPanel`, a child window of its main window, never as a `PaneContainerView` subview, so it draws above a preview's web view ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#pickers-are-child-windows)).
- An overlay's list is a `PickerListView`, the one way to build one. The overlay gives it a row source, a display closure and an activation closure, and owns what its rows come from, never the list's layout, search bar, keys or selection ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-list-for-every-overlay)).
- A row's icon is resolved in the list's display closure, which the table calls only for the rows it lays out, never in the row source. The file picker's goes through `WolfKeyMap`'s `PickerIconCache`, once per file type ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#row-icons-by-type-for-the-shown-rows)).
- A view whose layer takes a dynamic system colour re-resolves it in `viewDidChangeEffectiveAppearance()`, inside `performAsCurrentDrawingAppearance`.
- No window or view sets its own `appearance`: each inherits the `NSApp.appearance` that `AppDelegate` forces from Wolf's resolved appearance ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-titlebar)).
- Only `MainWindow` sets the toolbar's sidebar control selection, which it derives through `SidebarToolbarSeam`; no path that changes the sidebar sets it ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-toolbar)).

## Fonts and colours

- Every grid face, in the editor grid and the terminal panes, falls back to the bundled symbols face, which `FontRegistration` registers for the process at launch and `CellMetrics` puts in each face's cascade list ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons)).
- Colours arrive resolved in Rust ([wolf-ffi](../../../wolf-ffi/src/README.md#crossing-the-boundary)), and `Color.swift` builds them in sRGB, as the titlebar's colour is built ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-titlebar)).

## The window state

- `StatePersistence` writes no state itself: it asks for the coordinator's coalesced snapshot, which `AppDelegate` gathers from every live tab and submits whole ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#state-is-a-tree-and-the-front-end-owns-every-write)).
- A cursor or a scroll position is captured into `PaneContainerView.paneViews` at [§4](../../../../specs/application-state.md#cursor-and-scroll-capture)'s moments, never read at write time ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#the-per-tab-extras)).

## Opening folders and files

- Every Open Folder reaches `AppDelegate.openFolder(_:from:)`, and a fill replaces the empty tab with a new tab on the folder rather than changing its directory ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#opening-a-folder)).
- A request from outside Wolf, by the `wolf` command or Finder, waits in `AppDelegate`'s queue until the launch restore is in place ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#opening-files-from-outside-wolf)). A directory request raises the view its Open Folder lands on, since a fill does not activate the app.
- A new window takes its size from the stacking order's first window, never the key window, and cascades from it ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#new-windows)).

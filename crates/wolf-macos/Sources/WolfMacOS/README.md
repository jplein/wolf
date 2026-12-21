# wolf-macos/Sources/WolfMacOS

The AppKit application: windows, views, menus, and the coordinator that owns the tabs, each with its own captive Neovim. It holds only what needs a window; the decisions it acts on live in the pure [`WolfKeyMap/`](../WolfKeyMap/README.md) seam.

[`WolfMacOSTests`](../../Tests/WolfMacOSTests/README.md) tests this module offscreen and lists what only a person checks. The rationale for the decisions below is in [WolfMacOS's decisions](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md), which links its parts.

## Layout

Its subdirectories are folders of this module, not modules, and this README covers them but `Pickers/`.

- `AppDelegate` is the coordinator: launch and restore, the live tabs, the window state and the menus' actions.
- `AppMenu` and `CommandDispatcher` follow [the command lifecycle](../../../../specs/command-lifecycle.md).
- `AppDelegate.menuNeedsUpdate` sets Toggle Edit in Place's checkmark as the View menu opens, and `validateMenuItem` never reads it ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-toggle-edit-in-place-checkmark)).
- [`Pickers/`](Pickers/README.md) holds the overlays a tab opens over its editor.

## Tabs and threads

- A tab's teardown shuts its `TabCore`'s core down, or detaches a tab on a session ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-neovim-per-tab)).
- Everything here runs on the main thread, every `WolfCoreHandle` call included, so `WindowRegistry` and `FrameMetrics` take no lock. A wake callback, which [defers](../../../wolf-ffi/src/README.md#wakes) to the main queue, and a call that can wait past a frame run off it, but not launch's calls or a tab's attach ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#threading)).
- A per-core wake resolves its token through `WindowRegistry`, and does nothing once its tab has closed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#threading)).
- Tab focus and the stacking order follow the main window, not the key one ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#tab-focus-follows-the-main-window)).

## Closing tabs and windows

- A tab on a session closes unasked ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#a-tab-on-a-session-detaches)); the rest is for a tab whose Neovim ends with it.
- Close Tab dispatches `performClose(_:)`, whose `windowShouldClose(_:)` asks through `TabCloseGate`, and a drained `close_tab` arrives confirmed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-tab-asks-its-neovim)).
- Close Window and Quit ask every such tab they would close, and Close Window then closes the tab group with `close()` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-window-and-quitting-ask-every-tab)).

## The editor area

- `PaneContainerView` is a flat view that paints every pane itself, never a tree of nested split views ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-flat-pane-view-not-nested-split-views)).
- The view paints the layout core's [pane model](../../../../specs/pane-model.md) publishes and sends core every layout operation, keeping no pane state; an operation outside a render wake reads the layout again through `applyLayout()` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-view-renders-cores-layout)).
- A divider or drawer-edge drag floors each side by `DividerDragSeam` and `DrawerLayout.draggedWeight` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-view-renders-cores-layout)).
- A new per-window map is cleared in `resetAfterRestart()`, or it survives a crash-restart.
- A new input to `draw` joins `PanePaintKey` or `ViewPaintKey`, or a render wake leaves it stale on screen ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#what-a-render-wake-repaints)).
- A painter fills a whole row's backgrounds before it draws the row's glyphs ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons)), and a drawing subview of `PaneContainerView` clips to its bounds ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-terminal.md#terminal-panes)).
- A terminal view or a preview web view a [zoom](../../../../specs/pane-model.md#zoom) hides is kept with `isHidden` set, never removed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#zoom-pane)).
- A click that focuses a pane goes through `focusClickedPane`, which sends `pane_focus` ([Focus](../../../../specs/pane-model.md#focus), [why](../../../../notes/wolf-core/pane-model.md#a-focus-request-ends-on-its-answer)).
- A site that refuses or fails a user action says why through `PaneContainerView.refuse(_:)`, and a programming error or developer diagnostic through `NSLog` alone.

## Terminal panes

- A terminal pane's content is painted by its own `TerminalPaneView`, a subview of `PaneContainerView`, which still paints the pane's statusbar and scrollbar ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-terminal.md#terminal-panes)).
- A terminal pane's keys go through the input method, and an editor pane's never do ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input)).
- The terminal drawer is a full-width strip below core's published tree, and no leaf, neighbour or split of it ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-terminal.md#terminal-panes)).

## Previews

- A preview's web view follows [Preview trust](../../../../specs/preview-trust.md), through `PaneContainerView.previewWorld` and `loadPreviewDocument`.
- `WolfKeyMap`'s `PageHostSeam` and `PreviewScrollSeam`, `PaneContainerView+Preview.swift`, `PreviewScrollStateHandler` and `PreviewNavigationDelegate` share a model of how a document reaches its web view; read [it](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view) before changing any of them.
- An edit pane that edits in place hosts its page through the preview's code, keyed by window, so this section's rules, and the zoom's and the overlays' rules for a preview's web view, hold for its web view. A behaviour that differs by kind of page is a `PageHostSeam.Kind` answer, never a copy of the hosting ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#one-hosting-for-both-kinds-of-page)).
- An edit-in-place page gives the keyboard back to `PaneContainerView` after a click's focus and at every wake ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-keyboard)), `scrollWheel` takes no wheel over its pane to Neovim ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-wheel-and-the-synthetic-scrollbar)), and a local file clicked in it never goes to `preview_file` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-clicked-local-link)).
- An edit-in-place page shows its window's frames as [Presenting frames](../../../../specs/edit-in-place.md#presenting-frames) says, read through `in_place_frame` and told through `WolfKeyMap`'s `PagePresentationSeam` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-active-range)).
- While a pane shows its edit-in-place page, `syncGridSizes` leaves its grid alone, which is sized as [The pane's grid](../../../../specs/edit-in-place.md#the-panes-grid) says ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-pages-grid)).
- An edit-in-place page's view goes to core as [The slice](../../../../specs/edit-in-place.md#the-slice) says, its scroll posted at once to `PageScrollHandler`, never through the scroll-state report, which waits for an animation frame ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-pages-view)).
- A completion popup anchored to a cell of a pane that shows its edit-in-place page opens under the box the page's [`cell()`](../../../../specs/markdown-stylesheet.md#the-cell) answers, through `PagePresentationSeam.CellAnchor`: it asks when its cell changes, after each present to that page and on each scroll report from it, and takes only the latest ask's answer. A later view placed by a cell of that grid does the same, and `firstRect(forCharacterRange:)` answers a terminal pane alone ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-cell-of-the-page)).
- A preview's web view spans its pane below the statusbar strip, and its page caps its own content ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width)).
- A responder between a preview's web view and the window passes every command it does not handle on to `super` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#key-equivalents-over-a-preview)).

## Overlays and chrome

- Terminal and preview web views go below `PaneContainerView.overlayFloor`, and the empty state below the toast ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-empty-state-below-the-toast)).
- A view whose layer takes a dynamic system colour re-resolves it in `viewDidChangeEffectiveAppearance()`, inside `performAsCurrentDrawingAppearance`.
- No window or view sets its own `appearance`: each inherits the `NSApp.appearance` that `AppDelegate` forces from Wolf's resolved appearance ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-titlebar)).
- Only `MainWindow` sets the toolbar's sidebar control selection, through `SidebarToolbarSeam` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-toolbar)).

## Fonts and colours

- Every grid face falls back to the bundled symbols face through the cascade list `CellMetrics` builds ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons)).
- `GlyphPainter` draws a character drawn from code through `CellShapePainter`, never from the font, but in the command line, toast and completion popup ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#cells-drawn-from-code)).
- Colours arrive resolved in Rust ([wolf-ffi](../../../wolf-ffi/src/README.md#crossing-the-boundary)), and `Color.swift` builds them in sRGB ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-titlebar)).

## The window state

- `StatePersistence` writes no state: it asks for the coordinator's coalesced commit, and each tab's core posts its own tab ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#state-is-a-tree-and-the-coordinator-submits-its-windows)).
- Core captures each pane's cursor and scroll, `WolfWindowController.captureViewports()` at the [§4](../../../../specs/application-state.md#cursor-and-scroll-capture) moments the front-end owns ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#the-per-tab-extras)).
- The coordinator gives the store the focused window by `TabFocusSeam`'s rule ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#the-focused-window)).
- A window's ID is its native tab group's, which `TabGroupIds` keeps by the group object ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#a-windows-id-is-its-tab-groups)).
- Unless its session's server restored it, a launch restore hands core the saved tab through `seed_tab` and `restore_panes` ([Restoring a saved tab](../../../../specs/pane-model.md#restoring-a-saved-tab), [why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#the-per-tab-extras)).

## Opening folders and files

- Every Open Folder reaches `AppDelegate.openFolder`, and every Open Remote Folder `openRemoteFolder`; a fill replaces the empty tab rather than changing its directory ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#opening-a-folder)).
- A request or window command from `wolf`, or a Finder open, waits in `AppDelegate`'s one queue until the launch restore is in place, then runs in arrival order ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#opening-files-from-outside-wolf)).
- A command is answered after a snapshot, a `close-tab` its Neovim checks at that tab's teardown, and a `new-` command or a request naming another machine once its broker answers, landing as Open Remote Folder does, so later items may run first ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#window-and-tab-commands)).
- A new window takes its size from the stacking order's first window, never the key window, and cascades from it ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#new-windows)).

## Sessions

- Folder tabs attach to session servers unless the bundle has no `bin/wolf`, and every other tab's core runs in a session server inside the app ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#modes)).
- A wake first acts on `AttachSeam.wakeAction`: an ended session closes its tab unasked, and a lost connection replaces the tab on the same session, else offers Start Again ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#ended-or-lost)).
- Launch attaches folder tabs one at a time before any window shows, and restarts those of another version one at a time once the windows show ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#launch-reattaches-one-tab-at-a-time)). Open Folder reads the project state before it opens a session ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#open-folder-reads-the-project-state-first)).
- A route whose attach meets a session of another version restarts it through `restartSession` and runs again once, and its prompt's window closing before the person answers is Cancel ([Versions](../../../../specs/sessions.md#versions), [why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#a-session-of-another-version)).
- Open Folder, a request from outside Wolf and the launch's directory check count only the tabs of their path's machine ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#tabs-of-another-machine)).
- A tab paints its session at the driver's sizes, clipped or padded, and claims the driver as `TabFocusSeam.claimant` gives ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#the-driver)).

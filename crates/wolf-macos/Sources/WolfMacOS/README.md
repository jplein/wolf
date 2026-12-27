# wolf-macos/Sources/WolfMacOS

The AppKit application: windows, views, menus, and `AppDelegate`, the coordinator of launch and restore, the live tabs, the window state and the menus' actions. It holds only what needs a window; the decisions it acts on live in the pure [`WolfKeyMap/`](../WolfKeyMap/README.md) seam.

[`WolfMacOSTests`](../../Tests/WolfMacOSTests/README.md) tests this module offscreen and lists what only a person checks. The rationale for the decisions below is in [WolfMacOS's decisions](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md), which links its parts.

## Layout

Its subdirectories are folders of this module, not modules.

- `AppMenu` and `CommandDispatcher` follow [the command lifecycle](../../../../specs/command-lifecycle.md).
- `AppDelegate.menuNeedsUpdate` sets Toggle Edit in Place's checkmark as the View menu opens, and `validateMenuItem` never reads it ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-toggle-edit-in-place-checkmark)).
- [`Pickers/`](Pickers/README.md) holds the overlays a tab opens over its editor.

## Tabs and threads

- A tab's teardown shuts its `TabCore`'s core down, or on a session detaches ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-neovim-per-tab)).
- Everything here runs on the main thread, every `WolfCoreHandle` call included, so `WindowRegistry` and `FrameMetrics` take no lock. A wake callback, which [defers](../../../wolf-ffi/src/README.md#wakes) to the main queue, and a call that can wait past a frame run off it, but not launch's calls or a tab's attach, and a per-core wake resolves its token through `WindowRegistry` and does nothing once its tab has closed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#threading)).
- Tab focus and the stacking order follow the main window, not the key one ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#tab-focus-follows-the-main-window)).

## Closing tabs and windows

- A tab on a session closes unasked ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#a-tab-on-a-session-detaches)); the rest is for a tab whose Neovim ends with it.
- Close Tab dispatches `performClose(_:)`, whose `windowShouldClose(_:)` asks through `TabCloseGate`, and a drained `close_tab` arrives confirmed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-tab-asks-its-neovim)).
- Close Window and Quit ask every such tab they would close, and Close Window then closes the tab group with `close()` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-window-and-quitting-ask-every-tab)).

## The editor area

- `PaneContainerView` is a flat view that paints every pane itself, never a tree of nested split views ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-flat-pane-view-not-nested-split-views)).
- The view paints the layout core's [pane model](../../../../specs/pane-model.md) publishes and sends core every layout operation, keeping no pane state; an operation outside a render wake reads the layout again through `applyLayout()`, and a divider or drawer-edge drag floors each side by `DividerDragSeam` and `DrawerLayout.draggedWeight` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-view-renders-cores-layout)).
- A new per-window map is cleared in `resetAfterRestart()`, or it survives a crash-restart.
- A new input to `draw` joins `PanePaintKey` or `ViewPaintKey`, or a render wake leaves it stale on screen ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#what-a-render-wake-repaints)).
- A painter fills a whole row's backgrounds before it draws the row's glyphs ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#nerd-font-icons)), and a drawing subview of `PaneContainerView` clips to its bounds ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-terminal-panes.md#terminal-panes)).
- A terminal view or a preview web view a [zoom](../../../../specs/pane-model.md#zoom) hides is kept with `isHidden` set, never removed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#zoom-pane)).
- A click focuses a pane only through `focusClickedPane` ([Focus](../../../../specs/pane-model.md#focus), [why](../../../../notes/wolf-core/pane-model.md#a-focus-request-ends-on-its-answer)).
- A pane drag starts from a left press that `may_drag_pane` allows, on a pane's title strip or with Command anywhere in it, but never on its scrollbar's strip or a theme label, moved past `PaneDragSeam.threshold` ([Moving a pane](../../../../specs/pane-model.md#moving-a-pane)). The view holds the press back until then, and delivers it as a click when the button comes up short, so no mouse event of a drag, a wheel's or another button's included, reaches Neovim or a terminal ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-pane-drag)).
- Once a press becomes a drag, its ghost, a `PaneDragGhostView` copy of the dragged pane's title strip at `PaneDragSeam.ghostOpacity`, follows the pointer where `PaneDragSeam.ghost` places it, clipped to the pane area and hidden outside the window, takes no mouse event, and goes at a drop, Escape, a release over no target or a crash-restart.
- The title strip of a pane showing a page ends in its theme's display name and a chevron, which `WolfKeyMap`'s `PreviewThemeLabel` places and the file name gives way to. A left press on either opens an `NSMenu` of core's themes under the label through `presentThemeMenu`, the pane's checked, and focuses no pane; an item sets that pane's theme through `pane_set_theme` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-theme-label.md#the-theme-label)).
- A pane's scrollbar is a control, measured in an editor window's [screen rows](../../../../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll) or a terminal's scrollback rows. A press or the pointer's motion on its strip at the pane's right edge, and a drag of its thumb, is the bar's: it focuses no pane and never reaches Neovim or a terminal as a mouse event ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-scrollbar.md#the-scrollbar-is-a-control)).
- A refused or failed user action says why through `PaneContainerView.refuse(_:)`, and a programming error or diagnostic through `NSLog` alone.

## Terminal panes

- A terminal pane's content is painted by its own `TerminalPaneView`, a subview of `PaneContainerView`, which still paints the pane's statusbar and scrollbar ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-terminal-panes.md#terminal-panes)).
- A terminal pane's keys go through the input method, and an editor pane's never do ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input)).

## Previews

- A preview's web view follows [Preview trust](../../../../specs/preview-trust.md).
- `WolfKeyMap`'s `PageHostSeam`, `PreviewScrollSeam` and `PreviewCopySeam`, `PaneContainerView+Preview.swift`, `PreviewScrollStateHandler` and `PreviewNavigationDelegate` share a model of how a document reaches its web view; read [it](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view) before changing any of them.
- An edit pane that edits in place hosts its page through the preview's code, so every rule here for a preview's web view holds for it. A behaviour that differs by kind of page is a `PageHostSeam.Kind` answer, never a copy of the hosting ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#one-hosting-for-both-kinds-of-page)).
- An edit-in-place page gives the keyboard back to `PaneContainerView` after a click's focus and at every wake ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-keyboard)).
- An edit-in-place page shows its window's frames, each new body by core's patch where the page takes one, and core's match string as [Presenting frames](../../../../specs/edit-in-place.md#presenting-frames) says ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-active-range)), and `syncGridSizes` leaves its pane's grid alone ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-pages-grid)).
- An edit-in-place page's view goes to core as [The slice](../../../../specs/edit-in-place.md#the-slice) says, its scroll posted at once to `PageScrollHandler`, never through the scroll-state report ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-pages-view)), and its presses as [Clicks](../../../../specs/edit-in-place.md#clicks) says ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-press-on-the-page)).
- A view placed by a cell of an edit-in-place page's grid, a completion popup included, goes through `PagePresentationSeam.CellAnchor` to the box the page's [`cell()`](../../../../specs/edit-in-place-page.md#the-cell) answers ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-cell-of-the-page)).
- A preview's web view spans its pane below the statusbar strip, and its page caps its own content ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width)).
- A page's root style carries the editor's cells as `wolf_ffi_editor_cell_properties` writes them for its pane's theme, and `applyMetrics` sends it at once ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-theme-label.md#a-page-follows-the-editors-cells)).
- A preview's web view never accepts first responder, and a click in it gives every key to `PaneContainerView`, as one in an editor pane does; a responder between that web view and the window passes every command it does not handle on to `super` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#keys-over-a-preview)).
- A preview's web view is a `PreviewWebView`, which hands its container a press that arms a pane drag and takes back one that turns out a click ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-pane-drag)).

## Overlays and chrome

- Terminal and preview web views go below `PaneContainerView.overlayFloor`, a pane drag's ghost directly below it with the drop target's fill under the ghost, and the empty state below the toast ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-empty-state-below-the-toast)).
- A view whose layer takes a dynamic system colour re-resolves it in `viewDidChangeEffectiveAppearance()`, inside `performAsCurrentDrawingAppearance`.
- No window or view sets its own `appearance`: each inherits the `NSApp.appearance` that `AppDelegate` forces from Wolf's resolved appearance ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-titlebar)).
- Only `MainWindow` sets the toolbar's sidebar control selection, through `SidebarToolbarSeam` ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-toolbar)).
- The sidebar's file tree, `Sidebar/FileTreeView.swift`, lists the files [Project files](../../../../specs/project-files.md) defines, the set the file picker lists, and hides no name for its leading period.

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

- A wake first acts on `AttachSeam.wakeAction`, which closes the tab of an ended session and reattaches or offers Start Again for a lost one ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#ended-or-lost)).
- Launch attaches folder tabs one at a time before any window shows ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#launch-reattaches-one-tab-at-a-time)). Open Folder reads the project state before it opens a session ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#open-folder-reads-the-project-state-first)).
- A route whose attach meets a session of another version restarts it through `restartSession`, as [Versions](../../../../specs/sessions.md#versions) says, and its prompt's window closing before the person answers is Cancel ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#a-session-of-another-version)).
- Open Folder, a request from outside Wolf and the launch's directory check count only the tabs of their path's machine ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#tabs-of-another-machine)).
- A tab claims the [driver](../../../../specs/sessions.md#the-driver) as `TabFocusSeam.claimant` gives ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#the-driver)).

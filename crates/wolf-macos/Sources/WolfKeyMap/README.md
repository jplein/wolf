# wolf-macos/Sources/WolfKeyMap

The pure seam: Foundation plus the generated swift-bridge glue, with no AppKit, so its decisions are unit-testable with no window server ([the testing posture](../../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture)).

When you add behavior to wolf-macos, the decision belongs here and the wiring belongs in [`WolfMacOS/`](../WolfMacOS/README.md): a decision left inside a view class is a decision with no test. Coverage lives in [`Tests/WolfKeyMapTests/`](../../Tests/WolfKeyMapTests/README.md), and the rationale for the decisions below in [WolfKeyMap's decisions](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md).

## Layout

The subdirectories are folders of this module, not modules of their own, and this README covers them. Each type's doc comment carries its contract.

- `Persistence/` holds the decisions behind the window state of [application-state.md](../../../../specs/application-state.md): which windows a commit names and when, how a saved tab no core holds encodes, how windows, tabs and layouts restore, and Open Folder's step. Each tab's core captures its own tab.
- `Render/` holds what a render wake repaints of an editor pane, how a grid row decodes into paint, and the per-core wake coalescing. The reasons that span it and WolfMacOS's views are [what a render wake repaints](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#what-a-render-wake-repaints).
- `Sidebar/` holds the rules of the file-tree and search panels, the View menu's sidebar checkmarks and the toolbar's sidebar control.
- `Terminal/` holds a terminal pane's cell styles, damage, sizing, pointer mapping and input routing, and the terminal pickers' rows and Rename Terminal's target. The reasons that span it and [WolfMacOS's terminal views](../WolfMacOS/README.md#terminal-panes) are [the terminal-panes decisions](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-terminal-panes.md#terminal-panes).

## Conventions

- `wolf_key_map` in [`../../BUILD.bazel`](../../BUILD.bazel) lists this module's sources one by one, subdirectories included, so a new file joins its `srcs`. A file left out compiles into nothing, and a test of it fails to build with its type not in scope.
- Pane geometry is `Double` and the `Rect` of `PaneLayout.swift`, never `CGFloat` or `CGRect`. Only the window-state seams under `Persistence/` import CoreGraphics, for a window's frame.
- A seam takes the home directory, a directory check, a privileged step or a scheduled run as a value or a closure, so a test passes a value or runs the closure by hand.
- A mirror of a `wolf-ffi` discriminant module is an enum conforming to `BridgeDiscriminant`, never a constant: one case per constant, named its lowerCamelCase, whose raw value is the constant's value. `BridgeDiscriminantTests` checks every mirror against its module ([Discriminants](../../../wolf-ffi/src/README.md#discriminants)).

  `CommandKind`, by [the command lifecycle](../../../../specs/command-lifecycle.md#4-face-b--the-native-discriminant), has no raw values: its values are in `init?(ffi:)` and `ffi`. A `switch` over a mirror has no `default`, so a new case fails to compile until it is classified.

- A decoder of a bridged value fails closed: a value no case of its mirror holds is reported through `UnknownDiscriminant`, which logs each distinct line once, and decodes to the safe answer the decoder's doc names. For Close Tab's answer that is `.refused`, which keeps the tab ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#decoders-fail-closed)).
- A seam whose result reaches `PaneGeometry` or an `Int` conversion, as `CellMetricsMath`, `EditorInset`, `DrawerLayout` and `StatusbarLayout` do, collapses a non-finite input to zero, or floors it, rather than pass it on ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#non-finite-inputs)).
- A seam that ports a wolf-gnome counterpart keeps its rule ([the pure seams](../../../../notes/crates-wolf-gnome-decisions.md#the-pure-seams)), so a change to the rule changes both. The Swift file, or the README of the counterpart's directory, as [wolf-gnome's ports list](../../../wolf-gnome/src/README.md#ports-of-wolfkeymap-seams), names the pair, but for `CellMetricsMath` and `cell_metrics_math.rs`, `ScrollAccumulator` and `mouse.rs`, and `CloseTabSeam` and `tabs_ui::close_page_now`.

## Keys and commands

- `KeyMap` keeps the Shift contract that [the input events](../../../../specs/architecture.md#input-events-front-end--core) and wolf-core's `input.rs` state.
- `CommandKind` follows [the command lifecycle](../../../../specs/command-lifecycle.md), and a new command adds its case, its `init?(ffi:)` arm and its `ffi` arm by [its checklist](../../../../specs/command-lifecycle.md#8-checklist-adding-a-new-command).
- `PaletteSeam.isPaletteTrigger` and `ShortcutSeam.isNewWindowTrigger` are dormant: a menu item's key equivalent preempts `keyDown`, so nothing calls them. They stay, pinned by their tests, and are not dead code to delete ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#the-dormant-chord-predicates)). `isNewWindowTrigger` holds for ⇧⌘N as well as ⌘N, so wired as it is it would not tell New from New Window.

## Panes and geometry

- `PaneLayout` is the tree core's [pane model](../../../../specs/pane-model.md) publishes, decoded from the bridge's columns, and its pixel geometry; it changes no tree. The drawer is outside it, and `DrawerLayout` splits the pane area between the tree and the drawer ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#the-drawer-is-outside-the-pane-tree)).
- `PaneGeometry`'s column cap places everything a pane paints: its grid at `paintOffsetX`, its statusbar text through `StatusbarTextSpan`, the occlusion test, and a page through `PreviewWidthSeam`. Each rests on the cap `PaneContainerView.geometry(for:fullWidth:)` applies to `gridRect(ofPane:)`, so they change together ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#one-column-cap-places-a-panes-content)).
- `PreviewThemeLabel` places a pane's theme label and chevron at the right end of its strip's text span, the file name giving way first, and decides what a press on the strip lands on.
- `ScrollbarGeometry` projects a window's screen rows onto its pane's scrollbar and decides what a press on the bar and a drag of its thumb ask for. `ScrollbarDrag` paces a drag to one request a frame, the latest row winning, and `ScrollbarFade` decides when an overlay bar shows.
- `PaneModeToolbarSeam` derives what the toolbar's pane mode control shows from the active pane, and its titles repeat the command registry's, which `AppMenu`'s View items repeat on their own, so a renamed command changes all three.
- `PaneDragSeam` decides which press arms a pane drag, when it starts, where its ghost of the title strip lies, and what its release and Escape do. Whether a pane may be dragged and where it drops are core's `may_drag_pane` and `drop_target`, which the view asks and passes in ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#a-pane-drag-holds-its-press)).

## Rendering and wakes

- `PickerRefreshCoalescer` is a throttle, never a debounce: a request never pushes back the armed fire ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#a-throttle-not-a-debounce)). `WakeCoalescer` waits no time at all, because its wake is the frame.
- Recording a frame-time sample never changes what is painted ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#frame-time-instrumentation)).

## Previews

- `PageHostSeam` decides which windows host a rendered page, a preview's or that of an edit pane that edits in place, and of which document. A window in both of core's rows hosts the preview ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#one-hosting-for-both-kinds-of-page)).
- `PageHostSeam` also decides what each kind of page lets through: the keyboard while its web view is first responder, a wheel or a press to Neovim ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-wheel-and-the-synthetic-scrollbar)), a clicked local file to `preview_file`, and a link clicked with Option to be followed ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-clicked-local-link)).
- `PagePresentationSeam` decides when an edit-in-place page is presented its window's frame and with which body, whether its pane is focused, when the page is asked the grid that fits it and what its pane's grid is sent, when it is asked its view and which answer goes to core, and when it is handed core's match string, and gives the scripts. Core builds each presentation and string, and the seam reads no cell, as [Active range](../../../../specs/edit-in-place-page.md#active-range) says.
- `PagePresentationSeam` also decides where a menu anchored to a cell of the presented grid opens and which of the page's answers for that cell it holds, and which of the presses, drags and releases an edit-in-place page posts asks its `hit()` next.
- `PreviewLinkSeam` decodes core's classification of a clicked link, failing closed on one it cannot read, and decides only a declined file's fate; `PreviewSeam.AppLoads` holds every admission of a navigation that is not a link, so `PreviewNavigationDelegate` stays glue that dispatches their answers.
- `PaneOcclusion`'s containment tolerance is exactly zero, and no epsilon may be added ([why](../../../../notes/crates/wolf-macos/Sources/WolfKeyMap/PaneOcclusion.swift.md#why-the-tolerance-is-zero)).
- A string a preview script interpolates goes through `PreviewLinkSeam.jsonEscape`, never raw, but for core's presentation, JSON that `PagePresentationSeam` writes in unchanged as the JavaScript expression it is ([The presentation](../../../../specs/edit-in-place-page.md#the-presentation)). `PreviewScrollSeam` interpolates only numbers and has no escaper ([why](../../../../notes/crates/wolf-macos/Sources/WolfKeyMap/PreviewScrollSeam.swift.md#no-json-escaper)).
- `PreviewScrollSeam` and `PreviewCopySeam` share a model of how a document reaches its web view with WolfMacOS's preview code; read [it](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view) before changing either seam's scripts.

## Tabs and recovery

- Tab focus follows the main window, not the key one ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#tab-focus-follows-the-main-window)).
- `LivenessSeam` drains a tab's queued commands in every liveness state ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#commands-drain-in-every-liveness-state)).
- How a tab, a window and the app close is [WolfMacOS's](../WolfMacOS/README.md#closing-tabs-and-windows), which `CloseTabSeam` and `WindowCloseSeam` decide.

## The window state

- `PaneLayoutCodec`'s post-order token stream is the order [wolf-ffi's app-state builder](../../../wolf-ffi/src/README.md#application-state) replays, so neither side changes it alone. It encodes only a saved tab the front-end builds, never live state or a tab the store read.
- `SessionSeam.windowState` names each live tab by its core's tab ID, `WindowStateCodec.Tab.core`, since the core posts its own tab.
- A saved tab the store read that no core holds, such as a launch's orphan, is carried as `WindowStateCodec.Tab.loaded`, the bridge tab it was read as, and written whole, never rebuilt from `RestoreSeam.SavedTab`, which holds no terminal's number or name ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#a-tab-the-store-read-is-written-as-read)).
- A saved tab is restored by core, through `WolfCoreHandle.restore_panes`, which renders its layout-rebuild document in Rust, never in Swift ([why](../../../../notes/wolf-core/layout-and-state.md#the-rebuild-layout-wire-format)).

## The sidebar

- A file-tree row's accent follows its current-buffer flag alone, never its selection, by `SidebarRowStyle` ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#the-current-buffer-mark-is-the-labels-colour)).
- `SidebarToolbarSeam`'s tooltips spell out the shortcuts and its labels repeat the View menu's titles, which `AppMenu` sets on its own, so a rebound shortcut or a renamed item changes both.
- The search panel seeds its case toggle from Neovim's `:ignorecase` once, when it is first shown, and never writes it back, so the panel cannot change the editor's option.

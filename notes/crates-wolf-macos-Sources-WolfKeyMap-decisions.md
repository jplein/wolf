# wolf-macos/Sources/WolfKeyMap decisions

Last verified at commit `50d0ae1b0162cc8d26a226827dfc965f88525a0c`.

The rationale behind the decisions of [`crates/wolf-macos/Sources/WolfKeyMap/README.md`](../crates/wolf-macos/Sources/WolfKeyMap/README.md).

## Non-finite inputs

A non-finite value that reaches an `Int` conversion traps and aborts the app: a zero or NaN cell height in `PaneContainerView`'s global grid size, or a non-finite size or origin in `PaneGeometry`'s init or `cellAt`. So `CellMetricsMath`, `EditorInset`, `DrawerLayout` and `StatusbarLayout` stop such a value at the seam, and a guard tests `isFinite` as well as `> 0`, because `+inf` passes a bare `> 0`. A zero-height statusbar strip leaves a usable pane, where an infinite one leaves no grid at all.

## Decoders fail closed

A value no case of a mirror holds reaches a decoder only when the mirror is out of step with Rust, which `BridgeDiscriminantTests` exists to stop. The decoder cannot know what such a value means, so it takes the answer that loses nothing. Close Tab's answer is `.refused`, which keeps the tab, rather than `.noAnswer`, which closes it unchecked; the answer to Close Window's and Quit's silent ask is `.unsaved`, so they refuse and show the tab; and a command, palette row or layout intent decodes to `nil` and is skipped.

Liveness decodes to `.alive`, though that reads as the permissive answer. Every permissive branch keyed on liveness, the unchecked close and the automatic restart, needs a reading other than `.alive`, so `.alive` keeps the tab's Neovim asked before a close and leaves it running.

Underline and width are decoded per cell on every paint, so a skewed build would log once per cell per paint. So `UnknownDiscriminant.sink` passes each distinct line to `NSLog` once, and a test swaps the sink to read every report.

## The dormant chord predicates

Command+P and Command+N are key equivalents of menu items, which AppKit matches before `keyDown`, so the menu items are the triggers. `PaletteSeam.isPaletteTrigger` and `ShortcutSeam.isNewWindowTrigger` are kept, and pinned by `PaletteSeamTests` and `ShortcutSeamTests`, so the palette and new-window chords keep the shape of `PickerSeam.isPickerTrigger`, which `PaneContainerView.keyDown` calls.

## The drawer is outside the pane tree

Core's pane model holds the drawer outside its tree ([Focus](../specs/pane-model.md#focus)), as wolf-gnome renders it, so the published tree's geometry tiles the editor area alone. The drawer therefore has a geometry seam of its own, `DrawerLayout`, which splits the pane area between the tree and the drawer.

## One column cap places a pane's content

`PaneGeometry` caps a wide pane's grid and centres it, offsetting it by `paintOffsetX`. The statusbar text, the occlusion test and a hosted page take their left edge from the same capped grid rect; computed from another rect, the text, the grid and the page stop lining up. A page centres its content through its root style rather than its frame, which `PreviewWidthSeamTests` holds against that rect.

## A throttle, not a debounce

`PickerRefreshCoalescer` arms one trailing fire and drops the requests that arrive before it. A debounce would push the fire back on every request, so a steady stream of wakes, such as a long file traversal sends, would starve `perform` until the stream stopped.

## Frame-time instrumentation

Recording a frame-time sample never changes what is painted, and with `WOLF_FRAME_STATS` unset the cost at each call site is one `Bool` test. [Frame-time instrumentation](../build.md#frame-time-instrumentation) gives the variables, and [Measuring frame times](build-recipes.md#macos) the capture path.

`bazel run //crates/wolf-macos:WolfRelease` launches the app with the environment passed through too, since the rules_apple runner invokes the inner binary as a direct child, but it is a poor measurement. It unzips a temporary copy to a path that changes every launch, which macOS treats as a different app for TCC prompts and saved window state, and its output interleaves with Bazel's client output.

`wakes/key` in a report is a counter ratio, so it is an upper bound rather than real attribution. `prev.html` times both ways a preview's document is updated, the `loadHTMLString` call and the issue of the in-place `callAsyncJavaScript`, and only their synchronous dispatch, never the WebKit parse, layout or JavaScript it queues. The other buckets' caveats are on `FrameStats.swift`'s doc comments.

## Tab focus follows the main window

A [WolfMacOS](../crates/wolf-macos/Sources/WolfMacOS/README.md) tab is focused while the app is active and the tab's window is main, by [`TabFocusSeam`](../crates/wolf-macos/Sources/WolfKeyMap/TabFocusSeam.swift). Main rather than key, because a picker panel takes key and cannot become main: key-based focus would report a loss and a gain around every picker use, and each gain also rescans the file tree.

## Commands drain in every liveness state

`LivenessSeam.decision` sets `drain` for a stalled or a dead Neovim too, because the drain is how a close or a quit queued just before a crash reaches the window. Without it the command is stranded, and the window stays behind the overlay.

## The current-buffer mark is the label's colour

AppKit tints a selected source-list label only while its row view is emphasized, which takes a key window whose first responder is the outline. The sidebar's outline never becomes first responder, so a selection tint would hold until the first app switch and never return. The mark is therefore the label's own colour, which `SidebarRowStyle.labelColor` gives from the current-buffer flag.

## A tab the store read is written as read

`RestoreSeam.SavedTab` and `SavedPaneNode` project a saved tab for the views, and hold only what the views restore and each edit leaf's mode, which `WindowStateCodec` replays when it writes a tree: no terminal's number or name, and no count of started terminals. Every commit writes a launch's orphan back until a later attach opens it, and a write of its projection would drop those fields, so a restored session would forget its terminals' names and number them again ([application-state §5](../specs/application-state.md#5-restoring-at-launch)).

So the orphan carries the `FfiAppTab` launch read, which holds every field, and `wolf_ffi_app_state_add_loaded_tab` pushes it whole. Mirroring the fields in the projection instead would keep a second model of the saved tab to extend with every field the Rust one gains. GNOME carries its orphans whole too, as `TabEntry::Saved` from `state_seam::unopened_window`.

## A pane drag holds its press

A press that arms a pane drag is held back rather than sent and taken back, because Neovim moves its cursor and a terminal's program acts on a press at once, and none of a drag's events may reach either. A press released short of `PaneDragSeam.threshold` is then delivered with its release, so a click on a title strip, or with Command, does what it does with no drag, at the release rather than the press.

AppKit has no system drag threshold, so the seam names its own, compared along each axis as the drag tracker of Apple's LightTable sample compares its own. Escape cancels a held press or a drag and is taken, so Neovim never sees it; with no drag, Escape is Neovim's.

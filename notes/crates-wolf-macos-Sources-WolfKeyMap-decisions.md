# wolf-macos/Sources/WolfKeyMap decisions

Last verified at commit `64c5d1eaed06a53fce7aaa76c6b9eb98ae596e87`.

The rationale behind the decisions of [`crates/wolf-macos/Sources/WolfKeyMap/README.md`](../crates/wolf-macos/Sources/WolfKeyMap/README.md).

## Non-finite inputs

A non-finite value that reaches an `Int` conversion traps and aborts the app: a zero or NaN cell height in `PaneContainerView`'s global grid size, or a non-finite size or origin in `PaneGeometry`'s init or `cellAt`. So `CellMetricsMath`, `EditorInset`, `DrawerLayout` and `StatusbarLayout` stop such a value at the seam, and a guard tests `isFinite` as well as `> 0`, because `+inf` passes a bare `> 0`. A zero-height statusbar strip leaves a usable pane, where an infinite one leaves no grid at all.

## The dormant chord predicates

Command+P and Command+N are key equivalents of menu items, which AppKit matches before `keyDown`, so the menu items are the triggers. `PaletteSeam.isPaletteTrigger` and `ShortcutSeam.isNewWindowTrigger` are kept, and pinned by `PaletteSeamTests` and `ShortcutSeamTests`, so the palette and new-window chords keep the shape of `PickerSeam.isPickerTrigger`, which `PaneContainerView.keyDown` calls.

## The drawer is outside the pane tree

`PaneTree` is a 1:1 port of wolf-gnome's `layout.rs`, whose tree holds no drawer, so the drawer stays out of it too. So the drawer has a geometry seam of its own, `DrawerLayout`, and a focus move from the drawer cannot resolve through `PaneTree.neighbor`, which `DrawerFocusSeam` bridges.

## One column cap places a pane's content

`PaneGeometry` caps a wide pane's grid and centres it, offsetting it by `paintOffsetX`. The statusbar text, the occlusion test and a preview's page take their left edge from the same capped grid rect; computed from another rect, the text, the grid and the page stop lining up. A preview's page centres its content through its root style rather than its frame, which `PreviewWidthSeamTests` holds against that rect.

## A throttle, not a debounce

`PickerRefreshCoalescer` arms one trailing fire and drops the requests that arrive before it. A debounce would push the fire back on every request, so a steady stream of wakes, such as a long file traversal sends, would starve `perform` until the stream stopped.

## Frame-time instrumentation

Recording a frame-time sample never changes what is painted, and with `WOLF_FRAME_STATS` unset the cost at each call site is one `Bool` test. [Frame-time instrumentation](../build.md#frame-time-instrumentation) gives the variables and the capture path.

`wakes/key` in a report is a counter ratio, so it is an upper bound rather than real attribution. `prev.html` times both ways a preview's document is updated, the `loadHTMLString` call and the issue of the in-place `callAsyncJavaScript`, and only their synchronous dispatch, never the WebKit parse, layout or JavaScript it queues. The other buckets' caveats are on `FrameStats.swift`'s doc comments.

## Tab focus follows the main window

A [WolfMacOS](../crates/wolf-macos/Sources/WolfMacOS/README.md) tab is focused while the app is active and the tab's window is main, by [`TabFocusSeam`](../crates/wolf-macos/Sources/WolfKeyMap/TabFocusSeam.swift). Main rather than key, because a picker panel takes key and cannot become main: key-based focus would report a loss and a gain around every picker use, and each gain also rescans the file tree.

## Commands drain in every liveness state

`LivenessSeam.decision` sets `drain` for a stalled or a dead Neovim too, because the drain is how a close or a quit queued just before a crash reaches the window. Without it the command is stranded, and the window stays behind the overlay.

## The current-buffer mark is the label's colour

AppKit tints a selected source-list label only while its row view is emphasized, which takes a key window whose first responder is the outline. The sidebar's outline never becomes first responder, so a selection tint would hold until the first app switch and never return. The mark is therefore the label's own colour, which `SidebarRowStyle.labelColor` gives from the current-buffer flag.

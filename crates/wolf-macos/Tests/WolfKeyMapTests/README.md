# wolf-macos/Tests/WolfKeyMapTests

XCTest coverage of the pure [`WolfKeyMap`](../../Sources/WolfKeyMap/README.md) seams. No test imports AppKit or starts a Neovim, so the suite runs headlessly, with no window server:

```sh
bazel test //crates/wolf-macos:WolfKeyMapTests
```

## What the tests cover

Each test file's test names, with its doc comments and `MARK` lines where it has them, say what it covers. Together they cover:

- **Keys and commands:** the key translation an `NSEvent`'s fields feed, and which keys go through the dead-key composer; the command registry's decoding; the bridge's discriminant mirrors, checked against wolf-ffi's modules, and the safe answer each decoder gives a value outside its module; the palette's chord and row kinds, and the New Window chord; the command line's composed text and caret; the History menu's rows; and the font-size steps.
- **Panes:** the decoding of the layout core publishes, and its pane rects and dividers; Zoom Pane's geometry; a divider's drag and hit test; the terminal drawer's share of the pane area; a pane's grid size, column cap, insets, cell metrics, statusbar layout and text span, scroll steps and scrollbar; whether a pane is in preview mode; and the picker panel's frame.
- **Rendering and wakes:** which rows and panes a render wake repaints; how a grid row decodes into paint, a glyph's style, and a strikethrough's place and thickness from its face's metrics; the statusbar's text colours, the titlebar's background and the appearance a mode forces; whether a preview covers a pane's grid; the wake and picker-refresh coalescers, a wake's passes, and the frame-time statistics.
- **Terminal panes:** a cell's style and the cursor's; which rows repaint; the terminal's size, its pointer mapping and the pane that sizes it; input routing and focus reports; and the terminal pickers' row titles, query filter and placeholders, and Rename Terminal's target.
- **Previews:** the reload gate, the navigation admission and click-to-focus; the decoding of core's classification of a clicked link; the scroll anchor and the saved scroll; copy; and the page's content box, background and placement.
- **Tabs and windows:** the decisions of Close Tab, Close Window and Quit, a tab's that detaches from its session included; a tab's liveness; what a wake does for a session that ended or a connection that dropped, and the reconnect's delays and limit; End Session's prompt; when a refusal shows in the toast, and the text naming the machines a launch could not reach; tab focus and the tab a change of focus claims its session for; and the title a directory gives, on this machine or another, set again only when it changes.
- **State and opening:** which windows a commit names and when; the launch restore's plan, and the empty state when it opens no saved tab; window frames and the launch decision; stacking order; the pane-layout codec; a save and a restore over a real `wolf.sqlite`; Open Folder's step and a request from outside Wolf, each counting only this machine's tabs; Open Remote Folder's input and a typed path; whether a recent folder opens as Open Folder or as Open Remote Folder; and installing the `wolf` command.
- **The sidebar and the pickers:** the file picker's chord and its icons' cache by file type; the overlay list's selection and restore; the search panel's budget, highlights and toggle seeds; the View menu's checkmarks; a file-tree row's colour; the toolbar control; the file tree's memo and refresh gate; and the session picker's rows and what choosing one does.

## Adding a test file

A new file goes directly in this directory, by [the suites' rule](../README.md#adding-a-test-file). A file-scope function belongs in a helper file, such as `ScratchDirectory.swift`, and no test file defines a helper file's function again; [`shared-helpers`](../../../../tools/lint/README.md#shared_helpers) fails either. Beyond that:

- A test's own files go in a `scratchDirectory(_:)`, under `TEST_TMPDIR`, never in `FileManager.default.temporaryDirectory`, for [the reason WolfMacOSTests gives](../WolfMacOSTests/README.md#what-renders-under-bazel-test); [`macos-test-tmpdir`](../../../../tools/lint/README.md#macos_test_tmpdir) enforces it. `ScratchDirectory.swift` holds it, since this target does not compile `LiveCore.swift`.
- A test passes a seam its home directory, directory check, privileged step or scheduled run as a value or a closure, [as the seams take them](../../Sources/WolfKeyMap/README.md#conventions), and runs a captured closure by hand, so no test waits on a timer or a queue.
- A test that touches the app-state store goes in `WindowStateRoundTripTests.swift`, behind its `StateDirFence`, which points `WOLF_STATE_DIR` at a fresh directory before the store first opens. A lookup through wolf-ffi's builder scratch, as `FileOpenSeamTests.swift` and `OpenFolderSeamTests.swift` make, needs no fence.
- `BridgeDiscriminantTests.swift` checks every Swift mirror of a discriminant module of `crates/wolf-ffi/src/discriminants.rs` against that module over the bridge, and a new mirror joins its list. So a seam's test does not pin a mirror's values again, and a discriminant or flag bit a test passes as input is still a literal. `CommandSeamTests.swift` checks `CommandKind`'s decode against the linked registry the same way.
- A test that probes a decoder with a value outside its module reads `firstUnknownDiscriminant(_:)` from `BridgeTables.swift`, which follows the module, never a fixed literal: a value appended to the module would turn a literal probe into a known value.
- A case that matches a generated script asserts the whole text it expects, never a fragment the script holds elsewhere: `contains("true")` would also match `PreviewCopySeam`'s own `pending = true`.

## Cases shared with wolf-gnome

Each of these Swift files, in this directory unless the bullet names another, shares its cases with a wolf-gnome test, in one vocabulary of ids, bounds and helper names, so the two stay diffable, and a case added to one belongs in the other where the other can hold it. They are copies, never one file both suites read ([why](../../../../notes/crates-wolf-macos-Tests-WolfKeyMapTests-decisions.md#cases-kept-in-step-with-wolf-gnome)).

- `PickerSeamTests.swift`'s `nextSelection` and `restoredIndex` tables, with the tests of [`overlay_list.rs`](../../../wolf-gnome/src/overlays/overlay_list.rs).
- `StatusbarTextTests.swift`, with `statusbar_text_table` in [`statusbar_layout.rs`](../../../wolf-gnome/src/statusbar_layout.rs).
- `PreviewScrollSeamTests.swift`'s `arrives` table, with `a_load_arrives_on_a_first_load_or_a_source_switch` in [`pane_views.rs`](../../../wolf-gnome/tests/pane_views.rs).
- `PaneZoomTests.swift`'s K10, with K10 in [`pane_render.rs`](../../../wolf-gnome/tests/pane_render.rs).
- `TerminalPickerSeamTests.swift`, with [`terminal_picker.rs`](../../../wolf-gnome/tests/terminal_picker.rs).
- `WakePassTests.swift`, with [`wake_pass.rs`](../../../wolf-gnome/tests/wake_pass.rs).
- `WindowCloseSeamTests.swift`, with [`tab_close.rs`](../../../wolf-gnome/tests/tab_close.rs).
- `CloseTabSeamTests.swift`'s M1, with M1 in [`tab_close.rs`](../../../wolf-gnome/tests/tab_close.rs).
- `AttachSeamTests.swift`'s M3, M4 and RT1, `EndSessionSeamTests.swift`, `SessionPickerSeamTests.swift` and `RestartSeamTests.swift`, with [`session_ui.rs`](../../../wolf-gnome/tests/session_ui.rs).
- `SessionSeamTests.swift`'s LR1, with LR1 in [`app_state_seam.rs`](../../../wolf-gnome/tests/app_state_seam.rs).
- `OpenFolderSeamTests.swift`, with [`open_folder.rs`](../../../wolf-gnome/tests/open_folder.rs).
- `FileOpenSeamTests.swift`, with [`open_request.rs`](../../../wolf-gnome/tests/open_request.rs).
- `CwdTitleSeamTests.swift`'s RT2, with [`tab_titles.rs`](../../../wolf-gnome/tests/tab_titles.rs).
- `RestoreSeamTests.swift`'s RT5 and RT8, with [`app_state_seam.rs`](../../../wolf-gnome/tests/app_state_seam.rs).
- `RemoteSeamTests.swift`'s RT6 and RT7 and `RefusalSeamTests.swift`'s RT9, with [`remote_ui.rs`](../../../wolf-gnome/tests/remote_ui.rs).
- `TabFocusSeamTests.swift`'s CL1, with CL1 in [`tab_focus.rs`](../../../wolf-gnome/tests/tab_focus.rs).
- [`StrikethroughPaintTests.swift`](../WolfMacOSTests/StrikethroughPaintTests.swift)'s ST1 and ST2, in WolfMacOSTests, with ST1 and ST2 in [`strikethrough_paint.rs`](../../../wolf-gnome/tests/strikethrough_paint.rs).

## What only a person checks

A seam's wiring into the app is `WolfMacOS`'s: [`WolfMacOSTests/`](../WolfMacOSTests/README.md) drives it where an offscreen window reaches it, and lists [what only a person checks](../WolfMacOSTests/README.md#what-only-a-person-checks). [wolf-ffi's tests](../../../wolf-ffi/tests/README.md) cover the Neovim side of a route, such as `:edit`, a preview or the other pane, against a real Neovim. No test checks these on screen, so they are a person's checks too:

- the app's appearance following the system's while `appearance` is `auto`;
- a dead key composed through `KeyComposer`, though wolf-ffi's `unicode_key` test delivers composed text to Neovim;
- a preview selection copied with ⌘C;
- the statusbar text lining up with a preview's content ([how to check](../../../../notes/crates/wolf-macos/Tests/WolfKeyMapTests/StatusbarTextSpanTests.swift.md#manual-check)).

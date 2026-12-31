# wolf-macos/Tests/WolfKeyMapTests

XCTest coverage of the pure [`WolfKeyMap`](../../Sources/WolfKeyMap/README.md) seams. No test imports AppKit or starts a Neovim, so the suite runs headlessly, with no window server:

```sh
bazel test //crates/wolf-macos:WolfKeyMapTests
```

## What the tests cover

Each test file's test names, with its doc comments and `MARK` lines where it has them, say what it covers. Together they cover:

- **Keys and commands:** the key translation an `NSEvent`'s fields feed, and which keys go through the dead-key composer; the command registry's decoding; the bridge's discriminant mirrors, checked against wolf-ffi's modules, and the safe answer each decoder gives a value outside its module; the palette's chord and row kinds, and the New Window chord; the command line's composed text and caret; the History menu's rows; and the font-size steps and a tab's font scale.
- **Panes:** the decoding of the layout core publishes, and its pane rects and dividers; Zoom Pane's geometry; a divider's drag and hit test; a pane drag's press, threshold, release and Escape, its ghost's place, and its target's decoding; the terminal drawer's share of the pane area; a pane's grid size, column cap, insets, cell metrics, statusbar layout and text span, and scroll steps; its scrollbar's geometry in rows, what a press on it and a thumb drag ask for, a drag's pace, and when an overlay bar shows; whether a pane is in preview mode; and the picker panel's frame.
- **The window toolbar:** the pane mode control's reading of the active pane, its click rule and its segments; and the theme the preview theme control shows and when it is enabled.
- **Rendering and wakes:** which rows and panes a render wake repaints; how a grid row decodes into paint, a glyph's style, and a strikethrough's place and thickness from its face's metrics; the statusbar's text colours, the titlebar's background and the appearance a mode forces; whether a preview covers a pane's grid; the wake and picker-refresh coalescers, a wake's passes, and the frame-time statistics.
- **Terminal panes:** a cell's style and the cursor's; which rows repaint; the terminal's size, its pointer mapping and the pane that sizes it; input routing and focus reports; and the terminal pickers' row titles, query filter and placeholders, and Rename Terminal's target.
- **Pages:** which windows host a page, a preview's or that of an edit pane that edits in place, and what each kind lets through; and an edit-in-place page's presented frames, the match string it is handed, its pane's grid in the page's cells, the asks of its view and of its `hit()` with their scripts, and where a menu anchored to a cell of the page opens; and that every page script wolf-ffi hands a page parses.
- **Previews:** the reload gate, the navigation admission, the load journal and click-to-focus; the decoding of core's classification of a clicked link; the scroll anchor and the saved scroll; copy; and the page's content box at its zoom, the editor's cells, its colours and its placement.
- **Tabs and windows:** the decisions of Close Tab, Close Window and Quit, a tab's that detaches from its session included; a tab's liveness; what a wake does for a session that ended or a connection that dropped, and the reconnect's delays and limit; End Session's prompt; when a refusal shows in the toast, and the text naming the machines a launch could not reach; tab focus and the tab a change of focus claims its session for; and the title a directory gives, on this machine or another, set again only when it changes.
- **State and opening:** which windows a commit names and when; the launch restore's plan, and the empty state when it opens no saved tab; window frames and the launch decision; stacking order; the pane-layout codec; a save and a restore over a real `wolf.sqlite`; Open Folder's step and a request from outside Wolf, each counting only this machine's tabs; Open Remote Folder's input and a typed path; whether a recent folder opens as Open Folder or as Open Remote Folder; and installing the `wolf` command.
- **The sidebar and the pickers:** the file picker's chord and its icons' cache by file type; the overlay list's selection and restore; the search panel's budget, highlights and toggle seeds; the View menu's sidebar checkmarks; a file-tree row's colour; the toolbar control; the file tree's memo and refresh gate; and the session picker's rows and what choosing one does.

## Adding a test file

A new file goes directly in this directory, by [the suites' rule](../README.md#adding-a-test-file). A file-scope function belongs in a helper file, such as `ScratchDirectory.swift`, and no test file defines a helper file's function again; [`shared-helpers`](../../../../tools/lint/README.md#shared_helpers) fails either. Beyond that:

- A test's own files go in a `scratchDirectory(_:)`, under `TEST_TMPDIR`, never in `FileManager.default.temporaryDirectory`, for [the reason WolfMacOSTests gives](../WolfMacOSTests/README.md#what-renders-under-bazel-test); [`macos-test-tmpdir`](../../../../tools/lint/README.md#macos_test_tmpdir) enforces it. `ScratchDirectory.swift` holds it, since this target does not compile `LiveCore.swift`.
- A test passes a seam its home directory, directory check, privileged step or scheduled run as a value or a closure, [as the seams take them](../../Sources/WolfKeyMap/README.md#conventions), and runs a captured closure by hand, so no test waits on a timer or a queue.
- A test that touches the app-state store goes in `WindowStateRoundTripTests.swift`, behind its `StateDirFence`, which points `WOLF_STATE_DIR` at a fresh directory before the store first opens. A lookup through wolf-ffi's builder scratch, as `FileOpenSeamTests.swift` and `OpenFolderSeamTests.swift` make, needs no fence.
- `BridgeDiscriminantTests.swift` checks every Swift mirror of a discriminant module of `crates/wolf-ffi/src/discriminants.rs` against that module over the bridge, and a new mirror joins its list. So a seam's test does not pin a mirror's values again, and a discriminant or flag bit a test passes as input is still a literal. `CommandSeamTests.swift` checks `CommandKind`'s decode against the linked registry the same way.
- A test that probes a decoder with a value outside its module reads `firstUnknownDiscriminant(_:)` from `BridgeTables.swift`, which follows the module, never a fixed literal: a value appended to the module would turn a literal probe into a known value.
- A case that matches a generated script asserts the whole text it expects, never a fragment the script holds elsewhere: `contains("true")` would also match `PreviewCopySeam`'s own `pending = true`.

## What only a person checks

A seam's wiring into the app is `WolfMacOS`'s: [`WolfMacOSTests/`](../WolfMacOSTests/README.md) drives it where an offscreen window reaches it, and lists [what only a person checks](../WolfMacOSTests/README.md#what-only-a-person-checks). [wolf-ffi's tests](../../../wolf-ffi/tests/README.md) cover the Neovim side of a route, such as `:edit`, a preview or the other pane, against a real Neovim. No test checks these on screen, so they are a person's checks too:

- the app's appearance following the system's while `appearance` is `auto`;
- a dead key composed through `KeyComposer`, though wolf-ffi's `unicode_key` test delivers composed text to Neovim;
- a preview selection copied with ⌘C;
- the statusbar text lining up with a preview's content ([how to check](../../../../notes/crates/wolf-macos/Tests/WolfKeyMapTests/StatusbarTextSpanTests.swift.md#manual-check)).

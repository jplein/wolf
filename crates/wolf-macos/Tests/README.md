# wolf-macos/Tests

The XCTest suites of the macOS front-end. [Running the tests](../../../build.md#running-the-tests) has the commands. The rationale for what no test covers is in [the tests' decisions](../../../notes/crates-wolf-macos-Tests-decisions.md).

## What the tests cover

- [`WolfKeyMapTests/`](WolfKeyMapTests/README.md) covers the pure [`WolfKeyMap`](../Sources/WolfKeyMap/README.md) seams.
- [`WolfMacOSTests/`](WolfMacOSTests/README.md) covers what [`WolfMacOS`](../Sources/WolfMacOS/README.md) views draw, rendered offscreen; the stylesheet's rules, the background and the typing path in a preview's loaded page; keys over a preview, through `sendEvent(_:)` and menu dispatch called directly; the toolbar's sidebar control, sent its action; the overlay list's keys, selection and activation, through its field's delegate; and the pane container's mouse handlers for a click, a divider drag, a drawer-edge drag, a pane drag, and a press, a thumb drag and the pointer on a scrollbar.

Key-window routing, AppKit's event routing, menu validation, real clicks and real focus have no automated coverage ([why](../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture)). The bridge is covered by [wolf-ffi's tests](../../wolf-ffi/tests/README.md) and core by [wolf-core's](../../wolf-core/tests/README.md). The drained Ex-command route into `CommandDispatcher`, and a zoom surviving quit and relaunch, are covered against the built bundle only by the [app-launch smoke](../../../build.md#the-app-launch-smoke), which no gate runs.

## Adding a test file

A test of a `WolfKeyMap` seam goes directly in `WolfKeyMapTests/`, and one of a `WolfMacOS` view directly in `WolfMacOSTests/`. Each target's `srcs` in [`../BUILD.bazel`](../BUILD.bazel) globs its directory's `*.swift`, so a new file there compiles and runs with no edit to it, and a file in a subdirectory compiles in neither target. Each suite's README has its other conventions.

## Cases shared with wolf-gnome

Each of these Swift files, in `WolfKeyMapTests/` unless its bullet links one in `WolfMacOSTests/`, shares its cases with a wolf-gnome test, in one vocabulary of ids, bounds and helper names, so the two stay diffable, and a case added to one belongs in the other where the other can hold it. They are copies, never one file both suites read ([why](../../../notes/crates-wolf-macos-Tests-decisions.md#cases-kept-in-step-with-wolf-gnome)).

- `PickerSeamTests.swift`'s `nextSelection` and `restoredIndex` tables, with the tests of [`overlay_list.rs`](../../wolf-gnome/src/overlays/overlay_list.rs).
- `StatusbarTextTests.swift`, with `statusbar_text_table` in [`statusbar_layout.rs`](../../wolf-gnome/src/statusbar_layout.rs).
- `PreviewScrollSeamTests.swift`'s `arrives` table, with `a_load_arrives_on_a_first_load_or_a_source_switch` in [`pane_views.rs`](../../wolf-gnome/tests/pane_views.rs).
- `PaneModeToolbarSeamTests.swift`'s PS1 to PS8, with [`pane_mode_ui.rs`](../../wolf-gnome/tests/pane_mode_ui.rs), whose PS8 names the symbolic icons and no toolbar identifier.
- `PreviewThemeToolbarSeamTests.swift`'s TS1 and TS2, with [`preview_theme_ui.rs`](../../wolf-gnome/tests/preview_theme_ui.rs), which names Manuscript over a list without it where the Swift names `sepia`.
- `PaneZoomTests.swift`'s K10, with K10 in [`pane_render.rs`](../../wolf-gnome/tests/pane_render.rs).
- `FontSizeSeamTests.swift`'s step, bound and clamp cases, with [`font_size_ui.rs`](../../wolf-gnome/tests/font_size_ui.rs).
- `PaneDragSeamTests.swift`'s PD1 to PD9 and PD11 to PD16, with [`pane_drag.rs`](../../wolf-gnome/tests/pane_drag.rs).
- `TerminalPickerSeamTests.swift`, with [`terminal_picker.rs`](../../wolf-gnome/tests/terminal_picker.rs).
- `WakePassTests.swift`, with [`wake_pass.rs`](../../wolf-gnome/tests/wake_pass.rs).
- `WindowCloseSeamTests.swift`, with [`tab_close.rs`](../../wolf-gnome/tests/tab_close.rs).
- `CloseTabSeamTests.swift`'s M1, with M1 in [`tab_close.rs`](../../wolf-gnome/tests/tab_close.rs).
- `AttachSeamTests.swift`'s M3, M4 and RT1, `EndSessionSeamTests.swift`, `SessionPickerSeamTests.swift` and `RestartSeamTests.swift`, with [`session_ui.rs`](../../wolf-gnome/tests/session_ui.rs).
- `SessionSeamTests.swift`'s LR1, with LR1 in [`app_state_seam.rs`](../../wolf-gnome/tests/app_state_seam.rs).
- `OpenFolderSeamTests.swift`, with [`open_folder.rs`](../../wolf-gnome/tests/open_folder.rs).
- `FileOpenSeamTests.swift`, with [`open_request.rs`](../../wolf-gnome/tests/open_request.rs).
- `CwdTitleSeamTests.swift`'s RT2, with [`tab_titles.rs`](../../wolf-gnome/tests/tab_titles.rs).
- `RestoreSeamTests.swift`'s RT5 and RT8, with [`app_state_seam.rs`](../../wolf-gnome/tests/app_state_seam.rs).
- `RemoteSeamTests.swift`'s RT6 and RT7 and `RefusalSeamTests.swift`'s RT9, with [`remote_ui.rs`](../../wolf-gnome/tests/remote_ui.rs).
- `TabFocusSeamTests.swift`'s CL1, with CL1 in [`tab_focus.rs`](../../wolf-gnome/tests/tab_focus.rs).
- [`StrikethroughPaintTests.swift`](WolfMacOSTests/StrikethroughPaintTests.swift)'s ST1 and ST2, with ST1 and ST2 in [`strikethrough_paint.rs`](../../wolf-gnome/tests/strikethrough_paint.rs).

## Unproven on screen

Close Window's and Quit's checks are tested through their [seams](WolfKeyMapTests/WindowCloseSeamTests.swift) alone. The [app-launch smoke](../../../build.md#the-app-launch-smoke) quits clean tabs only, and no test clicks a window's buttons or sees a refusal on screen, so these are a person's checks ([why](../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-window-and-quitting-ask-every-tab)):

- **Shift-Cmd-W on a two-tab window.** With the background tab modified, it selects that tab, shows E37 and closes nothing. With both tabs clean it closes both, and as the last window a relaunch restores both tabs.
- **The red close button on a two-tab window**, which checks that AppKit asks every window of the group. It behaves as Shift-Cmd-W does. A tab's own close button closes that tab alone, after the settle, and refuses when it is modified.
- **Cmd-Q with a modified buffer** in a background or minimized window. That window is raised, the tab selected and E37 shown, and nothing quits; after `:w` it quits. The Dock's Quit, and a logout that Wolf cancels, behave the same.

No test sees which rects a render wake repaints, because an offscreen capture redraws the whole view, so this is a person's check too ([why](../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#what-a-render-wake-repaints)):

- **No stale pixels in an editor pane** after a typed character, a cursor move, a scroll or a `:colorscheme` change, since a wake repaints only what changed.

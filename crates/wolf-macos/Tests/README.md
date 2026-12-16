# wolf-macos/Tests

The XCTest suites of the macOS front-end. [Running the tests](../../../build.md#running-the-tests) has the commands. The rationale for what no test covers is in [the tests' decisions](../../../notes/crates-wolf-macos-Tests-decisions.md).

## What the tests cover

- [`WolfKeyMapTests/`](WolfKeyMapTests/README.md) covers the pure [`WolfKeyMap`](../Sources/WolfKeyMap/README.md) seams.
- [`WolfMacOSTests/`](WolfMacOSTests/README.md) covers what [`WolfMacOS`](../Sources/WolfMacOS/README.md) views draw, rendered offscreen; the stylesheet's rules and the background in a preview's loaded page; key equivalents over a preview, through responder and menu dispatch called directly; the toolbar's sidebar control, sent its action; the overlay list's keys, selection and activation, through its search field's delegate; and the pane container's mouse handlers for a click, a divider drag and a drawer-edge drag.

Key-window routing, event delivery, menu validation, real clicks and real focus have no automated coverage ([why](../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture)). The bridge is covered by [wolf-ffi's tests](../../wolf-ffi/tests/README.md) and core by [wolf-core's](../../wolf-core/tests/README.md). The drained Ex-command route into `CommandDispatcher`, and a zoom surviving quit and relaunch, are covered against the built bundle only by the [app-launch smoke](../../../build.md#the-app-launch-smoke), which no gate runs.

## Adding a test file

A test of a `WolfKeyMap` seam goes directly in `WolfKeyMapTests/`, and one of a `WolfMacOS` view directly in `WolfMacOSTests/`. Each target's `srcs` in [`../BUILD.bazel`](../BUILD.bazel) globs its directory's `*.swift`, so a new file there compiles and runs with no edit to it, and a file in a subdirectory compiles in neither target. Each suite's README has its other conventions.

## Unproven on screen

Close Window's and Quit's checks are tested through their [seams](WolfKeyMapTests/WindowCloseSeamTests.swift) alone. The [app-launch smoke](../../../build.md#the-app-launch-smoke) quits clean tabs only, and no test clicks a window's buttons or sees a refusal on screen, so these are a person's checks ([why](../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-window-and-quitting-ask-every-tab)):

- **Shift-Cmd-W on a two-tab window.** With the background tab modified, it selects that tab, shows E37 and closes nothing. With both tabs clean it closes both, and as the last window a relaunch restores both tabs.
- **The red close button on a two-tab window**, which checks that AppKit asks every window of the group. It behaves as Shift-Cmd-W does. A tab's own close button closes that tab alone, after the settle, and refuses when it is modified.
- **Cmd-Q with a modified buffer** in a background or minimized window. That window is raised, the tab selected and E37 shown, and nothing quits; after `:w` it quits. The Dock's Quit, and a logout that Wolf cancels, behave the same.

No test sees which rects a render wake repaints, because an offscreen capture redraws the whole view, so this is a person's check too ([why](../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#what-a-render-wake-repaints)):

- **No stale pixels in an editor pane** after a typed character, a cursor move, a scroll or a `:colorscheme` change, since a wake repaints only what changed.

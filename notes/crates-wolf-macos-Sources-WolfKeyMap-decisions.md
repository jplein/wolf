# wolf-macos/Sources/WolfKeyMap decisions

Last verified at commit `477967890dc1cca0b8a4dfafc4ecb53e3712badb`.

The rationale behind the decisions of [`crates/wolf-macos/Sources/WolfKeyMap/README.md`](../crates/wolf-macos/Sources/WolfKeyMap/README.md).

## Tab focus follows the main window

A tab is focused while the app is active and the tab's window is main, by [`TabFocusSeam`](../crates/wolf-macos/Sources/WolfKeyMap/README.md#tabfocusseamswift). Main rather than key, because a picker panel takes key and cannot become main: key-based focus would report a loss and a gain around every picker use, and each gain also rescans the file tree.

## Frame-time instrumentation

Recording a frame-time sample never changes what is painted, and with `WOLF_FRAME_STATS` unset the cost at each call site is one `Bool` test. [Frame-time instrumentation](../build.md#frame-time-instrumentation) gives the variables and the capture path.

One caveat when reading a report: `wakes/key` is a counter ratio, so it is an upper bound rather than real attribution. The per-bucket caveats are on `FrameStats.swift`'s doc comments, and what `prev.html` does and does not time is in [its entry](../crates/wolf-macos/Sources/WolfKeyMap/README.md#framestatsswift).

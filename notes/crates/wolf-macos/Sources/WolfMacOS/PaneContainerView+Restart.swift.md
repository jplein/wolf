# `crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Restart.swift`

Last verified at commit `b2c030c763732c2c3826da897995183a18b51c88`.

## Terminal restore

After a crash-restart, terminal sessions are still running but no window shows them. `TabCore.respawnNeovim` reads its tab's terminals with `capturedTerminals()` before the restart, computes the steps with `LivenessSeam.terminalRestore` and hands them over through `requestTerminalRestore`. The view runs them through `queue_bind_terminal` and `toggle_terminal`, both input-pump events, and only from a render wake after `ensureInitialPane` has bound its first pane.

Nothing earlier or blocking is safe, for the two races [When Neovim dies](../../../../../specs/terminal-panes.md#when-neovim-dies) states. Here a blocking bind would overtake the files `TabCore.respawnNeovim` queued, and a bind before the first wake would change the window `pickInitialWindow` gives the first pane.

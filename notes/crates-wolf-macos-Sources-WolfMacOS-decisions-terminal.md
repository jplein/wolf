# wolf-macos/Sources/WolfMacOS decisions: terminal panes

Last verified at commit `22fc7b7d4c4d6f496603cab9524f76a656453206`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern terminal panes and the drawer.

## Terminal panes

[Terminal panes](../specs/terminal-panes.md) owns the contract. These are the macOS choices behind it that reach past one site in `PaneContainerView` and the seams it calls.

A terminal pane's content is painted by its own [`TerminalPaneView`](../crates/wolf-macos/Sources/WolfMacOS/Terminal/TerminalPaneView.swift) subview, so a terminal publish, which shares the render wake, repaints only the rows its session frame's versions name, through `TerminalDamage`: the container damages by Neovim's grid frames, which a publish leaves unchanged. The container still paints the pane's statusbar and scrollbar and never reads its placeholder grid.

Any drawing subview of `PaneContainerView` must clip to its bounds or fill only its bounds: under the SDK's default `clipsToBounds == false` a dirty-rect fill reaches past the view and covers the panes the container painted, so an unclipped terminal pane blanks every Neovim pane beside it.

A terminal pane's keys reach the input method by `TerminalInputSeam`'s rules, and an editor pane's do not ([Text input](crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input)). A terminal's size takes `fullWidth(forWin:)` rather than `fullWidth(forGrid:)`, because the pane's grid may still be pending. `syncTerminalSizes` resends a session's size while its frame shows another, by [Sizing a session](../specs/terminal-panes.md#sizing-a-session), so a program's `DECCOLM` grid lasts only until the next render wake.

`syncTerminalFocus` sets each `TerminalPaneView`'s `focused`, which picks the cursor's shape under [the render contract](../specs/terminal-panes.md#the-render-contract). The painter decides rather than core, because focus belongs to a pane and a frame to a session, and the container knows its active pane at once, where core would learn it a wake late and publish a frame although no cell changed.

A terminal pane's focus loss is what makes core rescan the project ([The file-tree rescan](../specs/terminal-panes.md#the-file-tree-rescan)), so `resetAfterRestart()` ends with `syncTerminalFocus()`, though no terminal view is left: it reports the loss of the session whose pane the restart dropped.

Close Pane's menu item is always enabled, because on the tree's last leaf, even beside the drawer, only Neovim knows whether to close the tab or refuse unsaved changes ([`wolf_close_pane`](../specs/init-lua-contract.md#wolf_close_pane)). `closeActivePane()` and `splitActivePane(_:)` send no `focus_win` of their own: core's pane model queues a focus of the active pane's window first ([Layout operations](../specs/pane-model.md#layout-operations)), so they act on the pane the view shows active even while a focus move is in flight.

A picked file goes through `openPickedFile`, which sends it to `openFile` while the drawer is active, because `open` edits in Neovim's current window, the drawer's ([The drawer](../specs/terminal-panes.md#the-drawer)).

The drawer is outside core's tree, so the container hit-tests its top edge itself and lays it out with `DrawerLayout` at the share core publishes. Core keeps the share across a restart and puts the tab's terminals and drawer back after one ([After a Neovim restart](../specs/pane-model.md#after-a-neovim-restart)), so the view captures nothing for it.

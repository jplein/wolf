# `crates/wolf-macos/Sources/WolfMacOS/PaneContainerView.swift`

Last verified at commit `d916548931831f6174a902563e16a85fbded48b2`.

## Preview scratch grid

The hosting block's maps hold every window that hosts a page: a `WKWebView` subview shows core-rendered HTML over the pane below its statusbar strip. A preview pane's page sits over a blank Neovim scratch grid, and the page of an edit pane that edits in place over its own buffer's grid. Either grid is not painted while the web view fully and opaquely covers it; see `PaneOcclusion` and the `paintsGrid` parameter of `paintPane`.

The skip saves the grid's frame read and the bridge read and decode of every row it would repaint. A preview's scratch grid is blank, its cells a literal `" "` each, which build no `CTLine` and fill nothing ([`GridRowPaint`](../../../../../crates/wolf-macos/Sources/WolfKeyMap/Render/GridRowPaint.swift)).

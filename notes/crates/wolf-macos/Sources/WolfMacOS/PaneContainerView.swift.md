# `crates/wolf-macos/Sources/WolfMacOS/PaneContainerView.swift`

Last verified at commit `d916548931831f6174a902563e16a85fbded48b2`.

## Preview scratch grid

The hosting block's maps hold every window that hosts a page: a `WKWebView` subview shows core-rendered HTML over the pane below its statusbar strip. A preview pane's page sits over the Neovim grid of its scratch, and the page of an edit pane that edits in place over its own buffer's grid. Either grid is not painted while the web view fully and opaquely covers it; see `PaneOcclusion` and the `paintsGrid` parameter of `paintPane`.

The skip saves the grid's frame read and the bridge read and decode of every row it would repaint. Neovim draws a preview's scratch text in its grid ([The text](../../../../../specs/preview-navigation.md#the-text)), so a painted preview grid would also draw a glyph for each cell of that text that is not a space ([`GridRowPaint`](../../../../../crates/wolf-macos/Sources/WolfKeyMap/Render/GridRowPaint.swift)).

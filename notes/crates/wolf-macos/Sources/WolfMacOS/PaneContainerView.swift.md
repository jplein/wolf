# `crates/wolf-macos/Sources/WolfMacOS/PaneContainerView.swift`

Last verified at commit `75d85a8efd9bd1cc56e8521c9a9f3f7ee74dd957`.

## Preview scratch grid

A preview pane is a second pane content kind: a `WKWebView` subview shows core-rendered HTML over the pane below its statusbar strip, backed by a blank nvim scratch grid. That scratch grid is not painted while the web view fully and opaquely covers it; see `PaneOcclusion` and the `paintsGrid` parameter of `paintPane`.

The skip saves the scratch grid's frame read and the bridge read and decode of every row it would repaint. Its blank cells, a literal `" "` each, build no `CTLine` and fill nothing ([`GridRowPaint`](../../../../../crates/wolf-macos/Sources/WolfKeyMap/Render/README.md#gridrowpaintswift)).

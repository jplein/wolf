# wolf-macos/Sources/WolfMacOS decisions: a page's editor cells

Last verified at commit `8fe05185222936453f5d0d385c015d683dddcb96`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern the editor's cells a page reads.

## A page follows the editor's cells

Core writes the declarations that carry the editor's font size and cell height, `editor_cell_properties`, for a theme that reads them alone, so no front-end keeps a list of such themes, and a page in any other theme carries none. The stylesheet's DOM tests rest on that: their pages load in Traditional, so the Manuscript fixture's first run has no cell on its root, as [Tests](../specs/markdown-stylesheet.md#tests) requires.

`applyMetrics` sends each preview's page its root style at once, rather than leaving it to the wake that the grids' resize brings, so a Manuscript page's lines follow the grid's, and a font change that leaves every grid's size in cells unchanged still reaches the page.

# wolf-macos/Sources/WolfMacOS decisions: a page's editor cells and font scale

Last verified at commit `152cf760d604f82ac96903370702096be0feb682`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern the editor's cells a page reads and the font scale it is drawn at.

## A page follows the editor's cells

Core writes the declarations that carry the editor's font size and cell height, `editor_cell_properties`, for a theme that reads them alone, so no front-end keeps a list of such themes, and a page in any other theme carries none. The stylesheet's DOM tests rest on that: their pages load in Traditional, so the Manuscript fixture's first run has no cell on its root, as [Tests](../specs/markdown-stylesheet.md#tests) requires.

`applyMetrics` gives each page its zoom and its root style at once, rather than leaving them to the wake that the grids' resize brings, so a page's text follows the grid's, and a font change that leaves every grid's size in cells unchanged still reaches the page.

Core answers the zoom too, `page_zoom`, for the same reason: a page in Traditional or Modern takes the tab's [font scale](../specs/preview.md#font-size) and one in Manuscript, whose cells follow the font, takes 1, so no front-end lists which. The web view zooms the page, through `pageZoom`, rather than a `zoom` declaration on its root. Under the declaration `WKWebView` answers a box zoomed and a computed length not, so the page logic, which reads both, answers a cell whose width and height are at two scales ([measurements](page-zoom-measurements.md#a-zoom-declaration-on-the-root)).

Under the view's zoom the page reads every length in its own CSS pixels, which the view draws that many times as large, in WebKitGTK's zoom level as in `WKWebView`, so the page logic is unchanged ([measurements](page-zoom-measurements.md#the-web-views-zoom)). Only what crosses between the page and its view converts: the root style's padding and `max-width`, the view's points over the zoom, and a cell's box, the page's pixels times it. A press needs neither, since the page posts its own event's point in its pixels.

The zoom follows the pane's theme at the wake that brings it, as the cells do. So while a tab's scale is not 1, a theme change between Manuscript and another draws the page the pane still shows at the new zoom until the new theme's page replaces it; a curtain over that load would blank the pane instead.

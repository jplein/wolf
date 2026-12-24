# wolf-macos/Sources/WolfMacOS decisions: a preview's theme label

Last verified at commit `052f3775e120b98778cf51b5236500a239fe67fd`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern a preview's theme label and the editor's cells its page reads.

## The theme label

The label and its chevron are painted into the title strip by `paintStatusbar`, never a control subview such as an `NSPopUpButton`: the container is [one flat view](crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-flat-pane-view-not-nested-split-views) that paints every pane, and a drag's ghost copies a strip by painting it again, which would leave a subview out.

`mouseDown` tries the label after the scrollbar and before a pane drag's press, so a press on it, with Command or not, arms no drag, whose held press would come up short as a click and focus the pane. Opening the menu focuses no pane either, so Escape or a click elsewhere leaves everything as it was. An item sets the theme of the pane whose strip was pressed, through `pane_set_theme`, where the Preview Theme commands set the active pane's.

The menu goes through `presentThemeMenu`, which AppKit's `popUp(positioning:at:in:)` fills in the app. With no screen, as in an offscreen test run, a scratch program measured that call raising `NSInternalInconsistencyException` for a nil screen, which ends the process. So a test stands a recorder in, and chooses an item with `performActionForItem(at:)`, which the same kind of program measured firing the item's action with no screen.

The label is regular, in the strip's system font at the file name's size. A scratch program measured the regular and bold system faces sharing their ascender, descender, leading and `NSLayoutManager`'s baseline offset at sizes from 10 to 24 points, so a label drawn from the file name's line top sits on its baseline.

The file name gives way first, and the label shows whole or not at all, since a theme name cut short names no theme and the Preview Theme commands still reach every one. AppKit's tail truncation draws inside the rect it is given, and nothing in a rect of no width, as the same program measured, so the file name never reaches into the gap before the label.

## A page follows the editor's cells

Core writes the declarations that carry the editor's font size and cell height, `editor_cell_properties`, for a theme that reads them alone, so no front-end keeps a list of such themes, and a page in any other theme carries none. The stylesheet's DOM tests rest on that: their pages load in Traditional, so the Manuscript fixture's first run has no cell on its root, as [Tests](../specs/markdown-stylesheet.md#tests) requires.

`applyMetrics` sends each preview's page its root style at once, rather than leaving it to the wake that the grids' resize brings, so a Manuscript page's lines follow the grid's, and a font change that leaves every grid's size in cells unchanged still reaches the page.

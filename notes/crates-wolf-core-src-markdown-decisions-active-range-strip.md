# wolf-core/src/markdown decisions: the strip beside a block's rows

Last verified at commit `9eec66115c77eab608f5f8cb9b7fb6863df19da4`.

A part of [the active range's decisions](crates-wolf-core-src-markdown-decisions-active-range.md): why the rows of a block that paints a background paint it left of the slot, as [The rows](../specs/edit-in-place-page.md#the-rows) says.

## The strip

A code block as previewed paints its background over its padding, left of its text, and its slot starts where that text does ([The slot](../specs/edit-in-place-page.md#the-slot)). So the background its rows paint stops at the text's left edge, short of where the previewed block's reaches. Each row paints the rest itself, out of flow, so the slot's box, its columns and the grid that fits it stay where they stand, and a point in the strip is one beside the slot.

A row takes its last run's `bg`, the colour of its last cell, which on a line shorter than the window is the line's own past its text. The vendored orlando fills every line from a block's opening fence to its closing one out to the window's last column, and a selection from the first column paints the text's cells in `Visual` and leaves those past it in the line's colour ([readings](edit-in-place-measurements-slot.md#a-code-blocks-strip-and-its-line-background)). The first run's colour would carry such a selection into the strip.

The strip is each row's and not the slot's, because a block's rows differ: orlando paints neither the blank line a code block's unit ends with nor any line of an indented block, so one strip beside the slot would paint beside rows that paint nothing.

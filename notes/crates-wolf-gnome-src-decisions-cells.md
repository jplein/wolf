# wolf-gnome/src decisions: cells drawn from code

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md), the rationale behind the decisions of [`crates/wolf-gnome/src/README.md`](../crates/wolf-gnome/src/README.md) that concern the characters drawn from code.

## Cells drawn from code

The hook for [the characters drawn from code](../specs/architecture.md#cells-drawn-from-code) is at the top of `GlyphPainter::draw`, because every painted cell passes there: the grid rows, the terminal rows, the command line, toast and popup that `draw_cells` paints, and both cursors' glyphs. Core's rationale for drawing them at all is [its own](crates-wolf-core-src-decisions.md#cells-drawn-from-code).

The cell's size and underline thickness go to core in `render.rs`'s device units, which this crate takes for pixels under its 96-dpi assumption (`PANGO_DEFAULT_DPI`). The edges snap through the context's own `user_to_device` and back, so they land on device pixels whatever the transform. Each cell's drawing is clipped to its snapped rect, so a diagonal's overshoot cannot leak into a neighbour.

A shaped cell's underline and undercurl are Pango's, laid out over a space in the cell's face, and its strikethrough is a band filled at the face's own strikethrough metrics. Measured on the Linux worker against the pinned pangocairo, Pango 1.57.1: a lone space draws Pango's single underline and its error underline, but a strikethrough drew no pixel over a space, a no-break space, a figure space or U+2800, in DejaVu Sans Mono, iA Writer Mono S and JetBrains Mono. A cell the font draws keeps the Pango-attribute path.

The shapes are not cached: the call runs in process and costs less than the Pango layout it replaces.

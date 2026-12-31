# Decisions of `resources/icons/`

Last verified at commit `a77a92effee7deff2cd6d4bb28aae566a3d04e26`.

The rationale for the decisions in [`resources/icons/README.md`](../resources/icons/README.md).

## Full-bleed masters

macOS Tahoe applies its own squircle mask and shadow on top of the layer image, so transparent margins would show the icon's fill color around the edges and a baked shadow would be double-applied.

## Icon sizes

The icon-theme spec indexes by directory and never re-measures, so an export copied into the wrong hicolor directory passes every existence check and renders soft. That is why the install maps one export per directory, and why the layout test decodes each installed PNG.

## The dark GNOME export

The icon-theme spec indexes by size, scale and context and has no appearance axis at all, and both GNOME exports are full-bleed self-contained round icons carrying their own background plate rather than a recolourable symbolic pair. So a dark set installed under any name would either shadow the light one or add an icon nothing ever looks up.

## The light toolbar icons

The toolbar's artwork comes as one set, drawn for a dark toolbar. The light set is derived from it, never drawn apart: each light file keeps its dark file's shapes and opacities and changes only the colour, so a change to the artwork is one export and one recolour, and the two sets cannot drift apart in shape.

## The symbolic toolbar icons

GTK draws an icon whose name ends in `-symbolic` in the text colour of the widget it is in, so one file follows the header bar's text colour with no dark and light pair. GTK 4.22's parser for an icon found by name fills every shape and draws no stroke, so the preview's eye, a stroked outline in the artwork, carries its stroke's outline as a filled path. The drift check renders both files with librsvg, which draws the artwork's stroke as exported, and compares their coverage.

# Decisions of `resources/icons/`

Last verified at commit `c387ce60d4a194641d655c5d0c540af52f60e883`.

The rationale for the decisions in [`resources/icons/README.md`](../resources/icons/README.md).

## Full-bleed masters

macOS Tahoe applies its own squircle mask and shadow on top of the layer image, so transparent margins would show the icon's fill color around the edges and a baked shadow would be double-applied.

## Icon sizes

The icon-theme spec indexes by directory and never re-measures, so an export copied into the wrong hicolor directory passes every existence check and renders soft. That is why the install maps one export per directory, and why the layout test decodes each installed PNG.

## The dark GNOME export

The icon-theme spec indexes by size, scale and context and has no appearance axis at all, and both GNOME exports are full-bleed self-contained round icons carrying their own background plate rather than a recolourable symbolic pair. So a dark set installed under any name would either shadow the light one or add an icon nothing ever looks up.

# Decisions of `resources/icons/`

Last verified at commit `1bcf11db754dc92d086db3e5bcc7e3fa9dbfe252`.

The rationale for the decisions in [`resources/icons/README.md`](../resources/icons/README.md).

## Full-bleed masters

macOS Tahoe applies its own squircle mask and shadow on top of the layer image, so transparent margins would show the icon's fill color around the edges and a baked shadow would be double-applied.

## Icon sizes

The icon-theme spec indexes by directory and never re-measures, so an export copied into the wrong hicolor directory passes every existence check and renders soft. That is why the install maps one export per directory, and why the layout test decodes each installed PNG.

## The dark GNOME export

The icon-theme spec indexes by size, scale and context and has no appearance axis at all, and both GNOME exports are full-bleed self-contained round icons carrying their own background plate rather than a recolourable symbolic pair. So a dark set installed under any name would either shadow the light one or add an icon nothing ever looks up.

## The light toolbar icons

The toolbar's artwork comes as one set, drawn for a dark toolbar. The light set is derived from it, never drawn apart: each light file keeps its dark file's shapes and opacities and changes only the colour, so a change to the artwork is one export and one recolour, and the two sets cannot drift apart in shape.

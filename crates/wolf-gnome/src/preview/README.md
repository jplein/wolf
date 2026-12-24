# wolf-gnome/src/preview

The Markdown preview's widget-free rulebooks: its gates, statusbar and view settings, a refused link's toast and a fragment's scroll, and the page's content width and colours. [`pane_view/preview.rs`](../pane_view/preview.rs) is the widget glue that carries them out. The body, when it renders and what a clicked link means are core's ([`wolf_core::preview`](../../../wolf-core/src/README.md#preview)). Each file is a top-level module, such as `crate::preview_ui`, declared in `lib.rs` by `#[path]` ([why](../README.md#layout)), and each file's doc comments state its rules.

The rationale for the decisions below is in [the preview's decisions](../../../../notes/crates-wolf-gnome-src-preview-decisions.md).

## Decisions

- A page caps and centres its own content through `preview_width.rs`'s inline style on `<html>`, with a `max-width` only where `editor_inset::grid_rect` would cap an editor's grid ([why](../../../../notes/crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width)). The same style carries the page's colours, as wolf-core's `preview_colour_properties` writes them, and the view takes `Normal`'s background as its own ([Colours](../../../../specs/markdown-stylesheet.md#colours)).
- For a theme that reads them, the same style carries the editor's cells, as wolf-core's `editor_cell_properties` writes them from the font size and cell height the tab's grids paint with ([Manuscript](../../../../specs/markdown-stylesheet.md#manuscript)).
- A clicked link is classified by core's `wolf_core::preview::link`, which macOS reaches too ([Preview trust §4](../../../../specs/preview-trust.md#4-following-a-clicked-link)), and GNOME differs from macOS ([why](../../../../notes/wolf-gnome/following-a-link-in-the-preview.md)): it applies core's `require_gesture`, refusing a launch the navigation's `is_user_gesture()` does not vouch for, and the pane refuses a `file:` link core declines, where macOS edits or reveals it.

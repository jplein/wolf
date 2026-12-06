# wolf-gnome/src/preview

The Markdown preview's widget-free rulebooks: its gates, statusbar and view settings, a clicked link's URIs, the page's content width, and when its render runs. [`pane_view/preview.rs`](../pane_view/preview.rs) is the widget glue that carries them out. Each file is a top-level module, such as `crate::preview_ui`, declared in `lib.rs` by `#[path]` ([why](../README.md#layout)), and each file's doc comments state its rules.

The rationale for the decisions below is in [the preview's decisions](../../../../notes/crates-wolf-gnome-src-preview-decisions.md).

## Decisions

- `preview_coalescer.rs` collapses a typing burst into a render on its first edit, one whenever it has run `PREVIEW_MAX_STALENESS` unrendered and one after it ends, and its three constants live there alone ([why](../../../../notes/crates-wolf-gnome-src-preview-decisions.md#the-preview-renders-budget)). Call its `request` only for a due pane, or a timer stays armed for nothing.
- A page caps and centres its own content through `preview_width.rs`'s inline style on `<html>`, with a `max-width` only where `editor_inset::grid_rect` would cap an editor's grid ([why](../../../../notes/crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width)).
- `preview_link.rs` shares its link policy with the macOS [`PreviewLinkSeam`](../../../wolf-macos/Sources/WolfKeyMap/PreviewLinkSeam.swift) ([Preview trust §5](../../../../specs/preview-trust.md#5-following-a-clicked-link)), and diverges from it twice ([why](../../../../notes/wolf-gnome/following-a-link-in-the-preview.md)): `require_gesture` refuses a launch the navigation's `is_user_gesture()` does not vouch for, and a `file:` link core declines is refused by the pane, where macOS edits or reveals it.

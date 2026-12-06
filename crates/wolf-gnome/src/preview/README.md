# wolf-gnome/src/preview

The Markdown preview's widget-free rulebooks: its gates, statusbar and view settings, a clicked link's URIs, the page's content width, and when its render runs. [`pane_view/preview.rs`](../pane_view/README.md#previewrs) is the widget glue that carries them out. Each file is a top-level module, such as `crate::preview_ui`, declared in [`lib.rs`](../README.md#librs) by `#[path]` ([why](../README.md#files)).

## Files

#### `preview_coalescer.rs`

Purpose: the pure state machine behind the preview's coalesced render; every entry point takes `now`. [The preview's decisions file](../../../../notes/crates-wolf-gnome-src-preview-decisions.md#the-preview-renders-budget) owns the budget, whose three numbers live here alone, and [`pane_view/preview.rs`](../pane_view/README.md#previewrs) the glue. Call `request` only for a due pane, or a timer stays armed for nothing.

**Decisions**

- The leading edge needs both conjuncts, nothing pending and the last render at least `PREVIEW_LEADING_IDLE` old; dropping either renders once per keystroke under steady typing.
- No `cancel`, because the fire re-derives the pane set, the liveness and the document, so there is no wrong content to withdraw.

#### `preview_link.rs`

Purpose: the pure URI rulebook for a link clicked in the preview: what it means (`classify`, over the URI WebKit already resolved against the base), the base URI a document loads against (`file_uri_for`, whose exact form [Following a link in the preview](../../../../notes/wolf-gnome/following-a-link-in-the-preview.md) states), the fragment-scroll script (`scroll_into_view_js`), and a refusal's toast text (`refusal_message`). [`preview_ui.rs`](#preview_uirs) owns the gates and load strategy.

**Decisions**

- Only a `LAUNCH_SCHEMES` scheme answers `OpenExternally`, every other scheme but `file` and `about` is refused, and so is a `file:` authority other than empty or `localhost`: the policy the [macOS seam](../../../wolf-macos/Sources/WolfKeyMap/PreviewLinkSeam.swift) shares ([Preview trust §5](../../../../specs/preview-trust.md#5-following-a-clicked-link)).
- Where it diverges from the macOS seam ([why](../../../../notes/wolf-gnome/following-a-link-in-the-preview.md)): `require_gesture` refuses a launch the navigation's `is_user_gesture()` does not vouch for, and a `file:` link core declines is refused by the pane, where macOS edits or reveals it.
- A linked file's Markdown-ness needs the filesystem, so this module always answers `PreviewFile` and core's gate declines.

#### `preview_ui.rs`

Purpose: the pure rulebook for the preview pane: its gates (`preview_press`, `edit_press`, `may_render`, `preview_file_press`, `browser_press`), how a document reaches the view (`document_update`, `needs_reload`), the pane's status (`preview_status`), the page's scroll report ([why](../../../../notes/wolf-gnome/application-state.md#capture-moments)), which navigations a view admits (`AppLoads`), and the settings every preview view is built with (`preview_settings`). A search result's repoint is [`search_panel.rs`](../sidebar/README.md#search_panelrs)'s gate.

#### `preview_width.rs`

Purpose: the pure root style that caps and centres a preview page (`root_style`, with a `max-width` only where [`editor_inset.rs`](../README.md#editor_insetrs)'s `grid_rect` would cap), the document carrying it on `<html>` (`styled_document`), and the script setting it live (`apply_root_style_js`). [The preview's content width](../../../../notes/crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width) says why the page caps; [`pane_view/preview.rs`](../pane_view/README.md#previewrs) is the glue.

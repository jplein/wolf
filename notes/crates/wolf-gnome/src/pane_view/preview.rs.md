# `crates/wolf-gnome/src/pane_view/preview.rs`

Last verified at commit `c2dc5689178783e8d3ccea3a67d08b43d3cde0cf`.

## Every due pane has a view

`apply_pushed_bodies` records `loaded` even on `load_preview_document`'s no-view early return, which is sound only because every pane that reaches the record already has a web view. The argument rests on these facts:

- `current_load` is written only by `refresh_pane_state`, and a pane is due only when it is `Some`.
- `apply_pushed_bodies` runs only at the end of `refresh_previews`, after `sync_preview_view` over every pane in that same call, and every wake that runs `refresh_pane_state` runs `refresh_previews` later in that wake.
- A pane's widgets are made when `read_layout` reads a layout binding it: on a wake, before that wake's `refresh_pane_state` and `refresh_previews`, or on an operation sent outside a wake, which leaves `current_load` `None` until the next wake. So a pane has a view before it can be due.

Moving any of them records a body that was loaded into nothing, leaving the pane blank until core pushes its next body. A body core no longer holds by the time it is read is skipped and not recorded, since core drops a body only once neither a preview nor an edit-in-place pane shows its buffer, or when Neovim restarts.

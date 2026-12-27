# `crates/wolf-gnome/src/pane_view/preview.rs`

Last verified at commit `e039e7cd4174b688dffc89951892aece6043ded8`.

## Every due pane has a view

`apply_pushed_bodies` records `loaded` even on `load_preview_document`'s no-view early return, which is sound only because every pane that reaches the record already has a web view. The argument rests on these facts:

- `current_load` is written only by `refresh_pane_state`, and a pane is due only when it is `Some`.
- `apply_pushed_bodies` runs in `refresh_previews`, after `sync_preview_view` over every pane in that same call, and each caller of `refresh_pane_state`, a wake or `choose_theme` in `theme_label.rs`, runs `refresh_previews` after it.
- It also runs between wakes, from `catch_up_pushed_bodies` at a load's finish and in a refused navigation's idle callback. Every pane whose `current_load` is `Some` then still has the view its last `sync_preview_view` left it: only `sync_preview_view` removes a view, and `refresh_pane_state`, which precedes it, sets `current_load` to `None` for a pane that hosts no page.
- A pane's widgets are made when `read_layout` reads a layout binding it: on a wake, before that wake's `refresh_pane_state` and `refresh_previews`, or on an operation sent outside a wake, which leaves `current_load` `None` until the next `refresh_pane_state`. So a pane has a view before it can be due.

Moving any of them records a body that was loaded into nothing, leaving the pane blank until core pushes its next body. A body core no longer holds by the time it is read is skipped and not recorded, since core drops a body only once neither a preview nor an edit-in-place pane shows its buffer, or when Neovim restarts.

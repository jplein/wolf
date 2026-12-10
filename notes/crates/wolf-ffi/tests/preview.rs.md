# `crates/wolf-ffi/tests/preview.rs`

Last verified at commit `7e8a36efa53edb0391cf0bbb08fecafbd8c5ea3e`.

## Scroll-sync join

`WolfCoreHandle::previews()` reads each row's cursor through `wolf_core::Snapshot::followed_cursor`, keyed on the row's `source_bufnr`, which answers the source's `markdown_cursors` entry only while an editor pane shows the source, and exposes it as `FfiPreview::source_cursor_line()` and `source_cursor_col()`. No other test witnesses this join: the Lua-to-core half is pinned by `//crates/wolf-core:markdown_cursor`, the editor-pane rule by `//crates/wolf-core:preview_scroll` and the Swift arithmetic by `PreviewScrollSeamTests`, so without this test the join is covered only by compilation.

The contract pinned is the one the front-end consumes. The line is 1-based, matching the `L` of the `wl-{L}-{C}` marker scheme, and the column is a 0-based character column, its `C`. Both describe the row's own source buffer.

## Cursor-unknown sentinel

A preview whose source no editor pane shows, or whose source buffer has never reported a cursor, reads `(0, 0)`, the default `followed_cursor` answers. The front-end gates on that, since `CursorPos.isKnown` is `line > 0`, and refuses to scroll. A sentinel of `1` would make every such preview jump to the top of the document instead of staying put.

`preview_file` reaches that state deterministically. It loads the linked file with a background `bufadd`/`bufload` and binds only the preview scratch into the window, so no normal window shows the source, and neither the cursor autocmds nor the preview's opening reads a cursor for it. The scratch is excluded by the `b:wolf_preview_source` guard. This is why `wolf_preview_file` has no cursor re-emit.

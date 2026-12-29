# The `init.lua` contract

This spec owns the `_G.wolf_*` functions of [`runtime/nvim/init.lua`](../runtime/nvim/init.lua) and the wolf-core call sites that invoke them, in [`nvim.rs`](../crates/wolf-core/src/nvim.rs) and [`input.rs`](../crates/wolf-core/src/input.rs), but for the [on-demand helpers](init-lua-helpers.md), which a spec of their own owns, and the [use stamp](#the-use-stamp) `init.lua` keeps on each buffer. A difference between this file and either side is a bug in one of the two.

How `init.lua` is launched and resolved, and the Decisions and Limitations its entries cite, are in [`runtime/nvim/README.md`](../runtime/nvim/README.md).

## The `_G.wolf_*` contract

### Setup helpers

wolf-core invokes these once after `ui_attach`, in the order `set_up` in [`nvim.rs`](../crates/wolf-core/src/nvim.rs) gives. Each takes core's own RPC channel id, creates a `clear = true` augroup so re-invoking is idempotent, and emits once immediately so startup state is reflected without an event.

None of the notifications below is a redraw frame, so none bumps the snapshot `seq`. Which of them wake the front-end is the condition in [the core↔front-end contract](architecture.md#the-corefront-end-contract). [`redraw/decode.rs`](../crates/wolf-core/src/redraw/decode.rs) holds the decoding rules.

#### `wolf_setup_current_file_tracking(chan)`

Tracks the active buffer. A `BufEnter`/`BufWinEnter`/`BufFilePost`/`FileType` autocmd notifies **`wolf_current_file`** with four positional args: `expand('%:p')` (empty for an unnamed buffer), `vim.bo.filetype`, `is_preview`, and `is_full_width`. Core folds them into `Snapshot.current_file` and its `current_*` siblings. An emit whose four arguments equal the last ones sent sends nothing, `wolf_emit_current_file`'s included, so one `:edit` sends one notification.

A preview scratch pane (carrying `b:wolf_preview_source`) reports `("", "", true, <source buffer's b:wolf_full_width>)`, so core never treats the `Preview: <name>` scratch name as a real file, and the full-width checkmark tracks the document. `FileType` is in the event list so the filetype follows the active buffer even when detection lands after the buffer switch. Exposes `_G.wolf_emit_current_file`.

#### `wolf_setup_window_tracking(chan)`

Reports what every window shows, so the front-end can draw each pane and core can derive a per-pane navigation-history target. Notifies **`wolf_windows`** with one list of tuples `{ win, nvim_buf_get_name(buf), buf, is_drawer, terminal_id, full_width, preview, filetype, in_place }`, one per window of `nvim_list_wins()`.

`BufEnter`/`BufWinEnter`/`BufFilePost`/`FileType`/`WinEnter`/`WinNew`/`WinClosed`/`BufWinLeave` each schedule the emit through `vim.schedule`, so a burst of them sends one notification after the change is done, when a closed window has left `nvim_list_wins()` ([why](../runtime/nvim/README.md#decisions)).

`terminal_id` is the buffer's `b:wolf_terminal_id`, the core terminal session a placeholder shows, or `0`. `is_drawer` is the drawer window's tag `w:wolf_drawer`, set by `wolf_toggle_terminal`, and `full_width` is `vim.b[buf].wolf_full_width == true`. `preview` is `false` unless the buffer carries `b:wolf_preview_source`, and is otherwise `{ source_bufnr, source_abs_path, source_full_width }`: `source_bufnr` is `-1` when the source is unknown, and `source_full_width` is the source buffer's flag, which decides whether the preview renders capped or full-width.

`filetype` is the buffer's `'filetype'`, which the `FileType` event keeps current, since a `:set filetype` fires none of the others. `in_place` is `false` unless the window is one that [`wolf_set_in_place`](edit-in-place.md#which-windows-edit-in-place) last listed, and is otherwise `{ line, char_col }`, the window's cursor as `wolf_markdown_cursor` reads one.

Core applies the list whole, replacing `Snapshot.buffers`, `win_buffers`, `full_width`, `previews` and `in_place` together, so a closed window leaves them all at once. A window whose `preview` is `false` enters `win_buffers`, with `path = nil` when unnamed, and `buffers` when named. A preview window enters `previews` and neither buffer map, which keeps the two disjoint for the history fold. Every window enters `full_width`, where a preview's own flag is unused, since the front-end caps a preview by `source_full_width`.

A window whose `preview` is `false` and whose `in_place` is a cursor also enters `in_place`, with that cursor, when its buffer is named, its `filetype` is `markdown` and its `terminal_id` is `0` ([Edit-in-place pages](preview.md#edit-in-place-pages)). A nameless buffer enters it no more than a preview of one enters `previews`.

**A preview whose `b:wolf_preview_source` is present but empty enters neither `previews` nor `win_buffers`**, so a preview of a genuinely nameless buffer never becomes a preview pane. An unsaved buffer is not that case: [`wolf_new_untitled`](init-lua-helpers.md#wolf_new_untitled) names it `Untitled N.md` first.

It exposes `_G.wolf_emit_windows`, and `_G.wolf_sync_windows`, which emits at once unless suppressed and then blocks on a `wolf_barrier` request that core answers only once that emit is in the snapshot.

#### `wolf_setup_layout(chan)`

Rebinds the window chords and routes the typed quit, close and split commands to report layout intents, because Wolf, not Neovim, owns pane layout. Notifies **`wolf_layout`** with a map keyed by `action`, parsed by [`layout.rs`](../crates/wolf-core/src/layout.rs):

- `{ action = "split", orientation = "h"|"v", from, win }` — nvim splits first, then reports both handles.
- `{ action = "focus_dir", dir = "left"|"right"|"up"|"down", from }` — a pure intent: core's pane model resolves the neighbour and moves focus.
- `{ action = "drawer_open", win }` — from `wolf_toggle_terminal`, through `_G.wolf_emit_drawer`.

The close chords and commands refuse the tab's last pane, the drawer not counting, and report nothing ([why](../runtime/nvim/README.md#decisions)).

It also notifies **`wolf_active_win`** with the current window on `WinEnter`, and **`wolf_command`** with `close_tab` when a quit or Close Pane closes the tab or Close Tab's check passes. Exposes `_G.wolf_do_split`, `wolf_do_close`, `wolf_do_quit`, `wolf_do_focus`, `wolf_emit_drawer`, [`wolf_close_tab`](init-lua-helpers.md#wolf_close_tab) and [`wolf_close_pane`](init-lua-helpers.md#wolf_close_pane). `wolf_do_close(win)` returns whether it closed `win`, and `wolf_do_quit(opts)` whether it closed a window or notified `close_tab` or `wolf_end_session`.

In a session server's Neovim, whose `WOLF_SESSION_SERVER` is `1` ([sessions.md](sessions.md#the-server-process)), `do_quit` closes the tab on its last pane with no unsaved check, since the close detaches the tab and loses nothing. Its `:qa` family notifies **`wolf_end_session`** with whether it was forced, in place of `close_tab`, for the server to end the session.

`_G.wolf_split_pane(orient)`, the split commands' entry, is `wolf_do_split` but in a terminal placeholder, where it notifies **`wolf_terminal_split`** with the session id and `orient` for core to start the session.

Bindings: the `<C-w>` chords, which in Visual mode leave it first; `ZZ` and `ZQ`; a `CmdlineLeave` router onto `:WolfEx`; and `bd` and `bw` onto `:WolfBdelete` and `:WolfBwipeout` ([why](../runtime/nvim/README.md#decisions)). [`wolf_wait_register`](init-lua-helpers.md#wolf_wait_registerpath-id) describes its `wolf --wait` tracking and `:cq`.

#### `wolf_setup_dir_tracking(chan)`

Notifies **`wolf_cwd`** with `getcwd()` on `DirChanged` (pattern `*`, so `:cd`, `:lcd`, and `:tcd` all fire it). One run from inside another autocommand fires it only under [`++nested`](../crates/wolf-gnome/tests/smoke_headless/README.md#smoke-conventions). Core uses it to scope the file MRU by the live working directory.

The one-shot startup emit carries a distinguishing second argument `true`; `DirChanged` emits carry no second argument. Core tracks the flagged launch directory but does not record it in the recent-directories MRU — a passive launch cwd is not a directory the user opened.

#### `wolf_setup_theme_tracking(chan)`

Notifies **`wolf_theme`** with flat scalars, never a table, on `ColorScheme` and on `OptionSet` for `background`: `cursor_fg`, `cursor_bg`, `titlebar_fg`, `titlebar_bg`, `float_fg` and `float_bg`, read from the optional `WolfCursor` and `WolfTitlebar` highlight groups and from `NormalFloat`, then `g:terminal_color_0` to `g:terminal_color_15`, each through `nvim_get_color_by_name`, then the `fg` and `bg` of each group a preview's colours fall back through, then the link label's face, and last `&background`, a string.

A `:set background=…` re-sources a named colorscheme, which fires both events, while Neovim's built-in colorscheme recolors its groups and fires only `OptionSet`. Each integer is a packed `0xRRGGBB` color or `-1` for an unset channel.

The link label's face is `@markup.link.label.markdown_inline`'s `sp`, an integer, then its `bold`, `italic`, `underline`, `undercurl`, `underdouble`, `underdotted`, `underdashed`, `strikethrough` and `reverse`, each a boolean, `false` when the group leaves it unset. Core resolves the link's face from them and the group's colours, as [Colours](markdown-stylesheet.md#colours) gives.

The preview's groups are `@markup.heading.1.markdown` to `@markup.heading.6.markdown`, `@markup.link.label.markdown_inline`, `@markup.raw.markdown_inline`, `OrlandoCodeBlock`, `@markup.raw.block.markdown`, `@markup.quote.markdown`, `WinSeparator` and `StatusLine`, in that order. `init.lua` resolves no fallback between them: core resolves each colour's chain, down to `Normal`'s, as [Colours](markdown-stylesheet.md#colours) gives.

It also notifies on `FileType` for `markdown`, through `vim.schedule`, unless its payload equals the last one it sent, because the vendored orlando defines `OrlandoCodeBlock`'s default link only when it attaches to a markdown buffer. A session server sends its clients this notification as core decoded it, so a change to its payload raises `PROTOCOL_VERSION`.

Groups are read with `link = false`, so a linked group resolves to its target, and a treesitter group the colorscheme does not define to its parent's, as Neovim's highlighter resolves a capture. Neither Wolf group is painted on the grid, so this notification is core's only way to learn them: `WolfCursor` colors the app cursor, `WolfTitlebar` the titlebar background on both front-ends, ahead of `Normal`'s. `NormalFloat` colors the message toast, each unset channel falling back to `Normal`'s ([Theming](architecture.md#theming)).

#### `wolf_setup_commands(chan, commands)`

Registers both user-facing faces of every Wolf command. `commands` is a list of `{ id, ex_command }` pairs core builds from `COMMAND_SPECS` in [`command.rs`](../crates/wolf-core/src/command.rs).

For each pair the helper seeds `package.loaded["wolf"][id]` and creates a `:<ex_command>` user command (`nargs = 0`, `force = true`). Both faces notify **`wolf_command`** with the canonical id. Commands are user-triggered only: no autocmd, no emit on attach.

`close_tab`'s two faces run [`wolf_close_tab`](init-lua-helpers.md#wolf_close_tab) instead, so they notify only once the tab's check passes.

#### `wolf_setup_tabs(chan)`

Notifies **`wolf_tab_cwd`** with `getcwd(-1, 0)` on `DirChanged`: the tab-local directory, falling back to the global one for a tab never `:tcd`'d, which a window's `:lcd` does not move. Core canonicalizes it into `Snapshot.tab_cwd`, the directory a terminal starts in when nothing names another.

The helper also installs the tabpage lockout described under [Decisions](../runtime/nvim/README.md#decisions).

#### `wolf_setup_open_files(chan)`

Backs the crash-restart file restore. Notifies **`wolf_open_files`** with two arguments, `active_path` and `files`, on `BufEnter`/`BufWinEnter`/`BufWritePost`/`BufFilePost`/`WinEnter`, and after a `BufDelete` through `vim.schedule`, because that event fires while the deleted buffer is still listed. Core replaces `Snapshot.open_files` with them, which core reads before a restart and reopens after it.

`files` is Neovim's file-backed buflisted buffer set, with preview scratch, unnamed buffers and every buffer with a `buftype` excluded. `active_path` is the current window's buffer name, empty for an unnamed buffer, a preview scratch or a buffer with a `buftype`. The `buftype` filter keeps a scripted Neovim terminal's `term://` name out of the mirror, since replaying it after a crash would open an empty buffer named after the terminal in its place.

#### `wolf_setup_fs_events(chan)`

Feeds the file-search rescan. Notifies **`wolf_fs_changed`** with `{ event_name, abs_path }`: the buffer events `BufWritePost`/`BufFilePost`/`BufDelete` (file buffers only) carry the changed file's absolute path, and the refocus-edge events `ShellCmdPost`/`FocusGained` carry `""`. Core routes both into the rescan of every live file-search session (see [`files.rs`](../crates/wolf-core/src/files.rs)); only `BufWritePost` is conditional, rescanning only for a path not already listed. There is no initial emit.

It is a dedicated event rather than a reuse of `wolf_open_files`, whose augroup also fires on `BufEnter` and `WinEnter` and would turn every focus change into a rescan. A terminal pane's focus loss forces its rescan in core, through `terminal_focus`, as [the file-tree rescan](terminal-panes.md#the-file-tree-rescan) says.

Both front-ends report a tab's focus through `WolfCore::set_ui_focus`, so `FocusGained` fires on each. Core's filesystem watcher is how external changes reach a session, and these events are its fallback.

#### `wolf_setup_view_tracking()`

Takes no channel id and emits nothing, so no scroll or cursor payload ever crosses the FFI boundary. It keeps an in-nvim `winsaveview()` cache per `(win, buf)` and defines `_G.wolf_switch_buffer` as a closure over it.

#### `wolf_setup_preview(chan)`

Registers the autocmds of the Markdown notifications in one augroup.

Markdown-guarded `TextChanged`/`TextChangedI`/`BufWritePost` autocmds notify **`wolf_markdown_dirty`** with `{ source_bufnr, changedtick }` for a buffer [a page shows](#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent), which core upserts into `Snapshot.markdown_ticks` and joins to a page's buffer to decide when to render it again. `init.lua` never renders Markdown; `wolf_core::markdown` does.

`CursorMoved`/`CursorMovedI`/`BufEnter`/`BufWinEnter` autocmds notify **`wolf_markdown_cursor`** with flat scalars `(source_bufnr, line, char_col, win)` for a buffer [a page shows](#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent): a 1-based `line('.')` and a 0-based `charcol('.') - 1`, a character index so it pairs with the `wl-{L}-{C}` markers with no conversion, read from window `win`. Only the valid markdown buffer of a normal window that is no preview scratch emits, its cursor read from that window ([why](../runtime/nvim/README.md#decisions)).

Core upserts the cursor into `Snapshot.markdown_cursors`, and gives it to the `Snapshot.in_place` entry of `win` when that entry shows `source_bufnr`.

Exposes `_G.wolf_emit_markdown_cursor`.

The helper also sets up [the refit](edit-in-place.md#the-refit) of each window that edits in place, and [the running counts](preview-navigation.md#the-running-counts) of each window that shows a preview's scratch.

#### When `wolf_markdown_dirty` and `wolf_markdown_cursor` are sent

Only for a buffer a page shows: one a window on any tabpage shows the preview scratch of, and one a window that [`wolf_set_in_place`](edit-in-place.md#which-windows-edit-in-place) last listed shows, named and with the `filetype` `markdown`, as the window scan of [`wolf_setup_window_tracking`](#wolf_setup_window_trackingchan) finds them. The autocmds send neither for any other buffer, so typing in a Markdown buffer that neither a preview nor an edit-in-place window shows sends nothing.

When the window scan finds such a buffer that the scan before it did not, it sends that buffer's `wolf_markdown_dirty`, and its `wolf_markdown_cursor` from a normal window showing it if one does, before the `wolf_windows` that reports the page, so the page starts current. `wolf_emit_markdown_cursor(buf)` sends whether or not a page shows `buf`, because its callers call it for a buffer a preview is about to show.

#### When `wolf_search_matches` is sent

[`wolf_setup_preview`](#wolf_setup_previewchan) also notifies **`wolf_search_matches`** with the search matches of each buffer a window that edits in place shows and of each preview scratch a window shows, when they change, those of the pattern typed in a `/` or `?` line while it is open, as [Search matches](page-search.md#search-matches) says.

The helper frames the match a `/` or `?` line entered from such a window would land on, and shows the window whole for a `:` line that [turns it](page-search.md#a-colon-line), as [A search command line](page-search.md#a-search-command-line) says, and follows the rows a `:` line's preview draws in it, as [A preview's rows](page-search.md#a-previews-rows) says.

#### When `wolf_pager` is sent

[`wolf_setup_preview`](#wolf_setup_previewchan) notifies **`wolf_pager`** with flat scalars `(win, buf, line, col, lines, follow, seq, cells, halves, pages, align, to, search, back, land, land_back)` for a window `win` that shows the preview scratch `buf`: the cursor's 1-based line and 0-based byte column, the scratch's line count, the window's [running counts](preview-navigation.md#the-running-counts), and the scalars [A search line](preview-navigation.md#a-search-line) names.

Core keeps the latest of each window in `Snapshot.pagers`, and drops it at a `wolf_windows` report that shows no preview in the window.

It sends one on `CursorMoved` in such a window, on `BufWinEnter` of a scratch in the window it enters, after each key a scratch maps, for a cursor that [`wolf_set_pager_view`](init-lua-helpers.md#wolf_set_pager_viewwin-first_line-first_col-last_line-last_col) moves, at each `SafeState` from the opening of a [search line](preview-navigation.md#a-search-line) that holds the window to the first after it closed, and none that equals the last it sent for the window.

A session server sends its clients this notification as core decoded it, so a change to its payload raises `PROTOCOL_VERSION`.

#### `wolf_setup_terminals(chan)`

A `BufWinEnter` autocmd keeps a terminal in one window, as [Terminal panes](terminal-panes.md#terminal-panes-in-the-pane-tree) gives, for a placeholder shown without [`wolf_terminal_bind`](init-lua-helpers.md#wolf_terminal_bindid-win-split) or [`wolf_toggle_terminal`](init-lua-helpers.md#wolf_toggle_terminalid), such as by `:buffer` with its number. Through `vim.schedule`, every other window showing that placeholder then falls back as under `wolf_terminal_bind`, so the terminal stays in the window it entered last. The guard sends nothing, and it has no initial emit.

It also defines `_G.wolf_open_terminal()`, which notifies **`wolf_terminal_open`** with the current window, and the whole-word `:terminal` abbreviations [the spec](terminal-panes.md#what-goes-away) gives, which call it. The word expands even when arguments follow, so a typed `:terminal <cmd>` fails as Lua and opens nothing, and only a scripted `:terminal` makes a Neovim terminal.

#### `wolf_setup_scroll_rows(chan)`

Counts each window's document in screen rows, as `nvim_win_text_height` counts them: a line as the window wraps it, a closed fold as one row, and every virtual line. Notifies **`wolf_scroll_rows`** with one list of four-element tuples `{ win, total, above, height }`, one per normal window of the current tabpage: the document's rows, the rows above the window's first visible row, a partly scrolled first line's included, and the window's height as `winheight()` reads it. Core replaces `Snapshot.scroll_rows` with the list whole, and a list equal to the last one sent is not sent.

A scroll moves `above` by the rows between the window's old first visible row and its new one, or counts it from the document's start or end when that spans fewer lines, so that no scroll counts the whole document. Every window is followed again once the redraw after a scroll is done, since that redraw can scroll a window back after `WinScrolled` has fired. A window is counted whole once `SCROLL_ROWS_RECOUNT_MS` passes with no further change to its text, its buffer, its text width or an option `SCROLL_ROWS_OPTIONS` names, and keeps its last rows until then.

A fold opened or closed, or a virtual line added or removed, with no change to the text, waits for the next count. It defines `_G.wolf_scroll_to_row` and `_G.wolf_recount_scroll_rows` as closures over the counts.

No window it counts, but one that shows its page, shows rows past its document's end unless the whole document fits: one that does, as `nvim_win_text_height` counts the rows from its first visible row, is scrolled back by Neovim's own `<C-y>` until its last row is at its bottom or its first row at its top. So its rows above never pass its limit, its document's rows less its height, or `0` when the document fits. With `'smoothscroll'` the limit can lie partway into a wrapped line; without it `<C-y>` scrolls by whole lines, so the window can stop short of its limit, at the start of a line.

The scroll back comes before the redraw, on `WinScrolled`, on a change to the window's text and on a `SafeState` that finds a window's view moved since it was followed, and again once the redraw after a scroll is done and at each count. A window that a grid resize makes taller or wider, or whose rows a change to an option `SCROLL_ROWS_OPTIONS` names lowers, waits for that count, so it can show rows past the end until `SCROLL_ROWS_RECOUNT_MS` passes, and one whose rows a fold or a virtual line lowers, its view unchanged, waits for its next scroll, change to its text or count.

The scroll back puts back a cursor it moved within its line, as `:normal!` moves one past its line's end onto the last character in insert mode, and under `'smoothscroll'`, which keeps the cursor in view, one it moved to another line.

A window that shows its page, one that [`wolf_set_in_place`](init-lua-helpers.md#wolf_set_in_placewins) lists whose buffer took a [unit table](edit-in-place.md#the-unit-marks), is never scrolled back: [the refit](edit-in-place.md#the-refit) sets its view, or Neovim's own search while the window is [shown whole](page-search.md#a-search-command-line), so its rows above can pass its limit. One that stops showing its page waits for its next scroll, change to its text or count.

**Decisions**

- It counts the rows to the end afresh, up to a window's height of them, rather than reading the counts, which lag an edit by `SCROLL_ROWS_RECOUNT_MS` and a fold opened with no edit until the next count.
- A `SafeState` check backs `WinScrolled`: Neovim compares each window's view with the one it held before the last `WinScrolled` ran, so once that callback has scrolled a window back, a scroll back to the view before it fires none. `SafeState` comes before the redraw whenever Neovim waits with nothing pending.

#### `wolf_emit_current_file`, `wolf_emit_windows`, `wolf_emit_markdown_cursor`, `wolf_emit_drawer`

Each is a closure exposed by its setup helper, over that helper's channel, so it exists only after that setup has run. Every caller guards with `if _G.wolf_emit_… then`.

They re-emit when state changes without the autocmd that would report it: writing a buffer variable fires no event, and a background bind's autocmds describe the wrong pane, as [Decisions](../runtime/nvim/README.md#decisions) says.

## The use stamp

`init.lua` keeps each buffer's use stamp in `b:wolf_last_use`: a number greater than every stamp taken before it in that Neovim, which a buffer never stamped lacks. `list_buffers` in [`nvim.rs`](../crates/wolf-core/src/nvim.rs) reads it from `getbufinfo()`'s `variables` for the buffer picker's order, which [`buffer_picker.rs`](../crates/wolf-core/src/buffer_picker.rs) owns.

A stamp is taken where Neovim stamps a buffer's `lastused`, whose whole seconds let two uses tie:

- `BufWinEnter` stamps the buffer it shows, so an `:edit`, a [`wolf_switch_buffer`](init-lua-helpers.md#wolf_switch_bufferwin-buf) bind, an `nvim_win_set_buf` into a window that is not current and a bind inside [`wolf_suppress_windows`](init-lua-helpers.md#wolf_suppress_windowsfn) each take one. It takes none in the autocmd window `bufload()` loads a buffer in.
- `SafeState` in Normal, Visual or Select mode stamps the current buffer, as Neovim's Normal-mode redraw after each command and event stamps its `lastused`. So a move to another window stamps the buffer that window shows.

A `:badd`, a `bufload()` and an `nvim_buf_call` take none, and nor does the current buffer in Insert or Command-line mode. So a bind into another window in those modes ranks that window's buffer ahead of the current one, until a `SafeState` in Normal mode stamps the current buffer again.

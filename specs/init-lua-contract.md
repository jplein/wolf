# The `init.lua` contract

This spec owns the `_G.wolf_*` functions of [`runtime/nvim/init.lua`](../runtime/nvim/init.lua) and the wolf-core call sites that invoke them, in [`nvim.rs`](../crates/wolf-core/src/nvim.rs) and [`input.rs`](../crates/wolf-core/src/input.rs), but for those of a window that edits in place, whose headings here link [Edit in place](edit-in-place.md), and the [use stamp](#the-use-stamp) `init.lua` keeps on each buffer. A difference between this file and either side is a bug in one of the two.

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

**A preview whose `b:wolf_preview_source` is present but empty enters neither `previews` nor `win_buffers`**, so a preview of a genuinely nameless buffer never becomes a preview pane. An unsaved buffer is not that case: [`wolf_new_untitled`](#wolf_new_untitled) names it `Untitled N.md` first.

It exposes `_G.wolf_emit_windows`, and `_G.wolf_sync_windows`, which emits at once unless suppressed and then blocks on a `wolf_barrier` request that core answers only once that emit is in the snapshot.

#### `wolf_setup_layout(chan)`

Rebinds the window chords and routes the typed quit, close and split commands to report layout intents, because Wolf, not Neovim, owns pane layout. Notifies **`wolf_layout`** with a map keyed by `action`, parsed by [`layout.rs`](../crates/wolf-core/src/layout.rs):

- `{ action = "split", orientation = "h"|"v", from, win }` — nvim splits first, then reports both handles.
- `{ action = "focus_dir", dir = "left"|"right"|"up"|"down", from }` — a pure intent: core's pane model resolves the neighbour and moves focus.
- `{ action = "drawer_open", win }` — from `wolf_toggle_terminal`, through `_G.wolf_emit_drawer`.

The close chords and commands refuse the tab's last pane, the drawer not counting, and report nothing ([why](../runtime/nvim/README.md#decisions)).

It also notifies **`wolf_active_win`** with the current window on `WinEnter`, and **`wolf_command`** with `close_tab` when a quit or Close Pane closes the tab or Close Tab's check passes. Exposes `_G.wolf_do_split`, `wolf_do_close`, `wolf_do_quit`, `wolf_do_focus`, `wolf_emit_drawer`, [`wolf_close_tab`](#wolf_close_tab) and [`wolf_close_pane`](#wolf_close_pane). `wolf_do_close(win)` returns whether it closed `win`, and `wolf_do_quit(opts)` whether it closed a window or notified `close_tab` or `wolf_end_session`.

In a session server's Neovim, whose `WOLF_SESSION_SERVER` is `1` ([sessions.md](sessions.md#the-server-process)), `do_quit` closes the tab on its last pane with no unsaved check, since the close detaches the tab and loses nothing. Its `:qa` family notifies **`wolf_end_session`** with whether it was forced, in place of `close_tab`, for the server to end the session.

`_G.wolf_split_pane(orient)`, the split commands' entry, is `wolf_do_split` but in a terminal placeholder, where it notifies **`wolf_terminal_split`** with the session id and `orient` for core to start the session.

Bindings: the `<C-w>` chords, which in Visual mode leave it first; `ZZ` and `ZQ`; a `CmdlineLeave` router onto `:WolfEx`; and `bd` and `bw` onto `:WolfBdelete` and `:WolfBwipeout` ([why](../runtime/nvim/README.md#decisions)). [`wolf_wait_register`](#wolf_wait_registerpath-id) describes its `wolf --wait` tracking and `:cq`.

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

`close_tab`'s two faces run [`wolf_close_tab`](#wolf_close_tab) instead, so they notify only once the tab's check passes.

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

The helper also sets up [the refit](edit-in-place.md#the-refit) of each window that edits in place.

#### When `wolf_markdown_dirty` and `wolf_markdown_cursor` are sent

Only for a buffer a page shows: one a window on any tabpage shows the preview scratch of, and one a window that [`wolf_set_in_place`](edit-in-place.md#which-windows-edit-in-place) last listed shows, named and with the `filetype` `markdown`, as the window scan of [`wolf_setup_window_tracking`](#wolf_setup_window_trackingchan) finds them. The autocmds send neither for any other buffer, so typing in a Markdown buffer that neither a preview nor an edit-in-place window shows sends nothing.

When the window scan finds such a buffer that the scan before it did not, it sends that buffer's `wolf_markdown_dirty`, and its `wolf_markdown_cursor` from a normal window showing it if one does, before the `wolf_windows` that reports the page, so the page starts current. `wolf_emit_markdown_cursor(buf)` sends whether or not a page shows `buf`, because its callers call it for a buffer a preview is about to show.

#### When `wolf_search_matches` is sent

[`wolf_setup_preview`](#wolf_setup_previewchan) also notifies **`wolf_search_matches`** with the search matches of each buffer a window that edits in place shows, when they change, as [Search matches](edit-in-place.md#search-matches) says. It shows such a window whole for a `/` or `?` line entered from it and for a `:` line that [turns it](edit-in-place.md#a-colon-line), as [A search command line](edit-in-place.md#a-search-command-line) says, and follows the rows a `:` line's preview draws in it, as [A preview's rows](edit-in-place.md#a-previews-rows) says.

#### `wolf_setup_terminals(chan)`

A `BufWinEnter` autocmd keeps a terminal in one window, as [Terminal panes](terminal-panes.md#terminal-panes-in-the-pane-tree) gives, for a placeholder shown without [`wolf_terminal_bind`](#wolf_terminal_bindid-win-split) or [`wolf_toggle_terminal`](#wolf_toggle_terminalid), such as by `:buffer` with its number. Through `vim.schedule`, every other window showing that placeholder then falls back as under `wolf_terminal_bind`, so the terminal stays in the window it entered last. The guard sends nothing, and it has no initial emit.

It also defines `_G.wolf_open_terminal()`, which notifies **`wolf_terminal_open`** with the current window, and the whole-word `:terminal` abbreviations [the spec](terminal-panes.md#what-goes-away) gives, which call it. The word expands even when arguments follow, so a typed `:terminal <cmd>` fails as Lua and opens nothing, and only a scripted `:terminal` makes a Neovim terminal.

#### `wolf_setup_scroll_rows(chan)`

Counts each window's document in screen rows, as `nvim_win_text_height` counts them: a line as the window wraps it, a closed fold as one row, and every virtual line. Notifies **`wolf_scroll_rows`** with one list of four-element tuples `{ win, total, above, height }`, one per normal window of the current tabpage: the document's rows, the rows above the window's first visible row, a partly scrolled first line's included, and the window's height as `winheight()` reads it. Core replaces `Snapshot.scroll_rows` with the list whole, and a list equal to the last one sent is not sent.

A scroll moves `above` by the rows between the window's old first visible row and its new one, or counts it from the document's start or end when that spans fewer lines, so that no scroll counts the whole document. Every window is followed again once the redraw after a scroll is done, since that redraw can scroll a window back after `WinScrolled` has fired. A window is counted whole once `SCROLL_ROWS_RECOUNT_MS` passes with no further change to its text, its buffer, its text width or an option `SCROLL_ROWS_OPTIONS` names, and keeps its last rows until then.

A fold opened or closed, or a virtual line added or removed, with no change to the text, waits for the next count. It defines `_G.wolf_scroll_to_row` and `_G.wolf_recount_scroll_rows` as closures over the counts.

No window it counts, but one that shows its page, shows rows past its document's end unless the whole document fits: one that does, as `nvim_win_text_height` counts the rows from its first visible row, is scrolled back by Neovim's own `<C-y>` until its last row is at its bottom or its first row at its top. So its rows above never pass its limit, its document's rows less its height, or `0` when the document fits. With `'smoothscroll'` the limit can lie partway into a wrapped line; without it `<C-y>` scrolls by whole lines, so the window can stop short of its limit, at the start of a line.

The scroll back comes before the redraw, on `WinScrolled`, on a change to the window's text and on a `SafeState` that finds a window's view moved since it was followed, and again once the redraw after a scroll is done and at each count. A window that a grid resize makes taller or wider, or whose rows a change to an option `SCROLL_ROWS_OPTIONS` names lowers, waits for that count, so it can show rows past the end until `SCROLL_ROWS_RECOUNT_MS` passes, and one whose rows a fold or a virtual line lowers, its view unchanged, waits for its next scroll, change to its text or count.

The scroll back puts back a cursor it moved within its line, as `:normal!` moves one past its line's end onto the last character in insert mode, and under `'smoothscroll'`, which keeps the cursor in view, one it moved to another line.

A window that shows its page, one that [`wolf_set_in_place`](#wolf_set_in_placewins) lists whose buffer took a [unit table](edit-in-place.md#the-unit-marks), is never scrolled back: [the refit](edit-in-place.md#the-refit) sets its view, or Neovim's own search while the window is [shown whole](edit-in-place.md#a-search-command-line), so its rows above can pass its limit. One that stops showing its page waits for its next scroll, change to its text or count.

**Decisions**

- It counts the rows to the end afresh, up to a window's height of them, rather than reading the counts, which lag an edit by `SCROLL_ROWS_RECOUNT_MS` and a fold opened with no edit until the next count.
- A `SafeState` check backs `WinScrolled`: Neovim compares each window's view with the one it held before the last `WinScrolled` ran, so once that callback has scrolled a window back, a scroll back to the view before it fires none. `SafeState` comes before the redraw whenever Neovim waits with nothing pending.

#### `wolf_emit_current_file`, `wolf_emit_windows`, `wolf_emit_markdown_cursor`, `wolf_emit_drawer`

Each is a closure exposed by its setup helper, over that helper's channel, so it exists only after that setup has run. Every caller guards with `if _G.wolf_emit_… then`.

They re-emit when state changes without the autocmd that would report it: writing a buffer variable fires no event, and a background bind's autocmds describe the wrong pane, as [Decisions](../runtime/nvim/README.md#decisions) says.

### On-demand helpers

wolf-core drives these over `nvim_exec_lua`. They take no channel id.

#### `wolf_highlight_code_blocks(blocks)`

Highlights the Markdown preview's code blocks. Takes one array of `{ text, lang }` pairs and returns an array of the same length, so a whole batch costs one round-trip. Core sends only the code blocks that carry a language: a fenced block whose info string names one, with `lang` its first word lowercased, and a document's front matter, as `yaml` or `toml`; and of those only the ones its [highlight cache](../crates/wolf-core/src/highlight_cache.rs) does not hold. An indented block or a bare fence is never sent and renders plain, but the helper still answers `false` for a `lang` of `""`.

`results[i]` is either the scalar `false`, never an empty array, which msgpack cannot tell from an empty map — unknown language, missing parser or `highlights` query, parse failure, or no resolved spans — or an array of 7-element span tuples `{ row, start_col, end_col, fg, bold, italic, underline }`.

A span is a single-line, non-overlapping run: `row` is 0-based within the block text, `start_col` and `end_col` are 0-based half-open byte columns, `fg` is a packed `0xRRGGBB` integer or `-1`, and the three attributes are booleans. Capture names resolve through `@`-prefixed groups with dotted-prefix fallback, and later or higher-priority captures win a byte, matching nvim's precedence.

It is defined at module level, outside the conditional treesitter block, so it runs on every platform and gates per language: a fence in a language the pinned Neovim ships highlights with nothing vendored.

#### `wolf_path_cmd(cmd, path, bang, mods)`

Runs Ex command `cmd` on the file or directory `path` through `nvim_cmd`, with `!` when `bang` is `true` and `mods` as its modifier table, such as `{ split = "topleft" }`. Returns whether the command succeeded. A failure echoes its `E<n>:` text into the message history, which shows as a toast, as the [`:bd` interception](../runtime/nvim/README.md#decisions) does. Core's `Open`, `OpenAt`, `SaveAs` and `Chdir` call it, and so does every helper here that runs an Ex command on a path.

**Decisions**

- The path is an argument, with `magic = { file = false, bar = false }`, never Ex text built from it: no escaped string is safe. `vim.cmd` reads its string as lines, so a newline opens another file even through `vim.fn.fnameescape`, and an escape that misses a backtick or `$` lets a name run a shell command or open another file.
- A relative path is given a `./` prefix, because `nvim_cmd` still parses a leading `+` as `+cmd` and `++` as `++opt`, and `:tcd` reads `-` and `~` as the previous and the home directory.
- It never raises, so a caller carries on past a failure: `wolf_rebuild_layout` keeps a leaf whose `:edit` fails in its inherited buffer and still returns its handle.

#### `wolf_buf_path_cmd(buf, cmd, path, bang)`

Runs `wolf_path_cmd(cmd, path, bang)` with buffer `buf` current, through `nvim_buf_call`, which leaves the current window and buffer as they were, and returns its result. `0` is the current buffer. An invalid `buf` echoes E86 and returns false. Core's `SaveBufferAs` calls it, so a Save As writes the buffer pinned when its dialog opened.

#### `wolf_rebuild_layout(spec_json)`

Realizes a saved pane-split tree in the current tabpage's lone window and returns the window handles in depth-first leaf order, so each handle zips to its rebuilt leaf. A malformed spec returns an empty list. A leaf whose load raises keeps its window, the error shown as a toast. A split Neovim refuses, as for want of room, makes no window for that split's remaining children, whose leaves return `0`, so the list has one entry per leaf.

`spec_json` is a JSON string: a leaf is `{ leaf = true, path, preview, terminal, zoomed }`, where an edit leaf may add `cursor = { line, col }` and `top_line`, the focused leaf adds `focused = true`, and a split is `{ orientation = "h"|"v", weights, children }`. A terminal leaf may also hold `number` and `name`, which core alone reads. Core's `app_state` builds it ([why](../notes/wolf-core/layout-and-state.md#the-rebuild-layout-wire-format)).

A preview leaf with a path becomes a preview of that source in place, keeping its window's handle; a plain leaf with a path is `:edit`ed and takes its cursor and `top_line` under [`wolf_set_window_cursor`](#wolf_set_window_cursorwin-line-col-top_line)'s clamps; an empty leaf keeps its inherited buffer.

A terminal leaf's window is returned untouched, since its `path` is a directory: core binds the leaf's session there. nvim supplies no sizes: the front-end drives them from its own weights, then applies each view again ([why](../notes/wolf-core/layout-and-state.md#a-saved-view-is-applied-twice)).

It then makes the first zoomed leaf's window current, else the first focused leaf's ([why](../notes/wolf-core/layout-and-state.md#the-persisted-zoom-mark)).

It ends with `_G.wolf_sync_windows`, so core reports every returned window before the RPC answers ([why a request](../notes/wolf-core/threading.md#threading-and-locking)). Without it, a commit straight after the RPC could persist the startup `Untitled.md` over each restored file.

#### `wolf_set_window_cursor(win, line, col, top_line)`

Applies a saved view to `win` inside `nvim_win_call`, so `win` need not be current and the current window is left alone, then [refits](edit-in-place.md#the-refit) `win`; an invalid `win` does nothing. Core's `WolfCore::set_window_cursor` calls it.

It shares one local function with `wolf_rebuild_layout`'s edit leaves, so their clamps cannot drift apart. The line is clamped to the buffer, the column goes as given, and `top_line` is clamped to `[1, line_count]`.

#### `wolf_scroll_to_row(win, row)`

Scrolls `win` so that row `row` of its document, counted as [`wolf_scroll_rows`](#wolf_setup_scroll_rowschan) counts it, is its first visible row, then sends `wolf_scroll_rows` when the scroll changed it. A row past the window's limit, as [`wolf_setup_scroll_rows`](#wolf_setup_scroll_rowschan) gives it, scrolls to the limit. `win` need not be current, and a window `wolf_scroll_rows` does not count, invalid or floating, does nothing. Core's `ScrollToRow` calls it.

With `'smoothscroll'` off, which `init.lua` turns on, `<C-e>` and `<C-y>` scroll by lines, so the scroll lands off its row.

**Decisions**

- It scrolls by Neovim's own `<C-e>` or `<C-y>`, by the rows between the window's first visible row and `row`, so that the cursor moves only as a scroll moves it. A view restore at the line and offset that `nvim_win_text_height` gives with `max_height` lands on the same row, but Neovim then scrolls back to a cursor the new view leaves out.
- A `<C-y>` can stop a row short of its count, so a scroll that misses `row` is made once more, by the rows it missed.

#### `wolf_recount_scroll_rows()`

Has [`wolf_setup_scroll_rows`](#wolf_setup_scroll_rowschan) count the windows again, as after a change to a window's text width: once `SCROLL_ROWS_RECOUNT_MS` passes with no further change, a window whose text width changed is counted whole, and every window's height is read again, so a window the resize made taller is stopped at its limit. Core's `ResizeGrid` calls it after `nvim_ui_try_resize_grid`, which changes a window's text width and height but fires no `WinScrolled`, `WinResized` or `VimResized`.

#### `wolf_set_in_place(wins)`

Records the windows of the panes that edit in place, as [Which windows edit in place](edit-in-place.md#which-windows-edit-in-place) says.

#### `wolf_set_unit_table(buf, tick, units)`

Holds a buffer's unit table as extmarks, which the lookup `_G.wolf_units_at` reads, as [The unit marks](edit-in-place.md#the-unit-marks) says.

#### `wolf_show_slice(win, tick, table_first, table_last, anchor, low, high)`

Moves a window's view to the slice of its active range that the page's viewport covers, the cursor with it, as [The slice](edit-in-place.md#the-slice) says.

#### `wolf_set_page_view(win, tick, view)`

Holds the page's view of a window that edits in place, which the remapped scroll commands read, as [Vim's scroll commands](edit-in-place.md#vims-scroll-commands) says.

#### `wolf_page_click(win, tick, unit_first, line, col, top)`

Moves a window's cursor to where a click on its page's rendered text landed, and counts the click, as [Clicks](edit-in-place.md#clicks) says.

#### `wolf_close_tab()`

Close Tab's check, [`wolf_refuse_unsaved`](#wolf_refuse_unsaved), which `:qa` runs too. It returns `false` when the check refused with E37 or E162, and otherwise notifies `close_tab` and returns `true`. It ends no wait, so it must not reuse `do_quit`: Close Tab closes no window, so the shutdown's `1` answers each wait, as [§6](cli-and-file-open.md#6-waiting) gives, and `EDITOR="wolf --wait"` sees a failed editor.

Core's caller is `WolfCore::request_close_tab`, which a front-end runs before a user's close of a tab whose Neovim ends with it. Defined by `wolf_setup_layout`, as a closure over its channel.

#### `wolf_close_pane()`

Close Pane's action, which core's `InputEvent::ClosePane` runs. A pane that can close, the drawer or any pane but the tab's last, closes as `wolf_do_close` closes it. The tab's last pane takes `:q`'s path, `do_quit`, not `wolf_close_tab`'s: it ends every wait of the tab with `0` and notifies `close_tab`, unless it refuses with E37 or E162 and notifies nothing, which it never does in a session server's Neovim.

Vim's own `:close` refuses the last window, so a typed close never closes a tab, but Close Pane there closes the buffer's last window, which [§6](cli-and-file-open.md#6-waiting) counts as a close that also closes its tab. Defined by `wolf_setup_layout`.

#### `wolf_refuse_unsaved()`

Whether closing the tab must be refused for unsaved changes. At the first modified buffer of this Neovim, which is the tab's ([§8](application-state.md#8-one-neovim-per-tab)), it echoes Vim's refusal as an `ErrorMsg` and returns `true`; with none it echoes nothing and returns `false`.

`do_quit` runs the same check, passing over its own window's buffer for a forced `:q` and skipping it for a forced `:qa` and for `:q` in a session server's Neovim, and core reaches it through [`wolf_close_tab`](#wolf_close_tab) and through `WolfCore::show_unsaved`, which echoes for the tab a refused Close Window or Quit shows.

The search takes the order of Neovim's `check_changed_any`. The current buffer gives `E37`, and any other `E162` with the name Vim gives. Unlike native `:qa`, it does not show the refused buffer, because a refusal changes nothing.

**Every modified buffer counts, whatever its `'buftype'`.** Neovim never marks a preview scratch or a terminal buffer modified, and a buftype filter would pass over a modified help, quickfix or prompt buffer, which Neovim's own `:qa` refuses on.

#### `wolf_has_unsaved()`

Close Window's and Quit's silent ask: whether [`wolf_refuse_unsaved`](#wolf_refuse_unsaved) would refuse, by the same search, echoing nothing. Core's caller is `WolfCore::request_unsaved`, which a front-end runs for every tab it would close whose Neovim ends with it, so a refusal echoes only in the tab it then shows, and which a session server runs for an `end` without force. Like [`wolf_close_tab`](#wolf_close_tab), it ends no wait.

#### `wolf_switch_buffer(win, buf)`

Binds `buf` into `win` with a window-scoped `nvim_win_set_buf` — never `:edit`, so there is no disk re-read — then restores that pane's saved view for that buffer, forcing the top of the buffer when the pane has never shown it. It records no recent file, but the bind takes a [use stamp](#the-use-stamp). A `win` that already shows `buf` is left as it is, and its live view wins over a saved one, which predates it.

The body is `pcall`-wrapped and the helper returns that `ok` flag, so a bind that throws after the caller's validity checks (an open cmdwin, a `'winfixbuf'` window, an unabandonable modified buffer) is reportable rather than silent.

#### `wolf_history_set_buf(win, bufnr)`

Binds `bufnr` into `win` through `wolf_switch_buffer` and returns `bufnr`, or `0` when either handle is nil, zero, or invalid, or when the bind itself failed. Core turns a `0` into a history-cursor revert, so a target that has been wiped never silently drifts the pane.

On success it calls `_G.wolf_emit_windows` and `_G.wolf_emit_current_file`, the second load-bearing and the first hardening, as [Decisions](../runtime/nvim/README.md#decisions) says.

#### `wolf_history_open(win, path)`

Binds the buffer for absolute `path` into `win`, loading it if needed, and delegates the bind, view restore, and re-emits to `wolf_history_set_buf`. Returns the bufnr or `0`.

It rebinds an ordinary file buffer whose name equals or `resolve()`s to `path` before it falls back to `bufadd` and `bufload`, because core canonicalizes `path`, which under a symlinked project root can differ from the name nvim kept, and a never-written `Untitled N.md` has no file id for nvim's own matching.

#### `wolf_toggle_terminal(id)`

Opens, focuses or hides the drawer on core terminal `id`, which `WolfCore::toggle_terminal` picks or starts before it queues the call, by the rules of [The drawer](terminal-panes.md#the-drawer); the drawer window is per-tabpage and tagged `w:wolf_drawer`. Before the drawer shows `id`, any other window showing it falls back as under [`wolf_terminal_bind`](#wolf_terminal_bindid-win-split), and an `id` `wolf_terminal_exited` has handled changes nothing. A focus emits nothing, since the drawer's own `WinEnter` reports it, and an open emits `drawer_open`, the intent that makes the drawer visible.

The helper, not a front-end, decides whether the drawer is the active pane, by Neovim's current window. Every focus change a view makes is a `focus_win` on core's ordered input channel ahead of the toggle, so the current window is the active pane when the call runs, where a front-end check would race the asynchronous `wolf_active_win`.

#### `wolf_terminal_bind(id, win, split)`

Shows core terminal `id` in window `win` (`0` for the current one), splitting it first through `wolf_do_split` when `split` is `"h"` or `"v"`, and returns the window or `0`. It reuses a buffer already tagged with `id`, or creates the placeholder [Terminal panes](terminal-panes.md#terminal-panes-in-the-pane-tree) specifies, but returns `0` and changes nothing for an `id` [`wolf_terminal_exited`](#wolf_terminal_exitedid) has handled, since ids are never reused.

Before it shows the placeholder, every other window showing it falls back to its alternate buffer, or to a new empty buffer when that is missing, gone or a placeholder, and a drawer window showing it closes instead. It ends with `wolf_sync_windows`, so core's snapshot holds the binding and each fallback when the call returns.

#### `wolf_terminal_exited(id)`

Records `id` as exited, so a later bind or toggle of it is refused, then closes every window showing terminal `id`, giving the tab's last pane, the drawer not counting, a new empty buffer instead, and returns how many it closed or emptied. It then deletes every buffer still tagged with `id`, so no hidden placeholder names an exited terminal. Core removes the terminal from its registry when the call ends.

#### `wolf_terminal_close(win)`

Closes window `win` unless it is the tab's last pane, the drawer not counting, as `wolf_do_close` does, for core's `<C-w>c` and `<C-w>q` in a terminal pane. The drawer itself closes whenever its tabpage holds another window.

#### `wolf_toggle_full_width()`

Flips `b:wolf_full_width` on the effective buffer, then re-emits current-file and windows, since writing a buffer variable fires no autocmd. The flag lives per buffer because full width is a property of the document. From a preview scratch with a valid `b:wolf_preview_source_bufnr` it targets the source, so toggling from either view resizes both. A terminal placeholder's flag starts `true`, as [the spec](terminal-panes.md#terminal-panes-in-the-pane-tree) gives, and stays toggleable.

#### `wolf_suppress_windows(fn)`

Runs `fn` with `wolf_windows` emits suppressed through `_G.wolf_windows_suppressed`, then re-emits once from the outermost call so core sees the settled state. Nests safely.

It exists because coalescing cannot fix a multi-step window build: a `botright split` fires `WinNew` and `WinEnter` synchronously while the new window still shows the previous buffer, untagged, so those emits must be suppressed, not corrected later. Set the flag only through this helper, which clears it even when `fn` errors: a flag left set kills window tracking until the process exits.

#### `wolf_ensure_preview_buf(source_buf, source_path)`

Creates or reuses the preview scratch buffer for `source_buf` and returns its bufnr, memoized in `_G.wolf_preview_bufs` keyed by source buffer number. The buffer is an unlisted scratch, is named `Preview: <cwd-relative path>`, is `nomodifiable`, and carries `b:wolf_preview_source` (the source's absolute path) and `b:wolf_preview_source_bufnr`. Those two variables are what the path-based trackers skip on and what the preview window scan reads.

A rename of the source, as `:saveas`, rewrites the scratch's `b:wolf_preview_source` and its name, through a `BufFilePost` autocmd [`wolf_setup_preview`](#wolf_setup_previewchan) installs.

Unlisted is deliberate: the buffer picker lists one row per file, the source buffer, which [`wolf_preview_file`](#wolf_preview_filewin-path) lists on success, so the scratch contributes no `Preview: ` row and its name serves only the window title. Two sources sharing a cwd-relative path get a bufnr-disambiguated name, so the second preview still opens.

#### `wolf_open_preview()`

Replaces the active pane's buffer with its preview scratch and returns the preview buffer's number, or `0` when the active buffer's filetype is not `markdown`, the same gate as the Preview command.

It sends the source buffer's cursor before the bind, while a normal window still shows the source to read it from; a front-end follows it only once an editor pane shows the source ([Cursor position](preview.md#cursor-position)). Ends with the windows and current-file re-emits.

#### `wolf_edit_source()`

The inverse of `wolf_open_preview`: replaces the active pane's preview with its source file in place and returns the source bufnr, or `0` unless the current buffer is a preview scratch.

Binding prefers `nvim_win_set_buf` with the recorded source bufnr and falls back to `:edit`ing the recorded path when that bufnr is stale. It records no recent file. Ends with the same two re-emits.

#### `wolf_preview_buffer(win, bufnr)`

Previews an already-open buffer: binds `bufnr`'s preview scratch into window `win`, else the current window, and returns the source bufnr, or `0` when `bufnr` is invalid, unnamed, or not Markdown, on which the front-end falls back to a plain `switch_buffer`.

The gate honors an already-set filetype and otherwise asks `vim.filetype.match`, setting the filetype on a match. It `bufload`s the buffer, because a `:badd`-ed buffer can be buflisted yet unloaded and the render pull needs its lines. Ends with the same two re-emits.

#### `wolf_preview_file(win, path)`

The disk-path front half of `wolf_preview_buffer`: previews the Markdown file `path` in window `win`, where `path` is already absolute, resolved by core's link classification from a clicked link or by the front-end from a picked file. Returns the source bufnr, or `0` when `path` is empty, unreadable, or not Markdown.

It `bufadd`s and `bufload`s the source, then delegates the gate, bind, and re-emits to `wolf_preview_buffer`. Only on success does it mark the source buflisted, which gives a preview-only file its buffer-picker row. It deliberately does not re-emit the cursor: the source is loaded in the background with no window, so it carries no meaningful position.

#### `wolf_preview_in_other(target_win)`

Previews the active pane's Markdown file in another pane and returns the source bufnr — not the scratch, since the front-end joins `previews()` rows on the source — or `0` unless the active filetype is `markdown`. The gate runs before any split, so a mis-timed palette activation never changes the layout. `target_win` is the front-end-resolved window, `0` when the front-end wants a split.

A usable target, a valid window other than the current one and not a terminal pane, receives the scratch with focus untouched. Anything else takes the split path: the new pane `wolf_do_split("v")` puts right of `from` gets the scratch. Focus stays on the source editor either way, following the edit-mode view of the document. The cursor pre-emit, the re-emits and the no-MRU rule are `wolf_open_preview`'s.

#### `wolf_edit_in_other(target_win)`

Edits the active preview pane's source in another pane and returns `nvim_win_get_buf` of the bound window, or `0` unless the current buffer carries `b:wolf_preview_source` — gated before any split, like its sibling. Returning the bound window's buffer rather than the recorded bufnr is deliberate: the stale-bufnr `:edit` fallback still reports non-zero, a divergence from `wolf_edit_source`.

A target `wolf_preview_in_other` would use has the source bound into it, as `wolf_edit_source` binds, and is focused. On the split path the new right window keeps the scratch and the original window takes the source and focus: editor left, preview right. It records no recent file, and the re-emits are `wolf_edit_source`'s.

#### `wolf_open_split_left(path)`

Opens `path` with `topleft vsplit` through [`wolf_path_cmd`](#wolf_path_cmdcmd-path-bang-mods), a new window left of the whole tab, and returns that window, which is current, or `0` when the split fails, its error shown as a toast. It ends with `_G.wolf_sync_windows`, so core's snapshot holds the window when it returns. It emits no `wolf_layout` split, because a front-end applies a split intent to the pane it came from, never to the whole tab; the caller binds the window it is handed. A missing `path` opens as a new buffer for it.

#### `wolf_wait_register(path, id)`

Registers `wolf --wait` `id`, from core's `RegisterWait`, on the listed buffer named `path`, comparing full paths, then resolved ones. It never creates or loads a buffer. With no such buffer it ends the wait with `1` at once.

The `WolfWait` augroup, which `wolf_setup_layout` installs, notifies **`wolf_wait_ended`** with `(ids, status)`. A buffer ends its waits with `0` when [§6](cli-and-file-open.md#6-waiting) counts it closed. A hide ends nothing: once the buffer shows in no window, a **`wolf_wait_live`** request asks core which of its waits are still connected, since a killed command leaves its wait registered ([mechanism](../notes/runtime/nvim/init.lua.md#a-hide-asks-core)). While any is, it echoes `wolf --wait is still waiting for <file>` into the message history, which shows as a toast.

A typed `:cq`, in any spelling, is routed. In a window showing a waited buffer it ends that buffer's waits with `1` and `bdelete!`s it rather than quitting, because a captive Neovim that quits is a crash, which would end every wait in the tab ([§6](cli-and-file-open.md#6-waiting)). Anywhere else it runs Neovim's own `:cquit` as typed.

#### `wolf_next_untitled(cwd, exclude_buf, extra_collision)`

Pure name generator. Returns `(name, abspath)` for the first index whose name collides with neither a file or directory on disk in `cwd` nor any existing buffer's name, skipping `exclude_buf`. Index 1 is un-numbered `Untitled.md`, so the literal `Untitled 1.md` is never generated.

Buffer collisions consider every valid buffer, listed or not and loaded or not, because any of them can raise E95. The optional `extra_collision(abspath)` predicate adds a collision source, so the generator stays pure; every naming call site passes [`wolf_untitled_swap_exists`](#wolf_untitled_swap_existsabspath).

#### `wolf_name_untitled(buf, extra_collision)`

Names `buf` with the first free Untitled name in `getcwd()` and sets its filetype to `markdown`, which is what makes the in-app preview gate pass. It never writes to disk and never touches `buftype` or `bufhidden`, so the buffer stays a normal, modifiable, unsaved document until the user saves it. `swapfile` changes only through the long-path guard under [Decisions](../runtime/nvim/README.md#decisions).

`nvim_buf_set_name` is retried on an E95 race, and after a few attempts the buffer is left unnamed rather than raising; a stale swap is avoided by name, never caught ([Decisions](../runtime/nvim/README.md#decisions)). Naming fires `BufFilePost` and `FileType`, so the trackers re-emit the new name; inside the startup `VimEnter` callback `BufFilePost` does not fire, so it runs the long-path swap sync itself ([why](../notes/runtime/nvim/init.lua.md#long-path-swaps)).

#### `wolf_name_untitled_current(extra_collision)`

Guarded re-home of the current buffer into the working directory. It proceeds only when the buffer is normal (`buftype == ""`), unmodified, not a preview scratch, and either unnamed or carrying an existing `Untitled.md` / `Untitled N.md` name that is not yet on disk — so a real saved file is never renamed. Core's `Chdir` arm calls it after a `:tcd`, and the `WolfUntitled` `VimEnter` autocmd calls it at startup when exactly one buffer is listed.

#### `wolf_new_untitled()`

Runs `:enew` and names the resulting buffer. The previous buffer stays listed if it carried a real name, so repeated calls walk `Untitled.md`, `Untitled 2.md`, `Untitled 3.md`.

#### `wolf_untitled_swap_exists(abspath)`

Whether a Wolf-owned swap file already exists for `abspath`, meaning a crashed nvim left unsaved edits for that exact path. Every naming call site passes it as the `extra_collision` predicate, so no naming path opens a swap beside a stale one ([Decisions](../runtime/nvim/README.md#decisions)).

Two criteria, either sufficient: the `%`-mangled `.swp` nvim's own `findswapname` would pick, and any swap in `WOLF_SWAP_DIR` whose recorded owner path, expanded forward from nvim's `~<user>/…` form, is `abspath` ([why](../notes/runtime/nvim/init.lua.md#owner-path-matching)).

## The use stamp

`init.lua` keeps each buffer's use stamp in `b:wolf_last_use`: a number greater than every stamp taken before it in that Neovim, which a buffer never stamped lacks. `list_buffers` in [`nvim.rs`](../crates/wolf-core/src/nvim.rs) reads it from `getbufinfo()`'s `variables` for the buffer picker's order, which [`buffer_picker.rs`](../crates/wolf-core/src/buffer_picker.rs) owns.

A stamp is taken where Neovim stamps a buffer's `lastused`, whose whole seconds let two uses tie:

- `BufWinEnter` stamps the buffer it shows, so an `:edit`, a [`wolf_switch_buffer`](#wolf_switch_bufferwin-buf) bind, an `nvim_win_set_buf` into a window that is not current and a bind inside [`wolf_suppress_windows`](#wolf_suppress_windowsfn) each take one. It takes none in the autocmd window `bufload()` loads a buffer in.
- `SafeState` in Normal, Visual or Select mode stamps the current buffer, as Neovim's Normal-mode redraw after each command and event stamps its `lastused`. So a move to another window stamps the buffer that window shows.

A `:badd`, a `bufload()` and an `nvim_buf_call` take none, and nor does the current buffer in Insert or Command-line mode. So a bind into another window in those modes ranks that window's buffer ahead of the current one, until a `SafeState` in Normal mode stamps the current buffer again.

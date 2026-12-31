# The `init.lua` on-demand helpers

This spec owns the `_G.wolf_*` functions of [`runtime/nvim/init.lua`](../runtime/nvim/init.lua) that are [on-demand helpers](#on-demand-helpers), and the wolf-core call sites that invoke them, in [`nvim.rs`](../crates/wolf-core/src/nvim.rs) and [`input.rs`](../crates/wolf-core/src/input.rs), but for those of a window that edits in place, whose headings here link [Edit in place](edit-in-place.md). A difference between this file and either side is a bug in one of the two.

It is one part of [the `init.lua` contract](init-lua-contract.md), which holds the [setup helpers](init-lua-contract.md#setup-helpers) and the [use stamp](init-lua-contract.md#the-use-stamp).

## On-demand helpers

wolf-core drives these over `nvim_exec_lua`. They take no channel id.

### `wolf_highlight_code_blocks(blocks)`

Highlights the Markdown preview's code blocks. Takes one array of `{ text, lang }` pairs and returns an array of the same length, so a whole batch costs one round-trip. Core sends only the code blocks that carry a language: a fenced block whose info string names one, with `lang` its first word lowercased, and a document's front matter, as `yaml` or `toml`; and of those only the ones its [highlight cache](../crates/wolf-core/src/highlight_cache.rs) does not hold. An indented block or a bare fence is never sent and renders plain, but the helper still answers `false` for a `lang` of `""`.

`results[i]` is either the scalar `false`, never an empty array, which msgpack cannot tell from an empty map — unknown language, missing parser or `highlights` query, parse failure, or no resolved spans — or an array of 7-element span tuples `{ row, start_col, end_col, fg, bold, italic, underline }`.

A span is a single-line, non-overlapping run: `row` is 0-based within the block text, `start_col` and `end_col` are 0-based half-open byte columns, `fg` is a packed `0xRRGGBB` integer or `-1`, and the three attributes are booleans. Capture names resolve through `@`-prefixed groups with dotted-prefix fallback, and later or higher-priority captures win a byte, matching nvim's precedence.

It is defined at module level, outside the conditional treesitter block, so it runs on every platform and gates per language: a fence in a language the pinned Neovim ships highlights with nothing vendored.

### `wolf_path_cmd(cmd, path, bang, mods)`

Runs Ex command `cmd` on the file or directory `path` through `nvim_cmd`, with `!` when `bang` is `true` and `mods` as its modifier table, such as `{ split = "topleft" }`. Returns whether the command succeeded. A failure echoes its `E<n>:` text into the message history, which shows as a toast, as the [`:bd` interception](../runtime/nvim/README.md#decisions) does. Core's `Open`, `OpenAt`, `SaveAs` and `Chdir` call it, and so does every helper here that runs an Ex command on a path.

**Decisions**

- The path is an argument, with `magic = { file = false, bar = false }`, never Ex text built from it: no escaped string is safe. `vim.cmd` reads its string as lines, so a newline opens another file even through `vim.fn.fnameescape`, and an escape that misses a backtick or `$` lets a name run a shell command or open another file.
- A relative path is given a `./` prefix, because `nvim_cmd` still parses a leading `+` as `+cmd` and `++` as `++opt`, and `:tcd` reads `-` and `~` as the previous and the home directory.
- It never raises, so a caller carries on past a failure: `wolf_rebuild_layout` keeps a leaf whose `:edit` fails in its inherited buffer and still returns its handle.

### `wolf_buf_path_cmd(buf, cmd, path, bang)`

Runs `wolf_path_cmd(cmd, path, bang)` with buffer `buf` current, through `nvim_buf_call`, which leaves the current window and buffer as they were, and returns its result. `0` is the current buffer. An invalid `buf` echoes E86 and returns false. Core's `SaveBufferAs` calls it, so a Save As writes the buffer pinned when its dialog opened.

### `wolf_rebuild_layout(spec_json)`

Realizes a saved pane-split tree in the current tabpage's lone window and returns the window handles in depth-first leaf order, so each handle zips to its rebuilt leaf. A malformed spec returns an empty list. A leaf whose load raises keeps its window, the error shown as a toast. A split Neovim refuses, as for want of room, makes no window for that split's remaining children, whose leaves return `0`, so the list has one entry per leaf.

`spec_json` is a JSON string: a leaf is `{ leaf = true, path, preview, terminal, zoomed }`, where an edit leaf may add `cursor = { line, col }` and `top_line`, the focused leaf adds `focused = true`, and a split is `{ orientation = "h"|"v", weights, children }`. A terminal leaf may also hold `number` and `name`, which core alone reads. Core's `app_state` builds it ([why](../notes/wolf-core/layout-and-state.md#the-rebuild-layout-wire-format)).

A preview leaf with a path becomes a preview of that source in place, keeping its window's handle; a plain leaf with a path is `:edit`ed and takes its cursor and `top_line` under [`wolf_set_window_cursor`](#wolf_set_window_cursorwin-line-col-top_line)'s clamps; an empty leaf keeps its inherited buffer.

A terminal leaf's window is returned untouched, since its `path` is a directory: core binds the leaf's session there. nvim supplies no sizes: the front-end drives them from its own weights, then applies each view again ([why](../notes/wolf-core/layout-and-state.md#a-saved-view-is-applied-twice)).

It then makes the first zoomed leaf's window current, else the first focused leaf's ([why](../notes/wolf-core/layout-and-state.md#the-persisted-zoom-mark)).

It ends with `_G.wolf_sync_windows`, so core reports every returned window before the RPC answers ([why a request](../notes/wolf-core/threading.md#threading-and-locking)). Without it, a commit straight after the RPC could persist the startup `Untitled.md` over each restored file.

### `wolf_set_window_cursor(win, line, col, top_line)`

Applies a saved view to `win` inside `nvim_win_call`, so `win` need not be current and the current window is left alone, then [refits](edit-in-place.md#the-refit) `win`; an invalid `win` does nothing. Core's `WolfCore::set_window_cursor` calls it.

It shares one local function with `wolf_rebuild_layout`'s edit leaves, so their clamps cannot drift apart. The line is clamped to the buffer, the column goes as given, and `top_line` is clamped to `[1, line_count]`.

### `wolf_scroll_to_row(win, row)`

Scrolls `win` so that row `row` of its document, counted as [`wolf_scroll_rows`](init-lua-contract.md#wolf_setup_scroll_rowschan) counts it, is its first visible row, then sends `wolf_scroll_rows` when the scroll changed it. A row past the window's limit, as [`wolf_setup_scroll_rows`](init-lua-contract.md#wolf_setup_scroll_rowschan) gives it, scrolls to the limit. `win` need not be current, and a window `wolf_scroll_rows` does not count, invalid or floating, does nothing. Core's `ScrollToRow` calls it.

With `'smoothscroll'` off, which `init.lua` turns on, `<C-e>` and `<C-y>` scroll by lines, so the scroll lands off its row.

**Decisions**

- It scrolls by Neovim's own `<C-e>` or `<C-y>`, by the rows between the window's first visible row and `row`, so that the cursor moves only as a scroll moves it. A view restore at the line and offset that `nvim_win_text_height` gives with `max_height` lands on the same row, but Neovim then scrolls back to a cursor the new view leaves out.
- A `<C-y>` can stop a row short of its count, so a scroll that misses `row` is made once more, by the rows it missed.

### `wolf_recount_scroll_rows()`

Has [`wolf_setup_scroll_rows`](init-lua-contract.md#wolf_setup_scroll_rowschan) count the windows again, as after a change to a window's text width: once `SCROLL_ROWS_RECOUNT_MS` passes with no further change, a window whose text width changed is counted whole, and every window's height is read again, so a window the resize made taller is stopped at its limit. Core's `ResizeGrid` calls it after `nvim_ui_try_resize_grid`, which changes a window's text width and height but fires no `WinScrolled`, `WinResized` or `VimResized`.

### `wolf_set_in_place(wins)`

Records the windows of the panes that edit in place, as [Which windows edit in place](edit-in-place.md#which-windows-edit-in-place) says.

### `wolf_set_unit_table(buf, tick, units)`

Holds a buffer's unit table as extmarks, which the lookup `_G.wolf_units_at` reads, as [The unit marks](edit-in-place.md#the-unit-marks) says.

### `wolf_show_slice(win, tick, table_first, table_last, anchor, low, high)`

Moves a window's view to the slice of its active range that the page's viewport covers, the cursor with it, as [The slice](edit-in-place.md#the-slice) says.

### `wolf_set_page_view(win, tick, view)`

Holds the page's view of a window that edits in place, which the remapped scroll commands read, as [Vim's scroll commands](edit-in-place.md#vims-scroll-commands) says.

### `wolf_page_click(win, tick, unit_first, line, col, top)`

Moves a window's cursor to where a click on its page's rendered text landed, and counts the click, as [Clicks](edit-in-place.md#clicks) says.

### `wolf_close_tab()`

Close Tab's check, [`wolf_refuse_unsaved`](#wolf_refuse_unsaved), which `:qa` runs too. It returns `false` when the check refused with E37 or E162, and otherwise notifies `close_tab` and returns `true`. It ends no wait, so it must not reuse `do_quit`: Close Tab closes no window, so the shutdown's `1` answers each wait, as [§6](cli-and-file-open.md#6-waiting) gives, and `EDITOR="wolf --wait"` sees a failed editor.

Core's caller is `WolfCore::request_close_tab`, which a front-end runs before a user's close of a tab whose Neovim ends with it. Defined by `wolf_setup_layout`, as a closure over its channel.

### `wolf_close_pane()`

Close Pane's action, which core's `InputEvent::ClosePane` runs. A pane that can close, the drawer or any pane but the tab's last, closes as `wolf_do_close` closes it. The tab's last pane takes `:q`'s path, `do_quit`, not `wolf_close_tab`'s: it ends every wait of the tab with `0` and notifies `close_tab`, unless it refuses with E37 or E162 and notifies nothing, which it never does in a session server's Neovim.

Vim's own `:close` refuses the last window, so a typed close never closes a tab, but Close Pane there closes the buffer's last window, which [§6](cli-and-file-open.md#6-waiting) counts as a close that also closes its tab. Defined by `wolf_setup_layout`.

### `wolf_refuse_unsaved()`

Whether closing the tab must be refused for unsaved changes. At the first modified buffer of this Neovim, which is the tab's ([§8](application-state.md#8-one-neovim-per-tab)), it echoes Vim's refusal as an `ErrorMsg` and returns `true`; with none it echoes nothing and returns `false`.

`do_quit` runs the same check, passing over its own window's buffer for a forced `:q` and skipping it for a forced `:qa` and for `:q` in a session server's Neovim, and core reaches it through [`wolf_close_tab`](#wolf_close_tab) and through `WolfCore::show_unsaved`, which echoes for the tab a refused Close Window or Quit shows.

The search takes the order of Neovim's `check_changed_any`. The current buffer gives `E37`, and any other `E162` with the name Vim gives. Unlike native `:qa`, it does not show the refused buffer, because a refusal changes nothing.

**Every modified buffer counts, whatever its `'buftype'`.** Neovim never marks a preview scratch or a terminal buffer modified, and a buftype filter would pass over a modified help, quickfix or prompt buffer, which Neovim's own `:qa` refuses on.

### `wolf_has_unsaved()`

Close Window's and Quit's silent ask: whether [`wolf_refuse_unsaved`](#wolf_refuse_unsaved) would refuse, by the same search, echoing nothing. Core's caller is `WolfCore::request_unsaved`, which a front-end runs for every tab it would close whose Neovim ends with it, so a refusal echoes only in the tab it then shows, and which a session server runs for an `end` without force. Like [`wolf_close_tab`](#wolf_close_tab), it ends no wait.

### `wolf_switch_buffer(win, buf)`

Binds `buf` into `win` with a window-scoped `nvim_win_set_buf` — never `:edit`, so there is no disk re-read — then restores that pane's saved view for that buffer, forcing the top of the buffer when the pane has never shown it. It records no recent file, but the bind takes a [use stamp](init-lua-contract.md#the-use-stamp). A `win` that already shows `buf` is left as it is, and its live view wins over a saved one, which predates it.

The body is `pcall`-wrapped and the helper returns that `ok` flag, so a bind that throws after the caller's validity checks (an open cmdwin, a `'winfixbuf'` window, an unabandonable modified buffer) is reportable rather than silent.

### `wolf_history_set_buf(win, bufnr)`

Binds `bufnr` into `win` through `wolf_switch_buffer` and returns `bufnr`, or `0` when either handle is nil, zero, or invalid, or when the bind itself failed. Core turns a `0` into a history-cursor revert, so a target that has been wiped never silently drifts the pane.

On success it calls `_G.wolf_emit_windows` and `_G.wolf_emit_current_file`, the second load-bearing and the first hardening, as [Decisions](../runtime/nvim/README.md#decisions) says.

### `wolf_history_open(win, path)`

Binds the buffer for absolute `path` into `win`, loading it if needed, and delegates the bind, view restore, and re-emits to `wolf_history_set_buf`. Returns the bufnr or `0`.

It rebinds an ordinary file buffer whose name equals or `resolve()`s to `path` before it falls back to `bufadd` and `bufload`, because core canonicalizes `path`, which under a symlinked project root can differ from the name nvim kept, and a never-written `Untitled N.md` has no file id for nvim's own matching.

### `wolf_toggle_terminal(id)`

Opens, focuses or hides the drawer on core terminal `id`, which `WolfCore::toggle_terminal` picks or starts before it queues the call, by the rules of [The drawer](terminal-panes.md#the-drawer); the drawer window is per-tabpage and tagged `w:wolf_drawer`. Before the drawer shows `id`, any other window showing it falls back as under [`wolf_terminal_bind`](#wolf_terminal_bindid-win-split), and an `id` `wolf_terminal_exited` has handled changes nothing. A focus emits nothing, since the drawer's own `WinEnter` reports it, and an open emits `drawer_open`, the intent that makes the drawer visible.

The helper, not a front-end, decides whether the drawer is the active pane, by Neovim's current window. Every focus change a view makes is a `focus_win` on core's ordered input channel ahead of the toggle, so the current window is the active pane when the call runs, where a front-end check would race the asynchronous `wolf_active_win`.

### `wolf_terminal_bind(id, win, split)`

Shows core terminal `id` in window `win` (`0` for the current one), splitting it first through `wolf_do_split` when `split` is `"h"` or `"v"`, and returns the window or `0`. It reuses a buffer already tagged with `id`, or creates the placeholder [Terminal panes](terminal-panes.md#terminal-panes-in-the-pane-tree) specifies, but returns `0` and changes nothing for an `id` [`wolf_terminal_exited`](#wolf_terminal_exitedid) has handled, since ids are never reused.

Before it shows the placeholder, every other window showing it falls back to its alternate buffer, or to a new empty buffer when that is missing, gone or a placeholder, and a drawer window showing it closes instead. It ends with `wolf_sync_windows`, so core's snapshot holds the binding and each fallback when the call returns.

### `wolf_terminal_exited(id)`

Records `id` as exited, so a later bind or toggle of it is refused, then closes every window showing terminal `id`, giving the tab's last pane, the drawer not counting, a new empty buffer instead, and returns how many it closed or emptied. It then deletes every buffer still tagged with `id`, so no hidden placeholder names an exited terminal. Core removes the terminal from its registry when the call ends.

### `wolf_terminal_close(win)`

Closes window `win` unless it is the tab's last pane, the drawer not counting, as `wolf_do_close` does, for core's `<C-w>c` and `<C-w>q` in a terminal pane. The drawer itself closes whenever its tabpage holds another window.

### `wolf_toggle_full_width()`

Flips `b:wolf_full_width` on the effective buffer, then re-emits current-file and windows, since writing a buffer variable fires no autocmd. The flag lives per buffer because full width is a property of the document. From a preview scratch with a valid `b:wolf_preview_source_bufnr` it targets the source, so toggling from either view resizes both. A terminal placeholder's flag starts `true`, as [the spec](terminal-panes.md#terminal-panes-in-the-pane-tree) gives, and stays toggleable.

### `wolf_suppress_windows(fn)`

Runs `fn` with `wolf_windows` emits suppressed through `_G.wolf_windows_suppressed`, then re-emits once from the outermost call so core sees the settled state. Nests safely.

It exists because coalescing cannot fix a multi-step window build: a `botright split` fires `WinNew` and `WinEnter` synchronously while the new window still shows the previous buffer, untagged, so those emits must be suppressed, not corrected later. Set the flag only through this helper, which clears it even when `fn` errors: a flag left set kills window tracking until the process exits.

### `wolf_ensure_preview_buf(source_buf, source_path)`

Creates or reuses the preview scratch buffer for `source_buf` and returns its bufnr, memoized in `_G.wolf_preview_bufs` keyed by source buffer number. The buffer is an unlisted scratch, is named `Preview: <cwd-relative path>`, is `nomodifiable`, holds its page's rendered text, which core writes through [`wolf_set_preview_text`](#wolf_set_preview_textsource_buf-buf-tick-first-last-lines), and carries `b:wolf_preview_source` (the source's absolute path) and `b:wolf_preview_source_bufnr`. Those two variables are what the path-based trackers skip on and what the preview window scan reads.

It makes a new scratch in place of one Neovim wiped or unloaded, and wipes an unloaded one first, since `:bdelete` unloads a scratch, clears its options and variables and keeps its name.

A rename of the source, as `:saveas`, rewrites the scratch's `b:wolf_preview_source` and its name, through a `BufFilePost` autocmd [`wolf_setup_preview`](init-lua-contract.md#wolf_setup_previewchan) installs.

Unlisted is deliberate: the buffer picker lists one row per file, the source buffer, which [`wolf_preview_file`](#wolf_preview_filewin-path) lists on success, so the scratch contributes no `Preview: ` row and its name serves only the window title. Two sources sharing a cwd-relative path get a bufnr-disambiguated name, so the second preview still opens.

### `wolf_set_preview_text(source_buf, buf, tick, first, last, lines)`

Writes `lines` over the lines `first` to `last` of the preview scratch of `source_buf`, 0-based and end-exclusive as `nvim_buf_set_lines` takes them, and returns the scratch's buffer number and its `changedtick` after the write as `{ buf, tick }`. Unless `buf` is `0`, it writes only while the scratch is buffer `buf` at changedtick `tick`, the pair core's last write of it returned, and otherwise writes nothing and returns `{ 0, 0 }`, as it does for a source with no valid scratch and for a write Neovim refuses.

It sets the scratch's `undolevels` to `-1` and lifts its `modifiable` for the write, and sets `nomodifiable` after it whether or not the write took, so a write leaves the scratch as [The buffer](preview-navigation.md#the-buffer) says. Core's preview renderer calls it as [The buffer](preview-navigation.md#the-buffer) says, with a `buf` of `0`, a `first` of `0` and a `last` of `-1` for the whole text.

### `wolf_set_pager_view(win, first_line, first_col, last_line, last_col)`

Holds the view of a preview's page that core read for window `win`, as [The view](preview-navigation.md#the-view) says, replacing the view it held: from line `first_line` at byte column `first_col` to line `last_line` at byte column `last_col`, the lines 1-based and the columns 0-based. It does nothing for a window that is not valid or shows no preview scratch, and a view held for another buffer than the window shows counts as none.

When the window's cursor lies before the view's first position or past its last, it moves the cursor to the first and notifies [`wolf_pager`](init-lua-contract.md#when-wolf_pager-is-sent) for the window, a move that counts no `follow`. It moves no cursor while the window is current and Neovim is in any mode but Normal, so a selection keeps its ends and a pending operator its start.

### `wolf_open_preview()`

Replaces the active pane's buffer with its preview scratch and returns the preview buffer's number, or `0` when the active buffer's filetype is not `markdown`, the same gate as the Preview command.

It sends the source buffer's cursor before the bind, while a normal window still shows the source to read it from; a front-end follows it only once an editor pane shows the source ([Cursor position](preview.md#cursor-position)). Ends with the windows and current-file re-emits.

### `wolf_edit_source()`

The inverse of `wolf_open_preview`: replaces the active pane's preview with its source file in place and returns the source bufnr, or `0` unless the current buffer is a preview scratch.

Binding prefers `nvim_win_set_buf` with the recorded source bufnr and falls back to `:edit`ing the recorded path when that bufnr is stale. It records no recent file. Ends with the same two re-emits.

### `wolf_preview_buffer(win, bufnr)`

Previews an already-open buffer: binds `bufnr`'s preview scratch into window `win`, else the current window, and returns the source bufnr, or `0` when `bufnr` is invalid, unnamed, or not Markdown, on which the front-end falls back to a plain `switch_buffer`.

The gate honors an already-set filetype and otherwise asks `vim.filetype.match`, setting the filetype on a match. It `bufload`s the buffer, because a `:badd`-ed buffer can be buflisted yet unloaded and the render pull needs its lines. Ends with the same two re-emits.

### `wolf_preview_file(win, path)`

The disk-path front half of `wolf_preview_buffer`: previews the Markdown file `path` in window `win`, where `path` is already absolute, resolved by core's link classification from a clicked link or by the front-end from a picked file. Returns the source bufnr, or `0` when `path` is empty, unreadable, or not Markdown.

It `bufadd`s and `bufload`s the source, then delegates the gate, bind, and re-emits to `wolf_preview_buffer`. Only on success does it mark the source buflisted, which gives a preview-only file its buffer-picker row. It deliberately does not re-emit the cursor: the source is loaded in the background with no window, so it carries no meaningful position.

### `wolf_preview_in_other(target_win)`

Previews the active pane's Markdown file in another pane and returns the source bufnr — not the scratch, since the front-end joins `previews()` rows on the source — or `0` unless the active filetype is `markdown`. The gate runs before any split, so a mis-timed palette activation never changes the layout. `target_win` is the front-end-resolved window, `0` when the front-end wants a split.

A usable target, a valid window other than the current one and not a terminal pane, receives the scratch with focus untouched. Anything else takes the split path: the new pane `wolf_do_split("v")` puts right of `from` gets the scratch. Focus stays on the source editor either way, following the edit-mode view of the document. The cursor pre-emit, the re-emits and the no-MRU rule are `wolf_open_preview`'s.

### `wolf_edit_in_other(target_win)`

Edits the document of the active preview pane, its source, or of a window that edits in place, its own buffer, in another pane, and returns `nvim_win_get_buf` of the bound window, or `0` unless the current buffer carries `b:wolf_preview_source` or the current window is one [`wolf_set_in_place`](#wolf_set_in_placewins) recorded — gated before any split, like its sibling. Returning the bound window's buffer rather than the recorded bufnr is deliberate: the stale-bufnr `:edit` fallback still reports non-zero, a divergence from `wolf_edit_source`.

A target `wolf_preview_in_other` would use has the document bound into it, as `wolf_edit_source` binds, and is focused, and from a window that edits in place it takes that window's cursor. On the split path the new right window keeps what the original window showed, and the original window edits the document, with the focus: from a preview the source is bound into it, and from a window that edits in place both windows show its buffer at its cursor.

It records no recent file and re-emits the current file, as `wolf_edit_source` does, then ends with `wolf_sync_windows`, so core holds the split, the focus and every window when the helper answers.

### `wolf_open_split_left(path)`

Opens `path` with `topleft vsplit` through [`wolf_path_cmd`](#wolf_path_cmdcmd-path-bang-mods), a new window left of the whole tab, and returns that window, which is current, or `0` when the split fails, its error shown as a toast. It ends with `_G.wolf_sync_windows`, so core's snapshot holds the window when it returns. It emits no `wolf_layout` split, because a front-end applies a split intent to the pane it came from, never to the whole tab; the caller binds the window it is handed. A missing `path` opens as a new buffer for it.

### `wolf_wait_register(path, id)`

Registers `wolf --wait` `id`, from core's `RegisterWait`, on the listed buffer named `path`, comparing full paths, then resolved ones. It never creates or loads a buffer. With no such buffer it ends the wait with `1` at once.

The `WolfWait` augroup, which `wolf_setup_layout` installs, notifies **`wolf_wait_ended`** with `(ids, status)`. A buffer ends its waits with `0` when [§6](cli-and-file-open.md#6-waiting) counts it closed. A hide ends nothing: once the buffer shows in no window, a **`wolf_wait_live`** request asks core which of its waits are still connected, since a killed command leaves its wait registered ([mechanism](../notes/runtime/nvim/init.lua.md#a-hide-asks-core)). While any is, it echoes `wolf --wait is still waiting for <file>` into the message history, which shows as a toast.

A typed `:cq`, in any spelling, is routed. In a window showing a waited buffer it ends that buffer's waits with `1` and `bdelete!`s it rather than quitting, because a captive Neovim that quits is a crash, which would end every wait in the tab ([§6](cli-and-file-open.md#6-waiting)). Anywhere else it runs Neovim's own `:cquit` as typed.

### `wolf_next_untitled(cwd, exclude_buf, extra_collision)`

Pure name generator. Returns `(name, abspath)` for the first index whose name collides with neither a file or directory on disk in `cwd` nor any existing buffer's name, skipping `exclude_buf`. Index 1 is un-numbered `Untitled.md`, so the literal `Untitled 1.md` is never generated.

Buffer collisions consider every valid buffer, listed or not and loaded or not, because any of them can raise E95. The optional `extra_collision(abspath)` predicate adds a collision source, so the generator stays pure; every naming call site passes [`wolf_untitled_swap_exists`](#wolf_untitled_swap_existsabspath).

### `wolf_name_untitled(buf, extra_collision)`

Names `buf` with the first free Untitled name in `getcwd()` and sets its filetype to `markdown`, which is what makes the in-app preview gate pass. It never writes to disk and never touches `buftype` or `bufhidden`, so the buffer stays a normal, modifiable, unsaved document until the user saves it. `swapfile` changes only through the long-path guard under [Decisions](../runtime/nvim/README.md#decisions).

`nvim_buf_set_name` is retried on an E95 race, and after a few attempts the buffer is left unnamed rather than raising; a stale swap is avoided by name, never caught ([Decisions](../runtime/nvim/README.md#decisions)). Naming fires `BufFilePost` and `FileType`, so the trackers re-emit the new name; inside the startup `VimEnter` callback `BufFilePost` does not fire, so it runs the long-path swap sync itself ([why](../notes/runtime/nvim/init.lua.md#long-path-swaps)).

### `wolf_name_untitled_current(extra_collision)`

Guarded re-home of the current buffer into the working directory. It proceeds only when the buffer is normal (`buftype == ""`), unmodified, not a preview scratch, and either unnamed or carrying an existing `Untitled.md` / `Untitled N.md` name that is not yet on disk — so a real saved file is never renamed. Core's `Chdir` arm calls it after a `:tcd`, and the `WolfUntitled` `VimEnter` autocmd calls it at startup when exactly one buffer is listed.

### `wolf_new_untitled()`

Runs `:enew` and names the resulting buffer. The previous buffer stays listed if it carried a real name, so repeated calls walk `Untitled.md`, `Untitled 2.md`, `Untitled 3.md`.

### `wolf_untitled_swap_exists(abspath)`

Whether a Wolf-owned swap file already exists for `abspath`, meaning a crashed nvim left unsaved edits for that exact path. Every naming call site passes it as the `extra_collision` predicate, so no naming path opens a swap beside a stale one ([Decisions](../runtime/nvim/README.md#decisions)).

Two criteria, either sufficient: the `%`-mangled `.swp` nvim's own `findswapname` would pick, and any swap in `WOLF_SWAP_DIR` whose recorded owner path, expanded forward from nvim's `~<user>/…` form, is `abspath` ([why](../notes/runtime/nvim/init.lua.md#owner-path-matching)).

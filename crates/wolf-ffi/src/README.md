# wolf-ffi/src

`lib.rs` is the crate root: one `#[swift_bridge::bridge] mod ffi` plus the hand-written Rust glue behind it. It builds as a `staticlib` (the archive the `.app` links through the generated Swift) and as an `rlib`, so the Rust integration tests link and drive the same surface headlessly with no Swift runtime present. `bin/gen_bindings.rs` regenerates the committed bindings.

Read [`wolf-ffi-decisions.md`](../../../notes/wolf-ffi-decisions.md) first. It holds the durable constraints behind this file — the registered C function pointer that carries the wake, the per-core wake tokens, the wake channels, the append-only discriminant rule, and the generated-bindings workflow — and none of that is repeated here.

**Shapes that repeat across the whole surface.** Knowing these makes the entries below read as signatures rather than as a list of exceptions.

- Anything returned inside a `Vec`, or carrying an owned `String`, is an opaque `extern "Rust"` type read back through accessor methods. swift-bridge emits `Vec` support only for opaque types, and a transparent `swift_repr = "struct"` cannot hold a `String`. `FfiColor`, `FfiKeyEvent`, `FfiMouseEvent`, and `FfiScrollEvent` are the only transparent structs; they are re-exported at the crate root so rlib consumers can name them.
- Every entry point is infallible across the boundary. A shut-down core yields an empty-backed value — a `0x0` frame, an empty `Vec`, `""`, `false`, `0` — instead of an error, so the Swift side needs no error channel.
- Colors reach Swift already resolved in Rust against the snapshot's `HighlightTable`. Swift never re-resolves a highlight id.
- A session handle (`FfiFileSearch`, `FfiSearch`, `FfiCommandPalette`, `FfiBufferPicker`) is main-thread-only and uses a `RefCell` for interior mutability behind the bridge's `&self`. Dropping an `FfiSearch` cancels its ripgrep subprocess.
- The bridge module carries a scoped `#[allow(clippy::all, missing_docs, unused)]`, and the crate carries `#![allow(clippy::unnecessary_cast)]` because the macro expansion emits same-type raw-pointer casts into sibling items that a module-scoped allow cannot reach.

## The bridge surface

### Lifecycle

- `wolf_ffi_start(init_lua: String, cwd: String, cols: u16, rows: u16) -> Option<WolfCoreHandle>` — `init_lua` and `cwd` are filesystem paths. Logs and returns `None` on any startup error. Mints this core's wake token. Takes the core's terminfo directory from `WOLF_TERMINFO_DIR` through `wolf_core::terminfo_dir_from_env()` rather than a parameter, so the Swift signature is unchanged; `TabCore.swift` defaults that variable to the bundle's.
- `WolfCoreHandle` — Opaque and main-thread-only: `WolfCore` is not `Send`. Its `RefCell<Option<WolfCore>>` lets `shutdown` take the core by value while the bridge only ever hands Swift a `&self`.
- `wake_token(&self) -> u64` — Routing identity for this core's wakes. Tokens start at 1, leaving 0 free as the front-end's "no core" sentinel.
- `shutdown(&self)` — Takes the core out of the handle and drops it; every method afterwards returns its empty-backed value.
- `set_ui_focus(&self, gained: bool)` — `nvim_ui_set_focus`, reporting whether the tab this core serves has focus. nvim fires `FocusGained` on every `true`, which runs the autoread `:checktime`, so the front-end sends each edge once.

The `extern "C"` wake registrations, `wolf_ffi_set_wake` and its siblings, live in `generated/wolf_ffi_wake.h` rather than in `mod ffi`; see [`wolf-ffi-decisions.md`](../../../notes/wolf-ffi-decisions.md).

### Liveness and restart

- `liveness(&self) -> u8` — `mod liveness`. A lock-free snapshot read, no RPC, so the front-end can call it on every wake to drive the crash and stall overlay.
- `restart(&self) -> bool` — Force-kills and respawns the captive nvim in place, re-running the setup chain. Capture `open_files_for_tabpage` before calling, keyed by `active_tabpage`, which a dead core still answers: a respawn wipes the mirror.
- `open_files_for_tabpage(&self, tab: i64) -> FfiOpenFiles` — The Tier-1 open-file mirror; a snapshot read, no RPC. Only `active_path` is per-tabpage; `files` is not (below).
- `FfiOpenFiles::active_path(&self) -> String` — `""` for an unnamed buffer.
- `FfiOpenFiles::files(&self) -> Vec<String>` — Absolute paths. Reopen the active one last so it lands focused. This is the instance-global buflisted set, so a core showing several tabpages over-reopens.

### Render and frame

- `read_frame(&self) -> FfiFrame` — The active grid.
- `read_frame_for_grid(&self, grid: u64) -> FfiFrame` — One per pane, plus grid 1 for the command-line strip. An absent grid yields a `0x0` frame, which Swift reads as "grid gone".
- `resize(&self, cols: u16, rows: u16)` — The outer UI size.
- `resize_grid(&self, grid: u64, cols: u16, rows: u16)` — One window grid, in cells. nvim echoes the authoritative size back via `grid_resize`.

`FfiFrame` accessors:

- `cols() -> u16`, `rows() -> u16` — Both 0 marks an absent grid.
- `cursor_row() -> u16`, `cursor_col() -> u16` — Grid-local.
- `cursor_shape() -> u8` — `mod cursor_shape`.
- `cursor_cell_percentage() -> u32` — The mode's cursor width as a percentage of the cell.
- `cursor_visible() -> bool` — Per-grid: true only when the cursor sits on this frame's grid.
- `grid_id() -> u64` — The grid this frame was packed from.
- `cursor_grid() -> u64` — The grid the cursor lives on at pack time, so a pane can tell a foreign cursor from its own.
- `default_fg() -> FfiColor`, `default_bg() -> FfiColor` — The theme defaults.
- `cursor_fill() -> FfiColor`, `cursor_glyph() -> FfiColor` — Reverse-video cursor colors, honoring the `WolfCursor` theme group first. Two scalar accessors rather than a `Vec<FfiColor>`, which swift-bridge cannot emit for a transparent struct.
- `cells() -> Vec<FfiCell>` — Flat and row-major, `cols * rows` entries.
- `topline()`, `botline()`, `curline()`, `linecount() -> u64` — The viewport, as nvim's `win_viewport` reports it; `botline` is one past the last visible line. All 0 when the grid has no window.

`FfiCell` accessors:

- `text() -> String` — One grapheme cluster; empty for a wide-char trailing placeholder or a never-painted cell.
- `fg()`, `bg()`, `special() -> FfiColor` — Already resolved; `special` is the underline color.
- `flags() -> u8` — The `mod flag` bitset.

`FfiColor { rgb: u32, set: bool }` is a packed `0x00RRGGBB` plus an is-set flag, standing in for `Option<Rgb>` across a boundary with no `Option`. `FfiFrame::from_snapshot` and `from_snapshot_grid` are `pub` on the rlib so the headless `tests/frame_pack.rs` can pack a snapshot with no live core behind it.

### Input

- `send_key(&self, ev: FfiKeyEvent)` — Mapped into a `wolf_core::KeyEvent` here, so nvim notation stays core's business.
- `send_mouse(&self, ev: FfiMouseEvent)` — `nvim_input_mouse` against `ev.grid`. An unrecognized button or action discriminant drops the event silently.
- `send_scroll(&self, ev: FfiScrollEvent)` — `nvim_input_mouse("wheel", …)`. Same drop-on-unknown-discriminant contract.
- `FfiKeyEvent { kind, ch, fnum, ctrl, shift, alt, meta }` — Transparent. `kind` per `mod kind`; for a char key, `ch` is the already-shifted Unicode scalar, and Swift did the shifting.
- `FfiMouseEvent { button, action, grid, row, col, ctrl, shift, alt }` — Transparent. `grid` is the target window grid under `ext_multigrid` and `row`/`col` are grid-local.
- `FfiScrollEvent { direction, grid, row, col }` — Transparent. Same grid-local convention.
- `copy_selection(&self) -> String` — The visual selection yanked to text. Blocks briefly; `""` when not in visual mode or the selection is empty, and Swift writes the pasteboard only for a non-empty result.
- `paste(&self, text: String)` — `nvim_paste`.
- `is_visual_mode(&self) -> bool` — Gates the Neovim source of Edit > Copy; a selection in a Markdown preview enables that item without core's involvement.

### Panes and windows

- `drain_intents(&self) -> Vec<FfiLayoutIntent>` — Splits, focus-direction requests, and drawer opens, in arrival order.
- `windows(&self) -> Vec<FfiWinInfo>` — Every window nvim reports; Swift filters for live editor windows.
- `grid_for_win(&self, win: i64) -> u64` — 0 when no window maps to it.
- `active_win(&self) -> i64` — 0 until nvim reports one.
- `focus_win(&self, win: i64)` — Click-to-focus and resolved focus-direction moves.
- `close_pane(&self)` — Close Pane: closes the split rather than the buffer, through `init.lua`'s [`wolf_close_pane`](../../../runtime/nvim/README.md#wolf_close_pane). On the tab's last pane, the terminal drawer not counting, it closes the tab as `:q` does there.
- `split_horizontal(&self)`, `split_vertical(&self)` — Stacked (`:split`) and side-by-side (`:vsplit`) splits of Neovim's current window, through `WolfCore::split_pane`.
- `open_split_left(&self, path: String) -> i64` — [`WolfCore::open_split_left`](../../wolf-core/src/README.md#apirs), the whole-tab split with `path` on the left. No split intent follows, so the caller binds the window it returns. Blocks briefly; 0 on failure or after shutdown.
- `rebuild_tab(&self, tab: &FfiAppTab) -> Vec<i64>` — Realizes a saved tab's root in the current tabpage's lone window, returning the window handles in leaf order; empty when the tab has no root or the core is gone. Rust renders it with `wolf_core::app_state::tab_rebuild_spec`, so no front-end renders the spec, and it checks no file, so pass it `FfiAppTab::restored`'s output. Sizes come from the front-end's weights. When it returns, `win_buffer` and `previews` already report every returned window, so a state commit straight after it reads the restored files rather than the startup buffer. A terminal pane's window already shows its new session, and Neovim's current window and `active_win` are already the zoomed pane's, else the focused pane's, when the tab names one.
- `pane_status_for_grid(&self, grid: u64) -> FfiPaneStatus` — The statusbar strings for the window drawing into `grid`.
- `win_buffer(&self, win: i64) -> FfiWinBuffer` — What window `win` shows, read from core's `win_buffers` by handle. That map spans every tabpage, so a window on a tabpage that is not current is still reported, where `pane_status_for_grid` joins through the current-tabpage `windows` map and answers `[No Name]`. The front-end reads persisted leaf paths through it.
- `window_cursor(&self, win: i64) -> FfiWindowCursor` — Window `win`'s cursor and top line, read from Neovim through `WolfCore::window_cursor` for the state capture. It blocks, and a stalled Neovim costs the whole RPC timeout, so check liveness first.
- `toggle_full_width(&self)` — Flips `b:wolf_full_width` on the effective buffer, which for a preview scratch is the source buffer.
- `is_full_width_active(&self) -> bool` — Drives the View > Use full width for content checkmark.
- `full_width_for_win(&self, win: i64) -> bool` — The per-window flag the front-end threads into a pane's geometry.
- `FfiLayoutIntent::kind/orientation/dir/from/win` — A tagged flattening of `wolf_core::LayoutIntent`. Fields a given kind does not use read as 0; a drawer open reuses the `win` field for the new drawer window rather than adding a bridged field.
- `FfiWinInfo::grid/win/hidden` — `grid` is `>= 2` for editor windows.
- `FfiPaneStatus::filename/display_path/abs_path` — core's `PaneStatus`, whose rules are [`pane_status.rs`](../../wolf-core/src/README.md#pane_statusrs)'s. `abs_path` is never relativized.
- `FfiWinBuffer::reported/abs_path/terminal` — `reported` is whether `win_buffers` has the window; it is false for an unknown window or a shut-down core. `abs_path` is the canonical path `FfiPaneStatus::abs_path` gives a current-tabpage window, `""` when unnamed or unreported. `terminal` is the session the window shows, and a non-zero value is what makes its pane a terminal pane.
- `FfiWindowCursor::found/line/col/top_line` — `found` is false for `win <= 0`, an unknown window, an RPC error or timeout, or a shut-down core, and every other field then reads 0. `line` and `top_line` are 1-based, and `col` is a 0-based byte column.

### Terminal sessions

[Terminal panes](../../../specs/terminal-panes.md) owns the contract and core's [`terminal.rs`](../../wolf-core/src/README.md#terminalrs) the behaviour; these are thin maps onto `WolfCore`'s session methods. A session id is a `u64`, and `0` means none.

- `open_terminal(&self, win: i64, target: u8, command: String) -> u64` — `target` per `mod terminal_target`, and a `win` of 0 is Neovim's current window. `""` runs the user's shell and anything else runs as `/bin/sh -c <command>`, so the session's `shell` reads `sh`. The command is one string because only tests pass one and swift-bridge is not known to accept a `Vec<String>` parameter. Blocks briefly; 0 on failure, for an unknown `target` or after shutdown.
- `bind_terminal(&self, id: u64, win: i64, target: u8) -> bool` — Shows a running session as `open_terminal` places a new one; false for an unknown id or `target`.
- `queue_bind_terminal(&self, id: u64, win: i64, target: u8) -> bool` — `bind_terminal` through the input queue, behind everything queued before it, for the rebind after a restart. Never blocks; false for an id with no running session, an unknown `target` or a gone core.
- `toggle_terminal(&self)` — Opens, focuses or hides the drawer, by the cases [the spec](../../../specs/terminal-panes.md#the-drawer) gives, starting its session when none is live.
- `terminal_cwd(&self, id: u64) -> String` — The directory to persist as a terminal leaf's path; `""` when unknown.
- `terminal_frame(&self, id: u64) -> FfiTerminalFrame` — The empty frame, version 0 and `0x0`, for an unknown id or after shutdown.
- `terminal_key(&self, id: u64, ev: FfiKeyEvent)` — Goes through core's `<C-w>` router, so a chord may act on Neovim's windows instead of reaching the program.
- `terminal_text`, `terminal_paste(&self, id: u64, text: String)` — Text as typed, such as an input method's commit, and a paste, which is bracketed when the program set mode 2004.
- `terminal_mouse(&self, id: u64, kind: u8, button: u8, x: f64, y: f64, mods: u8)` — `kind` per `mod terminal_mouse_kind`, `button` per `mod mouse_button` with `NONE` for motion with nothing held, `mods` per `mod terminal_mods`. `x` and `y` are pixels from the content area's top-left, in the cell pixels of the last `resize_terminal`. An unknown discriminant drops the event.
- `terminal_scroll(&self, id: u64, direction: u8, lines: u16, x: f64, y: f64, mods: u8)` — `direction` per `mod scroll_dir`, the rest as `terminal_mouse`.
- `terminal_focus(&self, id: u64, gained: bool)` — Pane focus or window activation, reported to a program that set mode 1004.
- `resize_terminal(&self, id: u64, cols: u16, rows: u16, cell_w_px: u32, cell_h_px: u32)` — Sizes the session and its pty. The cell pixel size is also the unit of later pointer positions.
- `close_terminal(&self, id: u64)` — Hangs the session up.
- `assign_tab_id(&self) -> String` — A fresh [tab ID](../../../specs/cli-and-file-open.md#3-tab-ids), lowercase, which every session the core starts from then on carries. `""` after shutdown.
- `live_terminals(&self) -> Vec<u64>` — Running sessions, ascending. An exited session is not listed, though its frame stays readable.
- `terminal_selection_text(&self, id: u64) -> String` — `""` when nothing is selected.

Mouse and scroll take scalar arguments and a `mods` bitset rather than transparent structs. That keeps each method at seven inputs counting `self`, inside `clippy::too_many_arguments` without an allow.

`FfiTerminalFrame` shares core's `Arc<TerminalFrame>`, so a read copies no cells until `row_cells`. Every accessor answers 0, `false`, `""` or an unset colour out of range and on the empty frame.

- `version()`, `cols()`, `rows()` — `version` is monotonic per session.
- `row_version(row: u16) -> u64` — The frame version at which the row last changed, which is what lets a painter repaint only newer rows.
- `row_cells(row: u16) -> Vec<FfiTerminalCell>` — One row, left to right.
- `row_has_selection(row)`, `row_selection_start(row)`, `row_selection_end(row) -> u16` — The selected columns, inclusive.
- `has_cursor`, `cursor_col`, `cursor_row`, `cursor_visible`, `cursor_blinking`, `cursor_style() -> u8` — `has_cursor` is false while the cursor is scrolled out of view, and the rest then read 0, `false` or `BLOCK`. `cursor_style` per `mod terminal_cursor_style`.
- `default_fg`, `default_bg`, `cursor_color() -> FfiColor` — `cursor_color` is unset when the editor sets none.
- `scrollbar_total`, `scrollbar_offset`, `scrollbar_len() -> u64` — In rows; the offset is `total - len` at the bottom.
- `mouse_tracking() -> bool`, `title`, `pwd`, `shell() -> String` — `pwd` is `""` when the shell reported none, and `shell` is the program's basename.
- `has_exited() -> bool`, `exit_code() -> i32` — The code is 128 plus the signal for a signal death, 0 while running.

`FfiTerminalCell::text/fg/bg/flags/underline/width` — `text` is `""` for an empty cell or a spacer. `fg` and `bg` are unset for the frame's default and never swapped for inverse, which the painter resolves. `flags` per `mod terminal_flag`, `underline` per `mod terminal_underline`, `width` per `mod terminal_cell_width`.

### Tabpages

Core's tabpage API, for a front-end whose tabs are tabpages of one Neovim. A macOS tab's core holds one tabpage, and macOS reads only `active_tabpage` here, for its restart capture.

- `create_tabpage(&self, cwd: String) -> i64` — Optionally roots the tabpage at `cwd` via `:tcd`; an empty string skips it. Blocks briefly. 0 when the core is gone, and the caller then drops the would-be tab.
- `current_tabpage(&self) -> i64` — The authoritative current tabpage, via a blocking RPC.
- `active_tabpage(&self) -> i64` — The current tabpage read from the snapshot with no RPC, so a dead core still answers it.
- `cwd_for_tabpage(&self, tab: i64) -> String` — A tabpage's canonicalized `:tcd` cwd, authoritative for a tabpage that is not current. `""` for a closed or unknown handle.
- `set_current_tabpage(&self, tab: i64)` — Makes `tab` current; the front-end drives every tabpage switch.
- `close_tabpage(&self, tab: i64)` — A last-tabpage close is swallowed: a front-end ends the last tabpage by shutting the core down.

### Documents and directories

- `open(&self, path: String)` — Absolute path. The core's input pump records the file MRU.
- `open_at(&self, path: String, line: u64, col: u64)` — Open and jump. `line` is 1-based, `col` a 0-based byte offset.
- `chdir(&self, path: String)` — `:tcd`, the current tabpage's cwd; a macOS tab's core holds one tabpage, so the whole tab moves ([why](../../../notes/wolf-macos-decisions.md#one-neovim-per-tab)).
- `cwd(&self) -> String` — nvim's live canonicalized cwd, tracking `:cd` and `DirChanged`.
- `current_file(&self) -> String` — `""` for an unnamed buffer.
- `new_buffer(&self)` — An empty markdown-typed buffer named the next free `Untitled N.md`, not written to disk.
- `recent_dirs(&self) -> Vec<String>` — [`WolfCore::recent_dirs`](../../wolf-core/src/README.md#apirs) as strings, empty once the core is gone. Drives File > Open Recent.
- `record_recent_dir(&self, path: String)` — [`WolfCore::record_recent_dir`](../../wolf-core/src/README.md#apirs), Open Folder's record of the folder it opened, on the core of the tab that lands there. A no-op once the core is gone.
- `wolf_ffi_ancestors_to_reveal(rel_path: String) -> Vec<String>` — A free function, no session needed: the ancestor directories the sidebar expands before revealing a file.

### The open channel

The app's side of the [`wolf` command's channel](../../../specs/cli-and-file-open.md#2-the-channel), over core's [`OpenListener`](../../wolf-core/src/README.md#open_channelrs). The listener is process-wide, not per core ([why](../../../notes/wolf-core-decisions.md#opening-files-from-outside-wolf)).

- `wolf_ffi_open_listen(state_dir: String) -> String` — Binds the listener in `state_dir`, `""` meaning core's, first dropping one already bound. `""` on success, else the error's message.
- `wolf_ffi_open_stop()` — Drops the listener, which removes its socket.
- `wolf_ffi_open_drain() -> Vec<FfiOpenItem>` — The requests taken since the last drain, in arrival order, each resolved through `OpenRequest::target` and holding its `wolf --wait`, if any.
- `wolf_ffi_open_item(path: String) -> FfiOpenItem` — `path` resolved as a request with no tab ID, which is Finder's route ([§7](../../../specs/cli-and-file-open.md#7-finder-and-gnome-files)). `""` is an activate.
- `FfiOpenItem::kind/path/tab_id` — `kind` per `mod open_kind`, `tab_id` lowercase; a string is `""` when absent.
- `FfiOpenItem::waits() -> bool` — Whether the item still holds a wait.
- `WolfCoreHandle::wait_on(&self, item: &FfiOpenItem)` — Takes the item's wait and hands it to [`WolfCore::wait_on`](../../wolf-core/src/README.md#apirs) for the item's file, queued behind its placement. A no-op for an item with no wait; a target that is not a file, or a core shut down, ends the wait with `1`.

**Take drained items with `pop()`, never by iterating the vec.** Iterating a `RustVec` only borrows its items, and dropping the vec drops every item still in it, which ends each wait with `1` before the file is placed.

### Commands and the command palette

- `drain_commands(&self) -> Vec<FfiCommand>` — User-triggered `:Wolf…` Ex-commands and `require('wolf')` Lua calls, in arrival order.
- `request_close_tab(&self) -> u8` — `mod close_tab_answer`: Close Tab's check in the tab's Neovim, through [`WolfCore::request_close_tab`](../../wolf-core/src/README.md#apirs). It blocks up to the RPC timeout, so a front-end asks only an `ALIVE` core. `CLOSING` means the tab closes on its drained `close_tab`, and `NO_ANSWER`, which a shut-down core also gives, means the caller closes the tab unchecked.
- `request_unsaved(&self) -> u8` — `mod unsaved_answer`: Close Window's and Quit's silent ask of the tab's Neovim, through [`WolfCore::request_unsaved`](../../wolf-core/src/README.md#apirs). It blocks as `request_close_tab` does. `NO_ANSWER`, which a shut-down core also gives, counts as clean.
- `show_unsaved(&self) -> bool` — Echoes E37 or E162 in the tab a refused Close Window or Quit shows, once it is selected: `true` when it echoed, and `false` when nothing is unsaved, on an error or for a shut-down core.
- `FfiCommand::kind() -> u8` — `mod command_kind`. The packing match is exhaustive, so a new `wolf_core::Command` variant is a compile error here.
- `wolf_ffi_command_count() -> u8` — A free function, no session needed: `wolf_core::COMMAND_SPECS.len()`, one past the highest `command_kind`. Panics should the registry outgrow a `u8`, which the discriminants could not carry either.
- `wolf_ffi_command_kind(id: String) -> u8` — A free function, no session needed: the `command_kind` the command with registry id `id` drains as, or `u8::MAX` for an unknown id. The app calls neither function. They exist for the tests: `CommandSeamTests` checks Swift's decode against the registry through both, and the Rust tests read a kind by id rather than hand-typing it.
- `command_palette(&self) -> FfiCommandPalette` — Seeded with the recent directories and the command MRU.
- `FfiCommandPalette::add_window(&self, index: u16, cwd: String)` — One other open window; the caller excludes the current one. An empty `cwd` renders as "Untitled".
- `FfiCommandPalette::ranked(&self, query: String, max: usize) -> Vec<FfiCommandRow>` — Assembles the static commands, the added windows, and the recent directories, ranked MRU-first. There is no wake: candidates are fixed when the palette opens, and this re-filters synchronously per keystroke.
- `FfiCommandPalette::record(&self, key: String)` — Writes a row's `mru_key` into the global command MRU on activation.
- `FfiCommandRow::display/row_kind/command_kind/window_index/path/mru_key` — `row_kind` per `mod palette_row_kind`. `command_kind` is meaningful only for a static row, `window_index` only for a switch-window row, `path` only for an open-recent row.

### File picker

- `start_file_search(&self) -> FfiFileSearch` — A streaming traversal of the core's cwd, fed by the file-search wake.
- `FfiFileSearch::ranked(&self, query: String, max: usize) -> Vec<FfiFileEntry>` — Ranks in Rust with the bounded top-N variant, which heaps over the match set instead of sorting it. An empty query lists everything MRU-first.
- `FfiFileSearch::version(&self) -> u64` — Live snapshots start at 1, so 0 uniquely means no session backs this handle. The sidebar reloads only when it advances.
- `FfiFileEntry::display/path` — `display` is relative to the search root and is the string ranked; `path` is absolute and goes back to `open`.

### File tree

- `start_tree_search(&self) -> FfiFileSearch` — A separate, long-lived session for the sidebar, fed by its own tree wake.
- `FfiFileSearch::children_of(&self, dir: String) -> Vec<FfiTreeNode>` — Immediate children of `dir` (`""` is the root), directories first then files. Served from a version-keyed index cache, because AppKit's outline reload issues many calls at a single snapshot version.
- `FfiFileSearch::rel_path_for(&self, abs: String) -> String` — Exact entry-path match; `""` when no streamed entry matches.
- `FfiTreeNode::name/rel_path/abs_path/is_dir` — `abs_path` is `""` for a directory node.

### Content search

- `start_search(&self, query: String, use_regex: bool, case_sensitive: bool, all_files: bool) -> FfiSearch` — A ripgrep-backed session fed by the search wake. The three booleans are the panel's toggle buttons. An unset `WOLF_RG_BIN` degrades to no results rather than an error.
- `ignorecase(&self) -> bool` — Read once to seed the panel's case-sensitivity toggle as its inverse. Blocks briefly.
- `FfiSearch::version(&self) -> u64` — Same zero-means-absent convention as `FfiFileSearch::version`.
- `FfiSearch::files(&self, budget: u32) -> Vec<FfiSearchFile>` — `budget` is a character count for the context window around each match. Memoized on `(version, budget)`, for the same reload-storm reason as the tree index cache.
- `FfiSearchFile::label/rel_path/abs_path/matches` — `label` is `"<basename> - <parent dir>"`, bare basename at the root. `rel_path` is the sort key.
- `FfiSearchMatch::line_number/column` — `line_number` is 1-based. `column` is a byte offset into the original line, not into `display_text`, because it feeds `open_at`.
- `FfiSearchMatch::display_text/truncated_left/truncated_right` — The windowed line plus whether context was dropped on each side, which is what the front-end's ellipses mean.
- `FfiSearchMatch::range_starts/range_ends` — The bold ranges as parallel byte-offset vectors, avoiding a third opaque type. Swift maps them to UTF-16 spans.

### Buffer picker

- `buffer_picker(&self) -> FfiBufferPicker` — Seeded from a blocking snapshot of the listed buffers plus the live cwd.
- `FfiBufferPicker::ranked(&self, query: String, max: usize) -> Vec<FfiBufferRow>` — Ordered by `lastused` among matches; an empty query puts the current buffer at row 0. No wake, and no activation hook — activation happens on the handle.
- `switch_buffer(&self, bufnr: i64)` — A window-scoped `nvim_win_set_buf` plus a per-pane view restore, against the live active window.
- `FfiBufferRow::bufnr/display/modified` — `display` is cwd-relative, absolute, or `[No Name]`, and is also the ranked string.

### Preview

- `is_markdown_active(&self) -> bool` — Gates View > Preview and its palette row. It is true from launch, because the startup buffer is the Markdown-typed `Untitled.md`, and it stays true across a Markdown-to-Markdown `:e`, so it never shows that a file opened: wait on `current_file()` for that.
- `is_preview_active(&self) -> bool` — Gates View > Edit.
- `open_preview(&self) -> i64` — Previews the active markdown buffer in place: the active pane's buffer is replaced with the preview scratch. Returns the scratch bufnr, or 0 when the active buffer is not markdown.
- `edit_source(&self) -> i64` — The inverse: replaces the active pane's preview with its source, in place. Returns the source bufnr, or 0 off a preview pane.
- `render_preview(&self, source_bufnr: i64) -> String` — The themed HTML document the web view loads; `""` on error.
- `open_in_browser(&self) -> String` — Starts or reuses the loopback-only preview server pinned at the active markdown buffer and returns a `http://127.0.0.1:<port>/<relpath>` URL. The path is root-relative so links between markdown files resolve.
- `preview_file(&self, win: i64, path: String) -> i64` — Previews the markdown file at `path` in window `win` — the link-follow entry, and where the file picker and open dialog route when the active pane is in preview mode. `path` is absolute — no relative resolution happens here. Returns the file's source bufnr, left buflisted so a preview-only file keeps its picker row, or 0, and the front-end has its own fallback for 0.
- `preview_buffer(&self, win: i64, bufnr: i64) -> i64` — Previews an already-open buffer in window `win` — where the buffer picker routes in preview mode. Returns the source bufnr, or 0 when the buffer is invalid, unnamed, or not markdown; on 0 the front-end falls back to `switch_buffer`, converting the pane to edit mode.
- `preview_in_other(&self, target_win: i64) -> i64` — Previews the active markdown buffer in another pane. `target_win` is the front-end-resolved target window, `0` to split a new pane on the right; the Lua helper gates before any split, so a rejected call never changes the layout, and a split surfaces as an ordinary vertical Split intent. Focus stays in the source editor. Blocks briefly; returns the source bufnr, or 0 off a markdown buffer or after shutdown.
- `edit_in_other(&self, target_win: i64) -> i64` — The other-pane inverse: binds the active preview's source into `target_win` (or splits, with the source landing left) and focuses the pane editing it. Returns the bound window's bufnr — non-zero even on the stale-bufnr `:edit` fallback — or 0 off a preview pane or after shutdown.
- `previews(&self) -> Vec<FfiPreview>` — One entry per window showing a preview scratch buffer.
- `FfiPreview::win/source_bufnr/source_name/source_path/source_display_path` — `win` is the pane the web view overlays. `source_name` is the basename, `source_display_path` the cwd-relative or `~`-prefixed form.
- `FfiPreview::source_tick() -> u64` — The source buffer's `changedtick`; the front-end reloads the web view when it advances. 0 until the first dirty notification.
- `FfiPreview::source_full_width() -> bool` — The source buffer's full-width flag, which decides whether the preview's content fills the pane or is capped and centered inside the page.
- `FfiPreview::source_cursor_line() -> u32` / `source_cursor_col() -> u32` — The source buffer's editing cursor, joined in `previews()` from `Snapshot.markdown_cursors` by `source_bufnr`. `line` is 1-based to match the `wl-{L}-{C}` markers and `col` is a 0-based character column, which the front-end rounds down to a marker stride. A `line` of `0` means the cursor is unknown, and the front-end must not scroll for it. Both are opaque-type accessors, so they are additive and `wolf_ffi_wake.h` is unaffected.

### Per-pane navigation history

- `history_can_back(&self, win: i64) -> bool` — A snapshot read, no RPC. False for an unknown window, a never-navigated pane, or a terminal pane.
- `history_can_forward(&self, win: i64) -> bool` — Same contract.
- `history_back(&self, win: i64) -> bool` — Blocks briefly. Returns whether the pane actually moved, not whether the call was accepted.
- `history_forward(&self, win: i64) -> bool` — Same contract.
- `history_jump(&self, win: i64, index: u32) -> bool` — False for an out-of-range index and for the cursor's own index, so activating the checkmarked row is a true no-op.
- `history_entries(&self, win: i64) -> Vec<FfiHistoryEntry>` — Newest first, capped at 10 distinct targets. Core has already ordered, capped, disambiguated, and home-abbreviated them, so Swift only draws.
- `FfiHistoryEntry::display/index/is_current` — `display` is finished text — draw it verbatim. `index` goes back to `history_jump`. At most one row is current, and none is when the cursor's target fell outside the cap.

### Command line, completion popup, and toasts

- `cmdline(&self) -> FfiCmdline` — `ext_cmdline`. Inactive when nothing is showing.
- `FfiCmdline::active/firstc/prompt/text/pos/indent/level` — The content chunks are flattened into one `text`: the command line is deliberately unstyled across the boundary. `pos` is a byte offset, `level` is 1 at top level.
- `pum(&self) -> FfiPum` — `ext_popupmenu`.
- `FfiPum::visible/selected/anchor_grid/anchor_row/anchor_col/items` — `selected` is -1 for none. An `anchor_grid` of -1 means anchored to the command line, and `anchor_col` is then a byte offset into the command-line text.
- `FfiPumItem::word/kind/menu/info` — `kind` is the single-letter hint.
- `toast(&self) -> FfiToast` — `ext_messages`.
- `FfiToast::visible/kind/lines` — `kind` is the last message's kind. Every message's lines are flattened in order.
- `FfiToastLine::chunks`, `FfiToastChunk::text/fg/bg/special/flags` — Unlike the command line, message color is load-bearing, so each chunk's colors are resolved in Rust against the same highlight table the frame uses.

### Appearance and theme

- `set_background(&self, dark: bool)` — `:set background=dark|light`. The macOS front-end pushes the resolved appearance when each core starts and on every system change while in auto mode.
- `theme_titlebar_bg(&self) -> FfiColor` — The `WolfTitlebar` group's background, which macOS prefers to `Normal`'s for the titlebar. Unset when the group is absent or cleared.
- `theme_titlebar_fg(&self) -> FfiColor` — The same group's foreground, carried and applied by no front-end. Same unset convention.

### Config

- `wolf_ffi_load_config() -> FfiConfig` — A free function, no live core needed. Reads — or creates with defaults — `wolf-config.yaml` in the platform preferences directory, falling back to the built-in defaults on any error.
- `FfiConfig::font_family/font_size/line_height` — `line_height` is a percentage of the font size, so 130 means 130%.
- `FfiConfig::appearance() -> u8` — `mod appearance`.
- `FfiConfig::macos_option_as_alt() -> bool` — Whether Option produces `<M-…>` rather than composing accented characters. Defaults to false.

### Licences

- `wolf_ffi_font_license_notices() -> String` — A free function, no live core needed. Returns `wolf_core::FONT_LICENSE_NOTICES` verbatim; the macOS About panel's credits carry it.
- `wolf_ffi_library_license_notices() -> String` — The same for `wolf_core::LIBRARY_LICENSE_NOTICES`, which the credits carry after the font notices.

### Application state

The builder, submit and readers over core's [`AppStateStore`](../../wolf-core/src/README.md#app_state_storers). The write side pushes a fresh window state through free functions, since a recursive tree cannot cross a scalar bridge as one value. Every window shares the process-wide `SHARED_APP_STATE`, opened lazily over the state directory, because the store's unchanged-tree check is per handle; with no state directory, a commit writes nothing and the reads are empty. `shutdown` does not flush it: the final write is a front-end step taken before any Neovim exits.

- `wolf_ffi_app_state_begin()` — Clears the window state, its recency and the node stack.
- `wolf_ffi_app_state_add_window(has_position, x, y, width, height, active_tab)` — Frontmost first. `x` and `y` are stored as unset when `has_position` is false.
- `wolf_ffi_app_state_window_minimized(minimized)` — Sets the last window's `minimized`, false until called.
- `wolf_ffi_app_state_add_tab(directory, sidebar_visible, focused_kind, focused_index, zoomed_kind, zoomed_index)` — Attaches to the last window. Each reference is a `pane_ref` kind plus an index that only `PANE` reads; an unknown kind is unset.
- `wolf_ffi_app_state_tab_sidebar(mode, query, case_sensitive, use_regex, all_files)`, `wolf_ffi_app_state_tab_drawer(open, share)` — The last tab's fields, unset until called. An unknown `mode`, or `UNSET`, is unset.
- `wolf_ffi_app_state_push_pane(kind, path, weight)`, `wolf_ffi_app_state_push_layout(orientation, child_count, weight)`, `wolf_ffi_app_state_commit_root()` — A post-order token replay that assembles the last tab's root: a layout pops its `child_count` nodes, and `commit_root` attaches the one remaining node, a no-op unless exactly one remains. An unknown `kind` pushes an empty edit pane, so a later layout's count still matches.
- `wolf_ffi_app_state_pane_cursor(line, col, top_line)`, `wolf_ffi_app_state_pane_scroll(scroll)` — Apply to the pane just pushed when it is an edit or a preview pane respectively.
- `wolf_ffi_app_state_push_recency(tab)` — Appends to the last window's recency, most recently selected first. It picks a directory's project state and is never stored.
- `wolf_ffi_app_state_commit()` — Submits the state with its recency; an unchanged tree writes nothing. `wolf_ffi_app_state_flush() -> bool` blocks until the pending write has been attempted, bounded by an internal timeout, and is true when it was in time or no store exists.
- `wolf_ffi_app_state_window_state() -> FfiAppState` — The launch read. Empty with no store, nothing saved, or a table from a newer build.
- `wolf_ffi_app_state_project_state(directory) -> FfiProjectState` — The Open Folder read, which marks the row used. `found` is false when there is none, and `tab().directory()` is the directory asked for.
- `wolf_ffi_app_state_project_tab(directory) -> FfiProjectTab` — The tab Open Folder focuses, by `app_state::project_tab` over the scratch as the builder fed it, without a commit. It clears nothing and never opens the store, so a seam test can ask it outside the store's lifetime. `FfiProjectTab::found()` is false when no tab is open on `directory`; `window()`, frontmost first, and `tab()`, in tab-bar order, then read 0.
- `wolf_ffi_app_state_choose_pane(file) -> FfiPaneChoice` — [§5.2](../../../specs/cli-and-file-open.md#52-choosing-the-pane)'s choice for `file` in the scratch's last window's last tab, by `file_open::choose_pane`; with no tab, a split. `FfiPaneChoice::placement` is per `mod pane_placement`, and `pane` is depth-first, 0 for a split.
- `wolf_ffi_app_state_project_directory(file) -> String` — By `file_open::project_directory`, every scratch tab's non-empty directory counting as open.
- `FfiAppState::windows`, `FfiAppWindow`, `FfiAppTab`, `FfiAppNode` — Accessors over core's model. A field that was not saved or does not apply reads 0, `""`, `false`, `UNSET` or `NONE`, with a `has_…` accessor wherever 0 is also a real value. A missing root and an out-of-range `child` read as an empty edit pane. `FfiAppWindow::minimized` is the saved flag.
- `FfiAppTab::restored() -> FfiAppTab` — The tab as [`app_state::restored_tab`](../../wolf-core/src/README.md#app_staters) restores it, with the same directory: a missing file becomes an empty pane in place, and a zoom on it is dropped. The front-end reads its saved tab as is and rebuilds this one.

## Discriminant tables

These `u8` values are the ABI: Swift decodes raw integers, so the numbers are content, not magic. They are append-only — see [`wolf-ffi-decisions.md`](../../../notes/wolf-ffi-decisions.md).

| Module                  | Mirrors                                            | Values                                                                                                                                                                    |
| ----------------------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `kind`                  | `wolf_core::Key`                                   | `CHAR` 0, `ENTER` 1, `ESC` 2, `TAB` 3, `BACKSPACE` 4, `DELETE` 5, `LEFT` 6, `RIGHT` 7, `UP` 8, `DOWN` 9, `HOME` 10, `END` 11, `PAGE_UP` 12, `PAGE_DOWN` 13, `FUNCTION` 14 |
| `cursor_shape`          | `wolf_core::CursorShape`                           | `BLOCK` 0, `HORIZONTAL` 1, `VERTICAL` 2                                                                                                                                   |
| `appearance`            | `wolf_core::Appearance`                            | `AUTO` 0, `DARK` 1, `LIGHT` 2                                                                                                                                             |
| `intent_kind`           | `wolf_core::LayoutIntent`                          | `SPLIT` 0, `FOCUS_DIR` 1, `DRAWER_OPEN` 2                                                                                                                                 |
| `orientation`           | `wolf_core::SplitOrientation`                      | `HORIZONTAL` 0, `VERTICAL` 1                                                                                                                                              |
| `focus_dir`             | `wolf_core::FocusDir`                              | `LEFT` 0, `RIGHT` 1, `UP` 2, `DOWN` 3                                                                                                                                     |
| `mouse_button`          | `wolf_core::MouseButton`                           | `LEFT` 0, `RIGHT` 1, `MIDDLE` 2, `NONE` 3                                                                                                                                 |
| `mouse_action`          | `wolf_core::MouseAction`                           | `PRESS` 0, `RELEASE` 1, `DRAG` 2                                                                                                                                          |
| `scroll_dir`            | `wolf_core::ScrollDirection`                       | `UP` 0, `DOWN` 1, `LEFT` 2, `RIGHT` 3                                                                                                                                     |
| `liveness`              | `wolf_core::Liveness`                              | `ALIVE` 0, `NOT_RESPONDING` 1, `DEAD` 2                                                                                                                                   |
| `close_tab_answer`      | `wolf_core::CloseTabAnswer`                        | `NO_ANSWER` 0, `REFUSED` 1, `CLOSING` 2                                                                                                                                   |
| `unsaved_answer`        | `wolf_core::UnsavedAnswer`                         | `NO_ANSWER` 0, `UNSAVED` 1, `CLEAN` 2                                                                                                                                     |
| `palette_row_kind`      | `wolf_core::PaletteRowKind`                        | `STATIC` 0, `SWITCH_WINDOW` 1, `OPEN_RECENT` 2                                                                                                                            |
| `terminal_target`       | `wolf_core::TerminalTarget`                        | `WINDOW` 0, `SPLIT_HORIZONTAL` 1, `SPLIT_VERTICAL` 2                                                                                                                      |
| `terminal_mouse_kind`   | `wolf_core::TerminalMouseKind`                     | `PRESS` 0, `RELEASE` 1, `MOTION` 2                                                                                                                                        |
| `terminal_cursor_style` | `wolf_core::TerminalCursorStyle`                   | `BLOCK` 0, `BAR` 1, `UNDERLINE` 2, `HOLLOW` 3                                                                                                                             |
| `terminal_underline`    | `wolf_core::TerminalUnderline`                     | `NONE` 0, `SINGLE` 1, `DOUBLE` 2, `CURLY` 3, `DOTTED` 4, `DASHED` 5                                                                                                       |
| `terminal_cell_width`   | `wolf_core::TerminalCellWidth`                     | `NARROW` 0, `WIDE` 1, `SPACER_TAIL` 2, `SPACER_HEAD` 3                                                                                                                    |
| `pane_kind`             | `wolf_core::app_state::Pane`                       | `EDIT` 0, `PREVIEW` 1, `TERMINAL` 2                                                                                                                                       |
| `pane_ref`              | `wolf_core::app_state::PaneRef` after an unset     | `NONE` 0, `PANE` 1, `DRAWER` 2                                                                                                                                            |
| `sidebar_mode`          | `wolf_core::app_state::SidebarMode` after an unset | `UNSET` 0, `TREE` 1, `SEARCH` 2                                                                                                                                           |
| `tristate`              | `Option<bool>`                                     | `UNSET` 0, `OFF` 1, `ON` 2                                                                                                                                                |
| `open_kind`             | `wolf_core::OpenTarget`                            | `ACTIVATE` 0, `DIRECTORY` 1, `FILE` 2                                                                                                                                     |
| `pane_placement`        | `wolf_core::PanePlacement`                         | `FOCUS` 0, `OPEN` 1, `CONVERT` 2, `SPLIT_LEFT` 3                                                                                                                          |

`mod flag` is a bitset rather than an enum: `BOLD` `1 << 0`, `ITALIC` `1 << 1`, `UNDERLINE` `1 << 2`, `UNDERCURL` `1 << 3`, `STRIKETHROUGH` `1 << 4`, packed into `FfiCell::flags` and `FfiToastChunk::flags`.

`mod terminal_flag` is a bitset too: `BOLD` `1 << 0`, `FAINT` `1 << 1`, `ITALIC` `1 << 2`, `STRIKETHROUGH` `1 << 3`, `INVERSE` `1 << 4`, `INVISIBLE` `1 << 5`, `BLINK` `1 << 6`, packed into `FfiTerminalCell::flags`.

`mod terminal_mods` is the `mods` bitset of `terminal_mouse` and `terminal_scroll`: `SHIFT` `1 << 0`, `CTRL` `1 << 1`, `ALT` `1 << 2`.

`mod command_kind` mirrors `wolf_core::Command` and is contiguous from 0.

| Value | Constant                | Meaning                                                                                         |
| ----- | ----------------------- | ----------------------------------------------------------------------------------------------- |
| 0     | `NEW_WINDOW`            | Open a new editor window.                                                                       |
| 1     | `CLOSE_WINDOW`          | Close the focused window.                                                                       |
| 2     | `QUIT_APPLICATION`      | Quit the application.                                                                           |
| 3     | `HIDE_APPLICATION`      | Hide the application.                                                                           |
| 4     | `MINIMIZE_WINDOW`       | Minimize the focused window.                                                                    |
| 5     | `GO_TO_FILE`            | Open the file-picker overlay.                                                                   |
| 6     | `OPEN_FILE`             | Native open-file dialog.                                                                        |
| 7     | `OPEN_FOLDER`           | Native dialog to open a folder.                                                                 |
| 8     | `CLOSE_PANE`            | Close the current split, not the buffer, or on the tab's last pane the tab, as `:q` does.       |
| 9     | `NEW_BUFFER`            | New empty buffer in the current window.                                                         |
| 10    | `RESET_FONT_SIZE`       | Back to the configured default size.                                                            |
| 11    | `INCREASE_FONT_SIZE`    | One point larger.                                                                               |
| 12    | `DECREASE_FONT_SIZE`    | One point smaller.                                                                              |
| 13    | `COMMAND_PALETTE`       | Open the palette; excluded from the palette's own rows.                                         |
| 14    | `COPY`                  | Visual selection to the system clipboard.                                                       |
| 15    | `PASTE`                 | System clipboard into the active document.                                                      |
| 16    | `BUFFER_PICKER`         | Open the buffer-picker overlay.                                                                 |
| 17    | `NEW_TAB`               | New tab in the current window.                                                                  |
| 18    | `PREVIEW`               | Render the active markdown buffer into a preview pane.                                          |
| 19    | `EDIT`                  | From a preview pane back to its source file.                                                    |
| 20    | `TERMINAL`              | Toggle the terminal drawer.                                                                     |
| 21    | `PREVIEW_IN_BROWSER`    | Render the active markdown buffer and open it in the system browser.                            |
| 22    | `FULL_WIDTH`            | Toggle the active buffer between the default content width and full pane width.                 |
| 23    | `TOGGLE_SIDEBAR`        | Collapse or expand the sidebar; a native-only action.                                           |
| 24    | `SIDEBAR_SHOW_PROJECT`  | Reveal the sidebar's file tree; a native-only action.                                           |
| 25    | `SEARCH_IN_PROJECT`     | Reveal and focus the sidebar's search panel; a native-only action.                              |
| 26    | `PREVIEW_IN_OTHER_PANE` | Preview the active pane's markdown file in another pane.                                        |
| 27    | `EDIT_IN_OTHER_PANE`    | Edit the active preview's source file in another pane.                                          |
| 28    | `SPLIT_HORIZONTAL`      | Split the active pane into two stacked panes, as `:split`.                                      |
| 29    | `SPLIT_VERTICAL`        | Split the active pane into two side-by-side panes, as `:vsplit`.                                |
| 30    | `ZOOM_PANE`             | Toggle the active pane between zoomed, over the whole pane area, and not; a native-only action. |
| 31    | `CLOSE_TAB`             | Close the tab, and its window on its last tab, once the tab's Neovim finds nothing unsaved.     |

#### `bin/gen_bindings.rs`

Purpose: the standalone codegen behind `bazel run //crates/wolf-ffi:gen_bindings`. It parses the `#[swift_bridge::bridge]` module in `lib.rs` and rewrites the committed `generated/` tree in place.

**Public API**

- `main()` — takes no arguments; reads `BUILD_WORKSPACE_DIRECTORY` and exits 1 with a usage message when it is unset.

**Decisions**

- It flattens swift-bridge's nested per-crate output directory up into `generated/`, so the committed layout matches what `BUILD.bazel` and the modulemap name.
- It prepends `import WolfFFI` to each generated `.swift` file. The generated Swift references bare `__swift_bridge__$…` C symbols, which are in scope only once the C interop module named in `generated/module.modulemap` is imported, because the Swift sources compile as their own module.

**Gotchas**

- `generated/module.modulemap` and `generated/wolf_ffi_wake.h` are hand-written and are never overwritten here, so re-running this binary cannot restore them.
- Writing in-tree requires `bazel run`; see [`wolf-ffi-decisions.md`](../../../notes/wolf-ffi-decisions.md).

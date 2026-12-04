# wolf-core/src

The modules of [`wolf-core`](../README.md), one entry each. Everything the crate re-exports is listed in the crate README's public API table; this file says what each module is and why it is shaped the way it is.

Each module's comments carry its own rules and their reasons; an entry keeps what a reader of one file would miss.

**Read [wolf-core-decisions.md](../../../notes/wolf-core-decisions.md) first**, with the topic files it links. The GUI-free dependency rule, the threading and locking model, liveness and restart, the snapshot-and-wake session pattern, and the browser-preview security requirements all live there and are not repeated here.

### The core loop

#### `lib.rs`

Crate root. Declares every module and flattens the public surface into root re-exports, so consumers write `wolf_core::Snapshot` rather than `wolf_core::render::Snapshot`. The [`app_state`](#app_staters) model is the exception, reached as `wolf_core::app_state::…`, because its `Cursor` would collide with the root's `render::Cursor`.

#### `api.rs`

`WolfCore`, the FFI-shaped surface both front-ends share.

**Public API**

- Blocking queries (`list_buffers`, `request_close_tab` and siblings) fall back to empty, zero or `NoAnswer` on an RPC error or timeout, and at once while Neovim waits on the user, the close asks with `Waiting`. `open_split_left(path)` makes [§5.2](../../../specs/cli-and-file-open.md#52-choosing-the-pane) rule 4's split ([why](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf)). The rest is fire-and-forget, on the ordered input channel, so `split_pane`, `set_window_cursor` ([why](../../../notes/wolf-core/layout-and-state.md#a-saved-view-is-applied-twice)) and `wait_on` land behind the `focus_win`, resize or `Open` queued before them.
- A blocking query reaches Neovim only behind the input queued before it, but `render_preview`, `open_terminal`, `bind_terminal` and `rebuild_layout` reach it at once. So a step that must follow queued input is queued too, as `queue_bind_terminal` is ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- `request_unsaved` asks silently, so every tab a close would end can be asked; `show_unsaved` echoes, in the tab then selected.
- `restart_nvim` returns `Ok(false)` when no respawn happened and reopens nothing: capture `open_files_for_tabpage` first. After `Ok(true)` its state starts over ([what carries](../../../notes/wolf-core/threading.md#liveness-and-restart)).
- `kill` force-kills Neovim where `shutdown` sends `qa!`, so an unchecked close keeps the swap files.
- `start` ignores `SIGPIPE` and raises `RLIMIT_NOFILE` process-wide ([why](../../../notes/wolf-core/threading.md#liveness-and-restart), [why](../../../notes/wolf-core-decisions.md#the-descriptor-limit)).

**Decisions**

- `block_on_rpc` detaches a call outliving `WOLF_RPC_TIMEOUT_MS`: dropping its `nvim-rs` response receiver kills the io loop, which reads as a crash.
- `block_on_rpc` probes `nvim_get_mode` first, sending a waiting Neovim nothing ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- The generation stamp, not liveness, decides what a restart's swap stops, as input sent while `Alive` can still be queued then: typing, and a `SaveBufferAs` that `send_input_pinned` may stamp at its pin ([why](#pumprs)).

#### `pump.rs`

The input pump, which consumes `send_input`'s channel and the blocking queries' turns. While a batch's call is unanswered it keeps taking input, so a key can answer a prompt the call raised ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).

**Decisions**

- Held fast input is released one per `nvim_get_mode` answer that reads as waiting by `block_on_rpc`'s rule. Any other answer releases nothing and clears no stall, and the pump asks again after `PROBE_RETRY_DELAY` ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).
- A turn is never released, and a waiting answer answers every queued turn `Waiting`: its query would wait behind the call.
- The first poll writes the call before any probe, unless nvim-rs's writer lock is held. nvim-rs signals no write, so then a released key can land first. The answer waits out any release in flight, so no later key overtakes it.
- A paste is never released, nor stops a release, so a key lands ahead of an earlier paste ([spec](../../../specs/command-lifecycle.md#7-the-editor-affecting-path-back-into-nvim)), even in a wait that ends by itself, such as a pending mapping's.
- The call is pinned, never dropped ([why](#apirs)); probes and releases are spawned tasks, which dropping only detaches.
- A `SaveBufferAs` stamped before the last restart is applied as an `EchoError` of `SAVE_AS_AFTER_RESTART`, since a restart renumbers buffers.
- Input waits on a snapshot reader only to clear a toast that is not a prompt ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).

#### `nvim.rs`

Spawns and supervises the captive Neovim, and wraps every RPC core issues to it. The launch contract and the supervisor's role in liveness are in [`wolf-core-decisions.md`](../../../notes/wolf-core-decisions.md).

**Public API**

- `NvimConfig::from_env` resolves the binary, `start_timeout` from `WOLF_START_TIMEOUT_MS`, and creates the private state root. Its `Arc<TempDir>` keeps those directories while any clone of the config lives.
- `NvimProcess::handle` yields a cloned RPC handle usable without borrowing the process; the browser-preview server re-renders through one.
- The `setup_*` methods install the nvim-side wiring behind every out-of-band `wolf_*` notification. `launch` spawns, then runs the attach and that chain within `start_timeout`, for start and restart alike, and on a failed step or `NvimError::StartTimeout` kills and reaps the process before returning the error ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).
- `NvimError::Timeout` and `NvimError::WaitingOnUser` come only from `api`'s blocking queries, the second when the `waits_on_user` probe, or the input pump's ahead of a query's turn, finds Neovim waiting on the user.

**Decisions**

- Every method reachable from that chokepoint returns `impl Future<..> + Send + 'static`, over a cloned handle and owned arguments, never `async fn(&self)`: the timeout path detaches the future as a task, which cannot hold a borrow.
- Channel and window ids, modes and paths reach `nvim_exec_lua` as varargs, never interpolated into the code.
- `kill_in_place` waits, bounded, for the supervisor ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).

#### `redraw.rs`

The `nvim-rs` handler: folds each `redraw` notification into `RedrawFold`, which publishes into `Snapshot` at `flush`, and routes the out-of-band `wolf_*` notifications into its sibling cells, queues and registries. It answers two requests: `wolf_barrier` ([why](../../../notes/wolf-core/threading.md#threading-and-locking)), and `wolf_wait_live` with the waits still connected. The [wait tracking](../../../specs/init-lua-contract.md#wolf_wait_registerpath-id)'s `wolf_wait_ended` ends waits and fires no wake.

**Public API**

- `RedrawFold` and `FoldOutcome` are public for the headless tests alone.

**Decisions**

- [The core↔front-end contract](../../../specs/architecture.md#the-corefront-end-contract) says which notifications wake, that every change advances `generation` and that only `flush` bumps `seq`.
- Each facet handler goes through `SharedSnapshot::publish_changed` and wakes only on a change ([why it is race-free](../../../notes/wolf-core/threading.md#threading-and-locking)).
- `default_colors_set` stamps every row of every grid, because Neovim leaves the repaint after new default colors to the UI; `hl_attr_define` stamps none, because Neovim redraws the cells of an id it redefines.

**Gotchas**

- `RedrawHandler` is `Clone`; a respawn's clone shares the snapshot, queues and history, which the restart starts over but for the commands queue ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).
- Lock order: the nav-history fold takes the snapshot write lock then the nav mutex, with no `.await` between; `WolfCore` takes the nav mutex alone. Reversing one cycles.

#### `render.rs`

The toolkit-agnostic render-state model: `Snapshot` holds only flushed redraw state ([why](../../../specs/architecture.md#output-render-state-core--front-end)), each grid an immutable `GridFrame` behind an `Arc`, and `SharedSnapshot` is the one lock guarding it. The locking model is in [`wolf-core/threading.md`](../../../notes/wolf-core/threading.md#threading-and-locking).

**Public API**

- `grid_mut` copies a shared frame and stamps no row: it builds a snapshot by hand and never stands in for the fold.
- A `Cell` with empty `text` is either never-painted or the trailing half of a double-width glyph; `Grid::row_text` renders both as one space to keep columns aligned.
- `active_grid` falls back to a shared empty `0x0` grid, so a caller never dereferences a missing grid.
- `Toast::is_prompt` is the dismiss-on-input gate: a `confirm` toast must survive a passing keystroke.

**Decisions**

- `Grid::resize` preserves the overlap rather than clearing, because Neovim re-sends no `grid_line` for rows it considers unchanged.
- `WinInfo.hidden` is always `false`, kept only for FFI and Swift stability: a `win_hide` removes the window from `windows` outright.
- `ToastChunk` carries its `attr_id` across the FFI while `CmdlineChunk` is flattened to plain text, because message color is load-bearing.
- `write_async` sleeps between tries rather than parking, which would turn new readers away, and a dismissal locks only while a toast is left to dismiss, so input passes a paint.
- Each write guard advances `generation` as it drops, so `publish_changed` takes none for an unchanged value ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).

#### `liveness.rs`

The captive nvim's liveness cell: a lock-free `Alive` / `NotResponding` / `Dead` state over an `AtomicU8`, plus the transition helpers that mutate it. The state machine's meaning and who drives each edge are in [`wolf-core/threading.md`](../../../notes/wolf-core/threading.md#liveness-and-restart).

**Public API**

- The `Liveness` discriminants `0 / 1 / 2` are stable — `wolf-ffi` mirrors them as its own constants. `from_u8` clamps any unrecognized byte to `Dead`, so a garbled value can never read as `Alive`.
- `get`, `mark_dead`, `mark_not_responding`, `clear_not_responding`, and `reset_alive` take `&AtomicU8` and `&WakeFn` directly rather than a wrapper type, so the cell can live in `WolfCore` and be shared with the supervisor by `Arc`.

**Decisions**

- Each helper fires the wake only on an actual state change, so a repeated call is silent. `mark_not_responding` is a compare-exchange from `Alive` only, so a late stall signal cannot downgrade `Dead`.
- `reset_alive` is an unconditional store and the only exit from `Dead`. The auto-clear after an answered call or batch is `clear_not_responding`, a compare-exchange from `NotResponding` only, so a late answer from a dying process can never resurrect it.

#### `restart_budget.rs`

The automatic-restart limit: how often core restarts a tab's crashed Neovim by itself. Each `WolfCore` holds one `RestartBudget`, which `may_auto_restart` asks and `restart_nvim` feeds, so neither front-end keeps a count.

**Public API**

- `AUTO_RESTART_LIMIT` restarts begun within the sliding `AUTO_RESTART_WINDOW` stop automatic ones. A restart exactly the window old is outside it.
- `allows(now)` reads the window. `decide(liveness, now)` is `false` unless `liveness` is `Dead`, and otherwise answers `allows` at its first call and repeats that answer until the next `record(now)`, which counts a restart and drops it.
- Every method takes the instant, so a test drives the clock.

**Decisions** — What counts, why an answer is kept for the whole death and why the user's restart never asks are in [`wolf-core/threading.md`](../../../notes/wolf-core/threading.md#liveness-and-restart).

#### `logging.rs`

`init_tracing` installs the process-global stderr subscriber. It is idempotent and never panics: the first call wins and every later one discards `try_init`'s error, so each new project or window may call it freely.

**Decisions**

- Verbosity comes from `WOLF_LOG` using `EnvFilter` syntax, defaulting to `warn` when unset or unparseable. That default is chosen so the RPC-timeout warning is visible with no configuration while normal runs stay quiet.

### Configuration, state, and input

#### `config.rs`

Reads the user-preferences file `wolf-config.yaml` and resolves the per-platform preferences directory. Standalone: it touches neither `WolfCore`, the snapshot, nor nvim.

**Public API**

- `preferences_dir() -> Option<PathBuf>` — `WOLF_CONFIG_DIR` overrides everything (a test/determinism hook); otherwise macOS `~/Library/Preferences/Wolf`, Linux `~/.config/wolf`. `None` means no override and no home directory.
- `load_or_create(dir) -> WolfConfig` — infallible: a missing file is written with the defaults, and one that fails to parse yields the complete defaults and is left untouched.
- `WolfConfig` — `line_height` is a percentage of the font size, not points. `default_config()` supplies a platform-specific font size.
- `Appearance` (`Auto`/`Dark`/`Light`), `CONFIG_FILE_NAME`.
- `GtkTitlebarStyle` (`Tabs`/`Native`, default `tabs`) — where the GTK front-end, its only reader, draws its tab bar ([`tab_bar_slot.rs`](../../wolf-gnome/src/README.md#tab_bar_slotrs)). Read once at launch.

**Decisions**

- An absent `appearance`, `macos-option-as-alt` or `gtk-titlebar-style` takes its default, but a present, invalid one fails the whole section.

#### `state.rs`

Resolves the platform state directory, which holds `wolf.sqlite`, and the directories Wolf keeps under it.

**Public API**

- `state_dir()` — `WOLF_STATE_DIR` overrides the platform default; `swap_dir_for(cwd)` derives a stable per-project swap dir under it, named by `swap_dir_name(cwd)`, a toolchain-independent hash, so a fresh nvim finds a dead one's swaps ([why](../../../notes/wolf-core-decisions.md#naming-the-swap-directories)). `migrate_legacy_swap_dir(cwd)` moves a `legacy_swap_dir_name(cwd)` dir to that name, and must run before anything creates it.
- `spell_dir()` / `backup_dir()` / `runtime_user_dir()` / `parsers_user_dir()` — global subdirs of `state_dir()`, not per-project, exported as matching `WOLF_*` env vars; `None` when unresolvable. `seed_runtime_user_dir(dir)` seeds the `INIT_USER_FILE_NAME` template into a missing or empty dir only; a non-empty dir is never touched, even without the template ([why](../../../notes/wolf-core-decisions.md#the-bundle-is-wolfs-state_dir-is-the-users)).

**Decisions**

- Every directory Wolf creates under `state_dir()` is `PRIVATE_DIR_MODE`, through the crate-private `create_private_dir`. `ensure_private_dir` also narrows a wider existing one, and `keep_state_private` does so for `state_dir()` and its swap root at each start, but never for `runtime_user/` or `parsers_user/` ([why](../../../notes/wolf-core-decisions.md#private-state)).

#### `app_state.rs`

Purpose: the model of [§2](../../../specs/application-state.md#2-the-state-model), the rule that picks a directory's project state, and the restore helpers of [§5](../../../specs/application-state.md#5-restoring-at-launch). Its types serialize to the spec's JSON.

**Public API**

- `project_tab(state, recency, directory)` — [§4's rule](../../../specs/application-state.md#which-tab-becomes-a-directorys-project-state), as `(window, tab)`; `None` for `""`. `recency[w]` lists window `w`'s tabs most recent first, and empty recency is correct at launch.
- `project_states(state, recency)` — one entry per distinct non-empty directory: the chosen tab and its window's frame.
- `restored_tab(content)` — a missing edit file or preview source becomes an empty edit pane in place, which keeps the focus; a zoom on it, out of range or hiding nothing is dropped.
- `tab_rebuild_spec(content)` — the `wolf_rebuild_layout` document ([why its own shape](../../../notes/wolf-core/layout-and-state.md#the-rebuild-layout-wire-format)), `None` without a root, its leaves depth-first as `rebuild_layout` returns handles. It checks no file, so pass it `restored_tab`'s output.

**Decisions**

- `PaneRef` is a depth-first index, not a per-leaf mark ([why](../../../notes/wolf-core/layout-and-state.md#the-persisted-zoom-mark)).

#### `app_state_store.rs`

Purpose: `AppStateStore`, over the `window_state` and `project_state` state tables of `wolf.sqlite`, both opened on one connection through [`db.rs`](#dbrs) and written by a `wolf-app-state-writer` thread.

**Public API**

- `open(dir)` — infallible. Clones share the writer.
- `window_state()` for launch, and `project_state(directory)` for Open Folder, which marks the row most recently used. Each reads `None` for no row, a row that does not parse (left as it is), or a table from a newer build; `window_state()` skips a window that does not parse and reads the rest.
- `submit(state, recency)` — the whole window state plus each window's tab recency, which feeds `project_tab` and is never stored. Only a changed tree wakes the writer, or after a failed write any tree ([why](../../../notes/wolf-core/layout-and-state.md#the-application-state-store)); a changed recency alone waits for the next write. Numbers that are not finite are cleaned first, as [§4](../../../specs/application-state.md#4-saving) says.
- `flush(timeout)` — `false` when `timeout` passed first. `PROJECT_STATE_LIMIT` is the spec's limit.

**Decisions**

- Each write is one immediate transaction: the window state, every chosen project state, then the prune ([§4](../../../specs/application-state.md#one-transaction-per-write)).

**Gotchas**

- Two handles on one directory are safe in the database, but the unchanged-tree baseline and the newer-table flags are per handle, so a front-end opens one per process ([why](../../../notes/wolf-core/layout-and-state.md#the-application-state-store)).

#### `layout.rs`

The Neovim-to-shell intent channel. `runtime/nvim/init.lua` overrides the split and focus chords to `rpcnotify` a `wolf_layout` payload; [`redraw`](#redrawrs) parses each into a `LayoutIntent` for the front-end to drain.

**Public API**

- `LayoutIntent::from_payload(&rmpv::Value) -> Option<Self>` — any malformed or partial payload yields `None` rather than an error. Window handles are accepted both as plain integers and as a msgpack `Ext`.
- `LayoutIntent` (`Split`, `FocusDir`, `DrawerOpen`), `SplitOrientation`, `FocusDir`.

**Decisions**

- A split and a drawer-open are performed by nvim and also reported, so the window and its grid genuinely exist by the time the shell reacts. A focus move is a pure intent: nvim does not change focus, and the shell resolves the neighbouring pane in its own layout. Making focus performed, or splits pure, breaks the side that depends on the other behaviour.
- Closing has no intent in either direction. nvim performs a guarded close and the shell learns of it from the `win_close` redraw event.

#### `command.rs`

The canonical, platform-agnostic registry of Wolf commands. A command is a no-parameter, no-return user action with two faces derived from one canonical snake_case id: the Ex-command `:Wolf<Pascal>` and the Lua function `require('wolf').<snake>()`. Pure data and enums.

**Public API**

- `Command` — one variant per user action.
- `COMMAND_SPECS` — one `CommandSpec { command, id, ex_command, title, menu }` per command, in variant order. All fields are public so a caller can build the nvim registration list or a menu from it.
- `Command::from_id(id) -> Option<Command>` (a linear scan) and `Command::spec()`.
- `MenuGroup` — menu-grouping metadata; its own variant order is cosmetic.

**Decisions**

- The `Command` variant order is a discriminant contract shared with `wolf-ffi`'s `command_kind` and the Swift `CommandKind` port, and the `COMMAND_SPECS` slice index equals that discriminant. Adding a command means appending a variant and a row; reordering or removing one breaks every consumer across the FFI.

#### `input.rs`

The toolkit-neutral input vocabulary and its translation into Neovim keystroke notation and RPC.

**Public API**

- `InputEvent` — the events a front-end sends, with `Key`, `KeyEvent`, `MouseButton`, `MouseAction`, `MouseEvent`, `ScrollDirection` and `ScrollEvent`. `RegisterWait` is `WolfCore::wait_on`'s alone, and `EchoError` is `WolfCore::echo_error`'s: an `ErrorMsg` `nvim_echo` kept in `:messages`, which shows as the message toast.
- `key_to_notation(&KeyEvent) -> String` — follows the shift contract its doc states.
- `InputEvent::is_toast_dismissing()` — whether the event is Neovim input that dismisses a showing message toast. The whole rule is in [Input: events](../../../specs/architecture.md#input-events-front-end--core).

**Decisions**

- `is_typing` decides what a restart drops as typing ([`api.rs`](#apirs)), and `is_fast_input` what the [pump](#pumprs) may send past a waiting call.
- `Open`, `OpenAt`, `SaveAs` and `Chdir` run their Ex command through `init.lua`'s `wolf_path_cmd` over `nvim_exec_lua`, and `SaveBufferAs` through `wolf_buf_path_cmd`, which calls it with the pinned buffer current. None goes through `nvim_command` with the path in the command text, so no file name is parsed as Ex ([why](../../../specs/init-lua-contract.md#wolf_path_cmdcmd-path-bang-mods)). A failed one shows as a message toast.
- Every request an event makes logs Neovim's error answer and echoes the Ex error in it, since Neovim shows none a request raised ([§7](../../../specs/architecture.md#7-ui-extensions-native-command-line--messages--completion-with-ext_multigrid-for-native-panes)).

**Gotchas**

- Several variants delegate to `runtime/nvim/init.lua` helpers over `nvim_exec_lua`, which define their behaviour.

#### `markdown.rs`

Pure Markdown to themed-HTML rendering for the preview pane: a `&str` to `String` transform with no GUI toolkit and no filesystem access. Its CSS, themes, and fonts live in [`markdown/README.md`](markdown/README.md).

**Public API**

- `render_html(source, theme, width_mode) -> String` — a complete HTML document with CSS and fonts inlined, loadable directly by a web view. Headings get ids (explicit `{#custom}`, else a deduplicated auto-slug) for anchor links.
- `render_html_with_highlights(…, code_highlights)` — the same render with treesitter spans applied per block, keyed by document order; `None` or a past-the-end index leaves a block plain.
- `code_blocks(source)` — the blocks in document order; the highlight data comes from [`nvim`](#nvimrs).
- `CodeBlockInfo`, `BlockHighlight`, `HighlightSpan`, `HighlightStyle`, `PreviewTheme`, `theme_css`, `WidthMode`, `MARKER_COLUMN_STRIDE`.
- `PREVIEW_CSP` — the content security policy every rendered head carries.

**Decisions**

- Marker placement, its byte-identity guard, its exclusions, and the document-order guarantee consumers depend on are one contract with a long half-life: see [the preview position-marker contract](../../../notes/wolf-core/preview.md#the-preview-position-marker-contract).
- The head carries [`licenses.rs`](#licensesrs)'s notices as a constant HTML comment, which may not move into the body; see [`markdown/README.md`](markdown/README.md).
- The head's first element after the charset is `PREVIEW_CSP` as a policy `<meta>`, and the policy is a constant, so the head stays byte-identical. Raw HTML passes through to the body, and the policy is what keeps its script, frames and forms from running ([Preview trust](../../../specs/preview-trust.md#1-the-content-security-policy)).

#### `licenses.rs`

Two compiled-in registries of verbatim licence texts: every bundled font and statically linked library owes attribution. The texts it compiles in are in [`licenses/`](licenses/README.md) and [`markdown/assets/`](markdown/README.md).

**Public API**

- `FontLicense` — `font`, `license`, `provenance`, `text`. `provenance` names the archive, the path inside it and its pinned sha256, so a bumped text is re-derived rather than trusted.
- `FONT_LICENSES` — one row per bundled font.
- `FONT_LICENSE_NOTICES` — those rows as one plain-text block, which [`markdown.rs`](#markdownrs)'s document head and both About surfaces carry.
- `LibraryLicense` — `library`, `license`, `provenance` (as above), `text`. For a library offered under a choice, `license` names the licence Wolf takes.
- `LIBRARY_LICENSES` — libghostty-vt, then the code its static archive compiles in.
- `LIBRARY_LICENSE_NOTICES` — those rows as one block, which both About surfaces carry after the font block and the preview document does not, embedding none of that code.

### Search, traversal, and ranking

#### `files.rs`

Purpose: the streaming file-list traversal behind the picker's `FileSearch` session — a synchronous MRU seed, then a background `ignore`-crate walk — plus the `SearchRegistry`, which re-walks live sessions on `wolf_fs_changed` and on its own `notify` watcher's events. The traversal rules are in the module doc, the rescan's why in [wolf-core/search.md](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap), and the session shape is [the snapshot-and-wake pattern](../../../notes/wolf-core-decisions.md#the-snapshot-and-wake-session-pattern).

**Public API**

- `FileEntry` — the canonical definition, re-exported from `mru` and the crate root.
- `FileSearch::read` — returns an owned guard, so a reader's borrow may outlive the `FileSearch`.

**Decisions**

- The first walk and the rescan run `walk_files`, and `WatchFilter` replays its rules, so a change to the walk's options needs the same change to the filter ([the gitignore chain](../../../notes/crates/wolf-core/src/files.rs.md#the-gitignore-chain)).

#### `search.rs`

Purpose: the ripgrep-backed content search behind the sidebar panel's `SearchSession`, streaming `rg --json` match events into a versioned snapshot.

**Public API**

- `SearchOptions` — `case_sensitive` selects `rg -s` or `-i` outright; there is no smart-case. `all_files` off restricts the search to Markdown globs.
- `SearchMatch` — `line_text` is the matched line, or a window of it around the first match when long; `match_ranges` are byte offsets into it, clamped to it, with empty ranges dropped. `column` is a byte offset into the file's line, for `open_at`. `rel_path` falls back to the absolute path outside the root.
- `SearchState::matches` — in rg emission order; [`search_tree::project`](#search_treers) imposes the display order.
- `SearchState::truncated` — rg was stopped past `SEARCH_MAX_MATCHES`. A file skipped over `SEARCH_MAX_FILESIZE` does not set it.
- `SEARCH_LINE_CONTEXT` — the characters a stored line keeps each side of its first match.
- `SearchSession::projection(budget)` — the rows a panel draws, a [`SearchProjection`](#search_treers) of the current version with `budget` clamped to `SEARCH_MAX_BUDGET`. It is built at most once per version and clamped budget, and every read shares the `Arc`, so a front-end reads it per refresh rather than projecting `matches` itself.

**Decisions**

- `--no-config` keeps results independent of the user's ripgrep config, `-e` protects a query starting with a dash, and `--` separates the root.
- The match cap, the file-size limit, the line window and the range clamp are the [content-search ceiling](../../../notes/wolf-core/search.md#the-content-search-ceiling).

#### `search_tree.rs`

Purpose: the pure projection of a flat `SearchMatch` list into the panel's file and line rows, each line trimmed to the sidebar's width.

**Public API**

- `project` — groups by `abs_path`, sorts groups by `rel_path` case-insensitively, and stable-sorts each group's lines by line number.
- `SearchFileGroup::match_indices` — indices into the exact slice passed to `project`; they mean nothing against any other snapshot.
- `context_window(line, ranges, budget)` — `ranges` are first clamped to `line`, so one past it cannot panic ([why](../../../notes/wolf-core/search.md#the-content-search-ceiling)). The returned `ranges` are byte offsets re-based into the returned `text`.
- `project_rows(matches, budget, max_lines)` — `project`'s order, each line windowed, at most `max_lines` line rows across files; a file with none under the cap is left out.
- `SearchProjection` — one version as a panel draws it, capped at `SEARCH_MAX_ROWS`. `notice()` is the line both panels show when a match is left out, `+` marking a stopped rg.
- `SearchProjectionCache::projection_for(state, budget)` — clamps `budget` to `SEARCH_MAX_BUDGET` ([why](../../../notes/wolf-core/search.md#the-content-search-ceiling)), then builds only when the version or the clamped budget changes.

**Decisions**

- Width is a character budget so the math needs no display server and stays headlessly testable. The front-end converts its own pixel width and draws the ellipsis glyphs; keeping those out of `text` is what keeps the re-based byte offsets correct.
- The window is sliced on character boundaries, so a multibyte scalar or emoji is never split.

#### `tree.rs`

Purpose: the pure projection of the picker's flat `FileEntry` list into the per-directory children a lazy tree view needs, plus the helpers that reveal a file in that tree.

**Public API**

- `children_of(entries, dir)` — the immediate children of `dir`; `""` is the cwd root.
- `TreeIndex` — the same projection built in one pass, with `children_of` returning a borrowed slice.
- `TreeIndexCache::index_for(version, entries)` — rebuilds only when the file-search snapshot version changes; `build_count` reports actual rebuilds.
- `rel_path_for(entries, abs)` — exact path match only, so a parent directory never resolves to its child.

**Decisions**

- Siblings sort directories first, then case-insensitively by `name` with `rel_path` as a deterministic tie-break — the same rule `search_tree::project` applies to its groups.
- Directories are derived from file paths, so a directory appears only when it transitively contains a listed file, and phantom directories are impossible.
- The free `children_of` builds a throwaway index per call. A tree view whose per-child callbacks fire many times at one snapshot must go through `TreeIndexCache`, or every callback pays a full rescan of the flat list.
- Paths are split on `/` only, matching `FileEntry::display`'s separator.

#### `rank.rs`

Purpose: the pure, IO-free fuzzy match and ordering behind the file picker — given a query and the entries collected so far, which ones match and in what order.

**Public API**

- `rank_matches(query, entries)` — an empty or all-whitespace query returns every entry MRU-first. Otherwise the query splits on whitespace into terms, and an entry survives only if every term is a case-insensitive subsequence of `display`, each term matched independently, so term order does not matter.
- `rank_matches_top_n(query, entries, n)` — exactly `rank_matches(...).take(n)` for all inputs, selected with a bounded heap. This is what the picker FFI calls.
- `Match::index` — points into the input slice; map results back by index rather than reading `MatchKey`.

**Decisions**

- MRU-first is the locked top level of `MatchKey`'s order, above every match score.

#### `db.rs`

Purpose: the crate-private open, versioning and recovery of `wolf.sqlite`, by [§1 of the application-state spec](../../../specs/application-state.md#1-storage). A store reaches its tables only through a `Table`.

**Public API** (crate-private)

- `Table::open(dir, spec)`, and `open_all(dir, specs)` for several tables on one connection — infallible and eager, so the file exists once it returns. `Table::disabled(spec)` never connects.
- `with_conn(f)` — `None` for a disabled handle and on any failure; a missing connection is reopened lazily, and so is one whose path names another file than it opened, removing nothing ([why](../../../notes/wolf-core/layout-and-state.md#the-heal-guard)).
- `is_newer(spec)` — lock-free, so a `with_conn` closure may call it.

**Decisions**

- A newer state table's flag is sticky across reopens and heals ([why](../../../notes/wolf-core/layout-and-state.md#the-application-state-store)).
- Only `SQLITE_CORRUPT` or `SQLITE_NOTADB` deletes the file and its sidecars, and only while the path names the file the failing connection opened ([why](../../../notes/wolf-core/layout-and-state.md#the-heal-guard)).
- Every `Table::open_all` deletes the files [§1 removes](../../../specs/application-state.md#files-wolf-removes), `state.json` among them.
- Each connection makes the database and its sidecars `DB_FILE_MODE` right after SQLite's open, before the pragmas, and creates a missing state directory private ([why](../../../notes/wolf-core-decisions.md#private-state)).
- A core's `MruStore`, `RecentDirs` and `CommandMru` share one `open_all` handle, which `WolfCore::start` builds through each store's crate-private `with_table` ([why](../../../notes/wolf-core/layout-and-state.md#one-connection-for-the-recency-stores)).

#### `mru.rs`

Purpose: the recent-files cache — the global `file_mru` table of `wolf.sqlite`, opened through [`db.rs`](#dbrs) — letting the picker offer recent files synchronously and rank them first.

**Public API**

- `MruStore::open(dir)` — infallible, on a connection of its own, while a core's store shares one ([why](../../../notes/wolf-core/layout-and-state.md#one-connection-for-the-recency-stores)). A failed open leaves the store inert and retries on the next call.
- `MruStore::disabled()` — every method a no-op, for an unresolvable state directory.
- `record(directory, file)` / `recent(directory)` — `mru_rank` is the 0-based position in the returned list; `recent` omits and deletes rows whose backing file is gone.

**Decisions**

- One global table with a `directory` column, not one per project: isolation is a `WHERE directory = ?` filter. `record` and `recent` must apply identical normalization (canonicalize, else as-given), or macOS resolving `/var` to `/private/var` on one side alone makes rows unfindable.
- Every operation is fire-and-forget: nothing panics or propagates, because a cache hiccup must never block opening a file.

#### `recent_dirs.rs`

Purpose: the recent-directories cache — the global `folder_mru` table of `wolf.sqlite`, opened through [`db.rs`](#dbrs) — recording every directory the captive Neovim changes into with a typed `:cd`/`:lcd`/`:tcd`, and every folder a front-end opens (`WolfCore::record_recent_dir`).

**Public API**

- `RecentDirs::open` / `disabled` / `record` / `recent` — the same infallible, silently self-healing shape as [`mru.rs`](#mrurs), newest-first and capped at `RECENT_DIRS_LIMIT`.

**Decisions**

- Ordering is a monotonic `seq` column (`MAX(seq)+1` per insert), not a timestamp, so move-to-top and the cap stay deterministic for inserts landing in the same millisecond. That is what lets the tests avoid sleeps.
- `record` stores the path as given: its callers, `apply_cwd` and `record_recent_dir`, canonicalize first, so canonicalizing again would only add a filesystem hit.
- `recent` neither prunes nor filters vanished directories, unlike `MruStore::recent`: [`WolfCore::recent_dirs`](#apirs) filters them on read, so the store keeps a returning folder's row.

### Pickers, panes, and preview

#### `buffer_picker.rs`

Purpose: Pure candidate assembly and ranking for the buffer picker, over a snapshot of the captive Neovim's open buffers rather than the file tree.

**Public API**

- `BufInfo` — one buffer as decoded from `getbufinfo({'buflisted': 1})`.
- `BufferRow` — one ranked row; `display` is both the label shown and the string ranked against the query.
- `rank_buffers(buffers, cwd, query, max)` — orders by `lastused` descending (stable, tie-broken by `bufnr` ascending), so the current buffer sorts first and is included rather than filtered out. An empty query returns everything MRU-first.

**Decisions**

- Ranking delegates to `rank::rank_matches` by projecting each buffer into a `FileEntry` whose `mru_rank` is its position in the `lastused` order. One matcher serves the file picker, the palette and this, so their query semantics cannot drift apart.
- No IO at all, which is what keeps the module headlessly unit-testable. Candidates are fixed at picker-open by one blocking `WolfCore::list_buffers` and re-filtered synchronously — no streaming session and no wake.
- Display strings are cwd-relative or the absolute name verbatim; there is deliberately no `~`-home fold here, unlike `pane_status`.

#### `palette.rs`

Purpose: Pure candidate assembly and ranking for the command palette — static registry commands, "switch to window" rows, and "open recent folder" rows — ranked against the command MRU.

**Public API**

- `PaletteRowKind` — which of the three actions a row performs; it also determines which of `command` / `window_index` / `path` is `Some`.
- `PaletteWindow` — one _other_ open window. The caller excludes the current one.
- `PaletteRow` — `mru_key` is the opaque key the caller records into `CommandMru` on activation: a `COMMAND_SPECS` id, `switch_window:<cwd>`, or `open_recent:<path>`.
- `rank_palette(recent_dirs, windows, command_mru_recent, query, max)` — assembles in a fixed order (static commands, then windows, then recent dirs) that acts as the tie-break for equally ranked rows.

**Decisions**

- `Command::CommandPalette` is excluded from its own candidate list; the palette cannot dispatch itself.
- Ranking delegates to `rank::rank_matches` by projecting rows into `FileEntry` candidates, the same path `buffer_picker` and the file picker take, so query semantics stay identical across all three. The module does no IO, which keeps it headlessly unit-testable.

**Gotchas**

- `PaletteRowKind`'s variant order is a wire contract: wolf-ffi's `palette_row_kind` discriminants and the Swift `PaletteSeam` port are numbered from it. Append, never reorder.

#### `command_mru.rs`

Purpose: The global most-recently-used cache of command palette activations — the `command_mru` table of `wolf.sqlite`, opened through [`db.rs`](#dbrs) — keyed on an opaque command key string so it holds static commands and dynamic window/folder rows alike.

**Public API**

- `CommandMru::open(dir)` — infallible, on a connection of its own, while a core's store shares one ([why](../../../notes/wolf-core/layout-and-state.md#one-connection-for-the-recency-stores)). A failed open is silent, and is retried on the next call.
- `CommandMru::disabled()` — every method a silent no-op; used when `state::state_dir` cannot be resolved.
- `record(key)` — fire-and-forget move-or-add-to-top, pruned to `COMMAND_MRU_LIMIT`.
- `recent()` — keys newest-first, empty on any failure.

**Decisions**

- Ordering is a monotonic `seq` column, not a timestamp, so move-to-top and the cap stay deterministic for same-millisecond inserts and tests need no sleeps.
- Nothing panics or propagates, and the only log is at `debug`: the store is disposable, and a palette activation must never be blocked or made noisy by it.

**Gotchas**

- Nothing auto-records here — only an explicit `record` writes — so a fresh store reads back empty.

#### `pane_status.rs`

Purpose: Pure display-string math for a pane's statusbar: the base filename and the path shown beneath it.

**Public API**

- `NO_NAME` — the placeholder filename for an unnamed buffer, also reused by `buffer_picker`.
- `PaneStatus` — `display_path` is relativized (cwd-relative wins, else the `~`-prefixed home form, else absolute), while `abs_path` is the raw buffer path and is never relativized, because the macOS front-end persists it as a pane-layout leaf path.
- `pane_status(buf_path, cwd, home)` — for a buffer only. A terminal pane's status comes from its session ([`terminal.rs`](#terminalrs)).

**Decisions**

- The inputs must already be canonical, and the caller canonicalizes buffer path, cwd and home before calling. Relativization is `strip_prefix`, which is textual, so an uncanonical path silently falls through to the absolute form instead of failing.
- Touches no filesystem, which keeps it headlessly unit-testable.

**Gotchas**

- `buf_path == cwd` strips to an empty remainder and falls through to the home or absolute form rather than yielding an empty `display_path`.

#### `nav_history.rs`

Purpose: Per-pane back/forward navigation history, the single source of truth behind the History menu and its toolbar buttons. Keyed by nvim window handle and not persisted. The stack is a literal visit log, deduplicated only when rendering rows.

**Public API**

- `NavTarget` — the module's dedup key. `Edit(X)` and `Preview(X)` are deliberately distinct entries.
- `derive_target` — `None` for every terminal pane, the drawer included ([why](../../../specs/terminal-panes.md#what-goes-away)).
- `NavHistory` / `PaneHistory` — `observe` folds one target; `back`/`forward`/`jump` return a `NavMove`, and a failed move is undone with `revert(from: mv.to, to: mv.from)`.
- `menu_rows(limit, home)` — newest-first distinct targets with minimal-growth prefix labels; the checkmarked row's `index` is the cursor's own, so clicking it is a no-op.

#### `browser_preview.rs`

Purpose: The lazily-started loopback HTTP server behind `WolfCore::open_in_browser` — one per core, serving a tiny static site rooted at the project so relative links in rendered Markdown resolve in URL space.

It answers only its own `Host`, under a random path prefix, and serves the pinned buffer live at its root-relative path, reloading through a `tick` poll, and the Markdown, image and font files under the root. [Preview trust](../../../specs/preview-trust.md#6-the-browser-preview-server) states its rules; the module doc lists the routes.

**Public API**

- `BrowserPreview::port()` — the bound loopback port.

**Decisions**

- The loopback-only bind, the `Host` check, the prefix and the path guards are security requirements — see [wolf-core/preview.md](../../../notes/wolf-core/preview.md#browser-preview-security).
- A failed accept waits `ACCEPT_BACKOFF` before the next, rather than spinning ([why](../../../notes/wolf-core-decisions.md#the-descriptor-limit)).
- It stops after `IDLE_TIMEOUT` with no connection or re-point, which `WOLF_BROWSER_PREVIEW_IDLE_MS` overrides for a test. `open_in_browser` replaces a stopped server, so its URL changes then. There is no explicit stop: the idle period ends the loop, and the runtime's drop at the end of `shutdown` and `kill` cancels it.
- The reload script's text is the constant `RELOAD_SCRIPT`, which `PREVIEW_CSP`'s one `script-src` hash admits. Its render-time tick rides the element's `data-wolf-tick` attribute, and it reads the prefix from the page's location ([Preview trust](../../../specs/preview-trust.md#4-the-browser-preview)). Putting either into the text, or editing any byte of it without re-hashing, blocks the script and the browser tab stops reloading; [`tests/browser_preview.rs`](../tests/README.md#browser_previewrs) compares the hash.

### Terminal sessions

#### `terminal.rs`

Purpose: the terminal sessions core owns, each a pty, a shell, a `wolf_vt::Terminal` and a published `TerminalFrame`, shown in Neovim placeholder windows, and the registry behind `WolfCore`'s session methods. Its submodules are in [`terminal/`](terminal/README.md); [Terminal panes](../../../specs/terminal-panes.md) owns the contract.

**Public API**

- `open_terminal` and `bind_terminal` block through `block_on_rpc` and return once the binding is in `win_buffers`. The other session methods never wait on Neovim.
- `terminfo_dir_from_env()` reads `WOLF_TERMINFO_DIR` for `CoreConfig.terminfo_dir`, which reaches a shell verbatim as `TERMINFO` and must be absolute ([why](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions)).
- `live_terminals` lists running sessions only, while an exited session's frame stays readable until its pane closes ([why](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions)).
- The drawer, restart and restore methods, `toggle_terminal`, `drawer_terminal`, `queue_bind_terminal` and `terminal_cwd`, are specified in [Terminal panes](../../../specs/terminal-panes.md#the-drawer). `toggle_terminal` answers `false` when no drawer session could start, so no `drawer_open` follows.
- `set_tab_id` reaches only the sessions started after it ([§3](../../../specs/cli-and-file-open.md#3-tab-ids)).
- `TERMINAL_REPLY_QUEUE_MAX` bounds the bytes of query replies a session holds for its pty ([why](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions)).
- `terminal_cwd` checks no path on the calling thread, so a front-end may call it on its UI thread; the directory it returns may have gone since the reader checked it.

**Decisions**

- The registry reaches Neovim over the pump's current handle, never a captured one, because a restart replaces the handle while the sessions live on.

### Opening files from outside Wolf

#### `tab_id.rs`

Purpose: `TabId`, the tab ID of [§3](../../../specs/cli-and-file-open.md#3-tab-ids), and `WOLF_TAB_ID_ENV`, the variable that carries it to a tab's terminal sessions and that the `wolf` command reads.

**Public API**

- `TabId::random()` panics when the operating system's entropy source fails. `parse` accepts exactly the `8-4-4-4-12` form, hex in either case and any version. `Display` and serde both use the lowercase form.

**Decisions**

- The random bytes come from `libc::getentropy`, not the `uuid` crate, which would add a dependency for 16 bytes and two masks.

#### `file_open.rs`

Purpose: the rules that place a path opened from outside Wolf. `OpenTarget::of` decides directory versus file ([§1](../../../specs/cli-and-file-open.md#1-the-command)), `project_directory` finds the project directory of [§5.1](../../../specs/cli-and-file-open.md#51-choosing-the-tab) step 2, and `choose_pane` applies [§5.2](../../../specs/cli-and-file-open.md#52-choosing-the-pane) to a captured `app_state::TabContent`. Step 3 is [`project_tab`](#app_staters)'s rule, which the front-end applies to the directory `project_directory` returns.

**Public API**

- `OpenTarget::of` expects an absolute path. A `File` keeps the path below its nearest existing directory as written, its last component never resolved, and canonicalizes the rest. Neovim names a buffer by its resolved directory (`/tmp` is `/private/tmp` on macOS), so this is the form pane paths hold, and the form `project_directory` and `choose_pane` expect, since they compare paths lexically.
- `project_directory`'s `open_dirs` are canonical tab directories; an empty entry is ignored. It runs no process.
- `choose_pane`'s indices count the root's panes depth-first, as `PaneRef::Pane` does. Weights that do not fit their children count as equal shares.

**Decisions**

- Rule 2 of §5.1 considers only the nearest open directory above the repository root `R`. When `R` is a linked worktree of that directory's repository, `P` is `R`, and no farther open directory is tried.
- A linked worktree is recognised by reading `.git`'s `gitdir:` line and the `commondir` file it leads to, not by running `git` ([why](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf)).

#### `open_channel.rs`

Purpose: the channel of [§2](../../../specs/cli-and-file-open.md#2-the-channel), a Unix-domain socket named `OPEN_SOCKET_NAME` in the state directory. `OpenClient` is the command's side and `OpenListener` the app's. Its decisions are in [wolf-core/opening-files.md](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf).

**Public API**

- `open_socket_path` refuses a path over `OPEN_SOCKET_PATH_MAX` bytes, measured as given. `connect`, `connect_or_launch` and `bind` check it before touching the filesystem.
- `OpenListener::bind` returns `InUse` while a live listener holds the socket, and ignores `SIGPIPE` process-wide, as `WolfCore::start` does. It makes the state directory `0700` before it binds, and refuses one it cannot make private with `Io`. A plain request is queued and `wake` fired before the client reads `Taken`; a wait is queued just after its `Taken`, so a drain right after it may miss it until the next wake ([why](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf)).
- `ACCEPT_BACKOFF` is how long both accept loops, this listener's and `browser_preview.rs`'s, wait after a failed accept ([why](../../../notes/wolf-core-decisions.md#the-descriptor-limit)).
- `drain_taken` returns each request as a `TakenRequest` holding its `OpenWait` when it waits, which answers its command once, `1` when it drops unended; `drain_requests` drops every wait.
- The listener refuses, and never queues, a malformed request, a relative path, a line over `OPEN_REQUEST_MAX`, one not sent within `OPEN_REQUEST_TIMEOUT`, and a wait whose target is not a file.

#### `bin/wolf.rs`

Purpose: the `wolf` command of [§1](../../../specs/cli-and-file-open.md#1-the-command), which sends one `OpenRequest` and exits with the status its replies give. It makes `PATH` absolute against the working directory without resolving it, and sends `WOLF_TAB_ID` only when `TabId::parse` accepts it. Stdout stays empty. Why it lives in this crate is in [wolf-core/opening-files.md](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf).

**Decisions**

- A refused invocation, `--wait DIR` included, exits `2` before connecting, so it never reaches the app. A path that is not UTF-8 exits `2` too, because the request is JSON.
- `launcher()` is the hook that starts Wolf when nothing listens. On macOS it runs `open -b` on Wolf's bundle identifier, unless `WOLF_STATE_DIR` is set and non-empty; on Linux it starts the `wolf-gnome` beside the executable, when there is one ([why](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf)). Otherwise it is `None`, so nothing listening exits `2` with "Wolf is not running". A launcher makes the command use `connect_or_launch` with `LAUNCH_TIMEOUT`.
- It waits `REPLY_TIMEOUT` for `Taken`, then without a limit for a wait's end.

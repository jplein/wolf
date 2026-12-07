# wolf-core/src

The modules of [`wolf-core`](../README.md). They own the captive Neovim, from its launch and supervision to the input sent to it and the render state folded from its `redraw` stream; the sessions a front-end reads by snapshot and wake; the state Wolf keeps under `state_dir()`; the Markdown preview; and the rules that place a path opened from outside Wolf. They draw nothing, and the pane layout is the front-end's.

Each module's `//!` doc says what it owns, and each public item's doc comment carries its contract. The rationale behind the decisions below, and the present limitations, are in [the decisions of wolf-core's `src/`](../../../notes/crates-wolf-core-src-decisions.md) and the parts it links.

## Layout

- [`markdown/`](markdown/README.md) holds the preview's stylesheets and fonts, which `markdown.rs` compiles in.
- `licenses/` holds the licence texts `licenses.rs` compiles in, but the preview fonts', which are beside them in `markdown/assets/`. Each is committed as `.txt`, never `.md` ([why](../../../notes/crates-wolf-core-src-decisions.md#licence-texts-are-plain-text)).
- `terminal/` holds the submodules of `terminal.rs`.
- `bin/wolf.rs` is the `wolf` command ([below](#opening-files-from-outside-wolf)).

## The front-end surface

- `WolfCore` (`api.rs`) is the FFI-shaped surface both front-ends share: plain structs, handles and one wake callback.
- `WolfCore::start` ignores `SIGPIPE` and raises the soft `RLIMIT_NOFILE` for the whole process ([why](../../../notes/wolf-core/threading.md#liveness-and-restart), [why](../../../notes/crates-wolf-core-src-decisions.md#the-descriptor-limit)).
- An enum that crosses the FFI by discriminant is append-only: `Command`, whose `COMMAND_SPECS` row index is its discriminant, `PaletteRowKind` and `Liveness`. Reordering or removing a variant breaks wolf-ffi's constants and their Swift ports.
- `RedrawFold` and `FoldOutcome` are public for the headless tests alone, and `LuaHelper`, `LuaNotification` and `LuaRequest` for [`tests/lua_contract.rs`](../tests/lua_contract.rs).
- `config.rs` reads `wolf-config.yaml` and touches neither `WolfCore`, the snapshot nor Neovim.

## Threads and locks

- Each core owns a tokio runtime of `RUNTIME_WORKER_THREADS` workers, and nothing holds one for long: walks, rescans, `rg` and the recency records the redraw handler and the input pump hand to `recency.rs`'s writer run on its blocking pool, and terminal sessions, the file watcher, the open listener and the app-state writer on threads of their own ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- The snapshot's one lock is never held across an `.await`, and the wake fires only after it drops. An out-of-band facet handler writes through `SharedSnapshot::publish_changed`, which wakes only on a change.
- Lock order is the snapshot write lock, then the nav-history mutex, with no `.await` between; `WolfCore` takes the nav mutex alone.
- A front-end's read guard held across a queued query can cost the query its budget while a toast shows.

## Input and blocking queries

- Input rides one ordered channel to the input pump (`pump.rs`), and a blocking query takes a turn in it, so it reaches Neovim behind the input queued before it ([§7](../../../specs/command-lifecycle.md#7-the-editor-affecting-path-back-into-nvim)).
- `render_preview`, `rebuild_layout`, `open_terminal` and `bind_terminal` reach Neovim at once, ahead of queued input. A step that must follow queued input is queued too, as `queue_bind_terminal` is ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- A blocking query falls back to empty, zero or `NoAnswer` on an RPC error or timeout, and answers at once, unsent, while Neovim waits on the user. A call that returns nothing, such as `split_pane`, `set_window_cursor` or `wait_on`, is fire-and-forget on the same channel, behind the input queued before it.
- `block_on_rpc` asks `nvim_get_mode` before its call and sends nothing while Neovim waits on the user. No pending nvim-rs call is dropped: `block_on_rpc` detaches one that outlives `WOLF_RPC_TIMEOUT_MS`, and the pump keeps its call pinned.
- Every method reachable from that timeout path returns `impl Future<..> + Send + 'static` over a cloned handle and owned arguments, never `async fn(&self)`.
- While a call is unanswered the pump keeps receiving, and passes held keys, mouse and scroll events to Neovim only while it waits on the user; §7 of the spec says which input passes.
- Ids, modes and paths reach `nvim_exec_lua` as varargs, never in the code, and a path reaches an Ex command only through `init.lua`'s `wolf_path_cmd` or `wolf_buf_path_cmd` ([why](../../../specs/init-lua-contract.md#wolf_path_cmdcmd-path-bang-mods)).
- Core calls an `init.lua` helper only through the Lua code a `LuaHelper` variant gives, never a helper name typed into a string, and decodes what `init.lua` sends only through `LuaNotification::from_name` and `LuaRequest::from_name`, whose variants `RedrawHandler` matches with no wildcard arm. [`tests/lua_contract.rs`](../tests/lua_contract.rs) checks both name lists against a live Neovim ([why](../../../notes/crates-wolf-core-src-decisions.md#the-initlua-name-lists)).
- Every request an input event makes logs Neovim's error answer and echoes the Ex error in it as a message toast ([§7](../../../specs/architecture.md#7-ui-extensions-native-command-line--messages--completion-with-ext_multigrid-for-native-panes)).

## Liveness and restart

- Liveness (`liveness.rs`) changes only through its transition helpers, each waking once per real change, and only `reset_alive` leaves `Dead`.
- A restart starts the render state over, but for the commands queue, and the terminal sessions live on ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).
- The restart generation stamped on each input, not liveness, decides what a restart drops. A `SaveBufferAs` stamped before the last restart writes nothing and shows `SAVE_AS_AFTER_RESTART`.
- Core decides automatic restarts (`restart_budget.rs`): a front-end asks `may_auto_restart` and keeps no count, and the user's `restart_nvim` never asks.
- `shutdown` quits Neovim with `qa!`; a close Neovim did not check takes `kill`, which keeps the swap files ([why](../../../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim)).

## The render state

- `Snapshot` holds only flushed redraw state, each grid an immutable `GridFrame` behind an `Arc`, under the one `SharedSnapshot` lock. [The core↔front-end contract](../../../specs/architecture.md#the-corefront-end-contract) says which notifications wake and what advances `generation` and `seq`.
- `default_colors_set` marks every row of every grid changed, and `hl_attr_define` none ([why](../../../notes/crates-wolf-core-src-decisions.md#row-stamps-on-a-colour-change)).

## Launching Neovim

- Core locates Neovim only through `WOLF_NVIM_BIN`, launches it hermetic with swap files on, and speaks untyped `Neovim::call` RPC, never nvim-rs's typed API ([why](../../../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim)).
- `nvim::launch` runs the attach and the setup chain within `start_timeout`, for start and restart alike, and kills and reaps the process on a failed step ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).

## State on disk

- `state_dir()` (`state.rs`) holds `wolf.sqlite` and the directories Wolf keeps for Neovim, and `WOLF_STATE_DIR` overrides it. What Wolf creates there is private, but the user's `runtime_user/` and `parsers_user/` are never narrowed, and `seed_runtime_user_dir` seeds only a missing or empty one ([why](../../../notes/crates-wolf-core-src-decisions.md#private-state), [why](../../../notes/crates-wolf-core-src-decisions.md#the-bundle-is-wolfs-state_dir-is-the-users)).
- A project's swap directory is named by `swap_dir_name`, a toolchain-independent hash, and `migrate_legacy_swap_dir` runs before anything creates it ([why](../../../notes/crates-wolf-core-src-decisions.md#naming-the-swap-directories)).
- `wolf.sqlite` is reached only through `db.rs`'s `Table`, by [§1](../../../specs/application-state.md#1-storage). A heal deletes the file only while the path names the file the failing connection opened, and a state table found newer stays frozen for that handle's life ([why](../../../notes/wolf-core/layout-and-state.md#the-heal-guard), [why](../../../notes/wolf-core/layout-and-state.md#the-application-state-store)).
- A core's `MruStore`, `RecentDirs` and `CommandMru` share one connection ([why](../../../notes/wolf-core/layout-and-state.md#one-connection-for-the-recency-stores)). Every store is infallible and silent: nothing panics or propagates, and `RecentDirs` and `CommandMru` order by a monotonic `seq`, not a timestamp, which each record reads and writes in one immediate transaction ([why](../../../notes/wolf-core/layout-and-state.md#one-transaction-per-recency-record)).
- A front-end opens one `AppStateStore` per process, and each write is one immediate transaction ([why](../../../notes/wolf-core/layout-and-state.md#the-application-state-store)).
- `app_state::tab_rebuild_spec` renders the document `WolfCore::rebuild_layout` takes, so no front-end hand-rolls it, and a saved zoom is a depth-first pane index ([why](../../../notes/wolf-core/layout-and-state.md#the-rebuild-layout-wire-format), [why](../../../notes/wolf-core/layout-and-state.md#the-persisted-zoom-mark)).

## Sessions

- File search (`files.rs`), content search (`search.rs`) and terminal sessions (`terminal.rs`) follow the snapshot-and-wake pattern, which a new streaming capability adopts ([why](../../../notes/crates-wolf-core-src-decisions.md#the-snapshot-and-wake-session-pattern)).
- The first walk and the rescan run `walk_files`, and `WatchFilter` replays its rules, so a change to the walk's options needs the same change to the filter ([the gitignore chain](../../../notes/crates/wolf-core/src/files.rs.md#the-gitignore-chain), [the rescan](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- The walk and content search's `rg` take their ignore rules from `files::PROJECT_IGNORE`, and the Markdown-only search and the browser preview take their extensions from `markdown::MARKDOWN_EXTENSIONS`, so search and the picker agree on what a project contains ([why](../../../notes/wolf-core/search.md#what-a-project-contains)).
- A file search publishes every `SearchBounds::flush` and once at its end, each publish carrying `FileSearchState::tree`, which the walk's thread builds ([why](../../../notes/wolf-core/search.md#publishing-a-file-search)). A truncated session rescans only on a forced event, and the registry decides a burst of events once it has been quiet for the debounce window, or `RESCAN_MAX_WAIT_WINDOWS` windows after its first event ([why](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- `rg` runs with `--no-config`, the query after `-e` and the root after `--` ([why](../../../notes/crates-wolf-core-src-decisions.md#ripgrep-arguments)), and core bounds what it holds by [the content-search ceiling](../../../notes/wolf-core/search.md#the-content-search-ceiling). A front-end draws `SearchSession::projection`, never projecting `matches` itself.
- [Terminal panes](../../../specs/terminal-panes.md) owns the terminal contract, and [the terminal-sessions part](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions) the decisions behind core's half. The session registry reaches Neovim over the pump's current handle, never a captured one ([why](../../../notes/crates-wolf-core-src-decisions.md#the-session-registry-follows-the-current-handle)).
- Both ends of a session's pty are close-on-exec. Every pty write, the emulator's replies included, goes through the session's writer thread, and its reader thread does the rest: another thread changes state under the lock and pokes the reader, which builds every frame but the first at spawn ([why](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions)).
- `open_terminal` and `bind_terminal` return once the binding is in `win_buffers`; the other session methods never wait on Neovim, and `terminal_cwd` checks no path on the calling thread.

## Pure modules

- `rank`, `buffer_picker`, `palette`, `tree`, `search_tree`, `pane_status` and `nav_history` do no IO, so they are tested headlessly.
- One matcher, `rank::rank_matches`, ranks the file picker, the buffer picker and the palette, each projecting its candidates into `FileEntry`s.
- A tree view reads the published `FileSearchState::tree`, never the free `children_of`.

## Preview

- `markdown.rs` is a pure `&str` to HTML transform. Its position markers are one contract ([why](../../../notes/wolf-core/preview.md#the-preview-position-marker-contract)), and its head carries the `PREVIEW_CSP` policy right after the charset ([Preview trust](../../../specs/preview-trust.md#1-the-content-security-policy)) and carries the licence notices as a constant comment, never in the body ([why](../../../notes/wolf-core/preview.md#notices-in-the-head)).
- `highlight_cache.rs` keeps the code-block highlights of the latest preview render by language and text, shared by a core's in-app and browser previews, and drops them at every `wolf_theme` and every change of the default colours ([why](../../../notes/wolf-core/preview.md#the-code-block-highlight-cache)).
- The browser preview's loopback bind, `Host` check, random prefix and path guards are security requirements ([why](../../../notes/wolf-core/preview.md#browser-preview-security), [Preview trust](../../../specs/preview-trust.md#6-the-browser-preview-server)).
- The browser preview's reload script is the constant `RELOAD_SCRIPT`, which `PREVIEW_CSP`'s hash admits, so no byte of it changes without re-hashing ([Preview trust](../../../specs/preview-trust.md#4-the-browser-preview)); [`tests/browser_preview.rs`](../tests/browser_preview.rs) compares the hash.
- A licence text's `provenance` names its archive and pinned sha256, so a bumped text is re-derived, never edited.

## Opening files from outside Wolf

- [The `wolf` command and opening files](../../../specs/cli-and-file-open.md) owns the contract, and [the opening-files part](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf) the decisions behind core's half. `bin/wolf.rs` is the command, `open_channel.rs` its channel, `file_open.rs` the placement rules and `tab_id.rs` the tab ID.
- One `OpenListener` serves an app process, on std threads rather than a core's runtime. Both accept loops, its and the browser preview's, wait `ACCEPT_BACKOFF` after a failed accept ([why](../../../notes/crates-wolf-core-src-decisions.md#the-descriptor-limit)).
- `file_open` compares paths lexically, in the form `OpenTarget::of` gives, and recognises a linked worktree by reading `.git`, never by running `git`.

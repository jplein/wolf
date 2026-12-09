# wolf-core/src

The modules of [`wolf-core`](../README.md): the captive Neovim, the input sent to it and the render state folded from it; the sessions a front-end reads by snapshot and wake; each tab's pane model, whose published layout a front-end can render; the state under `state_dir()`; the Markdown preview; and the placement of a path opened from outside Wolf. They draw nothing.

Each module's `//!` doc says what it owns, and each public item's doc comment its contract. The rationale for the decisions below, and the present limitations, are in [the decisions of wolf-core's `src/`](../../../notes/crates-wolf-core-src-decisions.md) and its parts.

## Layout

- [`markdown/`](markdown/README.md) holds the preview's stylesheets and fonts, which `markdown.rs` compiles in.
- `licenses/` holds the licence texts `licenses.rs` compiles in, but the preview fonts', which are beside them in `markdown/assets/`. Each is committed as `.txt`, never `.md` ([why](../../../notes/crates-wolf-core-src-decisions.md#licence-texts-are-plain-text)).

## The front-end surface

- `WolfCore` (`api.rs`) is the FFI-shaped surface both front-ends share: plain structs, handles and one wake callback.
- `WolfCore::start` ignores `SIGPIPE` and raises the soft `RLIMIT_NOFILE` for the whole process ([why](../../../notes/wolf-core/threading.md#liveness-and-restart), [why](../../../notes/crates-wolf-core-src-decisions.md#the-descriptor-limit)).
- `Command`, `PaletteRowKind` and `Liveness` cross the FFI by discriminant, so each is append-only, but for a retired `Command` ([discriminants](../../wolf-ffi/src/README.md#discriminants)).
- The `redraw` module's decode and fold types, `redraw::publish`, `LuaHelper`, `LuaNotification` and `LuaRequest` are public for the tests alone.
- `config.rs` reads `wolf-config.yaml` and touches neither `WolfCore`, the snapshot nor Neovim.

## Threads and locks

- Each core owns a tokio runtime of `RUNTIME_WORKER_THREADS` workers, and nothing holds one for long: blocking work runs on its blocking pool, and long-lived work on threads of its own ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- The snapshot's one lock is never held across an `.await`, and the wake fires only after it drops. A notification that leaves an out-of-band facet unchanged takes no write lock, advances no `generation` and wakes nothing.
- The nav-history mutex is never held with the snapshot lock.
- A front-end's read guard held across a queued query can cost the query its budget while a toast shows.

## Input and blocking queries

- Input rides one ordered channel to the input pump (`pump.rs`), where a blocking query takes its turn behind the input queued before it ([§7](../../../specs/command-lifecycle.md#7-the-editor-affecting-path-back-into-nvim)).
- A step that must follow queued input is queued too, as `queue_bind_terminal` is, since `bind_terminal` reaches Neovim ahead of it ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- A `WolfCore` method reads the snapshot when it holds the answer, and a hot-path one rides the input channel and answers nothing. Any other is a blocking query, once per user action, falling back to empty, zero or `NoAnswer` on an error or timeout ([why](../../../notes/wolf-core/threading.md#which-calls-block)).
- `terminal_text` sends exactly one printable ASCII character through the `<C-w>` prefix router as a key, as [Input](../../../specs/terminal-panes.md#input) says, and any other text as it is.
- No pending nvim-rs call is dropped: `block_on_rpc` detaches one that outlives `WOLF_RPC_TIMEOUT_MS`, and the pump keeps its call pinned.
- Every method reachable from that timeout path returns `impl Future<..> + Send + 'static` over a cloned handle and owned arguments, never `async fn(&self)`.
- Ids, modes and paths reach `nvim_exec_lua` as varargs, never in the code, and a path reaches an Ex command only through `init.lua`'s `wolf_path_cmd` or `wolf_buf_path_cmd` ([why](../../../specs/init-lua-contract.md#wolf_path_cmdcmd-path-bang-mods)).
- Core calls an `init.lua` helper only through the Lua code a `LuaHelper` variant gives, never a helper name typed into a string, and decodes what `init.lua` sends only through `LuaNotification::from_name` and `LuaRequest::from_name`, matched with no wildcard arm ([why](../../../notes/crates-wolf-core-src-decisions.md#the-initlua-name-lists)).

## Liveness and restart

- Liveness (`liveness.rs`) changes only through its transition helpers, each waking once per real change, and only `reset_alive` leaves `Dead`.
- A restart starts the render state over, but for the commands queue, and the terminal sessions live on; core itself reopens the open files in the directory Neovim had moved to ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).
- The restart generation stamped on each input, not liveness, decides what a restart drops.
- Core decides automatic restarts (`restart_budget.rs`): a front-end asks `may_auto_restart` and keeps no count, and the user's `restart_nvim` never asks.
- `shutdown` quits Neovim with `qa!`; a close Neovim did not check takes `kill`, which keeps the swap files ([why](../../../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim)).

## The render state

- `Snapshot` holds only flushed redraw state, each grid an immutable `GridFrame` behind an `Arc`, under the one `SharedSnapshot` lock. [The core↔front-end contract](../../../specs/architecture.md#the-corefront-end-contract) says which notifications wake and what advances `generation` and `seq`.
- The redraw handler decodes each notification into an `Event`, applies it with the pure `RedrawFold`, and carries out the `FoldOutcome` it returns: the publish, then the other effects, then the wake. The fold's state is the whole snapshot, out-of-band facets included, and it makes no RPC, channel send, clock read or I/O ([why](../../../notes/crates-wolf-core-src-decisions.md#the-redraw-handlers-decode-fold-and-effects)).
- `default_colors_set` marks every row of every grid changed, and `hl_attr_define` none ([why](../../../notes/crates-wolf-core-src-decisions.md#row-stamps-on-a-colour-change)).

## The pane model

- `pane_model.rs` and its children hold each tab's panes and their bindings, focus, zoom, the drawer, restore and restart, by [Pane model](../../../specs/pane-model.md). They are pure: each step takes an owned `View` of core and returns `PaneEffect`s for `api/panes.rs` to carry out ([why](../../../notes/wolf-core/pane-model.md#why-core-keeps-the-pane-model)).
- `sync_panes` advances the model on the caller's thread, holding no model borrow while an effect runs, since a blocking effect's answer goes back into it. A caller that reads `pane_layout` never calls `drain_intents`, since they drain the same `IntentLog` ([why](../../../notes/wolf-core/pane-model.md#the-model-advances-on-the-callers-thread)).
- Each intent is stamped with the count of `wolf_windows` reports applied before it, and a pane closes on a later report that lacks its window. A sync takes the intents and the count under one `IntentLog` lock, then reads the snapshot ([why](../../../notes/wolf-core/pane-model.md#a-pane-closes-on-a-report-that-lacks-its-window)).
- A focus request ends on Neovim's answer to its `FocusWin`, matched by the ticket `FocusLedger` issues as core queues it ([why](../../../notes/wolf-core/pane-model.md#a-focus-request-ends-on-its-answer)).
- A close keeps the survivors' proportions, a resize moves one adjacent pair, and each side of the pair keeps `MIN_PANE_COLS` by `MIN_PANE_ROWS` of the area `PaneOp::SetArea` reports ([why](../../../notes/wolf-core/pane-model.md#proportions-pairs-and-the-smallest-pane)).
- A restore advances through `RestorePhase`, every failure ending `Failed`, and placed files wait for its rebuild, never for its reopened drawer ([why](../../../notes/wolf-core/pane-model.md#the-restores-phases)). A Neovim restart starts the model over with fresh pane ids ([why](../../../notes/wolf-core/pane-model.md#a-restart-starts-the-model-over)).

## Launching Neovim

- Core locates Neovim only through `WOLF_NVIM_BIN`, launches it hermetic with swap files on, and speaks untyped `Neovim::call` RPC, never nvim-rs's typed API ([why](../../../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim)).
- `nvim::launch` runs the attach and the setup chain within `start_timeout`, for start and restart alike, and kills and reaps the process on a failed step ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)).

## State on disk

- `state_dir()` (`state.rs`) holds `wolf.sqlite` and the directories Wolf keeps for Neovim, and `WOLF_STATE_DIR` overrides it. What Wolf creates there is private, but the user's `runtime_user/` and `parsers_user/` are never narrowed ([why](../../../notes/crates-wolf-core-src-decisions.md#private-state), [why](../../../notes/crates-wolf-core-src-decisions.md#the-bundle-is-wolfs-state_dir-is-the-users)).
- A project's swap directory is named by `swap_dir_name`, a toolchain-independent hash, and `migrate_legacy_swap_dir` runs before anything creates it ([why](../../../notes/crates-wolf-core-src-decisions.md#naming-the-swap-directories)).
- `wolf.sqlite` is reached only through `db.rs`'s `Table`, by [§1](../../../specs/application-state.md#1-storage), and a heal deletes the file only while the path names the file the failing connection opened ([why](../../../notes/wolf-core/layout-and-state.md#the-heal-guard)).
- A core's `MruStore`, `RecentDirs` and `CommandMru` share one connection ([why](../../../notes/wolf-core/layout-and-state.md#one-connection-for-the-recency-stores)), and every store is infallible and silent. `RecentDirs` and `CommandMru` order by a `seq` stamped in one immediate transaction ([why](../../../notes/wolf-core/layout-and-state.md#one-transaction-per-recency-record)).
- A front-end opens one `AppStateStore` per process, and each write is one immediate transaction ([why](../../../notes/wolf-core/layout-and-state.md#the-application-state-store)). Each core posts its own tab, which the store joins with the windows a front-end submits ([why](../../../notes/wolf-core/layout-and-state.md#core-captures-the-saved-tab)).
- `app_state::tab_rebuild_spec` renders the document `WolfCore::rebuild_layout` takes, so no front-end hand-rolls it, and a saved zoom is a depth-first pane index ([why](../../../notes/wolf-core/layout-and-state.md#the-rebuild-layout-wire-format), [why](../../../notes/wolf-core/layout-and-state.md#the-persisted-zoom-mark)).

## Sessions

- File search (`files.rs`), content search (`search.rs`) and terminal sessions (`terminal.rs`) follow the snapshot-and-wake pattern, which a new streaming capability adopts ([why](../../../notes/crates-wolf-core-src-decisions.md#the-snapshot-and-wake-session-pattern)).
- The first walk and the rescan run `walk_files`, and `WatchFilter` replays its rules, so a change to the walk's options needs the same change to the filter ([the gitignore chain](../../../notes/crates/wolf-core/src/files.rs.md#the-gitignore-chain), [the rescan](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- The walk and content search's `rg` take their ignore rules from `files::PROJECT_IGNORE`, and the Markdown-only search takes its extensions from `markdown::MARKDOWN_EXTENSIONS` ([why](../../../notes/wolf-core/search.md#what-a-project-contains)).
- A file search publishes every `SearchBounds::flush` and once at its end, each publish carrying `FileSearchState::tree`, which the walk's thread builds ([why](../../../notes/wolf-core/search.md#publishing-a-file-search)).
- `rg` runs with `--no-config`, the query after `-e` and the root after `--` ([why](../../../notes/crates-wolf-core-src-decisions.md#ripgrep-arguments)), and core bounds what it holds by [the content-search ceiling](../../../notes/wolf-core/search.md#the-content-search-ceiling). A front-end draws `SearchSession::projection`, never projecting `matches` itself.
- [Terminal panes](../../../specs/terminal-panes.md) owns the terminal contract, and [the terminal-sessions part](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions) the decisions behind core's half. The session registry reaches Neovim over the pump's current handle, never a captured one ([why](../../../notes/crates-wolf-core-src-decisions.md#the-session-registry-follows-the-current-handle)).
- Both ends of a session's pty are close-on-exec, every pty write goes through the session's writer thread, and its reader thread builds every frame but the first at spawn ([why](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions)).

## Pure modules

- `rank`, `buffer_picker`, `palette`, `tree`, `search_tree`, `pane_status`, `nav_history`, `pane_model` and `saved_tab` do no IO, so they are tested headlessly.
- One matcher, `rank.rs`'s, ranks the file pickers, the buffer picker and the palette, each projecting its candidates into `FileEntry`s, and the file pickers take its bounded form, `rank_matches_top_n`.
- A tree view reads the published `FileSearchState::tree`, never the free `children_of`.

## Preview

- `markdown.rs` purely renders a preview's body, and its page under a head built once. Its position markers are one contract ([why](../../../notes/wolf-core/preview.md#the-preview-position-marker-contract)), and its head carries `PREVIEW_CSP` ([Preview trust](../../../specs/preview-trust.md#1-the-content-security-policy)) and the licence notices as a constant comment, never in the body ([why](../../../notes/wolf-core/preview.md#notices-in-the-head)).
- `highlight_cache.rs` keeps the latest render's code-block highlights by language and text until a `wolf_theme` or new default colours ([why](../../../notes/wolf-core/preview.md#the-code-block-highlight-cache)).
- `preview.rs` pushes each previewed body, rendered outside the liveness accounting; a failure publishes nothing ([why](../../../notes/wolf-core/preview.md#the-pushed-body)). `preview/link.rs` classifies a clicked link for both front-ends ([why](../../../notes/wolf-core/preview.md#link-classification)), and `preview/asset.rs` guards a page's images.
- A licence text's `provenance` names its archive and pinned sha256, so a bumped text is re-derived, never edited.

## Opening files from outside Wolf

- [The `wolf` command and opening files](../../../specs/cli-and-file-open.md) owns the contract, and [the opening-files part](../../../notes/wolf-core/opening-files.md#opening-files-from-outside-wolf) the decisions behind core's half. `bin/wolf.rs` is the command.
- One `OpenListener` serves an app process, on std threads rather than a core's runtime. Its accept loop waits `ACCEPT_BACKOFF` after a failed accept ([why](../../../notes/crates-wolf-core-src-decisions.md#the-descriptor-limit)).
- `file_open` compares paths lexically, in the form `OpenTarget::of` gives, and recognises a linked worktree by reading `.git`, never by running `git`.

# wolf-core/src

The modules of [`wolf-core`](../README.md), the session protocol in [`session/`](session/README.md) among them.

The rationale for the decisions below, and the present limitations, are in [the decisions of wolf-core's `src/`](../../../notes/crates-wolf-core-src-decisions.md) and its parts.

## Layout

- `licenses/` holds the licence texts `licenses.rs` compiles in but those of the preview's Source families and Latin Modern Math, which sit beside their faces in `markdown/assets/`, each committed as `.txt`, never `.md` ([why](../../../notes/crates-wolf-core-src-decisions.md#licence-texts-are-plain-text)).

## The front-end surface

- `WolfCore::start` ignores `SIGPIPE` and raises the soft `RLIMIT_NOFILE` for the whole process ([why](../../../notes/wolf-core/threading.md#liveness-and-restart), [why](../../../notes/crates-wolf-core-src-decisions.md#the-descriptor-limit)).
- `Command`, `PaletteRowKind` and `Liveness` cross the FFI by discriminant, so each is append-only ([discriminants](../../wolf-ffi/src/README.md#discriminants)).
- The `redraw` module's decode and fold types, `redraw::publish`, `LuaHelper`, `LuaNotification` and `LuaRequest` are public for the tests alone.
- `config.rs` reads `wolf-config.yaml` and touches neither `WolfCore`, the snapshot nor Neovim.

## Threads and locks

- Nothing holds a core's tokio worker for long: blocking work runs on the blocking pool, and long-lived work on threads of its own ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- The snapshot's one lock is never held across an `.await`, and the wake fires only after it drops.
- The nav-history mutex is never held with the snapshot lock.
- The preview renderer's offer lock is taken before a snapshot read and never while a snapshot guard is held ([why](../../../notes/wolf-core/preview.md#the-unit-table-offer)).

## Input and blocking queries

- Input and blocking queries ride one ordered channel to the input pump ([§7](../../../specs/command-lifecycle.md#7-the-editor-affecting-path-back-into-nvim)). A step that must follow queued input is queued too, as `queue_bind_terminal` is ([why](../../../notes/wolf-core/threading.md#threading-and-locking)).
- A `WolfCore` method reads the snapshot when it holds the answer, and a hot-path one rides the input channel and answers nothing. Any other is a blocking query, once per user action, falling back to empty, zero or `NoAnswer` on an error or timeout ([why](../../../notes/wolf-core/threading.md#which-calls-block)).
- No pending nvim-rs call is dropped: `block_on_rpc` detaches one that outlives `WOLF_RPC_TIMEOUT_MS`, and the pump keeps its call pinned.
- Ids, modes and paths reach `nvim_exec_lua` as varargs, never in the code, and a path reaches an Ex command only through `init.lua`'s `wolf_path_cmd` or `wolf_buf_path_cmd` ([why](../../../specs/init-lua-contract.md#wolf_path_cmdcmd-path-bang-mods)).
- Core calls an `init.lua` helper only through a `LuaHelper` variant's Lua code, never a typed name, and decodes what `init.lua` sends only through `LuaNotification::from_name` and `LuaRequest::from_name`, matched with no wildcard arm ([why](../../../notes/crates-wolf-core-src-decisions.md#the-initlua-name-lists)).

## Liveness and restart

- Liveness changes only through its transition helpers, each waking once per real change, and only `reset_alive` leaves `Dead`.
- A restart starts the render state over, but for the commands queue, and the terminal sessions live on ([why](../../../notes/wolf-core/threading.md#liveness-and-restart)). The restart generation stamped on each input, not liveness, decides what a restart drops.
- Core decides automatic restarts through `may_auto_restart`, and a front-end keeps no count.
- `shutdown` quits Neovim with `qa!`; a close Neovim did not check takes `kill`, which keeps the swap files ([why](../../../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim)).

## The render state

- `Snapshot` holds only flushed redraw state, under the one `SharedSnapshot` lock. [The core↔front-end contract](../../../specs/architecture.md#the-corefront-end-contract) says what wakes and what advances `generation` and `seq`.
- The pure `RedrawFold` makes no RPC, channel send, clock read or I/O, and returns a `FoldOutcome` the handler carries out ([why](../../../notes/crates-wolf-core-src-decisions.md#the-redraw-handlers-decode-fold-and-effects)).
- `default_colors_set` marks every row of every grid changed, and `hl_attr_define` none ([why](../../../notes/crates-wolf-core-src-decisions.md#row-stamps-on-a-colour-change)).
- The fold takes a `wolf_refit` frame only for a window whose `in_place` entry shows the frame's buffer, and publishes `in_place_frames` with the redraw state at `flush`, never as a facet, dropping the frame of a window whose entry a windows report drops or whose buffer it changes ([why](../../../notes/wolf-core/preview.md#a-frame-is-published-at-a-flush)).
- `in_place_bodies` holds the bodies [The frame](../../../specs/edit-in-place.md#the-frame) names and the one whose table Neovim took, and `Snapshot::in_place_frame` reads a frame with its body. A refit with no body at its tick leaves the window the frame it had ([why](../../../notes/wolf-core/preview.md#a-frame-names-its-body)).

## The pane model

- `pane_model.rs` and its children carry out [Pane model](../../../specs/pane-model.md) purely: each step takes an owned `View` of core and returns `PaneEffect`s for `api/panes.rs` to carry out ([why](../../../notes/wolf-core/pane-model.md#why-core-keeps-the-pane-model)).
- `sync_panes` holds no model borrow while an effect runs ([why](../../../notes/wolf-core/pane-model.md#the-model-advances-on-the-callers-thread)).
- Each intent is stamped with the count of `wolf_windows` reports applied before it, and a pane closes on a later report that lacks its window ([why](../../../notes/wolf-core/pane-model.md#a-pane-closes-on-a-report-that-lacks-its-window)).
- A focus request ends on Neovim's answer to its `FocusWin`, matched by the ticket `FocusLedger` issues ([why](../../../notes/wolf-core/pane-model.md#a-focus-request-ends-on-its-answer)).
- A restore advances through `RestorePhase`, every failure ending `Failed`, and placed files wait for its rebuild, never its reopened drawer ([why](../../../notes/wolf-core/pane-model.md#the-restores-phases)).
- A pane that first previews takes the stored default theme through `PaneEffect::ReadDefaultTheme`, never a core's copy ([why](../../../notes/wolf-core/pane-model.md#reading-the-default-theme)).
- An edit pane takes its mode as [Edit in place](../../../specs/pane-model.md#edit-in-place) says ([why](../../../notes/wolf-core/pane-model.md#an-edit-panes-mode-is-settled-from-the-reports)), and `restore_panes` takes the tab as saved, never as `app_state::restored_tab` rewrites it ([why](../../../notes/wolf-core/pane-model.md#a-restore-gives-each-edit-leaf-its-saved-mode)).
- Core tells Neovim the windows of the panes that edit in place whenever that list, or the model's restart generation, differs from what it last told it ([why](../../../notes/wolf-core/pane-model.md#neovim-learns-the-in-place-windows)).

## Launching Neovim

- Core locates Neovim only through `WOLF_NVIM_BIN`, launches it hermetic with swap files on, and speaks untyped `Neovim::call` RPC, never nvim-rs's typed API ([why](../../../notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim)). The `wolf` binary, not the library, defaults it and the rest of a session server's runtime from beside itself ([why](../../../notes/crates-wolf-core-src-decisions.md#the-binary-finds-its-runtime)).

## State on disk

- What Wolf creates under `state_dir()` is private, but the user's `runtime_user/` and `parsers_user/` are never narrowed ([why](../../../notes/crates-wolf-core-src-decisions.md#private-state), [why](../../../notes/crates-wolf-core-src-decisions.md#the-bundle-is-wolfs-state_dir-is-the-users)).
- A project's swap directory is named by `swap_dir_name`, a toolchain-independent hash ([why](../../../notes/crates-wolf-core-src-decisions.md#naming-the-swap-directories)).
- `wolf.sqlite` is reached only through `db.rs`'s `Table`, by [§1](../../../specs/application-state.md#1-storage), and a heal deletes only the file the failing connection opened ([why](../../../notes/wolf-core/layout-and-state.md#the-heal-guard)).
- A core's `MruStore`, `RecentDirs`, `CommandMru`, `PreviewThemeStore` and `SettingsStore` share one connection ([why](../../../notes/wolf-core/layout-and-state.md#one-connection-for-a-cores-stores)). `RecentDirs` and `CommandMru` order by a `seq` stamped in one immediate transaction ([why](../../../notes/wolf-core/layout-and-state.md#one-transaction-per-recency-record)).
- `SettingsStore` keeps no copy of a setting: each read takes the stored value, which another process may have changed ([why](../../../notes/wolf-core/layout-and-state.md#the-settings-table)).
- A front-end opens one `AppStateStore` per process. Each write is one immediate transaction and deletes no row it did not write ([why](../../../notes/wolf-core/layout-and-state.md#the-application-state-store)). Each core posts its own tab, which the store joins with the windows a front-end submits ([why](../../../notes/wolf-core/layout-and-state.md#core-captures-the-saved-tab)).
- `app_state::tab_rebuild_spec` renders the document `WolfCore::rebuild_layout` takes, and a saved zoom is a depth-first pane index ([why](../../../notes/wolf-core/layout-and-state.md#the-rebuild-layout-wire-format), [why](../../../notes/wolf-core/layout-and-state.md#the-persisted-zoom-mark)).

## Sessions

- File search, content search and terminal sessions follow the snapshot-and-wake pattern, which a new streaming capability adopts ([why](../../../notes/crates-wolf-core-src-decisions.md#the-snapshot-and-wake-session-pattern)).
- A file search lists by [Project files](../../../specs/project-files.md): its first listing and each rescan take the git rule or the walk rule. `WatchFilter` replays the walk's rules under either, so a change to the walk's options needs the same change to the filter ([the gitignore chain](../../../notes/crates/wolf-core/src/files.rs.md#the-gitignore-chain), [the rescan](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- A file search keeps its entries in `files::entry_order` ([§5](../../../specs/project-files.md#5-one-list-for-the-picker-and-the-sidebar)), and its recently-opened files' ranks beside them in `FileSearchState::ranks`, so a rescan that lists the same files replaces only the ranks ([why](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- A session the git rule lists is listed again when the `wolf-repo-poll` thread finds that a repository-state file its listing recorded changed, never on the watcher's events under `.git/` ([why](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- A watched file search's first listing waits for its root's watch on macOS alone. One that starts first is listed again once the watch is live, but for a truncated walk and, off macOS, a git listing ([why](../../../notes/wolf-core/search.md#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)).
- In a git working tree content search runs `rg` over the files a file search lists, and elsewhere one `rg` walks the root under `files::PROJECT_IGNORE` ([§6](../../../specs/project-files.md#6-content-search)). The Markdown-only search takes its extensions from `markdown::MARKDOWN_EXTENSIONS` ([why](../../../notes/wolf-core/search.md#the-walk-and-content-search)).
- For a listed file core applies the Markdown-only filter and `SEARCH_MAX_FILESIZE` itself, and drops the matches of a file whose `end` event reports a binary offset ([why](../../../notes/wolf-core/content-search-over-the-list.md)).
- A file search publishes on the `SearchBounds::flush` timer, and applies each change to its tree index rather than build it ([why](../../../notes/wolf-core/search.md#publishing-a-file-search)).
- `rg` runs with `--no-config`, the query after `-e` and the root or the listed paths after `--` ([why](../../../notes/crates-wolf-core-src-decisions.md#ripgrep-arguments)), and core bounds what it holds by [the content-search ceiling](../../../notes/wolf-core/search.md#the-content-search-ceiling).
- The session registry reaches Neovim over the pump's current handle, never a captured one ([why](../../../notes/crates-wolf-core-src-decisions.md#the-session-registry-follows-the-current-handle)).
- A session's reader thread builds every frame but the first at spawn ([why](../../../notes/wolf-core/terminal-sessions.md#terminal-sessions)).

## Pure modules

- One matcher, `rank.rs`'s, ranks the file pickers, the buffer picker and the palette.
- A tree view reads the published `FileSearchState::tree`, never the free `children_of`.
- A pane drag takes whether it may start from `may_drag_pane` and its drop target from `drop_target`, and a front-end tests no pane's edges itself ([Moving a pane](../../../specs/pane-model.md#moving-a-pane)).
- `cell_shapes` defines its shapes in pixels relative to the cell, and its sextant and octant tables follow the characters' Unicode names ([why](../../../notes/crates-wolf-core-src-decisions.md#cells-drawn-from-code)).

## Preview

- `markdown.rs` purely renders a preview's body and its page, whose head, built once, carries the licence notices as a constant comment, never in the body ([why](../../../notes/wolf-core/preview.md#notices-in-the-head)). Its position markers follow [one contract](../../../notes/wolf-core/preview.md#the-preview-position-marker-contract).
- `markdown.rs` finds a document's front matter itself, never through pulldown-cmark's metadata options ([why](../../../notes/wolf-core/preview.md#front-matter)).
- `markdown.rs`'s `PREVIEW_PATCH_JS` is the preview's patch rule, which both front-ends' in-place updates wrap, so neither keeps a copy ([why](../../../notes/preview-typing-path.md#why-the-patch-is-shaped-as-it-is)).
- `highlight_cache.rs` keeps code-block highlights until a `wolf_theme` or new default colours ([why](../../../notes/wolf-core/preview.md#the-code-block-highlight-cache)).
- `preview.rs` pushes the body of each buffer a preview or an edit-in-place window shows, rendered outside the liveness accounting; a failure publishes nothing ([why](../../../notes/wolf-core/preview.md#the-pushed-body)). It offers Neovim each such body's unit table for an edit-in-place window through [`wolf_set_unit_table`](../../../specs/edit-in-place.md#the-unit-marks), but for one rendered again at the tick of the table Neovim holds ([why](../../../notes/wolf-core/preview.md#the-unit-table-offer)).
- The fold derives `Snapshot.in_place` from the `wolf_windows` report, never from the pane layout ([why](../../../notes/wolf-core/preview.md#the-in-place-entry-comes-from-the-windows-report)).

## Opening files from outside Wolf

- The `wolf` command's parser, help and reserved words read one table of flags and one of commands, so a command or a flag is added there alone ([why](../../../notes/wolf-core/opening-files.md#the-command-line)). `wolf internal-server` lies outside those tables and runs on macOS from a per-version copy ([why](../../../notes/crates-wolf-core-src-decisions.md#the-per-version-copy)).
- One `OpenListener` serves an app process, on std threads rather than a core's runtime ([why](../../../notes/wolf-core/opening-files.md#window-and-tab-commands)).
- `file_open` compares paths lexically, in the form `OpenTarget::of` gives, and recognises a linked worktree by reading `.git`, never by running `git`.

# wolf-core/tests

Integration tests for [`wolf-core`](../README.md). Most of them drive a real, pinned Neovim rather than a mock, because what is under test is a live RPC round-trip.

```sh
cargo test -p wolf-core                     # all of them, on the Linux and Nix path
bazel test //crates/wolf-core:file_search   # one target, on the macOS Bazel host
```

## Adding a test file

Cargo discovers every `tests/*.rs`. **Bazel does not.** A new file needs a matching target in [`../BUILD.bazel`](../BUILD.bazel) or it runs under `cargo test` alone, which makes it a silent macOS-only gap. Declare it by kind:

- **Real-nvim** — `wolf_nvim_test(name = "<file stem>")`, the [macro](../../wolf-test-support/README.md#defsbzl) that supplies the harness, the staged nvim and `init.lua`, their env and `no-sandbox`. A call passes only what its test adds: `size`, a `data` entry with the `env` value naming it, or `env_inherit`. [`nvim-test-macro`](../../../tools/lint/README.md#nvim_test_macro) fails a file with `mod common;` and no call, and a call whose file has none.
- **Headless** — a plain `rust_test`, carrying only what its test adds, such as a `data` entry and its `env`. It carries `no-sandbox` only when it spawns a process or binds a socket, which the macOS build sandbox refuses too.

Every target is `//crates/wolf-core:<file stem>`, and an entry's first line names its kind and only what its target or its body adds. Under Cargo, a real-nvim test needs `WOLF_NVIM_BIN`, which the flake devShell exports.

## The shared harness — `common/mod.rs`

Not a test — the shared harness `wolf_nvim_test` compiles into every real-nvim target in this directory. Headless targets do not include it.

It re-exports the helpers wolf-core's, wolf-ffi's and wolf-gnome's tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) owns their rules. Of its Neovim resolvers, `require_nvim_bin()` is the one used here, since these test bodies handle no skip.

A file with `mod common;` never defines a name the module defines or re-exports, and a helper with another contract takes another name; [`shared-helpers`](../../../tools/lint/README.md#shared_helpers) fails it.

Its own helpers:

- `poll_until(waiter, desc, observe, done) -> T` re-runs `observe` every `POLL_INTERVAL`, draining `waiter`, until `done` accepts what it returned, and returns that value.
- `temp_md`, `temp_md_path`, `start_core_at`, `start_core_recording`, and the input constructors.
- `start_core_with_disk_conflict()` returns a core whose current `note.txt` holds an unsaved edit while its file on disk changed under a future mtime.
- `start_core_with_temp_md[_sized]` opens a temp `.md` and returns once `FlushWaiter::wait_for_open` sees it current and drawn.
- `short_tempdir()` returns an owned, canonical temp dir. A swap-bearing fixture placed in it must keep its name within `SHORT_FIXTURE_NAME_MAX`.
- Terminal extras over the shared session helpers: `interactive_sh` and `cat_command` build `/bin/sh` commands. `open_cat`, `run_line`, `term_key`, `term_ctrl` and `settle_for` drive a session; `win_terminal`, `terminal_windows`, `active_window` and `grid_of_win` read the bindings in `win_buffers`; `wait_for_pid`, `pid_alive` and `wait_for_pid_gone` follow a shell's process.
- `ex_command` types `:{cmd}<CR>` as keystrokes, so the command goes through `init.lua`'s command-line routing: `:q` and `:qa!` are Wolf's quits, and a native quit is a typed `lua vim.cmd('qa!')` ([why](../../../runtime/nvim/README.md#decisions)).
- `self_sigkill` crashes nvim from its own `:lua` line.
- `probe_values` evaluates expressions inside the live nvim — the eval channel for a core that exposes no eval RPC.
- `count_notifications(core)` starts counting, by name, every notification Neovim sends from then on, and `notification_count(core, name, probe)` reads a count. It counts what Neovim sends, not what core applies.
- `shipped_en_spell_file(core)` returns the live nvim's `$VIMRUNTIME/spell/en.utf-8.spl`.
- `thread_names()` returns the name of every thread of the process, from `/proc/self/task` on Linux and `proc_pidinfo` on macOS, where an unnamed thread's name is empty.
- The browser preview's loopback HTTP client. `http_request` sends a `GET` with a chosen `Host` or none, `http_get` with the server's `own_host`, and returns an `HttpResponse`. `loopback_connect` returns `None` only for a refused connection. `port_from_url`, `path_from_url`, `prefix_from_url` and `wait_for_markdown_active` go with it.

**Gotchas**

- The open helper fences off no later frame, and a late treesitter redraw can satisfy any later single `wait_for_flush`. So a state a test's own input produces, or one that arrives out of band (`wolf_buffers`, `wolf_current_file`, `wolf_markdown_cursor`, `wolf_theme`, `wolf_cwd`) or across several flushes, is read with `poll_until`, never once after one `wait_for_flush`. `observe` returns owned values, because a snapshot guard held across a blocking core call, the drain or the sleep stalls the redraw handler's publish and, while a toast shows, the input pump.
- A fixture that needs a swap file must sit under `short_tempdir()`.

## Conventions

These hold for every file below, and an entry repeats none of them.

- A settle, wedge or bound constant is widened, never tightened, when its case flakes: tightening it makes a false pass likelier, or brings back the race the case pins.
- Temp paths are canonicalized, or compared through `pwd -P`, because macOS `/tmp` and `/var` are symlinks.
- The startup buffer is a named `<cwd>/Untitled.md`. Reaching `[No Name]` needs a raw typed `:enew`, since `InputEvent::NewBuffer` names its buffer, and history depths and buffer counts are asserted relative to the startup buffer.
- A case that sets process-global state, such as `WOLF_STATE_DIR`, `WOLF_FS_WATCH`, `WOLF_SEARCH_*`, `WOLF_RPC_TIMEOUT_MS`, `WOLF_START_TIMEOUT_MS`, `WOLF_BROWSER_PREVIEW_IDLE_MS`, `WOLF_RG_BIN`, `SIGPIPE`, the descriptor limit or a global `tracing` subscriber, holds its file's lock or owns its binary, because libtest runs a binary's tests on parallel threads. A case that counts the whole process's threads, descriptors or child processes owns its binary, since a neighbour's core would add its own.
- Cases assert membership, counts and round trips such as `grid_for_win`, never literal window or grid handles or map order.
- A plain `:hi` fires no `ColorScheme`, so a case follows it with `:doautocmd ColorScheme`.
- A missing premise or staged tool panics rather than skipping. `search.rs`'s `rg_bin_or_skip` is the exception.

## Files

#### `common/mod.rs`

Purpose: not a test, but the shared harness; see [The shared harness](#the-shared-harness--commonmodrs).

#### `app_state_model.rs`

Headless.

**Covers** — the serde shapes of [the state model](../../../specs/application-state.md#2-the-state-model).

#### `app_state_rebuild.rs`

Real Neovim.

**Covers**

- `restored_tab` and `tab_rebuild_spec` through `WolfCore::rebuild_layout`.
- `WolfCore::window_cursor`.
- `WolfCore::set_window_cursor`.

#### `app_state_rules.rs`

Headless; real temp files for the existence checks.

**Covers**

- `project_tab` and `project_states`: [§4's rule](../../../specs/application-state.md#which-tab-becomes-a-directorys-project-state).
- `restored_tab`'s pane, zoom and focus rules, and the document `tab_rebuild_spec` renders.

#### `app_state_store.rs`

Headless; real SQLite files in tempdirs.

**Covers**

- `AppStateStore` against [§1](../../../specs/application-state.md#1-storage), [§4](../../../specs/application-state.md#4-saving) and [§5](../../../specs/application-state.md#5-restoring-at-launch).
- The older-version migration is the in-source `db.rs` tests', in `//crates/wolf-core:wolf_core_lib_test`.

#### `appearance.rs`

Real Neovim.

**Covers** — `WolfCore::set_background(dark)` flipping nvim's global `&background`.

#### `autoread.rs`

Real Neovim.

**Covers** — init.lua's `WolfAutoRead` augroup.

**Gotchas** — Its reload poll holds no snapshot guard across `drain()` or a sleep, as [the harness](#the-shared-harness--commonmodrs) requires.

#### `browser_preview.rs`

Real Neovim and a real loopback TCP socket.

**Covers** — the loopback HTTP server behind `WolfCore::open_in_browser`, and the pin sending the buffer's tick at once.

#### `browser_preview_backoff.rs`

Real Neovim and a real loopback TCP socket, in a binary of its own.

**Covers** — the preview server's accept loop under a full descriptor table.

#### `browser_preview_idle.rs`

Real Neovim and a real loopback TCP socket, in a binary of its own.

**Covers** — the preview server's idle stop.

#### `buffer_rank.rs`

Headless.

**Covers** — `rank_buffers`.

#### `close_waiting.rs`

Real Neovim.

**Covers** — the close checks while Neovim waits on the user: `request_close_tab` and `request_unsaved` answer `Waiting`, `window_cursor` `None` and `show_unsaved` `false`, each within `RETURN_BOUND`.

#### `cmdline_pum.rs`

Real Neovim.

**Covers** — the `ext_cmdline` and `ext_popupmenu` folds.

**Gotchas** — Completion words can arrive shell-escaped (`File\ A.md`), so assertions compare through `deescape`.

#### `command_mru.rs`

Headless; real SQLite in a tempdir.

**Covers** — `CommandMru` and `COMMAND_MRU_LIMIT`.

#### `commands.rs`

Real Neovim.

**Covers**

- The command channel's faces, `:Wolf<Pascal>` and `require('wolf').<snake>()`; the quit overrides; `ZZ` and `ZQ`; and the registry's invariants.
- `request_close_tab()`, `request_unsaved()` and `show_unsaved()`.
- `InputEvent::ClosePane`.

#### `copy_paste.rs`

Real Neovim.

**Covers** — `Snapshot::is_visual_mode`, `WolfCore::copy_visual_selection` and `WolfCore::paste`.

#### `current_file.rs`

Real Neovim.

**Covers** — `Snapshot.current_file`, and one `:edit` sending one `wolf_current_file`.

#### `db.rs`

Headless; real SQLite files in tempdirs.

**Covers**

- The cache half of [the storage rules](../../../specs/application-state.md#1-storage).
- [Private state](../../../notes/crates-wolf-core-src-decisions.md#private-state) for what a store creates or opens.

**Gotchas** — The not-a-database fixture writes a garbage `-shm` and no `-wal`. A garbage `-wal` makes SQLite delete both sidecars itself when the failing connection closes, which hides whether the heal deleted them; the `-shm` is checked by inode against a hard-linked witness.

#### `descriptor_limit.rs`

Real Neovim, in a binary of its own.

**Covers** — `start` raising a soft limit as low as the one launchd gives a macOS app.

#### `drawer_last_pane.rs`

Real Neovim and the default shell, pinned to `/bin/sh`, in the drawer's pty; `size = "medium"`.

**Covers** — the tab's last pane beside the drawer, which [`wolf_setup_layout`](../../../specs/init-lua-contract.md#wolf_setup_layoutchan) defines with the drawer not counting.

#### `editorconfig.rs`

Real Neovim.

**Covers** — a project `.editorconfig` setting `trim_trailing_whitespace` and `spelling_language = de`.

#### `empty_state_cwd.rs`

Real Neovim.

**Covers** — the startup `wolf_cwd` emit never recording the launch directory into the folder MRU.

#### `ex_interception.rs`

Real Neovim; `size = "medium"`.

**Covers** — `init.lua`'s command-line routing.

#### `file_open_pane.rs`

Headless.

**Covers** — `choose_pane`'s rules of [§5.2](../../../specs/cli-and-file-open.md#52-choosing-the-pane).

#### `file_open_project.rs`

Headless, with real files and the real `git` binary; `no-sandbox`, for `git`.

**Covers** — `OpenTarget::of` and `project_directory`.

#### `file_search.rs`

Real Neovim, a real filesystem and the real `git` binary.

**Covers** — `WolfCore::start_file_search` and the `FileSearch` session. The traversal caps are [`file_search_bounds.rs`](#file_search_boundsrs)'.

#### `file_search_bounds.rs`

Real Neovim.

**Covers** — the traversal's entry cap, wall-clock budget and `WOLF_SEARCH_MAX_DEPTH`.

#### `file_search_rescan.rs`

Real Neovim.

**Covers** — rescans of a live `FileSearch`, from each nvim trigger with the watcher off and from the watcher alone.

#### `gtk_titlebar_style.rs`

Headless; `tempfile` dirs passed to `load_or_create`.

**Covers** — the `gtk-titlebar-style` key by table.

#### `held_read_guard.rs`

Real Neovim, but for the writer case, which drives `SharedSnapshot::write_async` on a runtime of its own.

**Covers** — a snapshot read guard the test holds: a key reaching Neovim past it while no toast shows, a showing toast dismissed once it drops, and a writer it blocks sleeping rather than spinning.

#### `input_keys.rs`

Real Neovim.

**Covers** — cursor advance and insert-mode `ModeInfo` selection, `Key::Insert`, and `key_to_notation`.

#### `layout_intents.rs`

Real Neovim.

**Covers** — the layout intent channel, `has_pending_intents` included, with the init.lua overrides installed.

#### `library_licenses.rs`

Headless.

**Covers** — `LIBRARY_LICENSES` and `LIBRARY_LICENSE_NOTICES`.

#### `many_cores.rs`

Real Neovim and the real pinned `rg`, `//bazel/rg:rg_tree` staged as `data`, in a binary of its own.

**Covers** — the process's threads, descriptors and child processes returning to a baseline once many live cores shut down.

**Gotchas** — It prints per-core costs uncaptured, even on a pass; under Bazel, `--test_output=all` shows them.

#### `markdown_cursor.rs`

Real Neovim.

**Covers** — `Snapshot.markdown_cursors`, and when `init.lua` sends `wolf_markdown_cursor` and `wolf_markdown_dirty`: only for a previewed buffer, and once when a preview of it opens.

#### `markdown_render.rs`

Headless.

**Covers**

- The preview render surface (`render_html`, `render_html_with_highlights`, `code_blocks`, `theme_css`).
- The content security policy in the rendered head.

**Gotchas** — A per-rule assertion names `body.wolf-markdown code` in full: a bare `code` also matches the `pre code` rule, so a declaration moved onto that rule alone stays green.

#### `messages.rs`

Real Neovim.

**Covers** — the `ext_messages` fold into `Snapshot.toast`.

#### `modelines.rs`

Real Neovim.

**Covers** — a file whose last line is a real modeline setting no option, and prose shaped like one raising nothing.

#### `mru.rs`

Headless; real SQLite in a tempdir.

**Covers** — `MruStore` and its recreate policy, both ways.

#### `mru_open_records.rs`

Real Neovim.

**Covers** — an `InputEvent::Open` recorded into the MRU by the input pump.

**Gotchas** — The record can land after the open's redraw flush, so a case polls `wait_for_mru_contains`.

#### `nav_history.rs`

Headless.

**Covers** — the `nav_history` model.

#### `nav_history_live.rs`

Real Neovim.

**Covers**

- The nav-history path end to end.
- Which front-end input records an entry.

#### `nvim_liveness.rs`

Real Neovim.

**Covers** — `liveness()` across a crash, a stall and the pump's own stall marking, and `liveness::clear_not_responding`.

#### `nvim_restart.rs`

Real Neovim.

**Covers**

- `restart_nvim()` and the Tier-1 open-file mirror that drives the reopen.
- What a restart resets.
- `may_auto_restart`.

**Gotchas** — The Tier-1 set includes the unsaved startup `Untitled.md`, whose `:e` reopen recovers its edits from swap.

#### `open_channel.rs`

Headless; real Unix-domain sockets, so `no-sandbox`.

**Covers** — [§2](../../../specs/cli-and-file-open.md#2-the-channel) on both sides.

#### `open_channel_backoff.rs`

Headless; real Unix-domain sockets, so `no-sandbox`, in a binary of its own.

**Covers** — the open listener's accept loop under a full descriptor table.

#### `out_of_band_wakes.rs`

Real Neovim.

**Covers** — a `wolf_*` notification that repeats the published value firing no wake and leaving `Snapshot.generation` alone, and one that changes its facet waking once and advancing it once.

#### `palette_rank.rs`

Headless.

**Covers** — palette assembly and ranking.

#### `pane_buffers.rs`

Real Neovim.

**Covers** — the per-window buffer paths `wolf_buffers` feeds, and `WolfCore::pane_status(grid)` joining grid to window to buffer.

#### `pane_status_unit.rs`

Headless.

**Covers** — the statusbar strings.

#### `parsers_user.rs`

Real Neovim and the vendored nvim-treesitter and parsers trees, staged as `data`.

**Covers** — the durable `:TSInstall` target.

#### `path_commands.rs`

Real Neovim.

**Covers** — every Ex command core or `init.lua` runs on a path reaching exactly the named path and running nothing.

#### `private_state.rs`

Real Neovim, in a binary of its own.

**Covers** — [private state](../../../notes/crates-wolf-core-src-decisions.md#private-state) at a core start.

#### `prompt_input.rs`

Real Neovim.

**Covers** — the key answering a Neovim prompt reaching Neovim while the [pump](../src/pump.rs)'s call that raised it is unanswered.

#### `query_order.rs`

Real Neovim.

**Covers** — a blocking query called right after `send_input`, with no poll between, seeing what the input did.

#### `rank_bounded.rs`

Headless.

**Covers** — one property across every case: `rank_matches_top_n(query, entries, n)` equals `rank_matches(query, entries).take(n)`.

#### `rebuild_layout.rs`

Real Neovim.

**Covers**

- `WolfCore::rebuild_layout(spec_json)` realizing `tab_rebuild_spec`'s document, preview leaves included.
- A terminal leaf's session, bound into its window.
- The window the rebuild returns on, and what `win_buffers` reports then.

#### `recent_dirs.rs`

Headless; real SQLite in a tempdir.

**Covers** — `RecentDirs`.

#### `recent_dirs_launch.rs`

Real Neovim.

**Covers** — `WolfCore::record_recent_dir`, Open Folder's record.

#### `recent_dirs_records.rs`

Real Neovim.

**Covers** — a typed `:cd` landing its target at rank 0 of the recent-dirs MRU.

#### `redraw_frames.rs`

Headless.

**Covers** — `RedrawFold`'s publish at `flush`, the row versions and stamps each kind of grid change sets, and the `generation` a publish advances.

#### `redraw_grid.rs`

Real Neovim.

**Covers** — the `ext_linegrid` fold.

#### `redraw_multigrid.rs`

Real Neovim.

**Covers** — the `ext_multigrid` model.

**Gotchas** — The per-grid resize case polls for the exact requested size. If Neovim clamps a window grid to the surrounding layout, relax it to assert that the target grid changed: the load-bearing claim is that only it changed.

#### `restart_budget.rs`

Headless.

**Covers** — `RestartBudget`.

#### `rpc_timeout.rs`

Real Neovim.

**Covers** — the blocking queries' timeout.

#### `runtime_user.rs`

Real Neovim.

**Covers** — the `runtime_user/` override directory through a full start.

#### `runtime_workers.rs`

Real Neovim, in a binary of its own.

**Covers** — the worker count of a started core's tokio runtime.

#### `save_open.rs`

Real Neovim.

**Covers** — opening an existing Markdown file, `InputEvent::Save`, `SaveAs` and `SaveBufferAs`, a pinned save after a restart, and a failed save's error in the toast.

#### `search.rs`

Real Neovim and the real pinned `rg`, `//bazel/rg:rg_tree` staged as `data`.

**Covers** — `start_search` streaming into a `SearchSession`, the `open_at` round trip, the [ceiling](../../../notes/wolf-core/search.md#the-content-search-ceiling) and `SearchSession::projection`.

#### `search_no_rg.rs`

Real Neovim and deliberately no rg: the target stages no `rg_tree` and sets no `WOLF_RG_BIN`.

**Covers** — `start_search` with rg absent.

#### `search_projection.rs`

Headless.

**Covers** — `search_tree`'s public projection.

#### `search_root_out_of_band.rs`

Real Neovim.

**Covers** — `resolve_search_root` reading `live_cwd()` out of band rather than a blocking `getcwd`.

#### `sigpipe.rs`

Real Neovim, in a binary of its own.

**Covers** — a host with `SIGPIPE` at its default surviving input sent after Neovim crashed.

#### `spawn.rs`

Real Neovim. The suite's smoke test: if it fails, nothing else in the real-nvim set is meaningful.

**Covers** — attaching as an `ext_linegrid` UI, and every start creating the durable user directories and exporting each into the captive nvim's environment.

#### `spell.rs`

Real Neovim.

**Covers** — the `WolfSpell` FileType autocmd.

#### `spell_download.rs`

Real Neovim and the real `curl`.

**Covers** — a missing spell file's download prompt, its download into `WOLF_SPELL_DIR`, and a restore that sets a missing language.

#### `spell_durable.rs`

Real Neovim.

**Covers** — a `zg`-added word landing in `<state_dir>/spell/en.utf-8.add`, and init.lua's escaping of a comma in the state dir's path.

#### `split_commands.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — `WolfCore::split_pane` from each kind of pane and the drawer, and `WolfCore::open_split_left`.

#### `start_failure.rs`

Real Neovim, in a binary of its own.

**Covers** — a start and a restart that cannot finish.

#### `state_unit.rs`

Headless; explicit `tempfile` dirs.

**Covers** — `state`'s directories, including the pinned vectors of `swap_dir_name` and `legacy_swap_dir_name`.

#### `store_connection.rs`

Real Neovim, in a binary of its own.

**Covers** — a core's `MruStore`, `RecentDirs` and `CommandMru` on one connection.

#### `swap_recovery.rs`

Real Neovim; `env_inherit = ["HOME"]`.

**Covers**

- No swap ever prompting ([why](../../../runtime/nvim/README.md#decisions)), and long paths past `SWAP_NAME_MAX` getting no swap.
- `WolfCore::kill` leaving a `:preserve`d edit's swap file, which the next open recovers, and `WolfCore::shutdown`'s `qa!` deleting it.

#### `tab_id.rs`

Headless.

**Covers** — `TabId::random`, `parse` and serde.

#### `tabpage_cwd.rs`

Real Neovim.

**Covers** — `cwd_for_tabpage` reading `Snapshot.tab_cwds` rather than a blocking RPC.

#### `tabpages.rs`

Real Neovim.

**Covers**

- The tabpage lifecycle.
- The tabpage scope of the snapshot maps.

#### `terminal_drawer.rs`

Real Neovim and the default shell, pinned to `/bin/sh`, in a pty; `size = "medium"`.

**Covers** — `toggle_terminal` and the drawer it opens on a core session.

#### `terminal_env.rs`

Real Neovim and a real `/bin/sh` session in a pty, in a binary of its own; `size = "medium"`.

**Covers** — the launch record of [Terminal sessions](../../../specs/terminal-panes.md#terminal-sessions).

#### `terminal_input.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — the `<C-w>` router, and keys, text, paste, mouse, scroll and focus as the bytes a program receives.

#### `terminal_lifecycle.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — a session's lifetime: its shell's exit, `close_terminal`, `shutdown`, a Neovim restart and `queue_bind_terminal`.

#### `terminal_reports.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — `TERMINAL_REPLY_QUEUE_MAX`, a Kitty graphics query, and which `OSC 7` reports `terminal_cwd` takes.

#### `terminal_rescan.rs`

Real Neovim and a real `/bin/sh` session; `size = "medium"`.

**Covers** — the file-tree rescan a terminal pane's focus loss forces.

#### `terminal_session.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — the session API, the frame a session publishes and the shown flag that gates it, and typed `:terminal`.

#### `terminal_tab_id.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — `WolfCore::set_tab_id` reaching a session's shell as `WOLF_TAB_ID`.

#### `terminal_terminfo.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`, plus `//bazel/ghostty-vt:ghostty_terminfo` as `data`.

**Covers** — the terminal type a session's shell gets from a core's `terminfo_dir`. A core with no directory is `terminal_session.rs`' case.

#### `terminal_toast.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — the message toast against terminal panes.

**Gotchas** — The wake case's input is a right-button press over an idle shell with tracking off, which publishes no frame by itself. If its no-toast leg fires a wake, choose another such input. The dismissal's wake is polled for, because it fires after the write guard drops and can trail the dismissed snapshot.

#### `theme.rs`

Real Neovim.

**Covers** — `Snapshot.theme` fed by `wolf_theme`.

#### `wolf_command.rs`

The real `wolf` binary, against a real `OpenListener` or a raw `UnixListener`; `:wolf` as `data`, named by `WOLF_TEST_WOLF_BIN`, and `no-sandbox`.

**Covers** — the invocation table and exit statuses of [§1](../../../specs/cli-and-file-open.md#1-the-command).

**Gotchas** — Every case sets `WOLF_STATE_DIR`, under which the macOS command never launches the app, so it never starts an installed Wolf.

#### `wolf_wait.rs`

`wolf --wait` end to end, [§6](../../../specs/cli-and-file-open.md#6-waiting): the real `wolf`, `OpenListener`, core and Neovim; `:wolf` as `WOLF_TEST_WOLF_BIN`.

#### `write_backup.rs`

Real Neovim, in a binary of its own.

**Covers** — the backup a save takes.

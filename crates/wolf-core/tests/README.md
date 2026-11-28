# wolf-core/tests

Integration tests for [`wolf-core`](../README.md). Most of them drive a real, pinned Neovim rather than a mock, because what is under test is a live RPC round-trip — see the testing note in [wolf-core-decisions.md](../../../notes/wolf-core-decisions.md).

```sh
cargo test -p wolf-core                     # all of them, on the Linux and Nix path
bazel test //crates/wolf-core:file_search   # one target, on the macOS Bazel host
```

## Adding a test file

Cargo discovers every `tests/*.rs`. **Bazel does not.** A new file needs a matching `rust_test` target in [`../BUILD.bazel`](../BUILD.bazel) or it runs under `cargo test` alone, which makes it a silent macOS-only gap. Mirror an existing sibling of the same kind:

- **Real-nvim** — lists `tests/common/mod.rs` in `srcs` and `//crates/wolf-test-support:wolf_test_support` in `deps`, stages `//bazel/nvim:nvim_tree` and `//runtime/nvim:init.lua` as `data`, wires the `WOLF_*` env vars via `$(rootpath)`, and carries `tags = ["no-sandbox"]`, because spawning a child process does not work under the macOS build sandbox. Results are still cached.
- **Headless** — needs none of that: no `data` and no env. It carries `no-sandbox` only when it spawns a process or binds a socket, which the macOS build sandbox refuses too.

Each entry below says which kind it is. Under Cargo, a real-nvim test needs `WOLF_NVIM_BIN`, which the flake devShell exports.

## The shared harness — `common/mod.rs`

Not a test — the shared harness compiled into every real-nvim target in this directory (each such target lists it in `srcs`). Headless targets do not include it.

It re-exports the helpers the three crates' tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) owns their rules: the nvim, `init.lua` and runfile resolution, including why a relative `WOLF_NVIM_BIN` is not trusted; the temp cwd and the hermetic `WOLF_STATE_DIR`; `config` and `config_in`; `FlushWaiter` and its waits; `start_core_sized`; the terminal-session helpers; and `deescape`. `require_nvim_bin()` is the one used here, since these test bodies handle no skip.

Its own helpers:

- `poll_until(waiter, desc, observe, done) -> T` re-runs `observe` every `POLL_INTERVAL`, draining `waiter`, until `done` accepts what it returned, and returns that value. It panics with `desc` and the last value after `FLUSH_TIMEOUT`.
- `temp_md`, `temp_md_path`, `start_core_at`, `start_core_recording`, and the input constructors.
- `start_core_with_disk_conflict()` returns a core whose current `note.txt` holds an unsaved edit while its file on disk changed under a future mtime, so Neovim's next check finds both sides changed with no sleep. It raises `updatetime` so `CursorHold`'s `:checktime` cannot find the conflict first, and calls no `block_on_rpc` method, for `nvim_liveness.rs`.
- `start_core_with_temp_md[_sized]` opens a temp `.md` and returns once `FlushWaiter::wait_for_open` sees it current and drawn. It panics naming the file after `FLUSH_TIMEOUT`.
- `short_tempdir()` returns an owned, canonical temp dir under the first of the OS temp dir and `/tmp` that is writable and at most `SHORT_TEMP_ROOT_MAX` bytes canonical. A swap-bearing fixture placed in it must keep its name within `SHORT_FIXTURE_NAME_MAX`; `SWAP_NAME_MAX` mirrors init.lua's constant.
- Terminal extras over the shared session helpers: `interactive_sh` and `cat_command` build `/bin/sh` commands. `cat_command(prelude)` prints `prelude`, makes its tty raw without echo, prints `CAT_READY` and becomes `cat -v`, so `cat_output` shows each byte the session was sent. `open_cat`, `run_line`, `term_key`, `term_ctrl` and `settle_for` drive a session; `win_terminal`, `terminal_windows`, `active_window` and `grid_of_win` read the bindings in `win_buffers`; `wait_for_pid`, `pid_alive` and `wait_for_pid_gone` follow a shell's process.
- `ex_command` types `:{cmd}<CR>` as keystrokes, so the command goes through `init.lua`'s abbreviations: `:q` and `:qa!` are Wolf's quits, which close a pane or notify `close_tab` and leave Neovim running, and a native quit is a typed `lua vim.cmd('qa!')` ([why](../../../runtime/nvim/README.md#decisions)).
- `self_sigkill` crashes nvim from its own `:lua` line, so what the command line shows afterwards is not pinned: a dying nvim's last frames may be lost ([why](../../../notes/wolf-core-decisions.md#threading-and-locking)).
- `probe_values` evaluates expressions inside the live nvim by having it `writefile` them to a probe path and polling that file — the eval channel for a core that exposes no eval RPC. Its timeout names the active window and its `win_buffers` entry.

**Gotchas**

- The open helper takes its `seq` baseline after a blocking `current_tabpage()`, because nvim flushes what it has drawn before it answers. A fixture with a blank first line gets no row-0 text check, because an empty file draws exactly like the startup buffer.
- The open helper fences off no later frame, and a late treesitter redraw can satisfy any later single `wait_for_flush`. So a state a test's own input produces, or one that arrives out of band (`wolf_buffers`, `wolf_current_file`, `wolf_markdown_cursor`, `wolf_theme`, `wolf_cwd`) or across several flushes, is read with `poll_until`, never once after one `wait_for_flush`. `observe` returns owned values, because a snapshot guard held across a blocking core call, the drain or the sleep stalls the redraw handler and the input pump.
- A fixture that needs a swap file must sit under `short_tempdir()`. Under a deep `TMPDIR` its path passes `SWAP_NAME_MAX`, where Wolf gives it no swap ([runtime/nvim](../../../runtime/nvim/README.md#decisions)). It panics, listing each refused root, rather than skipping.
- `SHORT_TEMP_ROOT_MAX` is deliberately derived from `SWAP_NAME_MAX`, not a small fixed cap. A sandboxed Bazel worker can deny `/tmp` while its deep `TEST_TMPDIR` still leaves room, so a small cap would refuse both roots and always panic.

## Files

#### `app_state_model.rs`

Headless (`//crates/wolf-core:app_state_model`: serde only, no nvim, no files).

**Covers**

- The serde shapes of [the state model](../../../specs/application-state.md#2-the-state-model): the spec's example round-trips and parses as meant; optional fields read `None` when absent, never written `null`; `frame.x`/`y`, `root` and `zoomed` always written; `minimized` written only when `true`; a pane reference an index or `"drawer"`; a project state `{"frame", "tab"}`, no `directory`.

**Gotchas**

- The example is compared by value through `same_json`, because the spec writes `120` where the model holds an `f64`, and `serde_json` keeps `120` and `120.0` as different numbers. Keys and array lengths must still match exactly.

#### `app_state_rebuild.rs`

Real Neovim (`//crates/wolf-core:app_state_rebuild`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- `restored_tab` and `tab_rebuild_spec` through `WolfCore::rebuild_layout`: a missing edit file rebuilds as the inherited `Untitled.md` with its zoom dropped, so `active_win` is the last leaf's; a saved cursor and top line restore; a cursor past the end of its file is clamped.
- `window_cursor_reads_each_windows_own_cursor_and_top_line`: `WolfCore::window_cursor` reads a window other than the current one with its own cursor and top line, and answers `None` for an unknown window and for window `0`.
- `a_saved_view_applies_again_after_a_grid_resize`: after a `resize_grid` re-scrolls a rebuilt leaf that is not the current window, `WolfCore::set_window_cursor` brings back its saved view and leaves the current window's alone, and a line past the end of a file is clamped.

**Gotchas**

- The top-line case first measures, on a fresh core, that the same cursor without a `top_line` lands on another top line, or it could not tell the saved one from Neovim's own scroll. Viewport lines come from `win_viewport` and are 0-based.
- The resize case likewise first polls until the resize has moved the leaf's top line off the saved one, which is the re-scroll under `splitkeep=cursor` the call exists for.

#### `app_state_rules.rs`

Headless (`//crates/wolf-core:app_state_rules`: real temp files for the existence checks, no nvim).

**Covers**

- `project_tab` and `project_states`: [the three branches](../../../specs/application-state.md#which-tab-becomes-a-directorys-project-state), an active tab anywhere beating a recent one in a front window, unlisted tabs ranking after listed ones, and `""` choosing nothing.
- `restored_tab`'s pane, zoom and focus rules, and the kind, cursor and zoom marks of the document `tab_rebuild_spec` renders: its leaves numbered depth-first through a nested layout, as a `PaneRef` counts them, a non-finite weight rendered as `0.0` with the split's shape kept, and a path holding `"`, `\` and a newline kept byte for byte, at the root and under a layout.

#### `app_state_store.rs`

Headless (`//crates/wolf-core:app_state_store`: real SQLite files in tempdirs, no nvim, no `WOLF_STATE_DIR`).

**Covers**

- `AppStateStore` against [§1](../../../specs/application-state.md#1-storage) and [§4](../../../specs/application-state.md#4-saving): the round trip; an unchanged tree, recency included, writing nothing; a burst writing once; `flush`; a closed directory keeping its row byte-equal; no row for an empty tab; `PROJECT_STATE_LIMIT` evicting the least recently used, Open Folder's read included; the chosen tab and frame; each newer table neither read nor written while the other still is; and the one transaction.
- The older-version migration is the in-source `db.rs` tests', in `//crates/wolf-core:wolf_core_lib_test`.

**Gotchas**

- The database is seeded and tampered with through raw `rusqlite`, and the versions it bumps are read from `schema` after a normal open, never hard-coded. Write counts come from `AFTER INSERT` and `AFTER UPDATE` triggers, and the transaction case from a `RAISE(ABORT)` trigger on `project_state`.

#### `appearance.rs`

Real Neovim (`//crates/wolf-core:appearance`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- `WolfCore::set_background(dark)` flips nvim's global `&background` in both directions; the captive nvim launches `dark`.

**Gotchas**

- Core exposes no eval or get-option helper, so `&background` is read indirectly: set a `WolfCursor guibg` marker chosen by the live `&background`, fire `:doautocmd ColorScheme` (a bare `:hi` does not fire it), then poll `Snapshot.theme.cursor.bg`. New cases need the same marker trick.

#### `autoread.rs`

Real Neovim (`//crates/wolf-core:autoread`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- init.lua's `WolfAutoRead` augroup: a file rewritten on disk from outside reloads into an unmodified buffer, and a buffer holding unsaved edits is never clobbered.
- Two cores on one cwd, as two macOS tabs on one folder: a save in one reloads in the other, unmodified, after its focus trigger, with `CursorHold` held off so only the trigger can reload it.

**Gotchas**

- The trigger is `set_ui_focus(false)` then `set_ui_focus(true)`, a loss and a gain as a tab reports them; the gain alone fires `FocusGained`.
- An external rewrite must differ in byte length from the original and follow a ~1.1s sleep, so `:checktime`'s size and mtime checks both trip.

#### `browser_preview.rs`

Real Neovim plus a real loopback TCP socket (`//crates/wolf-core:browser_preview`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`, which the socket also needs).

**Covers**

- The lazily started loopback HTTP server behind `WolfCore::open_in_browser`: the pinned file rendered with the reload script, the `GET /` redirect, `/tick`, static sibling renders, raw asset bytes, 404s, path-traversal rejection, port reuse, and the empty URL for a non-markdown buffer.

**Gotchas**

- The HTTP client is hand-rolled on `std::net::TcpStream` because an HTTP-client crate (reqwest/hyper/ureq) is denylisted from the Bazel test deps. Use the local `http_get` and `http_get_bytes` (the latter splits head from body on raw bytes so asset bytes survive intact).

#### `buffer_rank.rs`

Headless (`//crates/wolf-core:buffer_rank`: no nvim, no staged runfiles, no `no-sandbox` tag).

**Covers**

- `rank_buffers` over `BufInfo` into `BufferRow`: `lastused`-descending order with the current buffer first, `bufnr`-ascending tie-break, the query filter preserving MRU order among survivors, `max` truncation, and the cwd-relative / absolute / `[No Name]` display projection.

**Gotchas**

- `rank_buffers` is IO-free and fixtures are plain path strings under a `/tmp/proj` prefix that never exists on disk. Keep new cases off the filesystem.

#### `cmdline_pum.rs`

Real Neovim (`//crates/wolf-core:cmdline_pum`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- The `ext_cmdline` and `ext_popupmenu` folds: `:` then `e Fi` populating `Snapshot.cmdline`, `<Tab>` populating `Snapshot.pum` with the prefix-matching files alone, `<Esc>` tearing both down, and `cmdline.pos` as a byte offset (pinned with a multi-byte fixture).

**Gotchas**

- Fixtures are seeded into a temp dir pinned as nvim's cwd by a local `start_core_in(cwd)`.
- Completion words can arrive shell-escaped (`File\ A.md`), so assertions compare through `deescape`.

#### `command_mru.rs`

Headless (`//crates/wolf-core:command_mru`: real SQLite on a tempdir, no nvim, no staged runfiles).

**Covers**

- `CommandMru::open`/`disabled`/`record`/`recent` and `COMMAND_MRU_LIMIT`: eager creation of `wolf.sqlite`, newest-first order, re-record moving to the front without duplicating, the cap with rows physically pruned (proven across a re-open), and silent self-heal over a garbage file or a `command_mru` table with no `schema` row.

**Gotchas**

- Opens `CommandMru::open(<tempdir>)` directly, so it never reads `state_dir()` or `WOLF_STATE_DIR` and needs no env lock. Ordering comes from a monotonic `seq` column, so records need no sleeps.

#### `commands.rs`

Real Neovim (`//crates/wolf-core:commands`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`); the `COMMAND_SPECS` registry tests at the bottom start no core.

**Covers**

- The Neovim-to-shell command channel: the `:Wolf<Pascal>` Ex face and the `require('wolf').<snake>()` Lua face both enqueue the matching `Command`; the `:q`/`:q!`/`:wq`/`:qa`/`:qa!`/`:wqa` overrides draining `CloseTab`; `ZZ` and `ZQ` closing the last pane's tab with Neovim alive, `ZZ` writing only a modified buffer and `ZQ` nothing; and the registry invariants (`from_id` round-trip, uniqueness, the `Wolf` prefix and menu groups).
- The quits' tab-wide refusals, E37 for the current buffer and E162 for any other, `:wq` included; a modified buffer of any buftype refusing, named as Vim names it; `:wqa` writing every modified buffer, and `:wqa!` aborting on a failed write; and the sweep that no quit command notifies `CloseWindow`.
- `request_close_tab()` answering `Closing` with a drained `CloseTab`, `Refused` with E37 or E162 and none, and `NoAnswer` from a killed Neovim; `close_tab`'s two faces refusing with E37 before they notify.
- `request_unsaved()` answering `Clean`, `Unsaved` for a current or hidden modified buffer while echoing nothing, and `NoAnswer` from a killed Neovim; `show_unsaved()` echoing E37 and notifying nothing, or `false` when clean.
- `InputEvent::ClosePane` closing a split and notifying nothing, draining `CloseTab` on the tab's last pane, and refusing there, notifying nothing.

**Gotchas**

- Commands are user-triggered with no emit-on-attach, so a freshly attached core draining an empty queue is load-bearing; a new case should discard setup-time commands first.
- Core never acts on a drained command, so typing `:WolfQuitApplication` or `:qa` destroys nothing.

#### `copy_paste.rs`

Real Neovim (`//crates/wolf-core:copy_paste`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- `Snapshot::is_visual_mode` across `v`, `V`, `<C-v>`, and `<Esc>`; `WolfCore::copy_visual_selection` returning the yanked selection and `None` outside visual mode; and `WolfCore::paste` landing text on the active grid.

#### `current_file.rs`

Real Neovim (`//crates/wolf-core:current_file`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- `Snapshot.current_file`: set by `InputEvent::Open`, by a typed `:e <path>` (the autocmd reveal path for nvim-driven buffer changes), moving on a second open, and `None` for a genuinely unnamed buffer.

**Gotchas**

- The startup buffer is a named `Untitled.md`, so the unnamed case needs a raw typed `:enew`; `InputEvent::NewBuffer` routes through `wolf_new_untitled` and would name the buffer.
- Both sides are canonicalized because `/tmp` entries are often symlinks.

#### `db.rs`

Headless (`//crates/wolf-core:db`: real SQLite files in tempdirs, no nvim, no `WOLF_STATE_DIR`).

**Covers**

- The cache half of [the storage rules](../../../specs/application-state.md#1-storage): one `wolf.sqlite` with a `schema` row per table; a cache table at a newer or older version recreated while the other tables keep their rows; a file that is not a database replaced; a second heal, behind one that already replaced the corrupted file, keeping that file and its rows; the legacy `*-mru.sqlite` files and their sidecars removed at open with nothing imported; a well-formed old `state.json` and `state.json.tmp` deleted when `AppStateStore` opens, its window absent from `window_state()`; and concurrent opens of all three stores losing no row.
- The busy-database rule is in [`mru.rs`](#mrurs), and each store's table with no `schema` row is in its own file.

**Gotchas**

- The version a case tampers with is read from `schema` after a normal open, and the file and table names are literals from the spec, so a rename goes red.
- The not-a-database fixture writes a garbage `-shm` and no `-wal`. A garbage `-wal` makes SQLite delete both sidecars itself when the failing connection closes, which hides whether the heal deleted them; the `-shm` is then checked by inode against a hard-linked witness, while the store's handle is alive.
- The legacy fixtures are built at a neutral name and renamed into place, so nothing under `crates/` opens a database named `*-mru.sqlite`.

#### `drawer_last_pane.rs`

Real Neovim and the default shell, pinned to `/bin/sh`, in the drawer's pty (`//crates/wolf-core:drawer_last_pane`, as `terminal_drawer`, with `size = "medium"`).

**Covers** — the tab's last pane beside the drawer, which [`wolf_setup_layout`](../../../runtime/nvim/README.md#wolf_setup_layoutchan) defines with the drawer not counting:

- `:bd` and `:bw` in the only editor window keeping it, current, on the file shown before, or on a new unnamed listed buffer when no other is listed; `:bd %` deleting the shown buffer, not the replacement; the replacement being Neovim's own jumplist pick with the drawer closed; two windows on the buffer keeping one; a modified buffer refused with `E89` in the toast and nothing switched.
- With the drawer closed, `:bd` keeping the window on the earlier file, and `:bd <n>` deleting only that hidden buffer.
- `:q`, `:wq`, `:x`, `ZZ`, `ZQ` and `InputEvent::ClosePane` draining `CloseTab` with the editor window open; `:close`, `<C-w>c` and `<C-w>q` refused.
- `<C-w>q` from the drawer's session and `ClosePane` on the drawer closing only the drawer, its session live; in a lone terminal pane beside the drawer, `<C-w>c` refused and `ClosePane` draining `CloseTab` with the pane and both sessions kept.

**Gotchas** — The refused closes wait `NEGATIVE_SETTLE` for a close that must not happen; widen it if it flakes. The module doc lists the component premises each case measures.

#### `empty_state_cwd.rs`

Real Neovim (`//crates/wolf-core:empty_state_cwd`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- Folder-MRU hygiene at launch: the one-shot startup `wolf_cwd` emit updates the tracked-cwd cell alone and never records the launch directory, while a genuine later `:cd` lands at rank 0 — asserted through both `WolfCore::recent_dirs()` and the physical `wolf.sqlite`.

**Gotchas**

- `WOLF_STATE_DIR` is set to a fresh tempdir before the core starts, because the always-on recent-dirs store reads `state_dir()` eagerly. That is a process-global mutation, so a new case must keep the ordering and the cleanup.

#### `file_open_pane.rs`

Headless (`//crates/wolf-core:file_open_pane`).

**Covers** — `choose_pane`'s rules of [§5.2](../../../specs/cli-and-file-open.md#52-choosing-the-pane), table-tested over hand-built `TabContent` with every expected `PaneChoice` written out: an editor pane already showing the file focused, the active one among several, a preview never counting; the active editor pane taking the file, a drawer focus or an out-of-range index skipping that rule; the largest leftmost editor, ties to the topmost, and an editor off the left edge never leftmost; a leftmost preview converted; terminals alone, or no root, splitting left; every zoom undone first; malformed weights counting as equal shares.

#### `file_open_project.rs`

Headless, with real files and the real `git` binary (`//crates/wolf-core:file_open_project`: `no-sandbox`, for `git`).

**Covers** — `OpenTarget::of`: directory versus file, symlinks followed, `..` resolved, a missing path kept as written below its nearest existing directory. `project_directory` over repositories `git` builds: a plain repository; the nearest open directory inside the root; an open directory above a plain root; a submodule resolving to its open superproject; a linked worktree never resolving to its main checkout, nor past it; a file outside any repository, existing or not; and a path reached through a symlink.

**Gotchas**

- The file asserts its premises before relying on them, panicking rather than skipping: no ancestor of its temp root holds a `.git`, and `git rev-parse --git-common-dir` gives a worktree its main checkout's `.git` and a submodule a common dir of its own, which is what `project_directory` must agree with.
- `git` runs with no system or global configuration, set per `Command`, never process-wide.

#### `file_search.rs`

Real Neovim plus a real filesystem and the real `git` binary (`//crates/wolf-core:file_search`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- `WolfCore::start_file_search` and the `FileSearch` session: which entries the traversal yields (plain files and dotfiles, no directories, symlinks only to plain files, loop-safe), `.gitignore` plus `.git/` and `.wolf/` exclusion, the synchronous non-duplicated MRU seed, `cancel`, and both the root and the seed following nvim's live cwd rather than `cfg.cwd`.

**Gotchas**

- Every temp cwd is canonicalized (macOS `/tmp` is a symlink) so the traversal root, the MRU rows, and the relative `display` strings line up.
- MRU cases go through `MruStore::open(&common::hermetic_state_dir())`, the single global `wolf.sqlite`, not a per-project directory.
- Traversal-cap cases belong in the sibling `file_search_bounds.rs`, which owns a separate binary because it mutates the process-global `WOLF_SEARCH_*` env vars.

#### `file_search_bounds.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles).

**Covers**

- The bounded-traversal safety net: the entry cap and the wall-clock budget each end a walk both `complete` and `truncated`, while `WOLF_SEARCH_MAX_DEPTH` prunes silently, so the depth case asserts the absence of a too-deep file rather than the flag.

**Gotchas**

- A separate binary from `file_search.rs` because every case mutates the process-global `WOLF_SEARCH_*` caps, which `file_search.rs` assumes are default. Within this binary, hold `BOUNDS_ENV_LOCK` across `set_var` + `start_file_search` (the caps are read synchronously there) — a new case must do the same.

#### `file_search_rescan.rs`

Real Neovim (`//crates/wolf-core:file_search_rescan`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- Rescans of a live `FileSearch` session from each nvim trigger alone, with the watcher off: a file written through nvim appears with `version` bumped and the session `complete`; a deleted file stays gone despite the MRU seed; `:saveas` lists both names; `:w` of a listed file moves nothing; a burst converges deduplicated. The refocus-edge cases drive a `:silent !rm`, a `set_ui_focus` loss and gain, and the drawer's `terminal_focus(id, false)`, never a `doautocmd`.
- With the watcher on and changes made only through `std::fs`: a create appears; a delete, and a rename into an ignored directory, disappear; a `.gitignore` edit re-filters; ignored churn and a modify of a listed file bump no `version`.

**Gotchas**

- Every case starts its session through `start_search` under `WATCH_ENV_LOCK`, because `WOLF_FS_WATCH` is process-global.
- A watcher case `settle()`s after its first walk, so the new watch's catch-up rescan cannot satisfy it. The negative watcher cases prove the watch live, then `prime` a difference the next walk would see, since a no-op rescan bumps no `version`.
- The negative cases sleep `DEBOUNCE_SETTLE` (about seven times the rescan debounce). If one flakes, widen it; tightening makes a false pass likelier.
- The delete case opens its file via `InputEvent::Open` and polls `wait_for_mru_contains`, because a typed `:e` never records into the MRU and the resurrection guard would pass vacuously.
- The burst case asserts only the converged set: the debounce may run one walk or several.

#### `gtk_titlebar_style.rs`

Headless (`//crates/wolf-core:gtk_titlebar_style`): `tempfile` dirs passed to `load_or_create`, no nvim and no environment.

**Covers** — the `gtk-titlebar-style` key by table: absent and `tabs` parse to `Tabs`, `native` to `Native`, each keeping the file's font settings, and an invalid value falls the whole section back to the defaults and leaves the file byte-identical. An absent file gets a defaults file carrying `gtk-titlebar-style: tabs`, which re-reads as `Tabs`.

**Gotchas** — Every row writes non-default font fields, so a row that fell back to the defaults cannot pass as a parsed one.

#### `input_keys.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles), though only the cursor/mode case uses it.

**Covers**

- Cursor row/column advance and insert-mode `ModeInfo` selection against a live nvim, plus pure `key_to_notation` asserts for special keys, F-keys, and the modifier order `C-`, `S-`, `A-`, `D-`.

**Gotchas**

- The insert-mode check accepts either a mode name containing "insert" or a `Vertical` cursor shape, so it stays uncoupled from nvim's `mode_info_set` ordering and labels.

#### `layout_intents.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles).

**Covers**

- The Neovim-to-shell layout intent channel with the init.lua overrides installed: `<C-w>` chords and the `cnoreabbrev` ex-command path emit `Split`, `FocusDir`, and close intents; `focus_win` moves `active_win` and `current_file`; `<C-w>c` on the last window is a no-op; `:q`, `ZZ` and `ZQ` with several panes close only the current one.

**Gotchas**

- Focus is a pure intent — the core never acts on `FocusDir`, so `<C-w>l` must leave nvim focus and `active_win` unchanged. That negative assertion needs the `SETTLE` delay to be meaningful.
- Assert on membership and relative change, never literal window or grid handle values, and never HashMap order.

#### `library_licenses.rs`

Headless: the registry is compiled-in data, so the target needs no nvim, no runfiles, and no `no-sandbox` tag.

**Covers**

- `LIBRARY_LICENSES` has exactly seven rows with non-empty fields and texts above a size floor, and each text carries its own library's copyright phrase and no other row's.
- `LIBRARY_LICENSE_NOTICES` names every library and licence, carries every phrase, keeps registry order, and follows every text with a newline. Library names are unique.

**Gotchas**

- The phrases are re-typed locally and come from each text's copyright line, because five of the seven texts are MIT boilerplate that a mis-wired `include_str!` would still match.

#### `markdown_cursor.rs`

Real Neovim (`//crates/wolf-core:markdown_cursor`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers**

- `Snapshot.markdown_cursors`: the 1-based line and 0-based character column contract, including `charcol`'s past-end-of-line value in insert mode; entry on buffer enter with no motion; independence from `markdown_ticks`; the filetype, preview-scratch and window-type guards; and the source-bufnr key the FFI join depends on.

**Gotchas**

- `seq` invariance is deliberately not asserted: a cursor motion legitimately produces its own redraw batch, so the no-bump property is structural.
- The startup buffer is a markdown `Untitled.md` that is itself reported, so the map legitimately holds more than one entry; resolve the opened file's bufnr from `Snapshot.win_buffers` rather than assuming a single key.
- A background `bufload` case is what pins the `win_gettype()` guard; without it nvim's synthetic autocmd window reports a fabricated cursor that passes every other guard.

#### `markdown_render.rs`

Headless: no Neovim, no filesystem, no staged runfiles.

**Covers**

- Every bundled font's licence notice landing before `<body>` in every rendered document, the head placement `base.css`'s margin resets depend on.
- The public preview render surface (`render_html`, `render_html_with_highlights`, `code_blocks`, `theme_css`, `PreviewTheme`, `WidthMode`): `wl-{L}-{C}` anchor placement in both tiers — column-zero markers collapsing onto a block's opening tag, column markers inside a paragraph and a list item — the code-block, table and image-alt exclusions and their nested cases, MathML with inlined fonts, the paired dark/light palettes with each one's `pre` background, and a sweep putting every vertical dimension in the shipped `base.css` on the baseline grid.
- Per-rule pins the grid sweep cannot make: inline `code` declares zero leading, `pre code` none of its own and a transparent background, and each heading level declares the spec's top and bottom margins, since 0, 24 and 48 are all on grid.
- The last-block margin reset reaching a closing h3 to h6 past its trailing anchor.

**Gotchas**

- `COLUMN_STRIDE` and `BASELINE` are re-declared locally, not imported: an assertion states its expectation independently, so changing the source const fails this test instead of moving with it.
- The selectors `GRID_SELECTORS` omits are argued in its doc comment. Adding a rule to `COMPENSATION_ALLOWLIST` instead of fixing its arithmetic converts the audit into a rubber stamp.
- A per-rule assertion must name `body.wolf-markdown code` in full: a bare `code` also matches the `pre code` rule, so a declaration moved onto that rule alone stays green.

#### `messages.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles).

**Covers**

- The `ext_messages` fold into `Snapshot.toast`: `nvim_echo` and `:messages` populate it, consecutive messages replace rather than accumulate, `search_count` is suppressed, and the input pump clears the toast on the next key.

**Gotchas**

- A `confirm`-kind toast is exempt from the input dismiss (the `Toast::is_prompt` gate). The cases covering an answered prompt clearing, and a later message not resurrecting it, exist because of a real lingering-prompt bug.

#### `mru.rs`

Headless: real SQLite on a real tempfs, no Neovim.

**Covers**

- `MruStore` directly — `open` creates `<state_dir>/wolf.sqlite`; `record`/`recent` are directory-scoped and mutually isolated, most-recent-first with ascending `mru_rank`; re-recording upserts; a deleted file is pruned from the database, not merely filtered; `recent` caps at `MRU_LIMIT`.
- The recreate policy in both directions: a second, concurrent, or lock-losing open leaves every existing row readable, while a garbage file is still deleted and rebuilt, and a `file_mru` table with no `schema` row is dropped and rebuilt.

**Gotchas**

- The store canonicalizes its `directory` argument, so build directories with `canon_tempdir` or the relative `display` strings will not line up.
- Ordering cases need distinct `opened_at` values; keep the `REC_GAP` sleep between records. A flake there means the timestamp resolution or tiebreak needs fixing, not the test.
- The contention cases use real threads, a real barrier, and second `rusqlite` connections holding real locks rather than injected failures. The lock-losing one first converts the database back to rollback-journal mode, because `BEGIN EXCLUSIVE` does not block a reader in `WAL` mode. Its open then fails at `journal_mode=WAL`, its first statement that reads the file, whatever bookkeeping follows.
- The two healing cases take distinct paths: a file that is not a database is deleted, while a table with no `schema` row is dropped inside a file that stays. Either path can break while the other holds.

#### `mru_open_records.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles).

**Covers**

- The record-on-open path through the api.rs input pump: an `InputEvent::Open` lands in the MRU, and after a `:cd` the row is scoped to nvim's live cwd rather than the directory the core started in.

**Gotchas**

- The record can land after the open's redraw flush, so poll with `wait_for_mru_contains` instead of waiting on a flush.

#### `nav_history.rs`

Headless: pure path math, no Neovim and no filesystem.

**Covers**

- The `nav_history` data model — the per-pane stack and cursor, feedback-loop suppression via `expected`, the emit-level repeat filter, `menu_rows` selection and its single checkmark, and the `disambiguate` prefix-label pipeline.

**Gotchas**

- `disambiguate` is IO-free, which is why labels are asserted for paths that do not exist on disk.

#### `nav_history_live.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles).

**Covers**

- The whole nav-history path end to end: the `wolf_buffers` emit, the fold over `win_buffers` and previews, the `win_close` prune, and the `WolfCore::history_*` moves driving a live nvim.
- Which front-end input records an entry, measured against a live nvim rather than reasoned about: `InputEvent::Open` records; `OpenAt` records a jump to another file but not to another line of the same one; `SwitchBuffer` records; `Chdir` records nothing, with a following `Open` as its positive control.

**Gotchas**

- Never assert an absolute stack depth — the startup buffer is a named `<cwd>/Untitled.md`, so every pane's history opens with an extra `Edit`. Assert relative growth and newest-first row prefixes.
- The terminal cases guard `wolf_suppress_buffers` around the drawer open and core's exclusion of every terminal pane, which prunes a window that becomes one through a typed `:terminal`; a regression in either shows up here.
- A `preview_file` that returns `0` names its cause from core's captured warnings: a `Timeout` past `RPC_TIMEOUT_DEFAULT`, another `NvimError` such as `Rpc`, or none, where `wolf_preview_file` returned `0`. A `Timeout` after a relink with no `sync` is [the writeback stall](../../../notes/gates.sh.md#linux-gates).

#### `nvim_liveness.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles).

**Covers**

- Crash and stall detection: a self-SIGKILL fed through the input pump flips `liveness()` to `Dead`; a wedged event loop escalates repeated RPC timeouts to `NotResponding`; a successful RPC after recovery auto-clears back to `Alive`. Each transition fires a front-end wake.
- The pump's own stall: typing into a wedged nvim marks `NotResponding`, and nvim's answer clears it.
- Its exception: a `Save` held open by `:write`'s y/n prompt stays `Alive` across many budgets, so no overlay covers the prompt.
- `liveness::clear_not_responding`, headless with a counting wake: one wake per clear, silence on `Alive`, and `Dead` left alone.

**Gotchas**

- A typed `:qa!` cannot stand in for the SIGKILL: `init.lua`'s abbreviation makes it a tab close ([`commands.rs`](#commandsrs)).
- The two pump cases call no `block_on_rpc` method, probes included: one would detect and clear the stall itself, so both polls would pass without the pump.
- The stall cases set the process-global `WOLF_RPC_TIMEOUT_MS` and wedge nvim with a finite `vim.uv.sleep`; teardown force-kills the wedged child, so widen (never tighten) the wedge if a case flakes.
- It polls with its local `poll_without_draining`, not `poll_until`, because each case asserts the transition's wake afterward with `wait_for_wake`, and a drain would consume it.

#### `nvim_restart.rs`

Real Neovim (`WOLF_NVIM_BIN`, `no-sandbox` target with staged nvim runfiles).

**Covers**

- `restart_nvim()` from `Dead` respawns (`Ok(true)`) with none of the pre-crash files, and the mirror captured before it drives the reopen; on a live core it is a no-op `Ok(false)`.
- A scripted Neovim terminal is in neither half of the mirror ([why](../../../runtime/nvim/README.md#wolf_setup_open_fileschan)).
- Typing queued before the handle swap never reaches the fresh nvim; a queued resize does.
- The reset: no window, command line, intent or history of the dead nvim survives, and `seq` never goes back.
- Evidence, green on base: four death modes are each seen and restarted on one core, a death releases a waiting call, and a restart leaves a sibling core alone. Its `qa!` is scripted, because a typed `:qa!` closes the tab ([`commands.rs`](#commandsrs)).

**Gotchas**

- The Tier-1 set includes the unsaved startup `Untitled.md`, whose `:e` reopen recovers its edits from swap.
- Canonicalize every path: macOS `/tmp` and `/var` are symlinks.
- The queued-typing case holds a `SnapshotReadGuard` across the restart, parking the pump so the keys straddle the swap; unstalled, the test cannot fail. Its deferred kill leaves no command line open.
- The reset case kills nvim from outside, after the snapshot shows an open command line: the notifications queued at a death are dropped ([why](../../../notes/wolf-core-decisions.md#threading-and-locking)).
- The intents case drains nothing between `:vsplit` and the restart, so the dead split's `Split` stays queued.

#### `open_channel.rs`

Headless, over real Unix-domain sockets (`//crates/wolf-core:open_channel`: `no-sandbox`, for the sockets).

**Covers** — the 103-byte socket path limit on both sides, a refused path creating no directory; a request taken, queued and waking, and requests drained in arrival order; a wait without a file, a malformed line, a relative path and an oversized line refused and not queued; a stalled client not holding up another, and a silent one let go; a stale socket replaced, while a live listener, a socket of another kind and a file that is not a socket are left alone; the socket's mode `0600`, and a drop removing only its own socket; `connect_or_launch` retrying after a launch, giving up at its timeout, never launching a running app, and returning a launch failure at once.

A wait is taken and drains holding its `OpenWait`, which answers the status `end` gives, or `1` when dropped, and sees its command hang up.

**Gotchas**

- Bazel's test `TMPDIR` inside the macOS gate is about 120 bytes, so no absolute socket path under it fits. The binary enters a kept, canonical temp dir once, before any test names a socket, and every state dir is relative to it. A new case takes its dir from `fresh_state` or `dir_of_len`, never from `TMPDIR`.
- A wait is queued only after its `Taken`, so a case drains one by polling.

#### `palette_rank.rs`

Headless: `rank_palette` is IO-free, so the target needs no nvim, no runfiles, and no `no-sandbox` tag.

**Covers**

- Command-palette candidate assembly and ranking: the kind, label, `mru_key` and payload of static, switch-window and open-recent rows; the empty-cwd "Untitled" window; the `AND`-subsequence query filter; MRU float; and `max` truncation.

**Gotchas**

- `STATIC_COMMAND_COUNT` is `COMMAND_SPECS.len() - 1`, which holds because the palette excludes only its own invoking command and gates nothing else. A second exclusion or a gate fails the tests that use it, while a new command needs no edit here.

#### `pane_buffers.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- `Snapshot.buffers` (per-window buffer paths fed by the `wolf_buffers` notification) and `WolfCore::pane_status(grid)` joining grid to window to buffer: distinct filenames across splits, unnamed and preview panes staying out of the map, and closed windows dropping out.

**Gotchas**

- Cases pin an explicit temp cwd and canonicalize both sides so `display_path` survives the macOS `/var` and `/tmp` symlinks.
- The startup buffer is named `Untitled.md`; reaching the `[No Name]` path needs a raw `:enew`, which bypasses the `wolf_new_untitled` naming helper.

#### `pane_status_unit.rs`

Headless: `pane_status` is IO-free string and path math, so the target needs no nvim or runfiles.

**Covers**

- The pane statusbar display strings: cwd-relative remainder (nested and direct), the `~` home-relative form, absolute passthrough, `[No Name]` for an empty buffer path, and cwd-over-home precedence.

**Gotchas**

- Cases supply pre-aligned POSIX literals so `strip_prefix` lines up; the production caller canonicalizes cwd, home and buf_path itself.
- `path == cwd` and `path == home` are pinned deliberately: neither may collapse to an empty relative string.

#### `parsers_user.rs`

Real Neovim plus the vendored nvim-treesitter and parsers trees (`//crates/wolf-core:parsers_user` stages both alongside the nvim runfiles; `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — the durable `:TSInstall` target: core creates `<state_dir>/parsers_user` and exports `WOLF_PARSERS_USER_DIR`; init.lua registers `:TSInstall`, lands the user dir on `runtimepath` strictly ahead of the bundled parsers tree (user parsers shadow bundled), and points nvim-treesitter's `install_dir` at it.

**Gotchas** — Assertion order is load-bearing: `get_install_dir('parser')` mkdirs its target and appends to rtp itself, so the on-disk and rtp assertions must run before that probe. Both sides of the install-dir comparison are canonicalized (macOS `/var` vs `/private/var`; the Lua side is `vim.fs.normalize`d). The vendored trees resolve Bazel-first, devShell-second, and the test panics rather than skipping when neither resolves.

#### `prompt_input.rs`

Real Neovim (`//crates/wolf-core:prompt_input`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — the key answering a Neovim prompt reaches Neovim while the [pump](../src/README.md#pumprs)'s call that raised it is unanswered: `:write`'s y/n after `Save`, W12's `L` and `O` after a refocus, `L` passing a paste held ahead of it, the key completing a `<C-w>` chord that holds a call, and an ordering guard for typing behind a busy call.

**Gotchas**

- If an answering key waits behind its call, the poll for its effect runs out `FLUSH_TIMEOUT` and panics. Each answer is sent only once its prompt shows.
- Neovim throttles its focus check to once per 2 s and defers a throttled one to the main loop, where W12 never blocked a key. The W12 cases rely on each test's fresh Neovim, which has no check to throttle against.
- `typing_behind_a_busy_call_waits_for_it` is green on a pump that never releases held typing: it fails only if held typing is released before Neovim waits for input, and lands in `a.txt`. Widen its `BUSY_STEP_GAP` if it flakes, never tighten it.

#### `rank_bounded.rs`

Headless: ranking reads only each entry's `display` and `mru_rank`, so the target needs no nvim or runfiles.

**Covers**

- One property across every case — `rank_matches_top_n(query, entries, n)` equals `rank_matches(query, entries).take(n)` — which pins the bounded heap's `index` final tiebreak to the unbounded stable sort.

**Gotchas**

- Never hand-derive an expected order; compare against `rank_matches(..).take(n)` through the file's helpers, or the case stops proving equivalence.
- A useful new case picks an `n` that cuts through a scoring tie group; that boundary is where the two orders could diverge.

#### `rebuild_layout.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- `WolfCore::rebuild_layout(spec_json)` realizing `tab_rebuild_spec`'s document: one handle per spec leaf, distinct, in DFS/leaf order, each bound to the requested buffer — across nested splits, lone leaves, empty-path leaves, and `preview: true` leaves reopened as previews, not `:edit`ed.
- `rebuild_reports_every_leaf_window_on_return`: when the rebuild returns, `win_buffers` already reports every returned window with its leaf's file, and Neovim lists all three files, which rules out the `:edit`s themselves racing startup.
- A terminal leaf's session, bound into its window and started in the leaf's directory, else the tabpage cwd.
- `rebuild_ends_on_the_zoomed_leaf` and `_focused_leaf`: `active_win` on return is the zoomed leaf's window, else the focused leaf's, where an unmarked rebuild ends on the last leaf.

**Gotchas**

- Assert handle count, distinctness and buffers, never literal handle values.
- An empty-path leaf inherits the `Untitled.md` startup buffer, matched by basename so `/var` versus `/private/var` does not break it.
- The reporting, zoom and focus tests read the snapshot once, with no poll and no flush wait, because that instant is what a launch-time state commit sees. Do not add a poll: it would pass without the `wolf_barrier` guarantee they pin.
- A `WinLeave` sleeper, `R1_SLEEPER_MS` long, holds back the emit the first split arms, so a removed guarantee reads the startup map every run.

#### `recent_dirs.rs`

Headless: builds `RecentDirs::open(<tempdir>)` directly against real SQLite, so it needs no nvim, no runfiles, and no `WOLF_STATE_DIR` or env lock.

**Covers**

- The `RecentDirs` store: eager creation of `wolf.sqlite`, newest-first order, move-to-top on re-record, the `RECENT_DIRS_LIMIT` cap with physical pruning, silent self-heal over a garbage file or a `folder_mru` table with no `schema` row, and the no-op `disabled()` store.

**Gotchas**

- Ordering comes from a monotonic `seq` column rather than a timestamp, so no case needs a sleep between records.
- The cap case re-opens a second store on the same dir to prove rows were deleted, not merely capped by the read query's `LIMIT`.

#### `recent_dirs_launch.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- `WolfCore::record_recent_dir`, Open Folder's record: a core launched in `A` leaves `A` unrecorded, and recording `A/sub/..` puts canonical `A` on top, through `recent_dirs()` and a fresh `RecentDirs::open(state_dir)`.

**Gotchas**

- A binary of its own: it sets the process-global `WOLF_STATE_DIR` before the core starts, so it must not share one with `recent_dirs_records.rs`.

#### `recent_dirs_records.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- The record-on-`:cd` write path: a typed `:cd` lands its target at rank 0 of the always-on recent-dirs MRU, asserted through both `WolfCore::recent_dirs()` and a fresh `RecentDirs::open(state_dir)`; the launch cwd is never recorded.

**Gotchas**

- The store reads `state_dir()`, so a case must set `WOLF_STATE_DIR` to a fresh tempdir before `WolfCore::start` — the harness's set-if-absent hermetic default then leaves it alone.
- The recorded row trails the visible redraw flush, so poll rather than sleep.

#### `redraw_grid.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- The single-grid (`ext_linegrid`) redraw fold: typed text and its resolved `hl_id` reaching the grid, `grid_line` wide-char and repeat-run decoding, `grid_scroll` shifting content in both directions, global resize, and `win_viewport`'s `linecount`.

**Gotchas**

- `core.resize` is a global resize and drives grid 1, not the active window grid; per-grid resize is covered in `redraw_multigrid.rs`.
- Assertions inspect cell text and column alignment only, never how nvim chunks a `grid_line` or `grid_scroll` region.
- The line-count fixture joins lines with no trailing newline; adding one makes nvim report an extra empty final line.

#### `redraw_multigrid.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- The `ext_multigrid` model: window-grid creation on attach and `:split`, grid plus window removal on `:close`, `grid_line` landing only in the active grid, `cursor.grid` following focus, and per-grid resize leaving grid 1 untouched.

**Gotchas**

- Assert map sizes, membership, and that a `win` round-trips through `grid_for_win`; never literal `WinInfo.win` values or HashMap iteration order.
- The per-grid resize case polls for the exact requested dimensions. If nvim clamps a window grid to the surrounding layout, relax it to assert the target grid merely changed — the load-bearing claim is that only it changed.

#### `rpc_timeout.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- The central `block_on_rpc` chokepoint: with a small `WOLF_RPC_TIMEOUT_MS` and nvim wedged inside a `vim.uv.sleep`, `current_tabpage` returns within a bound and degrades to its documented `0` fallback. `start_file_search` is timed alongside as a cheap guard that the picker root stays out-of-band.

**Gotchas**

- The wedge races the input pump's coalesce-and-apply hop. If this turns flaky, widen the wedge sleep or the return bound — never tighten them, because a tight bound reintroduces the exact race the test exists to pin.
- The wedge sleep is finite on purpose, so nvim recovers on its own and teardown does not block.

#### `runtime_user.rs`

Real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — the `runtime_user/` override directory through a full core start: a fresh state dir is seeded with the `init_user.lua` template (greppable override sentence included); a pre-existing user file is sourced last — its `vim.o.linebreak = false` beats init.lua's wrap default — and is never rewritten; a non-empty dir without `init_user.lua` is left untouched; an erroring user file degrades to a `vim.notify` warning surfaced via `:messages` while startup succeeds with defaults intact. The headless seed-function contract lives in `state_unit.rs`.

**Gotchas** — Every test mutates `WOLF_STATE_DIR`, so each holds the file-local `ENV_LOCK` for its whole body and sets its own tempdir; none `remove_var`s. The `linebreak` readback is the position half of the sourced-last claim: a `1` means the load point moved above Wolf's wrap defaults, not merely that the file failed to run.

#### `save_open.rs`

Real Neovim: needs `WOLF_NVIM_BIN`, the staged nvim runfiles, and `tags = ["no-sandbox"]`.

**Covers**

- File semantics delegated to nvim: opening an existing Markdown file (with a heading-versus-body `hl_id` smoke check), `InputEvent::Save` writing the current buffer, and `InputEvent::SaveAs` creating a path that did not exist.
- Both arms of `SaveAs`'s `force` flag against an existing file: without it, the file's contents and the buffer's own name are both left alone — the positive readback is what keeps the negative from being a timing artefact — and with it, both are replaced. Each case discriminates the other.

**Gotchas**

- Writes land asynchronously, so a case polls the file until it contains the expected text rather than reading once after the input.

#### `search.rs`

Spawns a real Neovim **and** a real pinned `rg`: its target stages `//bazel/rg:rg_tree` alongside the nvim runfiles and is tagged `no-sandbox`.

**Covers** — `start_search` streaming into a `SearchSession`, the `all_files` / `use_regex` / `case_sensitive` toggles, `match_ranges` and `column` on a multi-submatch line, the `open_at(path, line, col)` round-trip, and the `.git/` / `.wolf/` exclusion in both glob modes while `.github/` is still searched.

**Gotchas** — Without a resolvable `WOLF_RG_BIN` the shared `rg_bin_or_skip` turns every case into a no-op pass, so green does not by itself prove rg ran. Matches accumulate in rg emission order, so ordering assertions must go through `project`.

#### `search_no_rg.rs`

Spawns a real Neovim but deliberately no rg — the target omits `//bazel/rg:rg_tree` and never wires `WOLF_RG_BIN`.

**Covers** — the graceful-degrade contract: with rg absent, `start_search` returns an immediately-`complete` session carrying `error == Some("WOLF_RG_BIN unset")` and no matches, and fires the wake so a front-end repaints into the error state.

**Gotchas** — It owns its own process precisely so it can `remove_var("WOLF_RG_BIN")`; Rust runs a binary's tests on parallel threads, so folding any of this into `search.rs` would race that binary's rg lookup.

#### `search_projection.rs`

Headless — pure functions only, so its target needs no staged runfiles, no `WOLF_*` env, and no `no-sandbox` tag.

**Covers** — the public projection and display surface re-exported from `search_tree`: `file_label`, `project` (grouping by `abs_path`, case-insensitive rel-path order, per-group line order), and `context_window` truncation at the start, end and middle of a line plus multibyte and emoji boundaries.

**Gotchas** — Cases build `SearchMatch` and read `SearchFileGroup` / `ContextWindow` as struct literals, so those fields must stay public. The private rg-JSON parsers are covered by the inline `#[cfg(test)]` module in `src/search.rs`, not here.

#### `search_root_out_of_band.rs`

Spawns a real Neovim (staged nvim runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — that `resolve_search_root` is an out-of-band `live_cwd()` read rather than a blocking `getcwd` RPC: `start_file_search` returns under `PROMPT_BOUND` while nvim is wedged, roots at the tracked cwd, and follows a `:cd`.

**Gotchas** — The wedge is a finite `vim.uv.sleep` fed through the input pump, so there is an inherent race between nvim actually sleeping and the timed call. If a case proves flaky, widen `WEDGE_SLEEP_MS` or `PROMPT_BOUND`; tightening them re-introduces the exact race the file exists to pin.

#### `sigpipe.rs`

Real Neovim, in a binary of its own because it sets the process-wide `SIGPIPE` disposition back to the default, as [`search_no_rg.rs`](#search_no_rgrs) owns its environment.

**Covers** — a host with `SIGPIPE` at its default, as the Swift app keeps it, surviving input sent after Neovim crashed, still reporting `Dead`, and restarting Neovim.

**Gotchas** — its red is the binary killed by signal 13, with no assertion message: no assertion can report the death.

#### `spawn.rs`

Spawns a real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`). The suite's smoke test — if this fails, nothing else in the real-nvim set is meaningful.

**Covers** — attaching as an `ext_linegrid` UI: global grid 1 is sized to the requested attach, highlight defaults are populated by `default_colors_set`, `mode_infos` is non-empty after `mode_info_set`, and `shutdown` is clean. Also that every start creates the durable user directories under `state_dir()` — `spell/`, `parsers_user/`, and a seeded `runtime_user/init_user.lua` — and exports each path into the captive nvim's environment, one assertion per creation and per export.

**Gotchas** — Under `ext_multigrid` only grid 1 carries the requested attach size; window grids (id >= 2) take the window content area instead.

#### `spell.rs`

Real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — the `WolfSpell` FileType autocmd: window-local `'spell'` on for markdown, text and gitcommit with `'spelllang'` pinned to `en` and `'spellfile'` at `<state_dir>/spell/en.utf-8.add`; and the design pin that `'spell'` ends up off when the same window switches from a prose file to a non-prose one — the case falsifies an always-on `"*"` callback (or anything leaving spell on globally), while the shipped explicit off is determinism hardening: nvim resets the window-local value from the window-global one on a buffer switch, so the off guarantee must not depend on that global staying off.

**Gotchas** — Uses the shared hermetic state dir and never mutates env, so cases stay concurrent-safe; the durable and comma-escaping cases live in `spell_durable.rs`, which owns exclusive `WOLF_STATE_DIR` mutation. Option state is observed via `probe_values`; the `:e`-driven cases pair each spell assertion with a `&filetype` precondition so a failure is attributable to the prose set rather than to filetype detection (the markdown case opens the harness's own `.md` fixture instead).

#### `spell_durable.rs`

Real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — durability of the user dictionary: a `zg`-added word lands in `<state_dir>/spell/en.utf-8.add` and reads back good (`spellbadword`) in a second core over the same state dir; and a state dir with a literal comma in its path still receives both the swap file (under `swap_dir_for(cwd)`) and the `zg` write — pinning init.lua's comma-escaping of `'directory'` and `'spellfile'`, each a comma-separated option list an unescaped comma silently splits.

**Gotchas** — Both tests mutate `WOLF_STATE_DIR` under the file-local `ENV_LOCK`, held for the whole body and never removed. Their cwds come from `short_tempdir()`, or under a deep `TMPDIR` the comma case finds no swap file. Each fixture's made-up token is its first word so the cursor already sits on it for a bare `zg`, and the buffer must be markdown so the `WolfSpell` autocmd has spell on — `zg` errors with spell off.

#### `split_commands.rs`

Real Neovim and real `/bin/sh` sessions in ptys (`//crates/wolf-core:split_commands`, as `terminal_input`).

**Covers** — `WolfCore::split_pane` both ways from an editor window, a terminal pane and a preview pane: each yields a `Split` intent of that orientation from the active window, and the new window shows the same buffer, a second live session, or a preview of the same source. The horizontal terminal case also checks the new shell starts in the origin shell's directory. From the drawer, neither orientation changes the window count, the live sessions or the `Split` intents. `open_split_left` from the right window of a vertical pair answers a new current window showing the file, as the first child of `winlayout()`'s root; on a missing path it splits onto a buffer named for it and creates no file.

**Gotchas** — The `Split` intent is sent from inside the split, ahead of the new window's notifications, so the editor and preview cases read the new window only after a blocking request and `SPLIT_SETTLE`. The drawer case's barrier is a `focus_win` queued behind both splits: its landing proves Neovim handled them, and the negative settle follows it.

#### `state_unit.rs`

Headless — explicit `tempfile` dirs; no nvim, no runfiles, no `no-sandbox` tag.

**Covers** — the directory surface of `state`: `state_dir` under a `WOLF_STATE_DIR` override, `swap_dir_for` stability per canonical cwd, the `spell_dir`/`runtime_user_dir`/`parsers_user_dir` resolvers, `seed_runtime_user_dir`'s one-time-seed contract (missing and empty dirs seeded, any non-empty dir left byte-identical even when `init_user.lua` is absent), and `NvimConfig::from_env` falling back to ephemeral `state_root` swap/spell dirs on an empty `DurableDirs`.

**Gotchas** — Env-mutating cases take the file-local `ENV_LOCK`, since cargo runs this binary's tests concurrently in one process.

#### `swap_recovery.rs`

Spawns a real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — no swap ever prompting: a dead owner's unsaved edit is recovered (`"r"`) through the `BufNew` re-arm, and an unsaved `Untitled.md` survives a crash-restart unshadowed. A live owner's swap is never offered, and a second core opening its file shows no prompt and no `W325` or `ATTENTION` toast. On the naming path `SwapExists` cannot reach ([`runtime/nvim/README.md`](../../../runtime/nvim/README.md#decisions)), a cold start over a stale `<cwd>/Untitled.md` swap names its buffer `Untitled 2.md` and keeps the first keystroke.

Long paths (`long_dir`): files past `SWAP_NAME_MAX` get no swap, the startup `Untitled.md` included, while a short file keeps one; a forcing `SaveAs` between cut-name siblings overwrites; a rename onto a short path restores the swap, but keeps it off when a crashed session left one for that name, with no `E325` prompt and the stale swap untouched; a stale cut-name swap survives a reload after `:bdelete`.

**Gotchas** — A case controls its swap dir (`swap_dir_for(cwd)`) by owning a canonical cwd from `short_tempdir()`. SIGKILL skips `preserve_exit`, so a case must `:preserve` and settle before killing.

The stale-`Untitled.md` case's cwd (`home_cwd`) sits under `$HOME` on purpose: Neovim stores the owner path as `~<user>/…`, so a `/tmp` fixture passes without the guard's normalization. It panics, never skips, when `HOME` is unset or so deep that `Untitled 2.md` passes `SWAP_NAME_MAX`.

#### `tab_id.rs`

Headless (`//crates/wolf-core:tab_id`).

**Covers** — `TabId::random` giving distinct version-4 IDs with the variant bits set; `parse` round-tripping, taking either case and any version, and refusing each malformed form a lenient parser would take; serde using the display string and refusing a malformed one.

#### `tabpage_cwd.rs`

Spawns a real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`). One test.

**Covers** — that `cwd_for_tabpage` is a cheap `Snapshot.tab_cwds` read fed out-of-band by the `wolf_tab_cwds` notification, not a blocking `tab_cwd` RPC: while nvim is wedged, both a current and a non-current tabpage resolve correctly under `PROMPT_BOUND`.

**Gotchas** — The wedge is a finite `vim.uv.sleep` fed through the input pump, so the timing is inherently racy; widen `WEDGE_SLEEP_MS` or `PROMPT_BOUND` if flaky, never tighten them. Do not set `WOLF_RPC_TIMEOUT_MS` here — the point is that no RPC remains on this path.

#### `tabpages.rs`

Spawns a real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`).

**Covers** — the tabpage lifecycle: `create_tabpage` / `set_current_tabpage` / `close_tabpage` / `cwd_for_tabpage` / `current_tabpage` plus `Snapshot.current_tabpage`, per-tabpage `:tcd` cwd including a non-current read, the shared buffer list, handle stability across a renumber, and the keystone that window handles survive a tabpage switch. Also that `showtabline` holds at `0` — at one tabpage, and across the creation of a second, where Neovim's default would otherwise draw a tabline neither front-end paints and spend a grid row on it.

It also measures the tabpage scope of the snapshot maps, which is a property of nvim plus the captive `init.lua` rather than of any Rust type: `win_buffers` and `buffers` hold every window of the whole instance, while `windows` holds the current tabpage's alone. A front-end can therefore resolve a background tabpage's buffers by window handle with no RPC, which is what per-tab persistence rests on. The falsifier is `nvim_tabpage_list_wins(0)` in place of `nvim_list_wins()` in `wolf_setup_buffer_tracking`'s emit.

**Gotchas** — A switch does not churn grid ids: nvim emits `win_hide` for the leaving tabpage's windows rather than `win_close` / `grid_destroy`, and reuses both the grid id and the window handle on the way back. That is an observation about nvim rather than a contract, so assert on window-handle membership and `grid_for_win` round-trips, never on literal grid ids or map order. `win_hide` removes the window from `Snapshot.windows` but keeps its grid in `Snapshot.grids` and its entry in `Snapshot.win_buffers`.

#### `terminal_drawer.rs`

Real Neovim and the default shell, pinned to `/bin/sh`, in a pty (`//crates/wolf-core:terminal_drawer`, as `terminal_input`).

**Covers**

- `toggle_terminal` opening the drawer on a core session and leaving Neovim on it: the `is_drawer` window carries the session `drawer_terminal` names, a `DrawerOpen` intent names it, and the placeholder is `nofile`, `bufhidden=hide` and full width.
- With the drawer open and another window current, `toggle_terminal` making the same drawer window current with no new window, and a second toggle closing it with the session kept.
- Hiding keeping the session and reopening reusing it; the shell's exit closing the drawer and leaving no placeholder, so the next toggle starts a new shell.
- Split chords in the drawer doing nothing, and `<C-w>c` hiding it.
- The drawer's session surviving a Neovim kill and `restart_nvim`, and the next toggle showing it again.

**Gotchas** — A hidden placeholder shows in no window, so the exit case counts tagged buffers through `getbufinfo()`. The ignored-chord case waits `NEGATIVE_SETTLE`; widen it if it flakes.

#### `terminal_input.rs`

Real Neovim and real `/bin/sh` sessions in ptys (`//crates/wolf-core:terminal_input`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`, `medium`).

**Covers**

- The `<C-w>` router: `s` and `v` split with a new session in the new window; `c` and `q` close the pane beside another and keep it in a tabpage's last window; `h j k l` and the arrows emit `FocusDir` from the placeholder window and send nothing; any other key follows the held `^W`; a lone `<C-w>` is sent after `TERMINAL_PREFIX_TIMEOUT` and not before; a `meta` chord never arrives.
- Keys encoded from the program's modes, bracketed paste, mouse reports with tracking and Shift's bypass, a drag selecting without tracking, up to the last column of a grid a program's `DECCOLM` narrowed and past the pty's width in one it widened, the wheel's three routes and the snap back on typing, and focus reports under mode 1004.
- A router split starting in the origin shell's directory, and in an `OSC 7` report's directory when that exists.

**Gotchas**

- Most cases read bytes back through a `cat_command` session, so a key whose bytes have not shown after `NEGATIVE_SETTLE` was not sent. Widen that settle if a negative case flakes; never tighten it.

#### `terminal_lifecycle.rs`

Real Neovim and real `/bin/sh` sessions in ptys (`//crates/wolf-core:terminal_lifecycle`, as `terminal_input`).

**Covers**

- A shell's exit reported in `exited` while Neovim is blocked, then its pane closed and the session gone; in a tabpage's last window, an empty buffer in its place.
- `:close` of the placeholder window and `close_terminal` each hanging the shell up; `shutdown` returning only once every shell is reaped, one that ignores `SIGHUP` included.
- A session surviving a Neovim kill and `restart_nvim`, taking input while Neovim is `Dead`, and re-bound through `bind_terminal`.
- After a restart, `queue_bind_terminal` landing behind an `Open` queued before it, and queueing nothing for an id with no session.

**Gotchas**

- A pid is checked with `kill -0`, which succeeds on a zombie, so a pid that is gone was both killed and reaped.
- The exit case blocks Neovim for `WEDGE` with `vim.uv.sleep`, so the timing is racy: widen `WEDGE`, never tighten it.

#### `terminal_rescan.rs`

Real Neovim and a real `/bin/sh` session (`//crates/wolf-core:terminal_rescan`, as `terminal_input`). One test.

**Covers** — a file a session's shell creates reaching a live `FileSearch` only once `terminal_focus(id, false)` reports the pane losing focus, with the watcher off.

**Gotchas** — It is a binary of its own because `WOLF_FS_WATCH=0` is process-global, and it starts its session under `WATCH_ENV_LOCK` as `file_search_rescan.rs` does. The negative half waits `DEBOUNCE_SETTLE`; widen it if it flakes.

#### `terminal_session.rs`

Real Neovim and real `/bin/sh` sessions in ptys (`//crates/wolf-core:terminal_session`, as `terminal_input`).

**Covers**

- Output reaching the frame's cells and keys reaching the shell; a resize reaching both the frame and `stty size`; a resize to the size and cell size a session already has publishing no frame, while a change of the cell size alone still reaches the shell as `SIGWINCH`; a resize undoing the 132-column grid a program set with `ESC[?40h ESC[?3h` and reaching the pty that grid left behind; the shell's `TERM`, `COLORTERM`, `TERM_PROGRAM` and tabpage cwd, and its `SIGPIPE` at the default although core's process ignores it.
- Ids counting up and never reused, a missing program opening nothing, the placeholder's `win_buffers` binding and buffer options, and `pane_status` reporting the shell name.
- Typed `:terminal` and every shorter form down to `:te` each opening a session in the current window, never Neovim's own terminal.
- Row versions following the rows that change, a publish waking without bumping `seq`, publishes at least `TERMINAL_PUBLISH_INTERVAL` apart, a render hold deferring the publish until released or until `TERMINAL_RENDER_HOLD_MAX`, and the default, `ANSI` and cursor colours following the editor.

**Gotchas**

- The interactive shell echoes what it is typed, so a case looks for an expression's output (`$((6*7))`) the typed text does not contain.
- Compare paths after `canonicalize` or with `pwd -P`: macOS temp dirs sit behind the `/var` link.
- A plain `:hi` fires no `ColorScheme`, so the colour case runs `:doautocmd ColorScheme` to make `wolf_theme` emit again.

#### `terminal_tab_id.rs`

Real Neovim and real `/bin/sh` sessions in ptys (`//crates/wolf-core:terminal_tab_id`, as `terminal_input`).

**Covers** — `WolfCore::set_tab_id` reaching as `WOLF_TAB_ID` the shell of a pane session, of the drawer, and of a session started after a Neovim restart; a core with no ID removing an inherited value.

**Gotchas**

- The inherited decoy `WOLF_TAB_ID` is set once per binary, before any core starts, so no `setenv` races a neighbouring test's `getenv`. A shell that shows it proves core neither set nor removed the variable.
- The drawer's shell echoes what it is typed, so the typed line spells the end marker in two quoted halves, and only the output holds it whole.

#### `terminal_terminfo.rs`

Real Neovim and real `/bin/sh` sessions in ptys (`//crates/wolf-core:terminal_terminfo`, as `terminal_input`, plus `//bazel/ghostty-vt:ghostty_terminfo` as `data`).

**Covers**

- A core whose `terminfo_dir` holds the compiled entry giving its shell `TERM=xterm-ghostty` and that `TERMINFO` over inherited decoys, and `infocmp -x xterm-ghostty` there succeeding with `setrgbf`.
- A directory without the entry falling back to `xterm-256color` and leaving the inherited `TERMINFO` alone. A core with no directory at all is `terminal_session.rs`' case.

**Gotchas**

- The entry is staged in `WOLF_TEST_TERMINFO_DIR`: the target's `data` on macOS, the devShell's export of `wolfGhosttyVt`'s `share/terminfo` on Linux. The tests panic rather than skip when it does not resolve.
- `infocmp` is `/usr/bin/infocmp` on macOS, which Bazel's test `PATH` keeps, and the devShell's ncurses on Linux.
- The decoy `TERM` and `TERMINFO` are set once per binary, before any core starts, so no `setenv` races a neighbouring test's `getenv`.

#### `terminal_toast.rs`

Real Neovim and real `/bin/sh` sessions in ptys (`//crates/wolf-core:terminal_toast`, as `terminal_input`).

**Covers**

- A non-prompt toast dismissed by a key, text, a paste, a mouse press and a scroll sent to a session, by `toggle_terminal`, and by a `focus_win` into a terminal pane; a motion, a release and a `focus_win` into an editor pane leaving it up.
- A `confirm()` prompt surviving all of those inputs and the toggle.
- A dismissal by terminal input firing the wake without bumping `seq`, and the same input with no toast firing none.

**Gotchas**

- Dismissed means hidden and empty, still so after `NEGATIVE_SETTLE`, and `show_toast` first watches the toast for `CONTROL_SETTLE` so a toast that would have gone anyway cannot pass. Widen either settle if a case flakes; never tighten it.
- The wake case's input is a right-button press over an idle shell with tracking off, which publishes no frame by itself. If its no-toast leg fires a wake, choose another such input.
- The dismissal's wake is polled for, not read once, because it fires after the write guard drops and can trail the dismissed snapshot.
- The prompt case ends by sending `Esc` to Neovim, which aborts the dialog the queued toggle waits on, so the core can shut down.

#### `theme.rs`

Spawns a real Neovim (staged runfiles, wired `WOLF_NVIM_BIN`, `no-sandbox`), started with the plain repo `init.lua` so nothing defines the Wolf highlight groups at startup.

**Covers** — `Snapshot.theme` fed by the `wolf_theme` notification: the startup emit-once reporting all-`None`, runtime `:hi WolfCursor` / `:hi WolfTitlebar` values, a linked group resolving to its target's effective attributes, and `:hi clear` falling back to all-`None`.

**Gotchas** — A plain `:hi` does not fire `ColorScheme`, so every mutation must be followed by an explicit `:doautocmd ColorScheme`; this is required by design, not a test convenience.

#### `wolf_command.rs`

The real `wolf` binary, against a real `OpenListener` or a raw `UnixListener` that records what it is sent and scripts replies (`//crates/wolf-core:wolf_command`: `:wolf` as `data`, named by `WOLF_TEST_WOLF_BIN`, `no-sandbox`, `wolf_test_support`).

**Covers** — the invocation table and exit statuses of [§1](../../../specs/cli-and-file-open.md#1-the-command): `wolf` alone activating; a relative path resolved against the working directory; `WOLF_TAB_ID` sent when well-formed and dropped otherwise; each refused invocation exiting `2` before connecting; `--` ending the options; nothing listening and an over-long socket path exiting `2`; on Linux, nothing listening starting the `wolf-gnome` beside it once, by the launcher's rules; the wait outcomes mapped to `0`, `1` and `2`; a close or a refusal before `Taken` exiting `2`; and a wait against the real listener exiting with its `end`, or `1` dropped.

**Gotchas**

- The binary is Cargo's `CARGO_BIN_EXE_wolf`, else the Bazel runfile, resolved before the test binary enters its base dir, for `open_channel.rs`' socket-path reason. Every test runs a copy at `bin/wolf` in the base, since Cargo builds the real `wolf-gnome` beside `CARGO_BIN_EXE_wolf`; the launcher's test puts a fake one beside a copy of its own. Each `wolf` runs in its case's `work` dir with a relative `WOLF_STATE_DIR` and no inherited `WOLF_TAB_ID`.
- Every case sets `WOLF_STATE_DIR`, under which the macOS command never launches the app, so nothing listening exits `2` there too, never starting an installed Wolf.
- Exit `2` alone cannot show a refusal came before connecting, since a `wolf` that gets no answer exits `2` too, so the raw listener asserts that nobody connected.

#### `wolf_wait.rs`

`wolf --wait` end to end, [§6](../../../specs/cli-and-file-open.md#6-waiting): the real `wolf`, `OpenListener`, core and Neovim (`//crates/wolf-core:wolf_wait`: staged nvim runfiles, `WOLF_NVIM_BIN`, `no-sandbox`, `:wolf` as `WOLF_TEST_WOLF_BIN`).

**Covers** — exit `0` after `:q` on the waited split; `:wq`, `ZZ`, `ZQ` or Close Pane on the tab's last pane; `:bd`, `:bw`, and `:bd` beside the drawer, keeping the pane; and `:q` after a hide by `:e other`, still waiting with the toast. Exit `1` after `:cq` in the waited window, beside the drawer too, keeping Neovim, while `:cq` elsewhere quits it; on any tab close, Close Tab's included; on a crash or a stalled Neovim's restart; and for a path no buffer shows. Also a shown file waited on its buffer; a hung-up command leaving no toast and other waits alone; and `git commit` with `wolf --wait` as editor, committing the typed message, or nothing after `:cq`.

**Gotchas**

- Each test is the front-end: `drain_taken`, `InputEvent::Open`, then `wait_on`. A case closing the last pane shuts the core down once `CloseTab` drains, so the `0` must arrive first.
- It enters a kept, canonical base dir and runs a copy of `wolf` at `bin/wolf`, for `wolf_command.rs`' reasons, each state dir relative to it.
- `git` comes from `PATH`, the system's on macOS and the dev shell's on Linux, without system or global config.

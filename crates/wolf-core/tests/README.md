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

It re-exports the helpers wolf-core's, wolf-ffi's and wolf-gnome's tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) owns their rules: the nvim, `init.lua` and runfile resolution, including why a relative `WOLF_NVIM_BIN` is not trusted; the temp cwd and the hermetic `WOLF_STATE_DIR`; `config` and `config_in`; `FlushWaiter` and its waits; `start_core_sized`; the terminal-session helpers; and `deescape`. `require_nvim_bin()` is the one used here, since these test bodies handle no skip.

A file with `mod common;` never defines a name the module defines or re-exports, and a helper with another contract takes another name; [`shared-helpers`](../../../tools/lint/README.md#shared_helpers) fails it.

Its own helpers:

- `poll_until(waiter, desc, observe, done) -> T` re-runs `observe` every `POLL_INTERVAL`, draining `waiter`, until `done` accepts what it returned, and returns that value. It panics with `desc` and the last value after `FLUSH_TIMEOUT`.
- `temp_md`, `temp_md_path`, `start_core_at`, `start_core_recording`, and the input constructors.
- `start_core_with_disk_conflict()` returns a core whose current `note.txt` holds an unsaved edit while its file on disk changed under a future mtime, so Neovim's next check finds both sides changed with no sleep. It raises `updatetime` so `CursorHold`'s `:checktime` cannot find the conflict first, and calls no blocking query, for `nvim_liveness.rs`.
- `start_core_with_temp_md[_sized]` opens a temp `.md` and returns once `FlushWaiter::wait_for_open` sees it current and drawn. It panics naming the file after `FLUSH_TIMEOUT`.
- `short_tempdir()` returns an owned, canonical temp dir under the first of the OS temp dir and `/tmp` that is writable and at most `SHORT_TEMP_ROOT_MAX` bytes canonical. A swap-bearing fixture placed in it must keep its name within `SHORT_FIXTURE_NAME_MAX`; `SWAP_NAME_MAX` mirrors init.lua's constant.
- Terminal extras over the shared session helpers: `interactive_sh` and `cat_command` build `/bin/sh` commands. `cat_command(prelude)` prints `prelude`, makes its tty raw without echo, prints `CAT_READY` and becomes `cat -v`, so `cat_output` shows each byte the session was sent. `open_cat`, `run_line`, `term_key`, `term_ctrl` and `settle_for` drive a session; `win_terminal`, `terminal_windows`, `active_window` and `grid_of_win` read the bindings in `win_buffers`; `wait_for_pid`, `pid_alive` and `wait_for_pid_gone` follow a shell's process.
- `ex_command` types `:{cmd}<CR>` as keystrokes, so the command goes through `init.lua`'s command-line routing: `:q` and `:qa!` are Wolf's quits, which close a pane or notify `close_tab` and leave Neovim running, and a native quit is a typed `lua vim.cmd('qa!')` ([why](../../../runtime/nvim/README.md#decisions)).
- `self_sigkill` crashes nvim from its own `:lua` line, so what the command line shows afterwards is not pinned: a dying nvim's last frames may be lost ([why](../../../notes/wolf-core-decisions.md#threading-and-locking)).
- `probe_values` evaluates expressions inside the live nvim by having it `writefile` them to a probe path and polling that file — the eval channel for a core that exposes no eval RPC. Its timeout names the active window and its `win_buffers` entry.
- `shipped_en_spell_file(core)` returns the live nvim's `$VIMRUNTIME/spell/en.utf-8.spl`, the only `.spl` the pinned Neovim ships, which a test copies as another language's spell file. It panics naming the path when the file is missing.
- `thread_names()` returns the name of every thread of the process, from `/proc/self/task` on Linux and `proc_pidinfo` on macOS, where an unnamed thread's name is empty.
- The browser preview's loopback HTTP client. `http_request` sends a `GET` with a chosen `Host` or none, `http_get` with the server's `own_host`, and returns an `HttpResponse`, which has no `Debug`, so that a failure message quotes its `summary()` rather than a page whose head inlines about 1 MB of fonts. `loopback_connect` returns `None` only for a refused connection, and a connection it makes counts as the server's activity. `port_from_url`, `path_from_url`, `prefix_from_url` and `wait_for_markdown_active` go with it.

**Gotchas**

- The open helper takes its `seq` baseline after a blocking `current_tabpage()`, because nvim flushes what it has drawn before it answers. A fixture with a blank first line gets no row-0 text check, because an empty file draws exactly like the startup buffer.
- The open helper fences off no later frame, and a late treesitter redraw can satisfy any later single `wait_for_flush`. So a state a test's own input produces, or one that arrives out of band (`wolf_buffers`, `wolf_current_file`, `wolf_markdown_cursor`, `wolf_theme`, `wolf_cwd`) or across several flushes, is read with `poll_until`, never once after one `wait_for_flush`. `observe` returns owned values, because a snapshot guard held across a blocking core call, the drain or the sleep stalls the redraw handler and the input pump.
- A fixture that needs a swap file must sit under `short_tempdir()`. Under a deep `TMPDIR` its path passes `SWAP_NAME_MAX`, where Wolf gives it no swap ([runtime/nvim](../../../runtime/nvim/README.md#decisions)). It panics, listing each refused root, rather than skipping.
- `SHORT_TEMP_ROOT_MAX` is deliberately derived from `SWAP_NAME_MAX`, not a small fixed cap. A sandboxed Bazel worker can deny `/tmp` while its deep `TEST_TMPDIR` still leaves room, so a small cap would refuse both roots and always panic.

## Conventions

These hold for every file below, and an entry repeats none of them.

- A settle, wedge or bound constant is widened, never tightened, when its case flakes: tightening it makes a false pass likelier, or brings back the race the case pins.
- Temp paths are canonicalized, or compared through `pwd -P`, because macOS `/tmp` and `/var` are symlinks.
- The startup buffer is a named `<cwd>/Untitled.md`. Reaching `[No Name]` needs a raw typed `:enew`, since `InputEvent::NewBuffer` names its buffer, and history depths and buffer counts are asserted relative to the startup buffer.
- A case that sets process-global state, such as `WOLF_STATE_DIR`, `WOLF_FS_WATCH`, `WOLF_SEARCH_*`, `WOLF_RPC_TIMEOUT_MS`, `WOLF_START_TIMEOUT_MS`, `WOLF_BROWSER_PREVIEW_IDLE_MS`, `WOLF_RG_BIN`, `SIGPIPE`, the descriptor limit or a global `tracing` subscriber, holds its file's lock or owns its binary, because libtest runs a binary's tests on parallel threads.
- Cases assert membership, counts and round trips such as `grid_for_win`, never literal window or grid handles or map order.
- A plain `:hi` fires no `ColorScheme`, so a case follows it with `:doautocmd ColorScheme`.
- A missing premise or staged tool panics rather than skipping. `search.rs`'s `rg_bin_or_skip` is the exception.

## Files

#### `common/mod.rs`

Purpose: not a test, but the shared harness; see [The shared harness](#the-shared-harness--commonmodrs).

#### `app_state_model.rs`

Headless; serde only, no files.

**Covers** — the serde shapes of [the state model](../../../specs/application-state.md#2-the-state-model): the spec's example round-trips and parses as meant, and each field is written always, only when set, or only when `true`, as the spec gives it.

#### `app_state_rebuild.rs`

Real Neovim.

**Covers**

- `restored_tab` and `tab_rebuild_spec` through `WolfCore::rebuild_layout`: a missing file rebuilds as the inherited `Untitled.md` with its zoom dropped, and a saved cursor and top line restore, clamped past the end of the file.
- `WolfCore::window_cursor` reading a window other than the current one, and `None` for an unknown window and for `0`.
- `WolfCore::set_window_cursor` bringing back a saved view after a `resize_grid` re-scrolls a leaf that is not current.

#### `app_state_rules.rs`

Headless; real temp files for the existence checks.

**Covers**

- `project_tab` and `project_states`: [the three branches](../../../specs/application-state.md#which-tab-becomes-a-directorys-project-state), an active tab anywhere beating a recent one in a front window, unlisted tabs ranking after listed ones, and `""` choosing nothing.
- `restored_tab`'s pane, zoom and focus rules, and the document `tab_rebuild_spec` renders: leaves numbered depth-first as a `PaneRef` counts them, a non-finite weight rendered as `0.0`, and a path holding `"`, `\` and a newline kept byte for byte.

#### `app_state_store.rs`

Headless; real SQLite files in tempdirs.

**Covers**

- `AppStateStore` against [§1](../../../specs/application-state.md#1-storage), [§4](../../../specs/application-state.md#4-saving) and [§5](../../../specs/application-state.md#5-restoring-at-launch): the round trip, an unchanged tree writing nothing, a burst writing once, `flush`, `PROJECT_STATE_LIMIT` eviction, the chosen tab and frame, each newer table left alone while the other is used, and a write's single transaction.
- A failed write retried by the next identical submit.
- Numbers that are not finite saved finite, read back and not rewritten on resubmit.
- A window that does not parse skipped while the others are read.
- The older-version migration is the in-source `db.rs` tests', in `//crates/wolf-core:wolf_core_lib_test`.

#### `appearance.rs`

Real Neovim.

**Covers** — `WolfCore::set_background(dark)` flipping nvim's global `&background` both ways from its `dark` launch value, read through a `WolfCursor` marker the live value picks, since core exposes no eval.

#### `autoread.rs`

Real Neovim.

**Covers**

- init.lua's `WolfAutoRead` augroup: a file rewritten on disk reloads into an unmodified buffer, and a buffer holding unsaved edits is never clobbered.
- Two cores on one cwd, as two macOS tabs on one folder: a save in one reloads in the other after its focus trigger, with `CursorHold` held off.

**Gotchas** — Its reload poll holds no snapshot guard across `drain()` or a sleep, as [the harness](#the-shared-harness--commonmodrs) requires.

#### `browser_preview.rs`

Real Neovim and a real loopback TCP socket.

**Covers** — the loopback HTTP server behind `WolfCore::open_in_browser`: each route its module doc lists, under the URL's prefix; `403` for a foreign, `localhost` or missing `Host`; `404` for a path without the prefix, with a dot segment in the request or through a symlink, or of a type the server does not serve; the policy header on every framed response; the pinned buffer alone when there is no root; server and URL reuse; and the empty URL for a non-markdown buffer. The pinned and a linked page share `render_html`'s head, policy included, and the served reload script's SHA-256 is the policy's one `script-src` source, computed by a test-local SHA-256 that known-answer vectors pin.

#### `browser_preview_backoff.rs`

Real Neovim and a real loopback TCP socket, in a binary of its own because it fills the process's descriptor table and installs a global `tracing` subscriber.

**Covers** — the preview server's accept loop under a full descriptor table: at least one failed accept, no more than `ACCEPT_BACKOFF` allows over the interval, and the page served again once the table frees.

**Gotchas** — macOS drops a connection whose accept finds the table full, so only Linux can show a spin.

#### `browser_preview_idle.rs`

Real Neovim and a real loopback TCP socket, in a binary of its own because it sets the process-global `WOLF_BROWSER_PREVIEW_IDLE_MS`.

**Covers** — the preview server's idle stop: a re-point renews the period, the port refuses once a period passes with no connection, and the next `open_in_browser` serves from a fresh server under another prefix.

**Gotchas** — Every connection the server accepts renews its period, a bare probe's included, so the case waits out the period without connecting and then connects once. Polling for the refusal would keep the server alive.

#### `buffer_rank.rs`

Headless.

**Covers** — `rank_buffers`: `lastused`-descending order with the current buffer first, the `bufnr` tie-break, the query filter keeping MRU order, `max`, and the cwd-relative, absolute and `[No Name]` display.

#### `close_waiting.rs`

Real Neovim; no `WOLF_RPC_TIMEOUT_MS`, so a call Neovim holds back costs `RPC_TIMEOUT_DEFAULT`.

**Covers** — the close checks while Neovim waits on the user, after `<C-w>`, after a count and at `:write`'s overwrite prompt, including a check queued behind the `Save` while its `BufWritePre` sleeps, before the question shows: `request_close_tab` and `request_unsaved` answer `Waiting`, `window_cursor` `None` and `show_unsaved` `false`, each within `RETURN_BOUND`, with liveness still `Alive`; once the wait is answered nothing is queued to close, and Neovim answers the checks again.

**Gotchas** — The prompt case pins the prompt-mode half of the wait rule, which `blocking` alone misses ([why](../../../notes/wolf-core-decisions.md#threading-and-locking)).

#### `cmdline_pum.rs`

Real Neovim.

**Covers** — the `ext_cmdline` and `ext_popupmenu` folds: a typed `:e Fi` in `Snapshot.cmdline`, `<Tab>` filling `Snapshot.pum` with the prefix-matching files alone, `<Esc>` tearing both down, and `cmdline.pos` as a byte offset.

**Gotchas** — Completion words can arrive shell-escaped (`File\ A.md`), so assertions compare through `deescape`.

#### `command_mru.rs`

Headless; real SQLite in a tempdir.

**Covers** — `CommandMru` and `COMMAND_MRU_LIMIT`: eager creation of `wolf.sqlite`, newest-first order, a re-record moving to the front, rows pruned past the cap across a re-open, and silent self-heal over a garbage file or a `command_mru` table with no `schema` row.

#### `commands.rs`

Real Neovim; the `COMMAND_SPECS` registry tests at the bottom start no core.

**Covers**

- The command channel's two faces, `:Wolf<Pascal>` and `require('wolf').<snake>()`, each enqueueing its `Command`; the `:q`/`:q!`/`:wq`/`:qa`/`:qa!`/`:wqa` overrides draining `CloseTab`, `:q!` when only its own buffer is modified; `ZZ` and `ZQ` closing the last pane's tab with Neovim alive; and the registry's invariants.
- The quits' tab-wide refusals, E37 for the current buffer and E162 for any other, and that no quit notifies `CloseWindow`.
- `:wq` on a file made read-only after it opened showing the write's `E505` in the toast and draining no `CloseTab`.
- `request_close_tab()`, `request_unsaved()` and `show_unsaved()` over each answer, `NoAnswer` from a killed Neovim included.
- `InputEvent::ClosePane` closing a split, and draining `CloseTab` on the tab's last pane.

**Gotchas** — Core never acts on a drained command, so typing `:WolfQuitApplication` or `:qa` destroys nothing.

#### `copy_paste.rs`

Real Neovim.

**Covers** — `Snapshot::is_visual_mode` across `v`, `V`, `<C-v>` and `<Esc>`; `WolfCore::copy_visual_selection` returning the selection, and `None` outside visual mode; and `WolfCore::paste` landing text on the active grid.

#### `current_file.rs`

Real Neovim.

**Covers** — `Snapshot.current_file` set by `InputEvent::Open` and by a typed `:e <path>`, moving on a second open, and `None` for an unnamed buffer.

#### `db.rs`

Headless; real SQLite files in tempdirs.

**Covers**

- The cache half of [the storage rules](../../../specs/application-state.md#1-storage): a `schema` row per table, a cache table at another version recreated while the others keep their rows, a file that is not a database replaced, a store left on a deleted `wolf.sqlite` writing to the file the path names, the legacy files removed with nothing imported, and concurrent opens of every store losing no row.
- [Private state](../../../notes/wolf-core-decisions.md#private-state): a new state directory `0700`, a new `wolf.sqlite` and its sidecars `0600`, and existing `0644` ones narrowed to `0600` on the same inode.
- The busy-database rule is in [`mru.rs`](#mrurs), and each store's table with no `schema` row is in its own file. The heal guard is the in-source `db.rs` tests', in `//crates/wolf-core:wolf_core_lib_test`.

**Gotchas** — The not-a-database fixture writes a garbage `-shm` and no `-wal`. A garbage `-wal` makes SQLite delete both sidecars itself when the failing connection closes, which hides whether the heal deleted them; the `-shm` is checked by inode against a hard-linked witness.

#### `descriptor_limit.rs`

Real Neovim, in a binary of its own because it lowers the soft `RLIMIT_NOFILE` before its core starts, and `start` raises it once per process.

**Covers** — `start` raising a soft limit as low as the one launchd gives a macOS app.

#### `drawer_last_pane.rs`

Real Neovim and the default shell, pinned to `/bin/sh`, in the drawer's pty; `size = "medium"`.

**Covers** — the tab's last pane beside the drawer, which [`wolf_setup_layout`](../../../runtime/nvim/README.md#wolf_setup_layoutchan) defines with the drawer not counting, and what a typed `|` line runs after a quit or close:

- `:bd` and `:bw` in the only editor window keeping it, on the file shown before or a new unnamed buffer, and refusing a modified buffer with `E89`.
- `:q`, `:wq`, `:x`, `ZZ`, `ZQ` and `InputEvent::ClosePane` draining `CloseTab`.
- `:close`, `:hide`, `:wincmd c`, `<C-w>c` and `<C-w>q` refused, and `:close`, `:hide` and `:wincmd c` or `q` followed by `| e other.md` opening nothing.
- `<C-w>q` and `ClosePane` on the drawer closing only the drawer, its session live.
- With no drawer, on one of two editor windows: `:close | e other.md` closing it and opening `other.md`, and `:q | …` on a modified buffer under `'nohidden'` refused with `E37` and skipping the rest.
- A lone terminal pane's shell exiting keeping the pane, on an empty buffer, and the tab.

#### `editorconfig.rs`

Real Neovim.

**Covers** — a project `.editorconfig` setting `trim_trailing_whitespace` and `spelling_language = de`: a Markdown save keeping its two-space hard break, for an opened file and a new untitled buffer; a text file still trimmed on save; and `'spelllang'` taking `de` over `WolfSpell`'s `en` on both paths.

**Gotchas**

- Each test first installs a copy of the shipped `en.utf-8.spl` as `de` in the durable spell dir, through a temp file and a rename since the binary's tests share it, so no download prompt takes the keys a test types.
- A kept hard break is asserted only once `b:editorconfig` holds the trim property, so it cannot pass with EditorConfig off.

#### `empty_state_cwd.rs`

Real Neovim.

**Covers** — the startup `wolf_cwd` emit never recording the launch directory into the folder MRU, while a later `:cd` lands at rank 0, through `WolfCore::recent_dirs()` and the physical `wolf.sqlite`.

#### `ex_interception.rs`

Real Neovim; `size = "medium"`.

**Covers** — `init.lua`'s command-line routing, each form typed as keys:

- Each quit spelling, `:qu`, `:exi`, `:wqal`, `:conf q` and `:w|q` among them, closing a clean last pane through `CloseTab` with Neovim alive.
- Each refusing on a last pane beside a hidden modified buffer with E162 naming it, `:q!`, `:wq!` and `ZQ` included, and keeping that buffer and the current one.
- `<C-w><C-q>`, `:wincmd q` and Visual `<C-w>q` refused on the last pane.
- The split commands and chords reporting a `Split` for the window they made, with their file in it, `:tab` dropped and `:vnew` and `<C-w>n` empty.

#### `file_open_pane.rs`

Headless.

**Covers** — `choose_pane`'s rules of [§5.2](../../../specs/cli-and-file-open.md#52-choosing-the-pane), table-tested over hand-built `TabContent` with every expected `PaneChoice` written out: each rule and its tie-breaks, a zoom undone first, and malformed weights counting as equal shares.

#### `file_open_project.rs`

Headless, with real files and the real `git` binary; `no-sandbox`, for `git`.

**Covers** — `OpenTarget::of` deciding directory or file, and keeping a missing path as written below its nearest existing directory. `project_directory` over repositories `git` builds: a plain one, an open directory inside or above the root, a submodule resolving to its open superproject, a linked worktree never resolving past its main checkout, and a file outside any repository.

#### `file_search.rs`

Real Neovim, a real filesystem and the real `git` binary.

**Covers** — `WolfCore::start_file_search` and the `FileSearch` session: which entries the traversal yields, the `.gitignore`, `.git/` and `.wolf/` exclusions, the synchronous MRU seed, `cancel`, and the root and the seed following nvim's live cwd. The traversal caps are [`file_search_bounds.rs`](#file_search_boundsrs)'.

#### `file_search_bounds.rs`

Real Neovim.

**Covers** — the entry cap and the wall-clock budget each ending a walk `complete` and `truncated`, while `WOLF_SEARCH_MAX_DEPTH` prunes silently, so the depth case asserts the absence of a too-deep file.

#### `file_search_rescan.rs`

Real Neovim.

**Covers**

- Rescans of a live `FileSearch` from each nvim trigger alone, with the watcher off: a written file appearing, a deleted one staying gone despite the MRU seed, `:saveas` listing both names, `:w` of a listed file moving nothing, and a burst converging. The refocus-edge cases drive a `:silent !rm`, a `set_ui_focus` loss and gain, and the drawer's `terminal_focus(id, false)`.
- With the watcher on and changes made through `std::fs` alone: a create, a delete, a rename into an ignored directory and a `.gitignore` edit, while ignored churn and a modify of a listed file bump no `version`.

#### `gtk_titlebar_style.rs`

Headless; `tempfile` dirs passed to `load_or_create`.

**Covers** — the `gtk-titlebar-style` key by table: absent and `tabs` parse to `Tabs`, `native` to `Native`, each keeping the file's font settings, and an invalid value falls the whole section back to the defaults and leaves the file byte-identical. An absent file gets a defaults file carrying `gtk-titlebar-style: tabs`.

#### `input_keys.rs`

Real Neovim for the cursor, mode and Insert key cases; the `key_to_notation` cases need none.

**Covers** — cursor advance and insert-mode `ModeInfo` selection against a live nvim, `Key::Insert` reaching Neovim as `<Insert>` and entering insert then Replace mode, and `key_to_notation` for special keys, function keys and the modifier order.

#### `layout_intents.rs`

Real Neovim.

**Covers** — the layout intent channel with the init.lua overrides installed: the `<C-w>` chords and the typed Ex commands emitting `Split` and `FocusDir`, `focus_win` moving `active_win` and `current_file`, `<C-w>c` on the last window doing nothing, and `:q`, `ZZ` and `ZQ` among several panes closing only the current one.

**Gotchas** — Focus is a pure intent, so `<C-w>l` must leave nvim's focus and `active_win` unchanged, which only the `SETTLE` delay makes meaningful.

#### `library_licenses.rs`

Headless; the registry is compiled-in data.

**Covers**

- Every `LIBRARY_LICENSES` row has non-empty fields and a text above a size floor, carrying its own library's copyright phrase and no other row's.
- `LIBRARY_LICENSE_NOTICES` names every library and licence, carries every phrase, keeps registry order, and follows every text with a newline.

#### `many_cores.rs`

Real Neovim and the real pinned `rg`, `//bazel/rg:rg_tree` staged as `data`, in a binary of its own because it counts every thread, descriptor and child process of the process.

**Covers** — `CORES` cores, each edited, saved, searched both ways and given a terminal shell, all live, then shut down in a mixed order; the three counts returning to at most a baseline. Linux reads `/proc`, macOS `proc_pidinfo` and `proc_listchildpids`, and both count a zombie.

**Gotchas**

- The baseline follows a warm-up core, because some resources live on once a first core creates them.
- Unjoined threads end after `shutdown` returns, so the final reading polls up to `SETTLE_TIMEOUT`. A macOS baseline thread can end during a failing run's wait, so a per-core thread leak can read a few below a multiple of `CORES`.
- Each live count must be at least `CORES` above the baseline, or the reader misses this process.
- It prints per-core costs uncaptured, even on a pass; under Bazel, `--test_output=all` shows them.

#### `markdown_cursor.rs`

Real Neovim.

**Covers** — `Snapshot.markdown_cursors`: the 1-based line and 0-based character column, `charcol`'s past-end value in insert mode, an entry on buffer enter with no motion, independence from `markdown_ticks`, the filetype, preview-scratch and window-type guards, and the source-bufnr key the FFI join depends on.

**Gotchas** — The startup `Untitled.md` is reported too, so a case resolves its file's bufnr from `Snapshot.win_buffers` rather than assuming a single key.

#### `markdown_render.rs`

Headless; no filesystem.

**Covers**

- The preview render surface (`render_html`, `render_html_with_highlights`, `code_blocks`, `theme_css`): `wl-{L}-{C}` anchor placement in both tiers and its exclusions, MathML with inlined fonts, the dark and light palettes, every font notice before `<body>`, and a sweep putting every vertical dimension in `base.css` on the baseline grid.
- The content security policy: a document of script, handler, meta refresh, form and `\text{}` payloads renders with the policy's exact directives first in its head and its raw HTML in the body, and that head is byte-identical to a plain document's.
- Per-rule pins the sweep cannot make: inline `code`'s zero leading, `pre code`'s transparent background, and each heading level's margins.

**Gotchas** — A per-rule assertion names `body.wolf-markdown code` in full: a bare `code` also matches the `pre code` rule, so a declaration moved onto that rule alone stays green.

#### `messages.rs`

Real Neovim.

**Covers** — the `ext_messages` fold into `Snapshot.toast`: `nvim_echo`, `:messages` and `WolfCore::echo_error` filling it, a message replacing the last, `search_count` suppressed, the next key clearing the toast, and a `confirm` prompt kept until answered and never brought back.

#### `modelines.rs`

Real Neovim; cwds from `short_tempdir()`, so each fixture has a swap file.

**Covers** — a file whose last line is a real modeline keeping its swap file and an empty `'buftype'`, opened and restored by `rebuild_layout`, and prose shaped like a modeline, `ex: buy milk`, opening a split through `open_split_left`.

#### `mru.rs`

Headless; real SQLite in a tempdir.

**Covers**

- `MruStore`: `record` and `recent` scoped by directory, most recent first, re-recording upserting, a deleted file pruned from the database, and `MRU_LIMIT`.
- The recreate policy both ways: a second, concurrent or lock-losing open keeping every row readable, while a garbage file is rebuilt and a `file_mru` table with no `schema` row is dropped.

**Gotchas** — The contention cases use real threads, a real barrier, and second `rusqlite` connections holding real locks, never injected failures. The lock-losing case first converts the database back to rollback-journal mode, because `BEGIN EXCLUSIVE` does not block a reader in `WAL` mode.

#### `mru_open_records.rs`

Real Neovim.

**Covers** — an `InputEvent::Open` recorded into the MRU by the input pump, and after a `:cd` scoped to nvim's live cwd.

**Gotchas** — The record can land after the open's redraw flush, so a case polls `wait_for_mru_contains`.

#### `nav_history.rs`

Headless; pure path math, no filesystem.

**Covers** — the `nav_history` model: the per-pane stack and cursor, feedback-loop suppression through `expected`, the repeat filter, `menu_rows` and its single checkmark, and the `disambiguate` labels.

#### `nav_history_live.rs`

Real Neovim.

**Covers**

- The nav-history path end to end: the `wolf_buffers` emit, the fold over `win_buffers` and previews, the `win_close` prune, and the `WolfCore::history_*` moves.
- Which input records an entry, measured: `InputEvent::Open` and `SwitchBuffer` do, `OpenAt` only for another file, and `Chdir` never.

**Gotchas** — A `preview_file` that returns `0` names its cause from core's captured warnings. A `Timeout` after a relink with no `sync` is [the writeback stall](../../../notes/gates.sh.md#linux-gates).

#### `nvim_liveness.rs`

Real Neovim.

**Covers**

- A self-SIGKILL flipping `liveness()` to `Dead`, a wedged event loop escalating to `NotResponding`, and an answered RPC clearing back to `Alive`, each with a wake.
- The pump's own stall marking and clearing, and a `Save` held open by `:write`'s prompt staying `Alive` across many budgets.
- `liveness::clear_not_responding`, headless with a counting wake.

**Gotchas** — The two pump cases call no blocking query, its probe included: one would clear the stall itself, so the polls would pass without the pump.

#### `nvim_restart.rs`

Real Neovim.

**Covers**

- `restart_nvim()` from `Dead` respawning with none of the pre-crash files, and the mirror captured before it driving the reopen; on a live core it is `Ok(false)`.
- A scripted Neovim terminal is in neither half of the mirror ([why](../../../runtime/nvim/README.md#wolf_setup_open_fileschan)).
- Typing queued before the handle swap never reaching the fresh nvim, while a queued resize does; no window, command line, intent or history of the dead nvim surviving; and `seq` never going back.
- Each death mode seen and restarted on one core, a death releasing a waiting call, and a sibling core left alone.
- `may_auto_restart` allowing exactly `AUTO_RESTART_LIMIT` automatic restarts of a Neovim killed after each respawn, after no-op restarts of the live core that count for nothing, then refusing the same death when asked again while the user's `restart_nvim` still respawns it.

**Gotchas**

- The Tier-1 set includes the unsaved startup `Untitled.md`, whose `:e` reopen recovers its edits from swap.
- The queued-typing case holds a `SnapshotReadGuard` across the restart, parking the pump so the keys straddle the swap; unstalled, it cannot fail.

#### `open_channel.rs`

Headless; real Unix-domain sockets, so `no-sandbox`.

**Covers** — [§2](../../../specs/cli-and-file-open.md#2-the-channel) on both sides: the socket path limit, requests taken in arrival order with a wake, each refusal the listener makes, a stalled client holding up no other, a stale socket replaced while a live one is left alone, the socket's mode, a `0755` state directory made `0700` by `bind`, `connect_or_launch`'s retry and timeout, and a wait answering with its `end`, or `1` when dropped.

**Gotchas** — Bazel's test `TMPDIR` inside the macOS gate is too long for any absolute socket path, so a new case takes its dir from `fresh_state` or `dir_of_len`, never from `TMPDIR`.

#### `open_channel_backoff.rs`

Headless; real Unix-domain sockets, so `no-sandbox`. It owns its binary for the reasons [`browser_preview_backoff.rs`](#browser_preview_backoffrs) does.

**Covers** — the open listener's accept loop under a full descriptor table, as `browser_preview_backoff.rs` covers the preview server's, and a request taken once the table frees.

**Gotchas** — Only Linux can show a spin, as there. Its socket path is relative to a short temp dir, for the reason [`open_channel.rs`](#open_channelrs) gives.

#### `palette_rank.rs`

Headless.

**Covers** — palette assembly and ranking: the kind, label, `mru_key` and payload of static, switch-window and open-recent rows, the empty-cwd "Untitled" window, the query filter, MRU float, and `max`.

**Gotchas** — `STATIC_COMMAND_COUNT` is `COMMAND_SPECS.len() - 1`, which holds because the palette excludes only its own invoking command. A second exclusion fails the tests that use it, while a new command needs no edit here.

#### `pane_buffers.rs`

Real Neovim.

**Covers** — the per-window buffer paths `wolf_buffers` feeds, and `WolfCore::pane_status(grid)` joining grid to window to buffer: distinct filenames across splits, unnamed and preview panes kept out of the map, and closed windows dropping out.

#### `pane_status_unit.rs`

Headless.

**Covers** — the statusbar strings: the cwd-relative remainder, the `~` form, absolute passthrough, `[No Name]`, cwd over home, and `path == cwd` and `path == home`, neither of which may collapse to an empty string.

#### `parsers_user.rs`

Real Neovim and the vendored nvim-treesitter and parsers trees, staged as `data`.

**Covers** — the durable `:TSInstall` target: core creates `<state_dir>/parsers_user` and exports `WOLF_PARSERS_USER_DIR`, and init.lua registers `:TSInstall`, puts the user dir on `runtimepath` ahead of the bundled parsers, and points nvim-treesitter's `install_dir` at it.

**Gotchas** — `get_install_dir('parser')` mkdirs its target and appends to the runtimepath itself, so the on-disk and runtimepath assertions run before that probe.

#### `path_commands.rs`

Real Neovim.

**Covers**

- Every Ex command core or `init.lua` runs on a path reaching exactly the named path and running nothing, for names holding a backtick pair, a newline, a relative leading `+`, `$`, a space, `%`, `#`, `|` and `!`.
- The callers: core's `Open`, `OpenAt`, `SaveAs`, `SaveBufferAs` and `Chdir`; `wolf_create_tabpage`; `wolf_rebuild_layout`; the stale-bufnr `:edit` fallbacks of `wolf_edit_source` and `wolf_edit_in_other`; and `wolf_open_split_left`.
- A failed `Chdir` showing its `E344` as a toast, and `create_tabpage` into a missing directory keeping the tab.

**Gotchas** — The backtick, newline and leading-`+` names are payloads: a form that builds Ex text from one of them runs `./x.md`, an executable in the core's working directory that creates a marker file, and the other names misread as another path. The backtick case comes first, so a form whose escape misses backticks fails the marker check.

#### `private_state.rs`

Real Neovim, in a binary of its own because it widens the hermetic state directory before its only core starts.

**Covers** — [private state](../../../notes/wolf-core-decisions.md#private-state) at a core start: the state directory, the swap root, the spell and backup directories widened to `0755` beforehand tightened to `0700`, and the project's swap directory, `runtime_user` and `parsers_user` created `0700`. It first asserts that the umask leaves a new directory's group or other bits set, without which the created cases prove nothing.

#### `prompt_input.rs`

Real Neovim.

**Covers** — the key answering a Neovim prompt reaching Neovim while the [pump](../src/README.md#pumprs)'s call that raised it is unanswered: `:write`'s y/n after `Save`, W12's `L` and `O` after a refocus, `L` passing a paste held ahead of it, the key completing a `<C-w>` chord, and ordering guards for typing behind a busy call and behind a call that runs `:sleep`, which answers the probe as not waiting.

**Gotchas** — If an answering key waits behind its call, the poll for its effect runs out `FLUSH_TIMEOUT` and panics, so each answer is sent only once its prompt shows.

#### `query_order.rs`

Real Neovim.

**Covers** — a blocking query called right after `send_input`, with no poll between, seeing what the input did: Copy after a selection key, Preview after a focus move, `request_unsaved` after an edit, and Back after a key, which must edit the buffer it was typed in.

#### `rank_bounded.rs`

Headless.

**Covers** — one property across every case: `rank_matches_top_n(query, entries, n)` equals `rank_matches(query, entries).take(n)`.

**Gotchas** — A case compares against `rank_matches(..).take(n)` through the file's helpers, never a hand-derived order, and a useful one picks an `n` that cuts through a scoring tie.

#### `rebuild_layout.rs`

Real Neovim.

**Covers**

- `WolfCore::rebuild_layout(spec_json)` realizing `tab_rebuild_spec`'s document: one distinct handle per leaf in depth-first order, each bound to its buffer, across nested splits, lone and empty-path leaves, and preview leaves reopened as previews.
- `rebuild_reports_every_leaf_window_on_return`: when the rebuild returns, `win_buffers` already reports every returned window with its leaf's file.
- A terminal leaf's session, bound into its window and started in the leaf's directory, else the tabpage cwd.
- `rebuild_ends_on_the_zoomed_leaf` and `rebuild_ends_on_the_focused_leaf`: `active_win` on return is the zoomed leaf's window, else the focused leaf's, else the last leaf's.

**Gotchas** — The reporting, zoom and focus tests read the snapshot once, with no poll and no flush wait, because that instant is what a launch-time state commit sees. A poll would pass without the `wolf_barrier` guarantee they pin.

#### `recent_dirs.rs`

Headless; real SQLite in a tempdir.

**Covers** — `RecentDirs`: eager creation of `wolf.sqlite`, newest-first order, move-to-top on re-record, rows pruned past `RECENT_DIRS_LIMIT` as a second store on the same dir reads them, silent self-heal over a garbage file or a `folder_mru` table with no `schema` row, and the `disabled()` store.

#### `recent_dirs_launch.rs`

Real Neovim.

**Covers** — `WolfCore::record_recent_dir`, Open Folder's record: a core launched in `A` leaves `A` unrecorded, and recording `A/sub/..` puts canonical `A` on top, through `recent_dirs()` and a fresh `RecentDirs::open(state_dir)`.

#### `recent_dirs_records.rs`

Real Neovim.

**Covers** — a typed `:cd` landing its target at rank 0 of the recent-dirs MRU, through `WolfCore::recent_dirs()` and a fresh `RecentDirs::open(state_dir)`, and the launch cwd never recorded.

#### `redraw_grid.rs`

Real Neovim.

**Covers** — the `ext_linegrid` fold: typed text and its `hl_id` reaching the grid, `grid_line`'s wide-char and repeat-run decoding, `grid_scroll` both ways, a global resize of grid 1, and `win_viewport`'s `linecount`.

**Gotchas** — Assertions inspect cell text and column alignment only, never how nvim chunks a `grid_line` or `grid_scroll` region. The line-count fixture joins lines with no trailing newline, which would add an empty final line.

#### `redraw_multigrid.rs`

Real Neovim.

**Covers** — the `ext_multigrid` model: window grids created on attach and `:split` and removed on `:close`, `grid_line` landing only in the active grid, `cursor.grid` following focus, and a per-grid resize leaving grid 1 alone.

**Gotchas** — The per-grid resize case polls for the exact requested size. If Neovim clamps a window grid to the surrounding layout, relax it to assert that the target grid changed: the load-bearing claim is that only it changed.

#### `restart_budget.rs`

Headless.

**Covers** — `RestartBudget` on a clock the test builds from one instant: `AUTO_RESTART_LIMIT` restarts within the window stopping automatic ones, the budget coming back once the window passes, with a restart exactly the window old outside it, a refusal holding for its death past the window until the next `record`, and an ask while not `Dead` deciding nothing.

**Gotchas** — Every offset is derived from `AUTO_RESTART_LIMIT` and `AUTO_RESTART_WINDOW`, never written out, so a change to either moves the cases with it.

#### `rpc_timeout.rs`

Real Neovim.

**Covers** — the blocking queries' timeout: with a small `WOLF_RPC_TIMEOUT_MS` and nvim wedged in a `vim.uv.sleep`, `current_tabpage` returns within a bound with its `0` fallback, `start_file_search` stays out of band, and a `request_close_tab` that timed out sends nothing once nvim is free, so no `close_tab` follows its `NoAnswer`.

#### `runtime_user.rs`

Real Neovim.

**Covers** — the `runtime_user/` override directory through a full start: a fresh state dir seeded with the `init_user.lua` template, a user file sourced last and never rewritten, a non-empty dir without the template left alone, and an erroring user file degrading to a warning. The headless seed contract is `state_unit.rs`'.

#### `runtime_workers.rs`

Real Neovim, in a binary of its own because it counts every thread of the process named `RUNTIME_THREAD_NAME`.

**Covers** — a started core running two runtime workers, however many CPU cores the host has.

**Gotchas** — The expected count is the file's own constant, never the private `RUNTIME_WORKER_THREADS`, so a change of the runtime's size fails it. Blocking-pool threads share the name, and a count above it right after `start` means a blocking task ran there.

#### `save_open.rs`

Real Neovim.

**Covers**

- Opening an existing Markdown file, with a heading-versus-body `hl_id` check, `InputEvent::Save`, and `InputEvent::SaveAs` creating a new path.
- Both arms of `SaveAs`'s `force` against an existing file: without it the file and the buffer's name are left alone, and with it both are replaced.
- `SaveBufferAs` writing the buffer it names, not the current one: an unnamed buffer saved to a new path while a named buffer is current takes the new name and file, and the current buffer stays current with its file untouched.
- A `SaveBufferAs` sent through `send_input_pinned` with the generation read before a restart writing no file, renaming no buffer and showing `SAVE_AS_AFTER_RESTART` in the toast, while one pinned after the restart, or with no restart, writes.
- A failed `Save` showing Neovim's error in the toast: `E505` for a file made read-only after it opened, and `E212` into an unwritable directory, where no file appears.

#### `search.rs`

Real Neovim and the real pinned `rg`, `//bazel/rg:rg_tree` staged as `data`.

**Covers** — `start_search` streaming into a `SearchSession`, its `all_files`, `use_regex` and `case_sensitive` toggles, `match_ranges` and `column` on a multi-submatch line, the `open_at` round trip, and the `.git/` and `.wolf/` exclusion while `.github/` is searched. It also covers the [ceiling](../../../notes/wolf-core-decisions.md#the-content-search-ceiling): a CRLF regex range clamped to the line; a long line stored as a bounded window that projects as the whole line does, with ranges cut to it; a range with no text in the line, empty or in its line ending, never placing that window; the match cap, with `truncated`, and a search of exactly the cap untruncated; and the size limit at and one byte past `SEARCH_MAX_FILESIZE`.

Past `SEARCH_MAX_ROWS` matches, `SearchSession::projection` shows that many and counts them all, and repeated reads of one version share one `Arc`.

**Gotchas** — Without a resolvable `WOLF_RG_BIN`, `rg_bin_or_skip` turns every case into a passing no-op, so green alone does not prove rg ran.

#### `search_no_rg.rs`

Real Neovim and deliberately no rg: the target stages no `rg_tree` and sets no `WOLF_RG_BIN`, and the file owns its environment, so it may `remove_var("WOLF_RG_BIN")`.

**Covers** — with rg absent, `start_search` returning an at-once-`complete` session with `error == Some("WOLF_RG_BIN unset")` and no matches, and firing the wake.

#### `search_projection.rs`

Headless.

**Covers** — `search_tree`'s public projection: `file_label`, `project`'s grouping and order, and `context_window` truncation at either end and the middle of a line, on multibyte and emoji boundaries, and clamping a CRLF range that runs past its line rather than panicking. Also `project_rows`' cap across files in `project`'s order, `SearchProjectionCache` building once per version and budget and again when either changes, a budget past `SEARCH_MAX_BUDGET` clamped to it so a line core cut keeps its cut, the head stored for a match with no range included, and `notice()`'s wording, with `+` only when `truncated`. The private rg-JSON parsers are the in-source tests' of `src/search.rs`.

#### `search_root_out_of_band.rs`

Real Neovim.

**Covers** — `resolve_search_root` reading `live_cwd()` out of band rather than a blocking `getcwd`: `start_file_search` returns under `PROMPT_BOUND` while nvim is wedged, roots at the tracked cwd, and follows a `:cd`.

#### `sigpipe.rs`

Real Neovim, in a binary of its own because it sets the process-wide `SIGPIPE` disposition back to the default, as [`search_no_rg.rs`](#search_no_rgrs) owns its environment.

**Covers** — a host with `SIGPIPE` at its default, as the Swift app keeps it, surviving input sent after Neovim crashed, still reporting `Dead`, and restarting Neovim.

**Gotchas** — Its red is the binary killed by signal 13, with no assertion message: no assertion can report the death.

#### `spawn.rs`

Real Neovim. The suite's smoke test: if it fails, nothing else in the real-nvim set is meaningful.

**Covers** — attaching as an `ext_linegrid` UI: grid 1 at the requested size, the highlight defaults, a non-empty `mode_infos`, and a clean `shutdown`; and every start creating the durable user directories under `state_dir()` and exporting each into the captive nvim's environment, with `'backupdir'` at the backup directory and its trailing `//`.

#### `spell.rs`

Real Neovim.

**Covers** — the `WolfSpell` FileType autocmd: window-local `'spell'` on for markdown, text and gitcommit, with `'spelllang'` at `en` and `'spellfile'` at `<state_dir>/spell/en.utf-8.add`, and `'spell'` off again when the window switches to a non-prose file, which an always-on callback fails.

**Gotchas** — Each `:e`-driven spell assertion is paired with a `&filetype` precondition, so a failure points at the prose set rather than at filetype detection.

#### `spell_download.rs`

Real Neovim and the real `curl`, which downloads from a `file://` directory that `require('nvim.spellfile').config` names, since no gate has network.

**Covers** — a typed `'spelllang'` with no spell file prompting on the command line, and `y` downloading the file into `WOLF_SPELL_DIR` with the window's `'spell'` back on; a spell file in `WOLF_SPELL_DIR` found on the runtime path; no `curl` on `PATH` toasting a warning instead of prompting; and a two-leaf restore in a project whose EditorConfig names a missing language returning its windows, then prompting once, a later buffer asking nothing.

**Gotchas** — Each test uses its own language, because the binary's tests share one `WOLF_SPELL_DIR`. A project `.editorconfig` holding only `root = true` keeps any file above the temp dir from naming a language.

#### `spell_durable.rs`

Real Neovim.

**Covers** — a `zg`-added word landing in `<state_dir>/spell/en.utf-8.add` and reading back good in a second core over the same state dir, and a state dir with a comma in its path still receiving the swap file and the `zg` write and reading back `'backupdir'` escaped, which pins init.lua's escaping of `'directory'`, `'spellfile'` and `'backupdir'`.

**Gotchas** — Its cwds come from `short_tempdir()`, or under a deep `TMPDIR` the comma case finds no swap file.

#### `split_commands.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — `WolfCore::split_pane` both ways from an editor, a terminal and a preview pane, each yielding a `Split` intent and a new window on the same buffer, a second live session or a preview of the same source; from the drawer, nothing. `open_split_left` answering a new current window showing the file as the first child of the root, and on a missing path creating no file.

**Gotchas** — The `Split` intent is sent from inside the split, ahead of the new window's notifications, so a case reads the new window only after a blocking request and `SPLIT_SETTLE`.

#### `start_failure.rs`

Real Neovim, in a binary of its own because it sets the process-global `WOLF_STATE_DIR` and `WOLF_START_TIMEOUT_MS`.

**Covers** — a start whose `init_user.lua` never returns failing with `NvimError::StartTimeout` within a bound, its Neovim killed and reaped, and a restart whose last setup step fails leaving no Neovim behind and the next restart `Alive` and answering.

#### `state_unit.rs`

Headless; explicit `tempfile` dirs.

**Covers** — `state`'s directories: `state_dir` under `WOLF_STATE_DIR`, `swap_dir_for` per canonical cwd, the pinned vectors of `swap_dir_name` and `legacy_swap_dir_name`, `migrate_legacy_swap_dir` keeping both dirs when the new one exists, the `spell_dir`, `backup_dir`, `runtime_user_dir` and `parsers_user_dir` resolvers, `seed_runtime_user_dir`'s one-time seed, and `NvimConfig::from_env` falling back to ephemeral swap, spell and backup dirs.

#### `store_connection.rs`

Real Neovim, in a binary of its own because it counts the process's descriptors on the hermetic state dir's `wolf.sqlite`, which every core of the process opens.

**Covers** — a core's `MruStore`, `RecentDirs` and `CommandMru` on one connection, each still recording and reading back.

**Gotchas** — It counts connections as descriptors on `wolf.sqlite`, of which SQLite holds one per connection; the `-wal` and `-shm` sidecars are not counted.

#### `swap_recovery.rs`

Real Neovim; `env_inherit = ["HOME"]`.

**Covers**

- No swap ever prompting: a dead owner's unsaved edit recovered, an unsaved `Untitled.md` surviving a crash-restart, a live owner's swap never offered, and a cold start over a stale `Untitled.md` swap naming its buffer `Untitled 2.md` ([why](../../../runtime/nvim/README.md#decisions)).
- Long paths past `SWAP_NAME_MAX` getting no swap, and a rename onto a short path restoring it unless a crashed session left one for that name.
- `WolfCore::kill` leaving a `:preserve`d edit's swap file, which the next open recovers, and `WolfCore::shutdown`'s `qa!` deleting it.
- A dead owner's swap under the legacy swap dir name, recovered through the migrated dir.

**Gotchas** — SIGKILL skips `preserve_exit`, so a case runs `:preserve` and settles before killing. The stale-`Untitled.md` case's cwd sits under `$HOME` on purpose, because Neovim stores such an owner path as `~<user>/…`.

#### `tab_id.rs`

Headless.

**Covers** — `TabId::random` giving distinct version-4 IDs with the variant bits set; `parse` round-tripping, taking either case and any version, and refusing each malformed form a lenient parser would take; serde using the display string.

#### `tabpage_cwd.rs`

Real Neovim.

**Covers** — `cwd_for_tabpage` reading `Snapshot.tab_cwds` rather than a blocking RPC: while nvim is wedged, a current and a non-current tabpage both resolve under `PROMPT_BOUND`.

**Gotchas** — It sets no `WOLF_RPC_TIMEOUT_MS`: the point is that no RPC remains on this path.

#### `tabpages.rs`

Real Neovim.

**Covers**

- The tabpage lifecycle: `create_tabpage`, `set_current_tabpage`, `close_tabpage`, `cwd_for_tabpage` and `current_tabpage`, per-tabpage `:tcd` cwds, the shared buffer list, and window handles surviving a switch; and `showtabline` held at `0`.
- The tabpage scope of the snapshot maps, measured: `win_buffers` and `buffers` hold every window of the instance, and `windows` the current tabpage's alone, which per-tab persistence rests on. The falsifier is `nvim_tabpage_list_wins(0)` in place of `nvim_list_wins()` in `wolf_setup_buffer_tracking`'s emit.

#### `terminal_drawer.rs`

Real Neovim and the default shell, pinned to `/bin/sh`, in a pty; `size = "medium"`.

**Covers** — `toggle_terminal` opening the drawer on a core session, focusing it, and hiding it with the session kept; reopening reusing the session; the shell's exit closing the drawer and leaving no placeholder; split chords doing nothing in the drawer and `<C-w>c` hiding it; and the session surviving `restart_nvim`.

#### `terminal_env.rs`

Real Neovim and a real `/bin/sh` session in a pty, in a binary of its own because it sets the launch record in the process environment before any core starts; `size = "medium"`.

**Covers** — the launch record of [Terminal sessions](../../../specs/terminal-panes.md#terminal-sessions): a named variable with a prior value taking it back, one without removed, the record and the prior removed, and a variable the record does not name reaching the shell unchanged.

#### `terminal_input.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers**

- The `<C-w>` router: `s` and `v` splitting with a new session, `c` and `q` closing the pane, the focus keys emitting `FocusDir`, any other key following the held `^W`, a lone `<C-w>` sent after `TERMINAL_PREFIX_TIMEOUT`, and a `meta` chord never arriving.
- Keys encoded from the program's modes, Insert encoded as `CSI 2 ~`, bracketed paste, mouse reports and Shift's bypass, a drag selecting without tracking, columns a program's `DECCOLM` changed, the wheel and its snap back on typing, and focus reports under mode 1004.
- A router split starting in the origin shell's directory, or in an `OSC 7` report's directory.

#### `terminal_lifecycle.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers**

- A shell's exit reported while Neovim is blocked, then its pane closed; in a tabpage's last window, an empty buffer in its place.
- `:close` of the placeholder and `close_terminal` hanging the shell up, and `shutdown` returning once every shell is reaped, one ignoring `SIGHUP` included.
- A session surviving a Neovim kill and `restart_nvim` and re-bound through `bind_terminal`, and `queue_bind_terminal` landing behind an `Open` queued before it.

#### `terminal_reports.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`, because the flood case waits out the shell's idle reads.

**Covers**

- A flood of `CSI c` queries from a program that does not read leaving it at most `TERMINAL_REPLY_QUEUE_MAX` of replies plus what the pty holds, and at least the cap less one reply; a `CSI c` after the program reads them answered again.
- A Kitty graphics query answered with nothing but the `CSI c` reply after it.
- An `OSC 7` report from another host ignored, one from `uname -n`'s host taken, and one naming a missing directory leaving `terminal_cwd` at the process cwd.

**Gotchas** — The query after the flood must be a `CSI c`: a shorter reply can fit in the 0 to 8 bytes a full queue leaves, so it would pass even if written replies never freed their budget.

#### `terminal_rescan.rs`

Real Neovim and a real `/bin/sh` session; `size = "medium"`.

**Covers** — a file a session's shell creates reaching a live `FileSearch` only once `terminal_focus(id, false)` reports the pane losing focus, with the watcher off.

#### `terminal_session.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers**

- Output reaching the frame and keys reaching the shell; a resize reaching the frame and `stty size`, also straight after each of many opens, a size the program writes back after a resize being set again, a same-size resize publishing no frame, and a resize undoing a program's 132-column grid; the shell's `TERM`, `COLORTERM`, `TERM_PROGRAM`, cwd and default `SIGPIPE`.
- Ids never reused, a missing program opening nothing, the placeholder's binding and options, and `pane_status` reporting the shell name.
- Typed `:terminal` and each shorter form opening a session, never Neovim's own terminal.
- Row versions, a publish waking without bumping `seq`, `TERMINAL_PUBLISH_INTERVAL`, a render hold up to `TERMINAL_RENDER_HOLD_MAX`, and colours following the editor.

#### `terminal_tab_id.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — `WolfCore::set_tab_id` reaching as `WOLF_TAB_ID` the shell of a pane session, of the drawer, and of a session started after a restart, and a core with no ID removing an inherited value.

#### `terminal_terminfo.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`, plus `//bazel/ghostty-vt:ghostty_terminfo` as `data`.

**Covers** — a core whose `terminfo_dir` holds the compiled entry giving its shell `TERM=xterm-ghostty` and that `TERMINFO`, with `infocmp -x` finding `setrgbf`, and a directory without it falling back to `xterm-256color`. A core with no directory is `terminal_session.rs`' case.

#### `terminal_toast.rs`

Real Neovim and real `/bin/sh` sessions in ptys; `size = "medium"`.

**Covers** — a non-prompt toast dismissed by each input sent to a session, by `toggle_terminal`, and by a `focus_win` into a terminal pane, while a motion, a release and a `focus_win` into an editor pane leave it; a `confirm()` prompt surviving all of them; and a dismissal firing the wake without bumping `seq`.

**Gotchas** — The wake case's input is a right-button press over an idle shell with tracking off, which publishes no frame by itself. If its no-toast leg fires a wake, choose another such input. The dismissal's wake is polled for, because it fires after the write guard drops and can trail the dismissed snapshot.

#### `theme.rs`

Real Neovim, started with the plain repo `init.lua`, so nothing defines the Wolf highlight groups at startup.

**Covers** — `Snapshot.theme` fed by `wolf_theme`: the startup emit reporting all-`None`, runtime `:hi WolfCursor` and `:hi WolfTitlebar` values, a linked group resolving to its target, and `:hi clear` falling back to all-`None`.

#### `wolf_command.rs`

The real `wolf` binary, against a real `OpenListener` or a raw `UnixListener` that records what it is sent and scripts replies; `:wolf` as `data`, named by `WOLF_TEST_WOLF_BIN`, and `no-sandbox`.

**Covers** — the invocation table and exit statuses of [§1](../../../specs/cli-and-file-open.md#1-the-command): activation, a relative path resolved, `WOLF_TAB_ID` sent only when well-formed, each refusal exiting `2` before connecting, nothing listening, on Linux the launcher starting `wolf-gnome` once, and each wait outcome.

**Gotchas** — Every case sets `WOLF_STATE_DIR`, under which the macOS command never launches the app, so it never starts an installed Wolf. Exit `2` alone cannot show a refusal came before connecting, so the raw listener asserts that nobody connected.

#### `wolf_wait.rs`

`wolf --wait` end to end, [§6](../../../specs/cli-and-file-open.md#6-waiting): the real `wolf`, `OpenListener`, core and Neovim; `:wolf` as `WOLF_TEST_WOLF_BIN`.

**Covers** — exit `0` on each close of the waited buffer's pane or buffer, and on `:q` after a hide by `:e other`; exit `1` after `:cq` in the waited window, on any tab close, on a crash or a restart, and for a path no buffer shows; a hung-up command leaving other waits alone; and `git commit` with `wolf --wait` as its editor.

**Gotchas** — A case closing the last pane shuts the core down once `CloseTab` drains, so the `0` must arrive first.

#### `write_backup.rs`

Real Neovim, its own binary: it points the process-global `WOLF_NVIM_BIN` at a wrapper script that runs the pinned Neovim under `ulimit -f 64` with `SIGXFSZ` ignored, so a large write fails partway.

**Covers** — a save that fails with `E514` leaving the file's text and inode and its copy in `<state_dir>/backup`, and a save that succeeds leaving no copy and keeping the inode.

**Gotchas**

- The failing case turns the buffer's swap off, because with it on the limit trips first in the swap file and the write never starts.
- The succeeding case reads the backup dir only after a probe, because the file holds the new text before Neovim deletes its copy, inside the same `:write`.

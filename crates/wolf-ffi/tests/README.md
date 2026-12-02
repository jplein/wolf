# wolf-ffi/tests

Integration tests for the [`wolf-ffi`](../README.md) bridge surface. Most drive a real, pinned Neovim rather than a mock, because what is under test is a live RPC round-trip across the FFI boundary.

```sh
cargo test -p wolf-ffi                     # all of them, on the Linux and Nix path
bazel test //crates/wolf-ffi:bridge_smoke  # one target, on the macOS Bazel host
```

## Adding a test file

Cargo discovers every `tests/*.rs`. **Bazel does not.** A new file needs a matching target in [`../BUILD.bazel`](../BUILD.bazel) or it runs under `cargo test` alone, which makes it a silent macOS-only gap. Declare it by kind:

- **Real-nvim** — `wolf_nvim_test(name = "<file stem>")`, the [macro](../../wolf-test-support/README.md#defsbzl) that supplies the harness, the staged nvim and `init.lua`, their env and `no-sandbox`. A call passes only what its test adds: `size`, a `data` entry with the `env` value naming it, or `deps`. [`nvim-test-macro`](../../../tools/lint/README.md#nvim_test_macro) fails a file with `mod common;` and no call, and a call whose file has none.
- **Headless** — a plain `rust_test` with no tag and no `common/`. It stages nothing unless it runs a crate binary, which it gets as a `data` entry with the `env` value naming it, as `generated_bindings` does.

Some targets pass the macro more to stage: `search` adds `//bazel/rg:rg_tree` and wires `WOLF_RG_BIN`; `orlando_load`, `lighthouse_load` and `terminal_lighthouse` add their vendored plugin trees; `terminal_terminfo` adds `//bazel/ghostty-vt:ghostty_terminfo` as `WOLF_TEST_TERMINFO_DIR`; the `treesitter_*` targets add the parser and `nvim-treesitter` trees. Each entry below says which kind it is and what it needs.

## The shared harness — `common/mod.rs`

The shared harness for every real-nvim `wolf-ffi` bridge test. It re-exports the helpers the three crates' tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) owns their rules: `nvim_bin_or_skip()` and its `NVIM_SKIP_ENV`, `rg_bin_or_skip()`, `init_lua_path()`, `fresh_cwd()`, `pin_default_shell()`, `deescape()`, `DEFAULT_COLS` and `DEFAULT_ROWS`, the [Lighthouse oracle](../../wolf-test-support/src/README.md#lighthousers) `Lighthouse` and its `Background`, and the re-exec helpers [`state_isolation.rs`](#state_isolationrs) uses.

A file with `mod common;` never defines a name the module defines or re-exports, and a helper with another contract takes another name; [`shared-helpers`](../../../tools/lint/README.md#shared_helpers) fails it.

Like the wolf-core suite, these tests fail without a real nvim: `nvim_bin_or_skip()` panics, because a pass that drove nothing reads as coverage, unless `WOLF_TEST_ALLOW_NVIM_SKIP=1` turns that into a loud skip. [`no_nvim.rs`](#no_nvimrs) guards both outcomes. That helper is also the state-dir funnel, so every test calls it before `wolf_ffi_start`; [`state_isolation.rs`](#state_isolationrs) is the guard.

- Because the helper publishes `WOLF_NVIM_BIN`, a test body needs no `std::env::set_var("WOLF_NVIM_BIN", …)` of its own — do not copy one from a sibling. Most real-nvim binaries here still carry that redundant write at the top of each test body, which the helper makes a no-op and which races its neighbours' environment reads in any binary holding more than one test. Removing them is pure plumbing that touches no assertion, and nobody has done it.
- The key, Ex and wait helpers the suite shares: `char_key`, `enter_key`, `send_ex_command`, `live_windows`, `live_window_count`, `wait_for_attach`, `wait_for_current_file`, `wait_for_markdown_active`, `wait_for_active_win`, `wait_for_previews`, `focus_markdown_source`, `seed_markdown_cwd` and `start_attached`. `send_ex_command`'s `cmd` includes the `:`, and the command goes through `init.lua`'s command-line routing, so `:q` and `:qa!` are Wolf's quits, which close a pane or notify `close_tab` and leave Neovim running ([why](../../../runtime/nvim/README.md#decisions)). Each wait panics after `FLUSH_TIMEOUT`.
- `orlando_dir_or_none()`, `lighthouse_dir_or_none()`, `parsers_dir_or_none()`, `nvim_treesitter_dir_or_none()` — staged vendored-tree resolvers, each over its own `WOLF_TEST_*_DIR`. Bazel wires all four from runfiles; the Linux devShell exports the orlando and lighthouse ones from the same derivations the Nix package installs, and the two treesitter resolvers fall back to its `WOLF_PARSERS_DIR` and `WOLF_NVIM_TREESITTER_DIR`. So every tree resolves on both platforms, and only a `cargo test` run outside the shell reaches the `None` arm, which returns the dependent test as a loud skip rather than a failure.
- The treesitter resolvers' `WOLF_TEST_*`-first order is load-bearing, as their doc comments explain, and untested: each host sets only one of the two variables, so no run reaches both arms. That gap is accepted rather than closed.
- Deleting either `shellHook` export reddens nothing in this suite — the tests over that tree would skip and pass — so `crates/wolf-gnome/tests/flake_exports.rs` carries a guard asserting both lines are still in `flake.nix`.
- `copy_dir_recursive()` — stages a sibling tree next to a temp `init.lua` for the tests whose Lua self-locates its siblings. It classifies entries with `std::fs::metadata`, which follows symlinks, because Bazel runfiles entries are symlinks that `DirEntry::file_type` would skip.

## Files

#### `common/mod.rs`

Purpose: not a test, but the shared harness; see [The shared harness](#the-shared-harness--commonmodrs).

#### `app_state.rs`

**Covers** — the application-state bridge end to end: the `wolf_ffi_app_state_*` builder over two windows, every field set through it read back through the `FfiAppState` family's accessors with unset fields reading `UNSET`, `NONE` or `false`, and `wolf_ffi_app_state_project_state` picking the tab the submitted recency names, or not `found`. A second submit pins `wolf_ffi_app_state_window_minimized` marking the last window only, and `FfiAppTab::restored` turning a read-back tab's edit pane on a missing file into an empty edit pane in place and dropping its zoom, while the saved tab keeps both. Headless — target `//crates/wolf-ffi:app_state` stages no nvim and carries no `no-sandbox` tag; the store opens in `WOLF_STATE_DIR` pointed at a tempdir.

**Gotchas** — one `#[test]` only: it sets the process-global `WOLF_STATE_DIR` before the process-wide `SHARED_APP_STATE` opens, so a sibling test could race it or find the store open elsewhere. The discriminants are local constants mirroring the bridge's private tables.

#### `appearance.rs`

**Covers**

`WolfCoreHandle::set_background(dark)` flipping the captive Neovim's global `&background`. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:appearance` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- The bridge exposes no `&background` accessor. A case observes it indirectly, by setting `WolfCursor guibg` to a marker chosen by the live option and reading `FfiFrame::cursor_fill()` back.
- A plain `:hi` does not fire `ColorScheme`, so the marker must be followed by `:doautocmd ColorScheme` or the theme tracker never re-emits.
- The captive `init.lua` launches with `&background` dark, so that is the baseline a new case starts from.

#### `attribute_highlight.rs`

**Covers**

Per-cell text attributes (`FfiCell::flags()`) and the special/underline color (`FfiCell::special()`) crossing the bridge, driven by an `nvim_set_hl` group applied with `matchadd`. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:attribute_highlight` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- The bit values are copied from `mod flag` in `src/lib.rs`; a new attribute case must mirror that layout rather than inventing bits.
- The styled repaint lags the `:lua` command by a frame or two, so the cell is located by its glyph text and polled.

#### `bridge_smoke.rs`

**Covers**

The baseline handle lifecycle: `wolf_ffi_start`, `read_frame` (dense `cols * rows` cells, cursor in bounds), `send_key` with hand-built `FfiKeyEvent`s, `resize`, `shutdown` — no Swift involved. A `kind` `INSERT` key reaches Neovim as Insert, entering insert mode. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:bridge_smoke` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- `FfiFrame` carries no snapshot `seq`, so every assertion polls `read_frame()` to a timeout rather than keying on a flush counter. Prefer a sequence accessor if one is ever added.
- `resize` drives the global UI size while `read_frame()` reports the active-window grid: the width matches the request exactly, the height is the request minus the cmdline row(s), so height assertions need a small tolerance.

#### `buffer_picker.rs`

**Covers**

`buffer_picker()` and its `ranked(query, max)` (buflisted-only, most-recently-used first), the window-scoped `switch_buffer(bufnr)`, the per-`(winid, bufnr)` view round-trip, and the union listing: a file both edited and previewed gets one row, and a preview-only file gets a row of its own with no `Preview: ` row anywhere. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:buffer_picker` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- The picker snapshots `list_buffers()` at construction, so a case that creates a buffer must call `buffer_picker()` again to see it.
- `getbufinfo().lastused` has one-second resolution. The fixture sleeps past a second boundary between opening two buffers and awaits each becoming current on either side, because `send_ex_command` is fire-and-forget and the keystrokes would otherwise drain together and tie on `lastused`.

#### `close_answers.rs`

**Covers**

The close answers a Neovim waiting after `<C-w>` sends across the bridge: `request_close_tab()` and `request_unsaved()` answer `3`, `WAITING`, as literals, since Swift mirrors the discriminants by value, and `show_unsaved()` `false`. Then `kill()` takes the core out, so the handle reads `DEAD` and answers `NO_ANSWER`. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:close_answers` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- No case here tells `kill` from `shutdown`: what `kill` does to Neovim, leaving its swap files, is wolf-core's [`swap_recovery.rs`](../../wolf-core/tests/README.md#swap_recoveryrs)'s question.
- The tab is unmodified, so `show_unsaved()`'s `false` holds whether or not the echo was sent; wolf-core's [`close_waiting.rs`](../../wolf-core/tests/README.md#close_waitingrs) times that call.

#### `close_pane.rs`

**Covers**

`close_pane()` dropping one split, counted through `windows()` (non-hidden grids at or above the first editor grid). Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:close_pane` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- Drive the handle method, not a typed `:close<CR>`: the captive `init.lua` routes a typed `:close` to `wolf_do_close`, while the method reaches `wolf_close_pane`, so typing it would test another helper. Only the setup `:vsplit` is typed.

#### `cmdline_ui.rs`

**Covers**

The native command line, completion popup and message toast — `cmdline()`, `pum()` and `toast()`, including per-chunk colors resolved in Rust against the highlight table. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:cmdline_ui` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- `emsg_toast_keeps_styled_color` asserts only that an `ErrorMsg` chunk's `fg()` differs from a plain echo's, never a fixed RGB. It would need softening if a future pinned colorscheme made `ErrorMsg` equal the default foreground.
- Completion words can come back shell-escaped, so a filename comparison de-escapes first — the seeded fixture files deliberately contain spaces.

#### `code_block_highlight.rs`

**Covers**

End-to-end treesitter highlighting of fenced code blocks in `render_preview` output: a `go` fence yields inline color-styled spans, an unknown-language fence stays plain `<pre><code>`. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:code_block_highlight` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- It also needs a queries tree and a parsers tree, from either provider: the Bazel-staged `WOLF_TEST_NVIM_TREESITTER_DIR` / `WOLF_TEST_PARSERS_DIR`, or the Linux devShell's `WOLF_NVIM_TREESITTER_DIR` / `WOLF_PARSERS_DIR`, Bazel first. It therefore asserts on both platforms and loud-skips only on a host carrying neither. The skip is about this fixture's language, not about the highlighter: `wolf_highlight_code_blocks` sits at module level in `runtime/nvim/init.lua`, outside the vendored-tree gate, so it runs everywhere and gates per language.
- The fixture rebuilds the bundle layout in a temp dir (`init.lua` beside sibling `nvim-treesitter/` and `parsers/`) because the captive block self-locates relative to the init file's own directory, and sanity-checks the staged `go.so` and injections query before paying for an nvim launch.
- The styled-span probe omits the space in `color:#`, which the emitted CSS rules (`color: #`) do not match.

#### `command_palette.rs`

**Covers**

A `command_palette()` session: static registry rows, `add_window` and recent-folder rows, and the `record` MRU round-trip observed through `ranked("")`. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:command_palette` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- One `#[test]` per binary by design: the case points the process-global `WOLF_STATE_DIR` at a tempdir before `wolf_ffi_start`, and the MRU stores open under it exactly once at core start.
- A session fixes its candidate rows and MRU order at construction, so observing a new window, recent dir or recorded key means opening a fresh `command_palette()`.
- The kinds come from `wolf_ffi_command_count` and `wolf_ffi_command_kind`: every kind below the count but `command_palette`'s must appear as a static row, so a new command needs no edit here.

#### `commands.rs`

**Covers**

The command channel and the Rust side's discriminant record: for every `wolf_core::COMMAND_SPECS` row, typing its `:Wolf…` Ex command drains an `FfiCommand` whose `kind()` is the row's index, and `wolf_ffi_command_kind` of its id is that index too. A moved, reordered or inserted `command_kind` fails here, while an appended one needs no edit here. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:commands` target stages the nvim runfiles and is tagged `no-sandbox`.

`request_close_tab()` answers `2` and drains `close_tab` on an unmodified tab, `1` once the buffer is modified, and `0` after `shutdown()`. In the same three states `request_unsaved()` answers `2`, `1` and `0`, and `show_unsaved()` `false`, `true` and `false`. All are checked as literals, since the Swift `CloseTabAnswer` and `UnsavedAnswer` mirror them by value.

**Gotchas**

- Typing every command is safe only because each Ex face just `rpcnotify`s its id, `close_tab`'s once its check passes (`_G.wolf_setup_commands` in `runtime/nvim/init.lua`), and no front-end is present to act on a drain, so nothing closes, quits or splits. The editor-affecting halves are covered in their own files.
- Each step takes the first command drained rather than waiting for the expected kind, so a wrong discriminant fails at once instead of after `FLUSH_TIMEOUT`.
- The edit before the `1` is typed, on the ordered input channel, while the request is a direct RPC, so the test waits for the edit in the frame before it asks. The marker text is built in Neovim from two halves, so the typed command line cannot satisfy that wait.

#### `config.rs`

**Covers**

`wolf_ffi_load_config()` and the `FfiConfig` accessors: font family/size/line-height, the `appearance` discriminant, `macos_option_as_alt`, back-compat for absent keys, and default-file creation. Headless — it spawns no Neovim, and the `:config` target stages no runfiles and carries no `no-sandbox` tag.

**Gotchas**

- Every case points the process-global `WOLF_CONFIG_DIR` at its own tempdir and holds `ENV_LOCK` across the whole set/load/remove window. Cargo runs these concurrently in one process, so a new case must take the lock as well.
- Expected defaults are duplicated from `wolf_core::config` and the font size is platform-split, so a default change has to be mirrored here.

#### `copy_paste.rs`

**Covers**

`is_visual_mode()`, `copy_selection()` and `paste(text)` across a full editing round-trip: type a word, select it, copy, leave visual mode, paste. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:copy_paste` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- The selection is built from keystrokes and the result checked by flattening the frame's cell texts, so cases stay free of exact coordinates.
- The drained `:WolfCopy` / `:WolfPaste` command discriminants live in `commands.rs`; this file covers only the handle methods.

#### `edit.rs`

**Covers**

The Edit surface: the `is_preview_active()` gate and the in-place `edit_source()` — the active pane's preview becomes its source in the same window while a second pane is left alone, `previews()` drops the window, `is_preview_active()` falls and `is_markdown_active()` rises — plus the off-preview no-op and neutral values after `shutdown()`. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:edit` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- After `:e alpha.md` a case must wait on `current_file()`, not just [`is_markdown_active()`](../src/README.md#preview), which returns immediately, so a synchronous `open_preview` or `edit_source` would race ahead of the buffered `:e`.
- `edit_source` is gated on the active pane being a preview, so a case must cycle focus onto the preview window first.

#### `file_actions.rs`

Real-nvim coverage of the native file-action methods on `WolfCoreHandle`, all driven against one session in a single `#[test]`.

**Covers**

- `chdir` / `open` / `new_buffer`, each observed by polling `cwd()` or `current_file()` until it settles.

**Gotchas**

- The startup buffer is a named `Untitled.md`, which `chdir` re-homes into the target directory, so `new_buffer()`'s collision walk lands on `Untitled 2.md`; a case that changes the `chdir` sequence changes that name.
- Path assertions canonicalize both sides — macOS temp dirs resolve `/var` to `/private/var`.

#### `file_search.rs`

Real-nvim coverage of the file-picker bridge: `start_file_search`, `FfiFileSearch::ranked`, and the `FfiFileEntry` accessors, seeded from a temp cwd.

**Covers**

- Ranking and per-entry shape (`display()` relative, `path()` absolute and under the cwd), plus `ranked`'s bounding to the requested `max`.

**Gotchas**

- The traversal runs on a background worker, so every assertion polls `ranked` until the seeded files stream in.
- `open` is only checked at the core-stays-responsive level: `FfiFrame` exposes no `current_file` accessor.
- The bounding case seeds a few hundred matching files on purpose, so the top-N select is observably narrower than the match set.

#### `font_license_notices.rs`

**Covers**

`wolf_ffi_font_license_notices()` returning `wolf_core::FONT_LICENSE_NOTICES` byte for byte, and naming every `FONT_LICENSES` font. Headless — it spawns no Neovim, and the `:font_license_notices` target stages no runfiles and carries no `no-sandbox` tag; it names `//crates/wolf-core:wolf_core` directly to read the constant it compares against.

#### `frame_pack.rs`

Headless, deterministic coverage of `FfiFrame::from_snapshot`: it builds a `wolf_core::Snapshot` by hand — no nvim, no `WolfCore`, no `tests/common/`. Target `//crates/wolf-ffi:frame_pack` needs no runfiles, no env, and no `no-sandbox` tag, so this is the packing coverage that still runs on a host with no nvim.

**Covers**

- Color packing and set/unset flags, the style-flag bitset, reverse-video resolution, cursor shape and visibility, cursor fill/glyph precedence (theme over mode attr over plain reverse video), and the dense row-major `cells()` grid.

**Gotchas**

- `from_snapshot` is public solely so this test can drive it without a live core.
- The flag and cursor-shape discriminants are copied from `src/lib.rs`; they are the values under test, so keep them in sync by hand.
- Build snapshots from `Snapshot::default()` plus field assignment — `..Snapshot::default()` fails with E0451 on the crate-private field.

#### `full_width.rs`

Real-nvim coverage of the per-buffer content-width toggle: `toggle_full_width`, `is_full_width_active`, `full_width_for_win`, and `FfiPreview::source_full_width`, plus `:WolfFullWidth` reaching the command channel.

**Gotchas**

- Drive the handle method, not the Ex command: `:WolfFullWidth` only enqueues an `FfiCommand`, and no front-end dispatcher exists in-test, so it never flips the flag on its own.
- After `:e alpha.md`, wait on `current_file()` rather than [`is_markdown_active()`](../src/README.md#preview), which returns immediately.
- A split leaves the preview scratch pane active, so focus the markdown source before toggling or the flag lands on the wrong buffer.

#### `generated_bindings.rs`

**Covers** — that the committed `generated/` is what [`gen_bindings`](../src/README.md#bingen_bindingsrs) writes from `src/lib.rs` ([why](../../../notes/wolf-ffi-decisions.md#generated-bindings-are-committed)). Run into a scratch tree holding a copy of `src/lib.rs`, it must write exactly the four generated files, each byte-identical to its committed copy; a failure names each stale file and its first differing line. The hand-written `module.modulemap` and `wolf_ffi_wake.h` are not compared. Headless — the target stages `:gen_bindings`, `src/lib.rs` and the four files, naming the first two in `WOLF_TEST_GEN_BINDINGS` and `WOLF_TEST_BRIDGE_SRC`.

**Gotchas** — the `WOLF_TEST_BRIDGE_SRC` runfile wins over `CARGO_MANIFEST_DIR`, which under Bazel is a build-sandbox path gone at run time.

#### `history.rs`

Real-nvim coverage of the per-pane navigation-history bridge — the six `WolfCoreHandle::history_*` methods and the opaque `FfiHistoryEntry` rows behind the History menu. Core owns the history and covers it in depth; these tests pin only what the bridge adds.

**Covers**

- Rows follow core (newest-first, one `is_current()`, descending stack indices), `index()` round-trips through `history_jump`, and unknown windows, the terminal drawer, and a shut-down core all fall back to `false` / empty.

**Gotchas**

- The startup buffer is a named `Untitled.md`, so every pane's history carries an extra row; assert relative order and prefixes, never an absolute depth.
- Each `:e` waits until the pane's newest row is that file, not on `current_file()`. `current_file()` is notified during `:edit`, but the history fold runs on the `wolf_buffers` emit, which `vim.schedule` holds back while typed input is pending, so a following `:e` can run first and the skipped file never gets a row.
- Each move is followed by a settle pause so the self-caused emit is absorbed before the next assertion.

#### `library_license_notices.rs`

**Covers**

`wolf_ffi_library_license_notices()` returning `wolf_core::LIBRARY_LICENSE_NOTICES` byte for byte, and naming every `LIBRARY_LICENSES` library. Headless, with a target shaped like [`font_license_notices.rs`](#font_license_noticesrs)'s.

#### `lighthouse_load.rs`

Real-nvim proof that the captive `runtime/nvim/init.lua` both finds and activates a sibling vendored `lighthouse/` colorscheme. Target `//crates/wolf-ffi:lighthouse_load` stages the nvim runfiles plus `//bazel/lighthouse:lighthouse_tree` (`WOLF_TEST_LIGHTHOUSE_DIR`) and runs unsandboxed; the Linux devShell exports the same variable from its own lighthouse derivation, so the test asserts on both platforms and loud-skips only where the tree is absent.

**Covers**

- `vim.g.colors_name` / `vim.o.background`, and the startup pickup of the scheme's `WolfCursor` group through the frame's cursor accessors, against values `common::Lighthouse` reads from the pinned file.
- The pinned scheme leaving `WolfTitlebar` unset, so `theme_titlebar_bg()` and `theme_titlebar_fg()` stay unset.

**Gotchas**

- `init.lua` self-locates the colorscheme relative to its own file, so the test rebuilds the bundle layout (`init.lua` beside `lighthouse/`) in a temp dir; pointing at the staged tree would skip the real code path.
- The bridge has no Lua-eval accessor, so activation is read back from a sentinel file written by a typed `:lua vim.fn.writefile(...)`.

#### `mouse_scroll.rs`

Real-nvim coverage of `send_mouse` / `send_scroll` and the `FfiFrame` viewport accessors (`topline` / `botline` / `curline` / `linecount`).

**Covers**

- Grid targeting: events carry a window grid (`>= 2`) with grid-local coordinates, and a press lands the cursor on exactly that cell; wheel down raises `topline`, wheel up lowers it.

**Gotchas**

- `topline` is 0-based, so it settles to 0 after `:1`.
- The fixture fills the buffer with zero-padded five-char lines, quoting the format with doubled single quotes: narrow lines would clamp the click column, and a literal double quote under `:put =` is parsed as an Ex comment.
- The drag check is deliberately soft (log, not fail) to avoid headless visual-mode flakiness.

#### `multi_window.rs`

Real-nvim coverage of multi-core identity and wake routing, running two cores at distinct cwds.

**Covers**

- Distinct `wake_token()` per core, per-core snapshot independence, and a process-global `wolf_ffi_set_wake` callback that attributes each wake to its own token without clobbering the other core.

**Gotchas**

- Deliberately one `#[test]`: it installs the process-global wake callback and sets `WOLF_STATE_DIR`, so new cases belong inside that test rather than beside it.
- Baselines are captured after a settle pause, so a late startup redraw wake is not mistaken for a misrouted one.

#### `no_nvim.rs`

**Covers** — that a real-nvim test finding no Neovim fails, naming `WOLF_TEST_ALLOW_NVIM_SKIP` and printing no skip banner, and that the opt-out set to `1` makes it a loud skip that passes. Real nvim; target `//crates/wolf-ffi:no_nvim`.

**Decisions** — the staged Neovim, its resolution cached per process and the process-wide variables put neither outcome in reach in-process. So each test re-executes its binary to run the ignored `no_nvim_payload` with both Neovim variables removed, and the opt-out removed or set.

**Gotchas** — the payload shows as ignored and runs only through the parent.

#### `open_folder.rs`

**Covers** — `wolf_ffi_app_state_project_tab`, the tab Open Folder focuses, fed through the builder with no commit and read through `FfiProjectTab`: a window whose active tab is in the directory wins over an earlier one holding it in a background tab, and with no active tab in it the pushed recency picks the later of two background tabs. `""` and an unseen directory are not found, and no `wolf.sqlite` appears in `WOLF_STATE_DIR`. Headless — target `//crates/wolf-ffi:open_folder` stages no nvim.

**Gotchas** — one `#[test]` only: the builder's scratch is process-wide, so two tests in one binary would race it.

#### `open_requests.rs`

**Covers** — the open channel's bridge, over real sockets and `wolf-core`'s real `OpenClient`. Drained requests resolve by kind: a file through a `..` segment, a canonical directory, and an activate, each with its tab ID lowercase or `""`, and a wait drains with `waits()` true where a plain request has it false. The wake `wolf_ffi_set_open_wake` registers runs once per taken request, and `wolf_ffi_open_stop` removes the socket, after which nothing listens and a drain is empty. An over-long socket path answers an error, and `wolf_ffi_open_item` resolves as a request with no tab ID, `""` as an activate. Headless, but `//crates/wolf-ffi:open_requests` carries `no-sandbox`, since the macOS build sandbox forbids the sockets, and depends on `//crates/wolf-core:wolf_core` for `OpenClient`.

**Gotchas** — every test holds one lock for its whole body, because the listener and the wake are process-wide. The binary enters a kept, canonical temp dir and names each state dir relative to it, because no absolute socket path under Bazel's test `TMPDIR` fits 103 bytes. A wait is queued just after its `Taken`, so every drain polls for the requests it expects. The discriminants are local constants mirroring the bridge's private `open_kind`.

#### `other_pane.rs`

**Covers**

`preview_in_other(target_win)` / `edit_in_other(target_win)`: the split path (a vertical Split intent from the original window; preview binds the scratch into the new right window and keeps focus in the source editor, edit binds the source into the original window and focuses it), reuse of an existing target window with no new intent, the gate-before-split no-ops (non-markdown and off-preview return 0 with no layout change), the fall-back-to-split for an invalid target, the terminal drawer and a split terminal pane, the stale-bufnr `:edit` fallback still returning non-zero, and post-shutdown neutrals. Spawns a real Neovim: needs `WOLF_NVIM_BIN`, and the `:other_pane` target stages the nvim runfiles and is tagged `no-sandbox`.

**Gotchas**

- The no-split and no-focus-move assertions hold a settle pause before checking, because the failure they guard against arrives asynchronously; a synchronous check passes vacuously.
- The drawer-rejection case opens the real drawer through `toggle_terminal()` and waits on its `DRAWER_OPEN` intent, so the check runs on a live drawer window rather than a hand-set variable. The drawer's placeholder also carries `b:wolf_terminal_id`, so this case cannot tell the `w:wolf_drawer` clause from the buffer clause.

#### `orlando_bg_stress.rs`

Real-nvim regression test for cells drawing with the wrong background inside an orlando code block: it stages the vendored plugin like `orlando_load` and hammers a fenced-code document with seeded-random scrolling, motion, edit+undo, and fence churn. Target `//crates/wolf-ffi:orlando_bg_stress` stages the nvim runfiles, `//bazel/orlando:orlando_tree`, and `//bazel/lighthouse:lighthouse_tree`, runs unsandboxed, and is `size = "medium"`; it skips without the orlando tree, and lighthouse is optional. Inside the Linux devShell both trees are exported, so it runs there against the vendored colorscheme rather than Neovim's defaults.

**Covers**

- After every op, at idle: each visible row's text equals its buffer line, and every cell of a code-block row shares one background.

**Gotchas**

- It exists because wolf-core's `grid_line` clamped a zero-width clear-to-EOL `repeat` up to 1, writing a stray default-background cell that Neovim's shadow grid never repaints. Checks run only at idle, so a failure means persistent divergence, not a transient frame.
- The block background must differ from the default background, so the check cannot pass vacuously.
- The document's block line ranges are pinned and asserted; edit `DOC` and you must update them. Seed and iteration count come from `WOLF_STRESS_SEED` / `WOLF_STRESS_ITERS`.

#### `orlando_load.rs`

Real-nvim proof that the captive `runtime/nvim/init.lua` finds a sibling vendored `orlando/` tree, puts it on `runtimepath`, and sources it. Target `//crates/wolf-ffi:orlando_load` stages the nvim runfiles plus `//bazel/orlando:orlando_tree` (`WOLF_TEST_ORLANDO_DIR`) and runs unsandboxed; the Linux devShell exports the same variable from its own orlando derivation, so the test asserts on both platforms and loud-skips only where the tree is absent.

**Gotchas**

- `init.lua` self-locates the plugin relative to its own file, so the test rebuilds the bundle layout (`init.lua` beside `orlando/`) in a temp dir rather than pointing at the staged tree.
- The bridge has no Lua-eval accessor, so `vim.g.loaded_orlando` and `require("orlando")` are read back from a sentinel file written by a typed `:lua vim.fn.writefile(...)`.

#### `pane_status.rs`

Real-nvim coverage of the per-pane statusbar bridge: `pane_status_for_grid` and the opaque `FfiPaneStatus` accessors. It opens one file, splits, opens a second, and requires the two grids to report distinct names — the assertion that makes the status per-window rather than global. A second case opens the terminal drawer and requires its grid to report `sh` with an empty `display_path()`.

**Gotchas**

- `abs_path()` is the raw, never-relativized buffer path, which core canonicalizes when it applies buffers, so compare against a canonicalized expectation.
- The drawer case sets the process-global `SHELL` to `/bin/sh` before start, because the drawer runs the default shell and the status names its program; that fixes the expected name. The other case opens no terminal, so `SHELL` does not reach it.

#### `panes.rs`

Real-nvim coverage of the split-panes bridge — `windows()`, `active_win`, `grid_for_win`, `read_frame_for_grid`, `drain_intents`, `resize_grid`, `focus_win` — over a split/resize/focus/close sequence.

**Gotchas**

- `drain_intents` drains, so accumulate intents across polls and keep the scalar fields; the opaque intent cannot be retained.
- Drive layout changes with Ex commands rather than `<C-w>` chords: both emit the same intent, but the Ex path is deterministic headless.
- Closing a window emits no intent — it is observed by the window vanishing from `windows()` and `grid_for_win` returning 0.
- Grid 1 is the outer cmdline strip, so pane assertions filter to grids `>= 2`.

#### `preview.rs`

**Covers** — the Markdown-preview bridge: the `is_markdown_active` gate, the in-place `open_preview()` and its round-trip with `edit_source()` including scratch reuse across cycles, the `previews()` rows (two panes previewing one source share the scratch), the buffer picker's one-row-per-file union with no `Preview: ` rows, and `render_preview` HTML (headings, slugs, LaTeX).

Also `preview_buffer(win, bufnr)` — markdown binds and returns the source bufnr, non-markdown returns 0, an unsaved `Untitled.md` works — `preview_file(win, path)` link-follow with the source left buflisted only on success, and the scroll-sync cursor join: a row's `source_cursor_line()` / `source_cursor_col()` matching `Snapshot.markdown_cursors` for its own source buffer, and the `line == 0` sentinel a background-loaded source produces. Real nvim; target `//crates/wolf-ffi:preview` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`). Each case seeds its own temp cwd and polls its own and [the shared](#the-shared-harness--commonmodrs) `wait_for_*` helpers.

**Gotchas** — the startup buffer is already a markdown `Untitled.md`, so `wait_for_markdown_active(true)` returns instantly across a markdown-to-markdown `:e`; use `wait_for_current_file` as the switch barrier before a synchronous `open_preview`. The temp cwd is nvim's working dir and search root, so keep it alive until after `shutdown()`.

#### `rebuild_tab.rs`

**Covers** — `WolfCoreHandle::rebuild_tab(&FfiAppTab)` on a tab committed through the `wolf_ffi_app_state_*` builder, read back and passed through `restored()`, as the macOS launch does: a vertical tab of two edit panes rebuilds into two distinct window handles in leaf order, each showing its pane's file; a tab of an edit pane and a terminal pane rebuilds, on a fresh core, with a session bound into the terminal pane's window only. Real nvim; target `//crates/wolf-ffi:rebuild_tab` (staged nvim runfiles, `tags = ["no-sandbox"]`).

**Gotchas** — one `#[test]` only, for the same `WOLF_STATE_DIR` reason as [`app_state.rs`](#app_staters). Paths are matched on their basenames, because nvim reports the temp dir under `/private/var` where the test created it under `/var`.

#### `recent_dirs.rs`

**Covers** — `WolfCoreHandle::recent_dirs()`, the global folder MRU read back newest-first after driving `:cd`; a deleted folder omitted while the other stays, then listed again in its old place once recreated, which proves the store kept its row. Last, `record_recent_dir` puts the launch cwd, which no `:cd` recorded, at rank 0. Real nvim; target `//crates/wolf-ffi:recent_dirs` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — deliberately a single `#[test]`: it sets the process-global `WOLF_STATE_DIR` before start, and the store opens `wolf.sqlite` once at core start, so new cases belong inside that test. The MRU is global, so the test asserts membership and order rather than length. nvim's launch cwd is not in it: `apply_cwd` skips the flagged initial emit.

#### `search.rs`

**Covers** — the content-search bridge: `start_search(query, use_regex, case_sensitive, all_files) -> FfiSearch`, the `projection(budget)` columns decoded into file and line rows with their truncation flags, highlight ranges and empty notice, `ignorecase()`, and `open_at(path, line, col)`. Real nvim plus a real `rg` child; target `//crates/wolf-ffi:search`, which additionally stages `//bazel/rg:rg_tree` and wires `WOLF_RG_BIN`, and fails without nvim but skips loudly without rg.

**Gotchas** — The seeded `notes.txt` is there to prove the non-`all_files` filter drops it.

#### `state_isolation.rs`

**Covers**

That the harness's state-dir funnel keeps a real-nvim test off the user's Wolf state dir. The visible test re-executes its own binary twice, each child under a scratch `HOME` holding a planted `runtime_user/init_user.lua` that sets `ignorecase`. `isolated_payload` asserts `state_dir()` left the plant, `ignorecase` stays off, and nothing was written there; `control_payload` aims `WOLF_STATE_DIR` at the plant and asserts `ignorecase` is on and the harness kept that dir. Real nvim; target `//crates/wolf-ffi:state_isolation` (staged nvim runfiles, `tags = ["no-sandbox"]`, and a direct `//crates/wolf-core:wolf_core` dep for `state_dir()`).

**Decisions**

- The re-exec and its checks are [`wolf-test-support`'s harness](../../wolf-test-support/src/README.md#reexecrs), shared with wolf-gnome's guard.
- The control payload is what makes the isolated `!ignorecase` non-vacuous.

**Gotchas**

- Both payloads show as ignored and run only through the parent.
- `PLATFORM_STATE_REL`'s Linux arm, which [must match](../../wolf-test-support/src/README.md#reexecrs) `state_dir()`'s default, runs here only under `cargo test` on Linux.

#### `tabpages.rs`

**Covers** — core's tabpage handle methods across the bridge, for a front-end whose tabs are tabpages of one Neovim (`current_tabpage`, `create_tabpage`, `active_tabpage`, `set_current_tabpage`, `cwd_for_tabpage`, `close_tabpage`) plus their neutral values after `shutdown()`. Real nvim; target `//crates/wolf-ffi:tabpages` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — one `#[test]`, which also sets the process-global `WOLF_STATE_DIR` for shutdown-flush hygiene. The `:vsplit`-then-switch-away-and-back step is the point of the test, not setup: it proves each window handle re-resolves to a live, paintable grid after a tabpage switch.

#### `terminal.rs`

**Covers** — the drawer through `WolfCoreHandle::toggle_terminal()`: its `DRAWER_OPEN` window showing a session that answers a typed line, hiding with the session kept, reopening on the same session, closing when its shell exits, a new session on the next toggle, and its full-width default. Also `terminal_cwd` and `queue_bind_terminal`, and both refusing an unknown id or target. Real nvim and the default shell, pinned to `/bin/sh`; target `//crates/wolf-ffi:terminal` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`, `medium`).

**Gotchas** — drive the handle method, not `:WolfTerminal`; the Ex command only enqueues an `FfiCommand` and there is no front-end dispatcher here to call the method back. Nothing drains layout intents, so they accumulate, and the test polls `drain_intents()` for the kind it wants.

#### `terminal_bridge.rs`

**Covers** — the [terminal-session surface](../src/README.md#terminal-sessions): opening into a window or a split, re-binding, `FfiWinBuffer::terminal`, every packed colour, flag, underline, width and cursor-style discriminant, text, keys, paste, focus, drag selection, wheel scrollback, resize, close, and the empty answers of a shut-down handle. Real nvim plus a real `/bin/sh` in a pty; target `//crates/wolf-ffi:terminal_bridge` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — an interactive `/bin/sh` echoes what it is typed, so a test looks for the result of an expression the typed text does not contain. The byte-level tests run `cat -v` under `stty raw -echo` behind a ready marker and read only the rows after it.

To print a session's cells and colours while debugging, add a scratch `#[test]` here that opens the session with `start`, `open` and `wait_frame`, as `open_terminal_binds_the_window_and_publishes_styled_cells` does. `frame_text` and `row_text` give the text, and each `FfiTerminalCell` of `row_cells(row)` gives `fg()` and `bg()`, an `FfiColor` with a packed `rgb` and a `set` bit, and its `flags()`. Run it with `--nocapture`, which Bazel takes as `--test_arg=--nocapture`, then delete it.

#### `terminal_lighthouse.rs`

**Covers** — a session's 16 ANSI colours under the vendored Lighthouse: every foreground and background cell matching Lighthouse's dark `g:terminal_color_0` to `_15`, then, after `set_background(false)`, the same open session matching the light ones. Real nvim over a temp `init.lua` beside a copy of the tree, as `lighthouse_load.rs` stages it, and a real `/bin/sh`; target `//crates/wolf-ffi:terminal_lighthouse` (nvim runfiles plus `//bazel/lighthouse:lighthouse_tree` as `WOLF_TEST_LIGHTHOUSE_DIR`, `tags = ["no-sandbox"]`). It skips as `lighthouse_load.rs` does.

**Gotchas** — every run prints a table of index, escape code, expected and measured colours, which `--nocapture` shows. No printed cell is bold, so no brightening enters the comparison.

#### `terminal_terminfo.rs`

**Covers** — `wolf_ffi_start` reading `WOLF_TERMINFO_DIR`, so a session's shell gets `TERM=xterm-ghostty` and that `TERMINFO` over an inherited decoy. Core's choice itself is `crates/wolf-core/tests/terminal_terminfo.rs`' case. Real nvim and a real `/bin/sh`; target `//crates/wolf-ffi:terminal_terminfo` (nvim runfiles plus `//bazel/ghostty-vt:ghostty_terminfo` as `WOLF_TEST_TERMINFO_DIR`, `tags = ["no-sandbox"]`).

**Gotchas** — it sets `WOLF_TERMINFO_DIR`, `TERM` and `TERMINFO` in its own process, so it stays the only test in its binary. It panics when `WOLF_TEST_TERMINFO_DIR` does not resolve.

#### `theme.rs`

**Covers** — `theme_titlebar_bg()` / `theme_titlebar_fg()` and the frame's pre-resolved `cursor_fill()` / `cursor_glyph()`, across defining and then clearing the `WolfTitlebar` and `WolfCursor` highlight groups. Real nvim; target `//crates/wolf-ffi:theme` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — follow every `:hi` mutation with an explicit `:doautocmd ColorScheme`: theme detection rides that autocmd and a plain `:hi` does not fire it. The target stages the repo `init.lua` with no lighthouse sibling, so no colorscheme defines the Wolf groups at startup; startup pickup from a real scheme is `lighthouse_load.rs`'s job.

#### `tree_search.rs`

**Covers** — the file-tree sidebar surface: `start_tree_search()`, `children_of(dir)` with the `FfiTreeNode` accessors, `rel_path_for(abs)`, the free function `wolf_ffi_ancestors_to_reveal`, and `cwd()` / `current_file()` round-tripped through `open`. Real nvim; target `//crates/wolf-ffi:tree_search` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — the seeded cwd carries a dotfile and a `.gitignore` plus the file it ignores on purpose; directories-before-files case-insensitive ordering, dotfile inclusion, and gitignore exclusion are all asserted against that exact layout. Path comparisons canonicalize, so the macOS `/var` to `/private/var` symlink does not break them.

#### `tree_search_rescan.rs`

**Covers** — the fs-event rescan reaching the tree bridge end to end: a long-lived `start_tree_search()` session gains a root node for a file created through typed keystrokes (`:e` / insert / `:w`), loses it after `remove_file` plus `:bdelete!`, advances `version()` on each swap, and keeps the directories-before-files ordering across the swaps. Real nvim; target `//crates/wolf-ffi:tree_search_rescan` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — the write assertion requires both the new node and a `version()` advance before declaring the rescan landed, because the version is what wakes the Swift side into `scheduleRefresh()`; a node without a bump is an invisible update in the real UI. Keystrokes go through `send_key` / `FfiKeyEvent` — the same path the generated Swift glue drives — never a convenience method.

#### `treesitter_highlight.rs`

**Covers** — the captive `init.lua` treesitter block, in two tests. The first opens a markdown buffer and reads back two sentinels: that treesitter is attached to it, and, the discriminating one, that a fenced `go` block yields an injected `go` langtree, which proves nvim-treesitter's `injections.scm` and the vendored grammar both reached `runtimepath`. The second covers the resolver in front of the gate: with decoy siblings staged and the environment also valid, the siblings win; a stale environment path with no siblings degrades to the bare-checkout no-op, observed as the absent augroup.

Real nvim plus queries and parsers trees from either provider, so both platforms run it; target `//crates/wolf-ffi:treesitter_highlight` adds `//bazel/nvim-treesitter:nvim_treesitter_tree` and `//bazel/treesitter-parsers:parsers_tree` to the nvim runfiles (`tags = ["no-sandbox"]`), and the first test skips loudly only where neither resolves.

**Gotchas** — the attached-to-the-buffer sentinel is a precondition, not evidence for the gate: the pinned Neovim starts treesitter on a markdown buffer by itself, so it reads true with the gate absent, and only the langtree sentinel discriminates. The `init.lua` block self-locates its siblings relative to its own directory, so the first test copies the real one and both trees into one temp dir; pointing nvim at the staged paths would not exercise the gate. The resolver test spawns nvim directly, because the bridge offers no per-spawn environment and mutating the process-wide one would turn its neighbour into a silent skip. Facts come back through a sentinel file nvim writes via `:lua vim.fn.writefile(...)`, since the bridge has no Lua-eval accessor.

#### `treesitter_parser_abi.rs`

**Covers** — that a compiled parser `.so` from a vendored parsers tree is ABI-compatible with the pinned Neovim: `vim.treesitter.language.add` by absolute path succeeds, and parsing yields an error-free `source_file` root. Real nvim plus a parsers tree from either provider — the Bazel-staged `//bazel/treesitter-parsers:parsers_tree` through `WOLF_TEST_PARSERS_DIR`, or the devShell's `WOLF_PARSERS_DIR`; target `//crates/wolf-ffi:treesitter_parser_abi` wires the first alongside the nvim runfiles (`tags = ["no-sandbox"]`). It skips loudly only when neither resolves, or when the go parser is missing from the one that did.

**Gotchas** — the two providers lay the tree out differently, nested `parsers/parser/<lang>.so` under Bazel and flat `parser/<lang>.so` from the devShell's `symlinkJoin`, and the probe accepts either. Scope is ABI only: it uses the captive `init.lua` unchanged, stages no sibling bundle, and never enables highlighting, which is `treesitter_highlight.rs`'s job. Results come back through a sentinel file, as with that sibling.

#### `unicode_key.rs`

**Covers** — the composed-character delivery path: a modifier-free `FfiKeyEvent { kind: char }` per Unicode scalar, the exact shape Swift's `KeyComposition.charEvents` emits, lands verbatim in insert mode both singly and as a two-scalar run that wolf-core fuses into one `nvim_input`. Real nvim; target `//crates/wolf-ffi:unicode_key` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — `FfiFrame` carries no sequence number, so a new case polls `read_frame()` and searches the flattened grid text rather than asserting once.

#### `untitled.rs`

**Covers** — anonymous-buffer naming over the existing `new_buffer` / `chdir` / `open` / `current_file` / `is_markdown_active` surface: the un-numbered first `Untitled.md`, the collision walk over both live buffers and files on disk, the absence of any write before an explicit `:w`, and chdir re-homing an untouched anonymous buffer while leaving a real file alone. Real nvim; target `//crates/wolf-ffi:untitled` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — each `#[test]` starts its own core through the local `start_core` on a fresh temp cwd, and the on-disk-collision case depends on that cwd being empty except for the file it seeds.

#### `win_buffer.rs`

**Covers** — `win_buffer(win)` reading a window on a tabpage that is not current: a window opened on one tabpage still reports its file after a second tabpage becomes current, while an unknown window and a shut-down core report nothing with an empty path. Real nvim; target `//crates/wolf-ffi:win_buffer` (staged nvim runfiles or `WOLF_NVIM_BIN`, `tags = ["no-sandbox"]`).

**Gotchas** — one `#[test]`, because it sets the process-global `WOLF_STATE_DIR` for the shutdown flush and a sibling in the binary would race it. The test polls `grid_for_win(win1) == 0` before the read, so the premise that the window left the current-tabpage `windows` map is measured: if Neovim ever kept it bound, the premise fails rather than the read passing vacuously.

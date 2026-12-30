# wolf-ffi/tests

Integration tests for the [`wolf-ffi`](../README.md) bridge surface. Most drive a real, pinned Neovim rather than a mock, because what is under test is a live RPC round-trip across the FFI boundary.

```sh
cargo test -p wolf-ffi                     # all of them, on the Linux and Nix path
bazel test //crates/wolf-ffi:bridge_smoke  # one target, on the macOS Bazel host
```

The rationale for the conventions below is in [the decisions of wolf-ffi's tests](../../../notes/crates-wolf-ffi-tests-decisions.md).

## What the tests cover

Each file's `//!` doc says what it covers.

Together the files cover the handle's lifecycle, frames, wake routing and a panicking call; key, mouse, scroll and composed-character input; the command line, completion popup and toasts; panes, windows, the statusbar, and the published pane layout and its operations; commands, the command palette, the close answers and the Edit in Place command, with the layout's column of the panes that edit in place; the file picker, file tree, content search, buffer picker, navigation history and recent folders; the preview, its links, images and other-pane commands; and terminal sessions.

For an edit pane that edits in place, they cover its page, its window's frame and the patch from one of its bodies to a later one.

They also cover the theme and the vendored colorscheme, plugin and treesitter trees; the open channel with its window commands and queries, and Open Folder; a core's saved tab committed through the app-state builder; and, headlessly, frame and toast packing, the cell shapes' columns, the answers of the stylesheet's check, its swap check, the active range's check and the page logic's call and patch checks, config, licence notices and the application state.

- `bridge_smoke.rs` is the baseline: a core from start to shutdown with no Swift.
- `generated_bindings.rs`, `guard_rule.rs`, `no_nvim.rs` and `state_isolation.rs` guard the bindings, the [guard rule](../src/README.md#crossing-the-boundary) and the harness.
- `terminal_lighthouse.rs` prints its colour table on stderr on every run, which `-- --nocapture` shows under Cargo, and `--test_output=all --test_arg=--nocapture` under Bazel.
- `orlando_bg_stress.rs` takes its seed and iteration count from `WOLF_STRESS_SEED` and `WOLF_STRESS_ITERS`.
- `session_handle.rs` covers a handle on a session server, of this machine or another, a handle on another machine searching its session's files; the broker calls and an attach on another machine, through a stand-in for `ssh` that replays their frames; a machine `ssh` cannot reach; and an attach to a server of another version, which says so, with its session's restart refused for unsaved work or failing to start.

  It serves its sessions on sockets under a state dir relative to a short base it enters once, since a socket path's length is capped ([why](../../../notes/crates-wolf-core-tests-decisions.md#relative-socket-paths)).

## Adding a test file

Cargo discovers every `tests/*.rs`. **Bazel does not.** A new file needs a matching target in [`../BUILD.bazel`](../BUILD.bazel) or it runs under `cargo test` alone, which makes it a silent macOS-only gap. Declare it by kind:

- **Real-nvim** — `wolf_nvim_test(name = "<file stem>")`, the [macro](../../wolf-test-support/README.md#declaring-a-real-neovim-test) that supplies the harness, the staged nvim and `init.lua`, their env and `no-sandbox`. A call passes only what its test adds: `size`, a `data` entry with the `env` value naming it, or `deps`. [`nvim-test-macro`](../../../tools/lint/README.md#nvim_test_macro) fails a file with `mod common;` and no call, and a call whose file has none.
- **Headless** — a plain `rust_test` with no `common/`, carrying only what its test adds: `deps`, `size`, a `data` entry with the `env` naming it, as `generated_bindings` stages `:gen_bindings` and `dom_metrics_bridge` wolf-core's stylesheet, active-range and parts fixtures. `open_requests` and `window_queries` also carry `no-sandbox`, since the macOS build sandbox forbids their sockets.

A test needing a vendored tree or tool adds it as `data` with the `env` its resolver reads, as `search` stages `rg` and the treesitter targets their trees. Every target is `//crates/wolf-ffi:<file stem>`.

## The shared harness — `common/mod.rs`

The module re-exports the helpers wolf-core's, wolf-ffi's and wolf-gnome's tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) points to their rules, and its module doc names its own helpers.

A file with `mod common;` never defines a name the module defines or re-exports, and a helper with another contract takes another name; [`shared-helpers`](../../../tools/lint/README.md#shared_helpers) fails it.

A test starts its core through `start_attached`, or through `start_core`, which returns before the core attaches, when it stages an `init.lua` of its own or needs no attach.

A test with `mod common;` waits through the module's `wait_for_…` helpers, or through `poll`, `poll_until` or `poll_last` for a condition of its own, never a deadline loop of its own, so every wait is bounded by `FLUSH_TIMEOUT` and polls every `POLL_INTERVAL` ([why](../../../notes/crates-wolf-ffi-tests-decisions.md#shared-waits)). A check that must hold throughout a settle pause keeps a loop of its own, since no condition ends it early, and so does `orlando_bg_stress.rs`'s `settle`, whose cadence is part of what it calls idle.

A test that finds no Neovim fails, unless `WOLF_TEST_ALLOW_NVIM_SKIP=1` makes it a loud skip; `no_nvim.rs` guards both outcomes. `nvim_bin_or_skip()` is also the state-dir funnel, so every test calls it before `wolf_ffi_start`, and `state_isolation.rs` guards that ([why](../../../notes/crates-wolf-ffi-tests-decisions.md#testing-posture)).

The helper publishes `WOLF_NVIM_BIN`, so a test body sets none: a `set_var` of it races its neighbours' environment reads in a binary of several tests.

## Conventions

- A case that writes a process-global variable, such as `WOLF_STATE_DIR`, `WOLF_CONFIG_DIR` or `WOLF_TERMINFO_DIR`, or registers a process-wide wake, the open listener or the app-state scratch, or opens the shared app-state store, which opens once per process in the state directory it first finds, is its binary's only `#[test]` or holds its file's lock. `pin_default_shell` sets `SHELL` once, before any core starts ([why](../../../notes/crates-wolf-core-tests-decisions.md#process-global-state)).
- The startup buffer is a named, Markdown-typed `<cwd>/Untitled.md`. So after an `:e` a case waits on `current_file()`, through `wait_for_current_file`, never on [`is_markdown_active()`](../src/README.md#preview), before a synchronous call such as `open_preview`, and history depths are asserted relative to its row.
- A case drives the handle method, never its `:Wolf…` Ex command, which only enqueues an `FfiCommand` no front-end is present to dispatch; `commands.rs` covers that channel.
- A plain `:hi` fires no `ColorScheme`, so a case follows it with `:doautocmd ColorScheme`.
- `FfiFrame` carries no `seq`, so a case polls `read_frame()` to a timeout rather than reading once.
- Temp paths are canonicalized before comparison ([why](../../../notes/crates-wolf-core-tests-decisions.md#canonical-temp-paths)).
- A discriminant a test checks is a literal or a local constant, kept in sync by hand. A `command_kind` is the exception: a test reads it by registry id through `wolf_ffi_command_kind`, and `commands.rs` pins each one to its `COMMAND_SPECS` row ([why](../../../notes/crates-wolf-ffi-tests-decisions.md#discriminants-as-literals)).
- A test of a vendored tree copies `init.lua` and the tree into one temp dir with `copy_dir_recursive`, rather than pointing Neovim at the staged tree ([why](../../../notes/crates-wolf-ffi-tests-decisions.md#the-bundle-layout)).
- The bridge has no Lua-eval accessor, so a case reads Neovim's state from a sentinel file that a typed `:lua vim.fn.writefile(…)` writes.
- A missing vendored tree, or `rg` for `search.rs`, is a loud skip through its resolver. A missing Neovim fails, and so does `terminal_terminfo.rs` without `WOLF_TEST_TERMINFO_DIR`.
- An absence asserted after an asynchronous action waits a settle pause first ([why](../../../notes/crates-wolf-ffi-tests-decisions.md#settling-before-an-absence)).
- `drain_intents` drains, so a case keeps what each poll drained. An interactive `/bin/sh` echoes what it is typed, so a case looks for the output of an expression the typed text does not contain.

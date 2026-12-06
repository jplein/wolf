# wolf-test-support

The real-`WolfCore` test harness shared by the integration tests of [`wolf-core`](../wolf-core/tests/README.md), [`wolf-ffi`](../wolf-ffi/tests/README.md) and [`wolf-gnome`](../wolf-gnome/tests/README.md). It resolves the pinned Neovim, the captive `init.lua` and Bazel runfiles, gives each core a temp cwd and the test binary a throwaway `WOLF_STATE_DIR`, builds `CoreConfig`s, waits on the wake channel, and opens and reads terminal sessions. It also holds the state-isolation guards' re-exec harness and the Lighthouse colour oracle, which reads a test's expected colours from the pinned `lighthouse.lua`.

Each consumer's `tests/common/mod.rs` re-exports what its tests use and keeps that crate's own helpers, which its tests README describes.

## How a consumer reaches it

- Cargo: a `[dev-dependencies]` path entry in the consumer's `Cargo.toml`. wolf-gnome has no Bazel target, so this is its only route.
- Bazel: `//crates/wolf-test-support:wolf_test_support`, a `testonly` `rust_library`. A real-Neovim target is a [`wolf_nvim_test`](#defsbzl), which names it. A plain `rust_test` using the harness without Neovim, such as wolf-core's `wolf_command`, names it in `deps` itself, because `all_crate_deps` never lists a workspace member.

It is never a normal dependency of a shipped crate. Bazel enforces that through `testonly`; Cargo enforces nothing, so it is a rule to keep.

The `wolf-core-deps` gate lists its dependency graph beside wolf-core's, for the reason [the one hard rule](../../notes/crates-wolf-core-decisions.md#the-one-hard-rule) gives. It depends on wolf-core and `std` alone.

**Gotchas**

- wolf-core's own `#[cfg(test)]` modules cannot use it. It links wolf-core's library, whose types are distinct from those of the crate under unit test.

## Public API surface

Everything is at the crate root as `wolf_test_support::…`. [`src/README.md`](src/README.md) has the detail.

| Module           | Entry points                                                                                                                                           |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `lib.rs`         | `DEFAULT_COLS`, `DEFAULT_ROWS`, `FLUSH_TIMEOUT`, `POLL_INTERVAL`, `deescape`                                                                           |
| `reexec.rs`      | `PLANT_ENV`, `PLANT_BODY`, `PLATFORM_STATE_REL`, `ScratchDir`, `plant_home`, `run_child`, `assert_child_passed`, `list_tree`, `planted_home_or_return` |
| `resolve.rs`     | `require_nvim_bin`, `nvim_bin_or_skip`, `NVIM_SKIP_ENV`, `rg_bin_or_skip`, `init_lua_path`, `resolve_runfile_value`, `resolve_test_runfile`            |
| `core_config.rs` | `config`, `config_in`, `fresh_cwd`, `unique_temp_dir`, `hermetic_state_dir`                                                                            |
| `wake.rs`        | `FlushWaiter`, `wake_channel`, `recording_wake_channel`, `WakeLog`, `start_core_sized`                                                                 |
| `terminal.rs`    | `pin_default_shell`, `sh_script`, `open_session`, `frame_of`, `frame_text`, `poll_frame`, `wait_for_text`                                              |
| `lighthouse.rs`  | `Lighthouse`, `Background`, `rgb8`, `LIGHTHOUSE_DIR_ENV`                                                                                               |

## Declaring a real-Neovim test

#### `defs.bzl`

Purpose: `wolf_nvim_test`, which declares each real-Neovim integration test of wolf-core and wolf-ffi.

**Public API** — `wolf_nvim_test(name, size = "small", data = [], env = {}, deps = [], **kwargs)` declares a `no-sandbox` `rust_test` over `tests/common/mod.rs` and `tests/<name>.rs`. It stages `//bazel/nvim:nvim_tree` and `//runtime/nvim:init.lua`, names them in `WOLF_NVIM_BIN`, `WOLF_TEST_NVIM_DIR` and `WOLF_TEST_INIT_LUA`, and links the package's library, this crate and the normal and dev crate deps. `data`, `env` and `deps` add to that set; `**kwargs` goes to `rust_test`.

**Decisions**

- `no-sandbox`, not `local`: nvim cannot spawn under the macOS build sandbox, and `no-sandbox` keeps result caching.
- Normal plus dev deps, as Cargo gives them: the dev map alone omits tempfile, a normal and a dev dep of wolf-core.
- The relative `WOLF_NVIM_BIN` is ignored by the harness ([why](src/README.md#resolvers)).

**Gotchas**

- An extra `data` entry and the `env` value naming it go together: `$(rootpath)` accepts only a label in `data`.
- The package's library must be named for its directory, `-` as `_`, as `:wolf_core` is, or analysis fails.
- A headless test stays a plain `rust_test`.

## Building and testing

It has no tests of its own: the consumers' suites exercise it.

```sh
nix develop --command cargo clippy -p wolf-test-support -- -D warnings   # Linux
bazel build //crates/wolf-test-support:wolf_test_support                 # macOS
```

On macOS, clippy and rustfmt reach the crate through `//tools/lint:clippy_test_support` and `:rustfmt_test_support`; see [`tools/lint`](../../tools/lint/README.md).

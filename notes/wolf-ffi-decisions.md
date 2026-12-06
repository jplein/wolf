# wolf-ffi decisions

Last verified at commit `7b9be3dba8bdc5ece1a2577620736718aeabb32c`.

The durable constraints behind the Rust-to-Swift bridge. Read this before changing anything here — most of the surface is an ABI contract, so a change that compiles can still break a consumer silently. Per-file detail lives in [`src/README.md`](../crates/wolf-ffi/src/README.md).

## Containment

swift-bridge is confined to this crate's dependency graph and never enters [`wolf-core`](../crates/wolf-core/README.md)'s tree. That is what keeps core's one hard rule enforceable; see [wolf-core's decisions](crates-wolf-core-decisions.md#the-one-hard-rule).

## The wake is a registered C function pointer, not `extern "Swift"`

```c
void wolf_ffi_set_wake(void (*wake)(uint64_t token));   // generated/wolf_ffi_wake.h
```

The obvious design is an `extern "Swift"` symbol, and it is wrong here: a Rust-only integration test could never resolve one at link time. Registration keeps `wolf_ffi_start` linkable and runnable with no Swift runtime present, which is what lets the real-nvim tests drive the bridge at all. An unregistered wake is a harmless no-op.

Each per-core callback carries the firing core's wake token, a `u64` minted in `wolf_ffi_start`, so one process-global callback routes each wake to the right core without clobbering. The token identifies one core, which on macOS is one tab's captive Neovim, and the front-end hands the wake to that tab.

The wake fires on whichever thread made the change: a tokio worker for a redraw, the caller's thread for a liveness change inside `block_on_rpc` or `restart_nvim` and for a content search started with no `WOLF_RG_BIN`, which on macOS is the main thread, and a terminal session's `wolf-term-<id>` reader thread for its frames. So the registered thunk always defers to the main queue and never runs the pass inline: off the main thread the pass would touch AppKit, and on it the pass would run in the middle of the core call that fired the wake.

The wake must not touch the `!Send` handle, which is precisely why identity crosses the boundary as a plain `Send` scalar rather than a pointer. The registered thunk must stay `@convention(c)`, so it can capture nothing but globals.

## Wake channels

Each is registered independently:

| Registration                   | Fires for                                             |
| ------------------------------ | ----------------------------------------------------- |
| `wolf_ffi_set_wake`            | The editor render stream and terminal frame publishes |
| `wolf_ffi_set_filesearch_wake` | File-picker traversal                                 |
| `wolf_ffi_set_tree_wake`       | File-tree traversal                                   |
| `wolf_ffi_set_search_wake`     | Content-search results                                |
| `wolf_ffi_set_open_wake`       | An open request the listener took, with token `0`     |

The open wake is process-wide, because one listener serves the app rather than one core, so its token is always `0`, and it fires on the listener's connection threads rather than on tokio's.

This distinction governs regeneration. An additive `WolfCoreHandle` method rides an existing wake and its regen touches only `wolf-ffi.swift` and `wolf-ffi.h`, leaving `wolf_ffi_wake.h` byte-identical. Only a genuinely new streaming channel adds a registration, and that is the change worth scrutiny — it means a new callback the front-end must register and a new thread-safety question to answer.

## Discriminant tables are append-only

The `u8` discriminant modules in `src/lib.rs` are the ABI, and [`src/README.md`](../crates/wolf-ffi/src/README.md#discriminant-tables) lists their tables. Swift decodes raw integers, so renumbering an existing value silently changes behavior on the other side of the boundary rather than failing to compile.

Append at the end, never renumber or reuse. `command_kind` is contiguous from `0` and is the Rust side's record of each `wolf_core::Command` discriminant. The `//crates/wolf-ffi:commands` test requires every `COMMAND_SPECS` row to drain as its index, which turns a renumbering or a reorder into a test failure, and `CommandSeamTests` checks Swift's decode against it over the bridge.

## Editor frames cross shared, a row at a time

`grid_frame` shares core's published `Arc<GridFrame>` and a clone of the same snapshot's `HighlightTable`, whose entries core keeps behind an `Arc` (`HighlightTable::attrs` in `crates/wolf-core/src/render.rs`). So taking a frame copies no cell or entry and holds no lock afterwards, and a held frame keeps resolving as it did when taken.

A row crosses as one `FfiGridRow` of flat arrays, each cell resolved once, because an opaque object per cell costs an allocation and a bridge call per accessor. Its text is one string with byte ends. `FfiSearchProjection` crosses as flat columns for the same reason, so a version crosses in a fixed number of calls whatever its row count.

The cursor crosses on the frame as `FfiGridFrame::cursor`, read from the same snapshot, so the painter's cursor and rows describe one flush.

A site that needs only a grid's size, the default colours, the cursor's grid or a viewport reads that accessor, because `read_frame_for_grid` resolves and copies every cell.

## Generated bindings are committed

`generated/` holds the swift-bridge output plus two hand-written files:

- `SwiftBridgeCore.swift` / `SwiftBridgeCore.h` — the shared swift-bridge runtime.
- `wolf-ffi.swift` / `wolf-ffi.h` — this crate's bridge.
- `wolf_ffi_wake.h` — the hand-written wake registrations.
- `module.modulemap` — exposes the C headers to Swift as the `WolfFFI` module, matching the `import WolfFFI` line `gen_bindings` prepends to the generated Swift and the `swift_interop_hint` in `BUILD.bazel`.

```sh
bazel run //crates/wolf-ffi:gen_bindings                       # rewrites generated/, then commit
CARGO_BAZEL_REPIN=1 bazel build //crates/wolf-ffi:wolf_ffi     # after a Cargo dependency change
```

`gen_bindings` must be a `bazel run` binary rather than a genrule: it writes in-tree by reading `BUILD_WORKSPACE_DIRECTORY`, which only `bazel run` provides, and a genrule cannot write into the source tree.

Swift compiles against the committed files, and C linkage carries no types, so a `lib.rs` signature changed without a regeneration still compiles and links, then corrupts arguments at run time. `//crates/wolf-ffi:generated_bindings` therefore regenerates into a scratch tree and fails on any difference from `generated/`.

## Testing posture

Tests drive a real pinned Neovim, never a mock, because the thing under test is a live RPC round-trip. They carry `tags = ["no-sandbox"]` since spawning a child nvim does not work under the macOS build sandbox; results are still cached.

A test that finds neither an absolute `WOLF_NVIM_BIN` nor the staged nvim tree fails, because a pass that ran nothing reads as coverage; `WOLF_TEST_ALLOW_NVIM_SKIP=1` turns that into a loud skip. Staging is `wolf_nvim_test`'s, so a real-nvim test declared as a plain `rust_test` fails on the Bazel host, and [`nvim-test-macro`](../tools/lint/README.md#nvim_test_macro) names the cause first by failing the declaration. See [`tests/README.md`](../crates/wolf-ffi/tests/README.md).

The harness keeps tests off the user's Wolf state dir by publishing a throwaway `WOLF_STATE_DIR` from `nvim_bin_or_skip()`, not by changing `HOME` or adding a Bazel `env`. A Bazel `env` value cannot expand to a per-run path, so it would share one fixed directory across concurrently running targets, and it does nothing for `cargo test`, which inherits the user's `HOME`. A scratch `HOME` for every target would also break wolf-core's `swap_recovery`, which needs the real one through `env_inherit`. `//crates/wolf-ffi:state_isolation` guards the funnel.

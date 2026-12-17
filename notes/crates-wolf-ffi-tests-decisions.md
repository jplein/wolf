# wolf-ffi/tests decisions

Last verified at commit `8e640dcc651285bf851bd7ae3295c52bd126af3c`.

The rationale behind the conventions of [`crates/wolf-ffi/tests/README.md`](../crates/wolf-ffi/tests/README.md).

## Testing posture

Tests drive a real pinned Neovim, never a mock, because the thing under test is a live RPC round-trip. They carry `tags = ["no-sandbox"]` since spawning a child nvim does not work under the macOS build sandbox; results are still cached.

A test that finds neither an absolute `WOLF_NVIM_BIN` nor the staged nvim tree fails, because a pass that ran nothing reads as coverage; `WOLF_TEST_ALLOW_NVIM_SKIP=1` turns that into a loud skip. Staging is `wolf_nvim_test`'s, so a real-nvim test declared as a plain `rust_test` fails on the Bazel host, and [`nvim-test-macro`](../tools/lint/README.md#nvim_test_macro) names the cause first by failing the declaration.

The harness keeps tests off the user's Wolf state dir by publishing a throwaway `WOLF_STATE_DIR` from `nvim_bin_or_skip()`, not by changing `HOME` or adding a Bazel `env`. A Bazel `env` value cannot expand to a per-run path, so it would share one fixed directory across concurrently running targets, and it does nothing for `cargo test`, which inherits the user's `HOME`. A scratch `HOME` for every target would also break wolf-core's `swap_recovery`, which needs the real one through `env_inherit`. `//crates/wolf-ffi:state_isolation` guards the funnel.

## Discriminants as literals

Swift mirrors each discriminant table by value, so the values are what is under test. A test that read the bridge's own constant would move with a renumbering instead of failing, so a test writes the value as a literal or a local constant.

A `command_kind` is pinned once, in `commands.rs`, which checks each drained kind and each `wolf_ffi_command_kind` lookup against the value its `COMMAND_SPECS` row takes, from `0` in order past each retired value, which the test writes as a literal, so a renumbered or reordered kind fails there. The other tests read the kind through the bridge's lookup, so an appended command needs no edit to them.

## The bundle layout

`init.lua` self-locates its vendored siblings from its own directory, so a test that pointed Neovim at the staged tree would skip the path the bundle runs. A test of a vendored tree therefore rebuilds the bundle's layout in a temp dir.

## Settling before an absence

The failure an absence check guards against, such as a stray split or a focus move, arrives asynchronously, so a check made at once passes vacuously. The check waits a settle pause first.

## Shared waits

Every wait in a file with `mod common;` goes through the polls of `common/mod.rs`, so the suite's timeout and poll cadence are wolf-test-support's `FLUSH_TIMEOUT` and `POLL_INTERVAL`, and a retune of either reaches every test. A deadline loop in a test file would carry its own copy of both, which a retune misses.

A check held throughout a settle pause is not a wait, since only the pause ends it, so it keeps its own loop. `orlando_bg_stress.rs`'s `settle` keeps one too: it counts a frame idle after a streak of identical reads at its own `IDLE_POLL`, so the shared cadence would change how long a frame must hold still.

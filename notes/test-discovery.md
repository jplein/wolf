# Test discovery

Last verified at commit `8e640dcc651285bf851bd7ae3295c52bd126af3c`.

Where each suite's test files are wired, for the rule in [`CLAUDE.md`](../CLAUDE.md) that every new test runs. A file left out of its target is skipped without an error.

- **Rust (`crates/*/tests/*.rs`)**: runs under both `bazelisk test` (macOS) and `cargo test` (Linux/Nix). `cargo test` discovers every `tests/*.rs`, but Bazel does not, so add a matching target in the crate's `BUILD.bazel`. A real-nvim test is a [`wolf_nvim_test`](../crates/wolf-test-support/README.md#declaring-a-real-neovim-test), which supplies the staged runfiles, the wired `WOLF_*` env and `no-sandbox`; a headless test is a plain `rust_test` that mirrors a sibling.

  [`nvim-test-macro`](../tools/lint/README.md#nvim_test_macro) fails a wolf-core or wolf-ffi file whose `mod common;` and declaration disagree. An unwired file is a macOS-only gap, so verify with `bazelisk test`. wolf-gnome has no `BUILD.bazel`, so its tests run under `cargo test` alone.

- **Swift (`crates/wolf-macos/Tests/WolfKeyMapTests/*.swift` and `crates/wolf-macos/Tests/WolfMacOSTests/*.swift`)**: each directory runs only through its `swift_test` target, `//crates/wolf-macos:WolfKeyMapTests` or `//crates/wolf-macos:WolfMacOSTests`, whose `srcs` globs the directory's `*.swift`. A new file directly in the directory, fixtures and helpers included, compiles into the test binary with no `BUILD.bazel` edit, and XCTest runs every `test…` method in it. A file in a subdirectory compiles into neither binary.
- **doc-lint (`tools/doc-lint/tests/*.rs`)**: doc-lint is a Cargo workspace of its own, outside the root one, so `cargo test --workspace` never reaches it; `gates.sh` runs it on Linux with `cargo test --manifest-path tools/doc-lint/Cargo.toml`. Bazel runs it only through the `rust_test` targets in `tools/doc-lint/BUILD.bazel`, so add a target for every new file.
- **Lint scripts (`tools/lint/*_test.sh`)**: each needs an `sh_test` in `tools/lint/BUILD.bazel` for macOS and a `run` line in the Linux gates of [`gates.sh`](../gates.sh). Neither side finds the script on its own. A test that needs the host Xcode `swift-format`, which Linux lacks, gets the `sh_test` only, and one that needs `cargo`, which the macOS dev shell lacks, the `run` line only. A test whose subject runs Bazel itself, as `nvim_probe_test.sh`'s probe does on macOS, gets a `run` line in both platforms' gates and no `sh_test`, since a test action cannot run its own workspace's Bazel.

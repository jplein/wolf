# wolf-test-support

The real-`WolfCore` test harness shared by the integration tests of [`wolf-core`](../wolf-core/tests/README.md), [`wolf-ffi`](../wolf-ffi/tests/README.md) and [`wolf-gnome`](../wolf-gnome/tests/README.md).

It resolves the pinned Neovim, the captive `init.lua` and Bazel runfiles, gives each core a temp cwd and the test binary a throwaway `WOLF_STATE_DIR`, builds `CoreConfig`s, starts a core in process or a client through a session server, waits on the wake channel, and opens and reads terminal sessions, its helpers taking any `CoreApi`. It also holds the state-isolation guards' re-exec harness and the Lighthouse colour oracle, which reads a test's expected colours from the pinned `lighthouse.lua`.

Each consumer's `tests/common/mod.rs` re-exports what its tests use and keeps that crate's own helpers, which its tests README describes. The rules a test follows in using the harness are in [`src/README.md`](src/README.md).

## How a consumer reaches it

- Cargo: a `[dev-dependencies]` path entry in the consumer's `Cargo.toml`. wolf-gnome has no Bazel target, so this is its only route.
- Bazel: `//crates/wolf-test-support:wolf_test_support`, a `testonly` `rust_library`. A real-Neovim target is a [`wolf_nvim_test`](#declaring-a-real-neovim-test), which names it. A plain `rust_test` using the harness without Neovim, such as wolf-core's `wolf_command`, names it in `deps` itself, because `all_crate_deps` never lists a workspace member.

It is never a normal dependency of a shipped crate. Bazel enforces that through `testonly`; Cargo enforces nothing, so it is a rule to keep.

The `wolf-core-deps` gate lists its dependency graph beside wolf-core's, for the reason [the one hard rule](../../notes/crates-wolf-core-decisions.md#the-one-hard-rule) gives. It depends on wolf-core and `std` alone.

wolf-core's own `#[cfg(test)]` modules cannot use it: it links wolf-core's library, whose types are distinct from those of the crate under unit test.

## Declaring a real-Neovim test

`wolf_nvim_test` in [`defs.bzl`](defs.bzl) declares each real-Neovim integration test of wolf-core and wolf-ffi: a `no-sandbox` `rust_test` over `tests/common/mod.rs` and `tests/<name>.rs`, staged with the pinned Neovim and `init.lua`. Its docstring gives its arguments and what it stages and links, and its comments the reasons.

## Test threads

A test binary that starts Neovims runs a bounded number of its tests at once, through libtest's `RUST_TEST_THREADS`, where libtest's default is one per CPU. Under Bazel, `wolf_nvim_test` sets it to `NVIM_TEST_THREADS` in [`defs.bzl`](defs.bzl) for every real-Neovim target of wolf-core and wolf-ffi, and a call's `env` can replace it. Under Cargo, the root [`.cargo/config.toml`](../../.cargo/config.toml) sets it for every `cargo test` in the checkout, wolf-gnome's cage smokes included, and a value already in the environment wins.

The Cargo value is no lower than `DEFAULT_SMOKE_JOBS_CAP` in `smoke_headless`, whose cage slots libtest's threads bound ([why](../../notes/crates-wolf-test-support-decisions.md#test-threads)).

Under Cargo, an exported `RUST_TEST_THREADS` above the root `.cargo/config.toml`'s value fails wolf-core's [`test_threads.rs`](../wolf-core/tests/test_threads.rs), and so does a `--test-threads` above the cap, which libtest takes over `RUST_TEST_THREADS`. Raise the cap only for a run without that file, such as `cargo test -p wolf-gnome`.

Under `cargo nextest run`, the Linux gate's runner, each test is a process of its own, so libtest's pool bounds nothing. There [`.config/nextest.toml`](../../.config/nextest.toml)'s `test-threads` bounds the tests at once across every binary, and it is no higher than the root `.cargo/config.toml`'s `RUST_TEST_THREADS`, which nextest also gives each test. `test_threads.rs` checks that through `NEXTEST_TEST_THREADS`, so a `-j` or an exported `NEXTEST_TEST_THREADS` above the cap fails it.

The cage smokes run in a test group of their own, which [Running the smokes](../wolf-gnome/tests/smoke_headless/README.md#running-the-smokes) describes. A binary runs once per test under nextest, so what the harness does once per binary, such as publishing `WOLF_STATE_DIR`, it does once per test there.

## Executables a test runs

A test writes each script or binary that it, or the code under test, runs through `write_executable`, never through `std::fs::write` or `std::fs::copy`, so that a fork on another test thread cannot leave the file busy when it runs ([why](../../notes/crates-wolf-test-support-decisions.md#executables-a-test-runs)).

A built binary that a test runs from a path of its own, such as wolf-core's tests' `wolf`, is put there with `link_executable`, never copied per process. Every process sharing the temp dir links one copy of it, and a test never writes through the link ([why](../../notes/crates-wolf-test-support-decisions.md#shared-copies-of-a-built-binary)).

A test whose subject is such a binary's metadata, as wolf-core's `session_server.rs` bundle is, puts it there with macOS's `clone_executable` instead, a clone with an inode of its own, since a link shares its change time with every other link ([why](../../notes/crates-wolf-test-support-decisions.md#a-clone-where-a-test-reads-the-metadata)).

## A stand-in for ssh

`ssh_stand_in` writes the text of a stand-in for `ssh` that wolf-core's, wolf-ffi's and wolf-gnome's tests point `WOLF_SSH_BIN` at. It parses the arguments `wolf_core::session::remote`'s `channel` passes, so a change to them is made once, and each consumer supplies what a call does.

## Building and testing

[`tests/write_executable.rs`](tests/write_executable.rs) covers `write_executable` and `link_executable`, and the consumers' suites exercise the rest.

```sh
nix develop --command cargo test -p wolf-test-support                                   # Linux
nix develop --command cargo clippy -p wolf-test-support --all-targets -- -D warnings   # Linux
bazel test //crates/wolf-test-support:write_executable                                  # macOS
```

On macOS, clippy and rustfmt reach the crate through `//tools/lint:clippy_test_support` and `:rustfmt_test_support`; see [`tools/lint`](../../tools/lint/README.md).

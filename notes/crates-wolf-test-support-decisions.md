# wolf-test-support decisions

Last verified at commit `9c1c4c067d3a24f0b3c9346eaeb093fcc4e1c547`.

The rationale behind the decisions of [`crates/wolf-test-support/README.md`](../crates/wolf-test-support/README.md).

## Test threads

libtest runs one test per CPU unless told otherwise, and Bazel, at its default `--jobs` and `--local_test_jobs` of `auto`, runs up to one test target per CPU at once. Uncapped, a Bazel host can run the square of its CPUs as Neovim-starting tests at once, 144 on a 12-CPU Mac; capped, at most `NVIM_TEST_THREADS` times its CPUs. Cargo runs one test binary at a time, so its value bounds the whole run, and the two values differ because the runners do.

The cap answers [T6 of the 2026-11-27 review](recommendations-2026-11-27/structure.md#tests-gates-and-build).

The cap sits in `wolf_nvim_test` and the root `.cargo/config.toml` rather than in `gates.sh`, so that it holds for every `bazel test` and `cargo test` in the checkout, the gate's included: the CPUs-squared load comes with any `bazel test //...`. The harness's Rust code cannot set it, because libtest fixes its thread count before any test code runs.

The Cargo value is no lower than `DEFAULT_SMOKE_JOBS_CAP` in `crates/wolf-gnome/tests/smoke_headless/main.rs`. libtest's threads bound the cage slots, as `CageSlots`' doc says, so a lower value would hold the smokes below their measured default, whose wall times that constant's doc gives.

No `cpu:<n>` tag reserves a CPU per thread. The tests mostly wait, and the reservation would cut the targets Bazel runs at once to the CPUs divided by `NVIM_TEST_THREADS`, at a cost no run measured.

Cargo documents `[env]` only for build scripts, rustc and `cargo run`. That it reaches `cargo test`'s binaries is measured by `crates/wolf-core/tests/test_threads.rs`, which fails when the variable is missing. crate_universe never reads the file: in rules_rust 0.71.3, `splicing/splicer.rs`'s `setup_cargo_config` deletes any `.cargo/config.toml` in the spliced workspace, and `MODULE.bazel` sets no `cargo_config`. The Nix package's `wolfPackageSourceFilter` leaves `.cargo/` out.

`test_threads.rs` fails under a raised cap rather than skipping. An exported `RUST_TEST_THREADS` and a `.cargo/config.toml` or `defs.bzl` value raised by mistake reach it alike, so a skip would pass both, and wolf-core's tests panic on a missing premise rather than skip ([convention](../crates/wolf-core/tests/README.md#conventions)).

### The measured cost

On 2026-12-07, on an Apple M4 Pro with 12 CPUs, `bazel test --nocache_test_results //crates/wolf-core/... //crates/wolf-ffi/...` took 31 s and 40 s uncapped and 38 s and 36 s capped. No target timed out under the cap. `NVIM_TEST_THREADS` is the value tried first, kept because the capped runs stayed within a quarter of the uncapped time.

The same day, on regina's Linux worker with 32 threads, `cargo test --locked --workspace --no-fail-fast` took 396 s with `RUST_TEST_THREADS=32` exported and 410 s under the Cargo value.

## Executables a test runs

On Linux, `execve` fails with `ETXTBSY` while any process holds the file open for writing. A fork copies every descriptor of the forking process, close-on-exec ones included, and the child holds them until it execs. libtest runs a binary's tests on parallel threads that spawn Neovim, `wolf`, shells and `cage`, so a script a test writes in its own process can be busy when the test, or a program it started, runs it. [review-1-1](retrospectives/review-1-1.md) and [doc-checks-3](retrospectives/doc-checks-3.md) record the failure in `path_commands.rs` and `packaged_layout.rs`.

`write_executable` stages the contents in a scratch file and has `cp` write the file, so no descriptor of the test process ever writes it, and `cp` has exited before the helper returns. A bounded retry on `ExecutableFileBusy` would cover only an exec the test makes itself, never one inside `wolf`, the app, Neovim or a script's interpreter. Where the busy error comes from a shell, on its stderr, the command has already run partway, so a retry would run it twice.

macOS ran a script held open for writing (measured on 2026-12-07), so the race is Linux's, and the helper serves both platforms so that one convention holds.

The helper's test makes the fork land while the helper reads the contents, through a `pre_exec` hook that blocks, so on Linux a helper that holds the file open for writing while it reads the contents fails it on every run. On Linux the test also checks that a control script held open at that fork is busy, so a fork that holds no descriptor cannot pass it vacuously.

A helper that reads the contents whole and only then writes the file in its own process, as `read_to_end` followed by `std::fs::write` would, passes the test, since no fork the reader starts can land after its last read. The helper's doc comment, not its test, guards against that form.

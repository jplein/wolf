# wolf-test-support decisions

Last verified at commit `a8f203f8f152b0bde6dc446e215af21921ed9bf9`.

The rationale behind the decisions of [`crates/wolf-test-support/README.md`](../crates/wolf-test-support/README.md).

## Test threads

libtest runs one test per CPU unless told otherwise, and Bazel, at its default `--jobs` and `--local_test_jobs` of `auto`, runs up to one test target per CPU at once. Uncapped, a Bazel host can run the square of its CPUs as Neovim-starting tests at once, 144 on a 12-CPU Mac; capped, at most `NVIM_TEST_THREADS` times its CPUs. `cargo test` runs one test binary at a time, so the Cargo value bounds the whole run, and the two values differ because the runners do.

The cap answers [T6 of the 2026-11-27 review](recommendations-2026-11-27/structure.md#tests-gates-and-build).

The cap sits in `wolf_nvim_test` and the root `.cargo/config.toml` rather than in `gates.sh`, so that it holds for every `bazel test` and `cargo test` in the checkout, the gate's included: the CPUs-squared load comes with any `bazel test //...`. The harness's Rust code cannot set it, because libtest fixes its thread count before any test code runs.

The Cargo value is no lower than `DEFAULT_SMOKE_JOBS_CAP` in `crates/wolf-gnome/tests/smoke_headless/main.rs`. libtest's threads bound the cage slots, as `CageSlots`' doc says, so a lower value would hold the smokes below their measured default, whose wall times that constant's doc gives.

No `cpu:<n>` tag reserves a CPU per thread. The tests mostly wait, and the reservation would cut the targets Bazel runs at once to the CPUs divided by `NVIM_TEST_THREADS`, at a cost no run measured.

Cargo documents `[env]` only for build scripts, rustc and `cargo run`. That it reaches `cargo test`'s binaries is measured by `crates/wolf-core/tests/test_threads.rs`, which fails when the variable is missing. crate_universe never reads the file: in rules_rust 0.71.3, `splicing/splicer.rs`'s `setup_cargo_config` deletes any `.cargo/config.toml` in the spliced workspace, and `MODULE.bazel` sets no `cargo_config`. The Nix package's `wolfPackageSourceFilter` leaves `.cargo/` out.

`test_threads.rs` fails under a raised cap rather than skipping. An exported `RUST_TEST_THREADS` and a `.cargo/config.toml` or `defs.bzl` value raised by mistake reach it alike, so a skip would pass both, and wolf-core's tests panic on a missing premise rather than skip ([convention](../crates/wolf-core/tests/README.md#conventions)).

### Under nextest

`cargo nextest run` runs each test in a process of its own and the tests of every binary side by side, so libtest's pool bounds nothing, and `.config/nextest.toml`'s `test-threads` bounds the run instead. It is held at the Cargo value, the bound `cargo test` gave the whole run, so the gate's peak load stays what it was. The tests that wait on time, such as the cage smokes' fixed settles and the real-Neovim waits on `FLUSH_TIMEOUT`, then see no more load at once than before.

The Linux worker's container also caps its tasks, threads included: its `pids.max` read 2048 on 2026-12-17, and every test process, Neovim, cage and WebKit process shares that cap. Raising the value is a measured change of its own. `test_threads.rs` holds the cap below its probe count, so a raise edits that file as well as `.cargo/config.toml` and `.config/nextest.toml`.

The value is a fixed number rather than nextest's default of one test per CPU, which would grow the load with the host, and on the 32-thread worker double the bound `cargo test` had. The cage smokes start first, through their group's priority, because they are the slowest tests: nextest refills a finished test's group first, so the cage phase runs its cages side by side from the start, and the short tests fill the end rather than leaving a tail of lone smokes.

### The measured cost

On 2026-12-07, on an Apple M4 Pro with 12 CPUs, `bazel test --nocache_test_results //crates/wolf-core/... //crates/wolf-ffi/...` took 31 s and 40 s uncapped and 38 s and 36 s capped. No target timed out under the cap. `NVIM_TEST_THREADS` is the value tried first, kept because the capped runs stayed within a quarter of the uncapped time.

The same day, on regina's Linux worker with 32 threads, `cargo test --locked --workspace --no-fail-fast` took 396 s with `RUST_TEST_THREADS=32` exported and 410 s under the Cargo value.

On 2026-12-17, on the same worker, each run with a fresh `TMPDIR`, `sync` first and stdin from `/dev/null`, `cargo test --locked --workspace --no-fail-fast` took 442 s and 443 s. Its `smoke_headless` binary took 193 s of that, and no other binary over 15 s. `cargo nextest run --locked --workspace --no-fail-fast` followed by `cargo test --locked --workspace --doc --no-fail-fast` took 195 s in each of three runs, the doctests 1 s of it.

nextest ran every test `cargo test` passed, plus the tests of `link_executable`, which the tree `cargo test` ran lacked, and skipped every test `cargo test` ignored; the doctest step found none to run. No test failed in any run. The container's `pids.peak` was 803–808 under `cargo test` and 855–859 under nextest, the most `nvim` processes at once 28 and 27–31, and the most cages 16 under both, and no run reached `pids.max`.

Under nextest the slowest smoke, `zoom_pane_hides_restores_and_unzooms_under_cage`, took about 95 s, and it sets the length of the step's tail.

## Executables a test runs

On Linux, `execve` fails with `ETXTBSY` while any process holds the file open for writing. A fork copies every descriptor of the forking process, close-on-exec ones included, and the child holds them until it execs. libtest runs a binary's tests on parallel threads that spawn Neovim, `wolf`, shells and `cage`, so a script a test writes in its own process can be busy when the test, or a program it started, runs it. [review-1-1](retrospectives/review-1-1.md) and [doc-checks-3](retrospectives/doc-checks-3.md) record the failure in `path_commands.rs` and `packaged_layout.rs`.

`write_executable` stages the contents in a scratch file and has `cp` write the file, so no descriptor of the test process ever writes it, and `cp` has exited before the helper returns. A bounded retry on `ExecutableFileBusy` would cover only an exec the test makes itself, never one inside `wolf`, the app, Neovim or a script's interpreter. Where the busy error comes from a shell, on its stderr, the command has already run partway, so a retry would run it twice.

macOS ran a script held open for writing (measured on 2026-12-07), so the race is Linux's, and the helper serves both platforms so that one convention holds.

The helper's test makes the fork land while the helper reads the contents, through a `pre_exec` hook that blocks, so on Linux a helper that holds the file open for writing while it reads the contents fails it on every run. On Linux the test also checks that a control script held open at that fork is busy, so a fork that holds no descriptor cannot pass it vacuously.

A helper that reads the contents whole and only then writes the file in its own process, as `read_to_end` followed by `std::fs::write` would, passes the test, since no fork the reader starts can land after its last read. The helper's doc comment, not its test, guards against that form.

## Shared copies of a built binary

wolf-core's `session_commands.rs`, `session_host.rs`, `wolf_command.rs` and `wolf_wait.rs` run the built `wolf` from a path in a base directory of their own, once per process through a `OnceLock`, and `session_server.rs` once per case. On Linux the `wolf` command starts the `wolf-gnome` beside its own executable, and Cargo builds the real one beside the built `wolf`, which is why they never run the build's own. Under `cargo test` a binary is one process, but under nextest each test is one, so a copy per process is a copy per test.

On 2026-12-17, on regina's Linux worker, the debug `wolf` was 162 MB, so a copy per test wrote about 15 GB to `TMPDIR` in a nextest run. About 140 s into each run, `Dirty` in `/proc/meminfo` rose to 4.7–4.9 GB within 3 s and then to 7.1–10.7 GB, against at most 0.96 GB under `cargo test`. A sampler appending a line per second under `target/` then stalled for up to 17 s, against 2 s under `cargo test`.

In those windows `wolf_command`'s `nothing_listening_exits_2` took 18.56 s, against 0.11 s in another run, and `wolf_wait`'s `git_commit_*` tests 16–18 s. In a gate run, `terminal_bridge`'s `text_and_keys_reach_the_shell` and `the_terminal_list_and_show_cross_the_bridge` ran out `FLUSH_TIMEOUT` waiting on a fresh shell, and passed in 10 of 10 runs of the binary alone. The mechanism is the writeback stall of [the Linux gates](gates.sh.md#linux-gates); that the copies alone caused it is derived, not measured in isolation.

So `link_executable` writes one copy per temp dir and build of the binary, and hard-links it at each test's path. The copy's name comes from the binary's metadata, so a rebuild gets a copy of its own and no process hashes 162 MB. The first process to want a name writes the copy under a lock file, because nextest starts a binary's tests together and without the lock each would write its own, and writes it under another name that it then renames, so the name never shows a partial file.

A program started through a hard link sees the link's path as its own. A probe's `std::env::current_exe()` printed its link's path on the Linux worker, built with the dev shell's `rustc` 1.96.1, and on macOS, built with Bazel's, so `wolf` finds the `wolf-gnome` beside its link. A symbolic link would not do, because `/proc/self/exe` resolves it to `target/debug/`, beside the real `wolf-gnome`.

A hard link straight to the build output fails on the worker with `CrossesDevices`, from `/tmp` to the workspace, so the helper links a copy in the temp dir, and on that error writes a copy of its own at the test's path. `/dev/shm` is `noexec` there ([Temporary directory](gates.sh.md#temporary-directory)). A nextest test group over these binaries would spread the copies in time but write the same bytes, all of which the run would still write back.

After the change, on the same day and worker, peak `Dirty` was 0.38–0.41 GB in each nextest run of [the measured cost](#the-measured-cost), the sampler never stalled over 2 s, and no test failed. `TMPDIR` then held one copy of the built `wolf`, and a second keyed by that copy, which `wolf_command.rs`'s Linux-only cases link from their binary's first link.

### A clone where a test reads the metadata

Hard links share one inode, and with it its metadata: each link any process makes or removes moves the change time every link reports, while the size, inode and modification time stay. On the macOS worker, `printf x > a && stat -f %Fc a && ln a b && stat -f %Fc a && ln a c && stat -f %Fc b && rm c && stat -f %Fc b` printed a later time at each step.

wolf-core's per-version copy is named for the change time of each entry of a bundle's resources, among other fields ([the per-version copy](../specs/sessions.md#the-per-version-copy)). So a bundle whose `wolf` is a link to the shared copy names a second copy whenever a process sharing its temp dir links or unlinks that copy between two starts from the bundle, which is how `session_server.rs`'s bundled case met two copies under `versions/`.

Under Bazel on macOS, every test action of one `bazel test` takes the client's `TMPDIR`, so every wolf-core target that links the built `wolf` shares the copy: after 20 runs of `session_server` it held 61 links, the copy's own and one per run of each case that links it.

Measured on the macOS worker on 2026-12-20, each command with `--nocache_test_results --test_arg=--skip --test_arg=a_link_made_to_the_shared_wolf_between_two_bundled_starts_leaves_one_copy`:

- `bazel test //crates/wolf-core:session_server --runs_per_test=20` failed the bundled case in 9 of 20 runs with the bundle's `wolf` linked, and in 0 of 20 with it cloned.
- `bazel test //crates/wolf-core/... --runs_per_test=//crates/wolf-core:session_server@10`, a gate's load, failed it in 5 of 10 runs linked and in 0 of 10 cloned.
- Each failure listed `bin/wolf` alone as changed, with its change time moved and its size, inode and modification time the same.

The case's flake was also measured for flakes-and-followups task 3 on the macOS worker, logging each fingerprint's walk. Under a run of wolf-core's targets with 20 runs each of `session_server` and `session_daemon`, it failed 16 of 20, and every bundled start reported the dev shell's `TMPDIR`, so every wolf-core run linked one shared copy. With its two starts held at least 15 s apart it failed 20 of 20, each pair of walks differing in `bin/wolf`'s link count and change time alone. With the clone, those runs failed 0 of 20, each pair finding `bin/wolf` at one link and one change time.

Not the cause: a binary's first exec. A fresh ad-hoc-signed binary's change time and extended attributes, `com.apple.provenance` alone from its creation, were the same before its first exec and after it, and the cloned runs above, each of whose first start is its clone's first exec, held no failure. Nor does the clone touch its source: a `clonefile` of a resources tree left every entry's `stat` unchanged.

`clone_executable` clones with `cp -c` rather than copying, because a clone writes no bytes on a filesystem that can clone, as the Mac's can, and the bundled case writes its bundle twice. Where the filesystem cannot clone, `cp` falls back to a copy. GNU `cp -c` means something else, so the helper is macOS-only, as the bundle is.

The fingerprint keeps the change time: the spec names a copy for the state of every file of the resources, and a real bundle's files have no links elsewhere, so a change of metadata alone costs a spare clone ([why](crates-wolf-core-src-decisions.md#the-per-version-copy)).

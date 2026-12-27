# `gates.sh`

Last verified at commit `c90c1dafcc98370724ebc682b92c8d97c534d1bb`.

## Dev shell entry

Every gate needs the flake's dev shell, which pins the toolchain each platform's gates call. So `gates.sh` runs the gates directly only when `WOLF_DEV_SHELL=1`, which both shellHooks in `flake.nix` export, and otherwise runs itself once more under `nix develop --command`. The marker is Wolf's own because any flake's shell sets `IN_NIX_SHELL`, so a run started inside another project's shell would skip entering this one. Regina already wraps each gate of a `workflow = nix` project in `nix develop`, so there `gates.sh` starts inside the shell and must not wrap again.

The second run is a child rather than an `exec`, so the first one outlives it. It removes `target/gates` before entering, and a directory still missing afterwards means `nix develop` or the inner run failed before any gate ran, usually at the loop guard below, which it reports as exit 2. `WOLF_GATES_REENTERED` guards against a loop: an inner run that sees it without the marker exits 2 rather than entering again, since only a shellHook that lost the export gets there.

The marker is trusted, never checked against `flake.nix`, so a direnv environment loaded before an edit to the flake carries it without the edit. [build.md](../build.md#the-verification-gate) has the command for that case.

`/usr/bin/env bash` outside the dev shell on macOS is bash 3.2, so the script avoids `mapfile`, associative arrays and `wait -n`, and never expands an empty array under `set -u`.

## Temporary directory

On Linux the gates run with `TMPDIR` set to a fresh `/tmp/wolf-gates.XXXXXX`, removed on exit. The cage smokes in `crates/wolf-gnome/tests/smoke_headless/` make each compositor's runtime directory under `TMPDIR` and assert that its path fits `RUNTIME_DIR_MAX_BYTES`, because the Wayland socket inside it must fit `sun_path`. `nix develop` nests `TMPDIR` under its own `nix-shell.XXXXXX`, 17 bytes of that budget, so the base is always `/tmp` and never the inherited `TMPDIR`.

The outer run makes the directory before entering the shell, so the directories `nix develop` leaves behind land inside it and go with it. It passes the path on as `WOLF_GATES_TMPDIR`, from which the inner run restores `TMPDIR`. An inner run started without one, as under regina, makes its own.

On macOS `gates.sh` leaves `TMPDIR` alone, and `make_tmpdir` must stay Linux-only. No gate there has a path budget, and regina's Seatbelt profile grants a worker its own `TMPDIR` and denies `/tmp`. A directory removed on exit would also be pulled from under the Bazel server, which outlives the run. The cost is that a run started outside the dev shell leaves the one `nix-shell.*` directory `nix develop` makes under the inherited `TMPDIR`.

On regina's Linux worker each command runs in a fresh rootless Podman container. `/tmp` is the container's root overlay, mounted `fsync=volatile`, whose upper directory is on the same host ext4 as the workspace and so as `target/`. Nothing under `/tmp` outlives the command, and `XDG_RUNTIME_DIR` is unset. `/dev/shm` is a tmpfs a command can write, mounted `noexec` with `size=0k`, which tmpfs reads as no limit.

## Gate order

Every gate runs even after one fails, so one run reports every failure, and they run fast to slow, so a formatting slip shows within seconds. The format and Markdown checks compile nothing, nor do the other `tools/lint/` scripts that run as steps of their own, the tests among them, but for `rustdoc-links-test`, which documents scratch crates and runs after `clippy`, just before the step it tests, for macOS's `nvim-probe-test`, which runs last ([why](#macos-gates)), and for `webview-probe-test` and `page-cost-test`, which build their programs, after `build` on Linux and last on macOS.

doc-lint is a small crate with no dependencies, so its gates come next, on macOS after [`fmt-gnome`](#macos-gates), a format check that compiles nothing and is a run's first Bazel command but for the build of doc-lint that [a change of comments](#comment-only-changes) asks for before the first step. `wolf-core-deps` runs just before the first gate that compiles core's dependency graph, `clippy` on Linux and `lint` on macOS, so a forbidden dependency fails in seconds and the graph it fetches is the one that gate reuses.

On macOS `lint-rust` follows `lint`, whose library clippy has compiled most of the graph it needs. clippy precedes `rustdoc-links` and the build because it compiles the dependency graph both then reuse, and the tests run last, but for [`local-hop`](#local-hop) and the [package steps](#package-gates), because they dominate the wall clock.

Prettier's scope, on both platforms, is `**/*.md` and `**/*.css` minus `.prettierignore`, so the stylesheets `markdown.rs` embeds are formatted too. Each glob is quoted so prettier expands it rather than the shell, whose `**` without `globstar` descends one directory only. Prettier 3.9.10 follows no symlinked directory while it expands a glob: with the ignore file disabled it reports nothing under `.direnv/` or the `bazel-*` links, whose Markdown it flags when named directly, and the check takes about a second on macOS.

`prettier-claude` runs `tools/lint/prettier_claude.sh`, the same script both documentation gates of `regina.conf.template` run, over the Markdown of `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/`, which `.prettierignore`'s `.claude/` entry keeps out of the `prettier` step: that entry is there for `/orchestrate`'s scratch, whose dirty copies must never fail a gate. Why the script passes `--ignore-path .gitignore` is in [the decisions of `tools/lint/`](tools-lint-decisions.md#prettier-over-claude).

`regina-sections` runs `tools/lint/regina_sections_check.sh`, which fails when two copies of a section or paragraph that [the agent definitions share](../.claude/skills/regina/README.md#agents) differ. `rust-version` runs `tools/lint/rust_version_check.sh`, which fails when `MODULE.bazel`, `flake.nix` and the Cargo manifests name different Rust versions.

`markdown-size` runs `tools/lint/markdown_size_check.sh`, just after `markdown` on Linux and just before `fmt-gnome` on macOS. It runs git in the checkout, which a Bazel test action has not, so it is a step of its own on both platforms rather than a member of `//tools/lint:check`. It judges the working tree against `HEAD`, tracked and untracked files alike, so a run on a clean tree checks nothing.

Under regina the step judges the test writer's and the coder's change, which the macOS implementation gate finds uncommitted on the task's last commit. The Linux secondary checks out a snapshot commit of the workspace, whose tree holds the change, so there it finds nothing. Neither documentation gate of [`regina.conf.template`](../.claude/skills/regina/README.md#runs) runs `gates.sh`, so each runs `markdown_size_check.sh` after its markdown checker: on macOS it judges a technical writer's edit as the implementation gate judges the coder's, and on Linux it again finds nothing.

`run` takes one command, so each platform's `wolf-core-deps` pipeline is a function, `core_deps_cargo` or `core_deps_bazel`, which the log's first line names. Under `pipefail` a producer that fails fails the gate, and the checker exits 2 on an empty listing, so a listing that never arrived cannot pass as clean.

## `doc-anchor`

With no setting, the `doc-lint` gate runs `--root` with every rule, as the documentation gate does, so a person's `./gates.sh` fails what that gate would. With `WOLF_GATES_DOCS_PENDING=1` it adds `--skip-doc-anchor`, and so does not check whether a linked anchor matches a heading. Any other value adds nothing. A path that does not exist still fails under the variable, as `doc-ref`, whether a comment, a string or a plain-text file holds it.

Regina's `gate-implementation` sets the variable. A README heading is written after that gate, so a comment that links one, as most test files' `See …/README.md#<anchor>` header does, could not otherwise pass it in the change that adds it. Only `doc-anchor` is skipped: the technical writer writes a README's link to a decisions file and its link back in one sitting, so `decisions-link` has nothing pending at that gate.

The choice lives in `tools/lint/doc_lint_scope.sh` so that its test, the `doc-lint-scope-test` step on Linux and a member of `//tools/lint:check` on macOS, reaches it without running the gates. The `doc_lint_scope` array holds `--root` and `$PWD` beside what the script prints, so it is never empty ([why](#dev-shell-entry)). The root is absolute because on macOS `bazel run` starts doc-lint in its runfiles tree.

## Markdown-only changes

With `WOLF_GATES_BASE` set, `gates.sh` runs `tools/lint/markdown_only.sh` with it before the first step. When every path changed since that commit is Markdown, `run` skips each step that `markdown_steps` does not name and prints `<name> skipped` in place of its exit status, and `print_packaged` prints nothing for a step that left no log.

The steps it names are the ones that read the checkout's Markdown: `prettier`, `prettier-claude`, `regina-sections`, `markdown`, `markdown-size` and `doc-lint`. On macOS the markdown checker is a member of `lint`, so only a Markdown-only run has a `markdown` step of its own.

Markdown under a `testdata/` or `fixtures/` directory counts as a change of another kind, because tests read it: `markdown_check_test` and `wolf_gnome_wording_check_test` read `tools/lint/testdata/`, and doc-lint's tests `tools/doc-lint/tests/fixtures/`.

No other target reads the checkout's Markdown but `:markdown` and `:comments`, and the `doc-lint` step's `--root` run reports what `:comments` would: at commit `dbc67ff02f5917b3c568db73108e210439a6715f`, `rdeps(//..., …, 1)` over every checkout Markdown file in `deps(//...)` found those tests, their fixture filegroups and the `markdown_srcs` filegroups that the two read. No crate includes a Markdown file, and the scripts' tests write theirs in scratch repositories.

The helper lists the tracked paths that differ from the base with `git diff --no-renames`, so a file renamed to `.md` still lists its old name, then the untracked ones, which on macOS hold a new file until regina commits it. An empty change counts as Markdown alone. A base that names no commit makes the helper exit 2, and `gates.sh` then runs every step. Its test, the `markdown-only-test` step on Linux and a member of `//tools/lint:check` on macOS, runs the helper on scratch repositories and a copy of `gates.sh` with its tools stubbed.

## Comment-only changes

When `markdown_only.sh` exits 1, `gates.sh` runs `tools/lint/comments_only.sh` with `WOLF_GATES_BASE`. The helper exits 0 when each path changed since that commit is Markdown as `markdown_only.sh` counts it, or a source file that `doc-lint same-code` finds the commit's but for comments, and one at least is such a file; `run` then skips each step `code_steps` names and prints `<name> skipped`. Which changes a regina gate finds comments alone follows from the bases of [Markdown-only changes](.claude-skills-regina-decisions.md#markdown-only-changes), which this shortcut shares.

A path the helper is unsure of runs every step, so it refuses, naming the first: one under a `testdata/` or `fixtures/` directory; a new, deleted or renamed file, or one whose mode or type changed; one under `tools/`, `gates.sh` or a build file, `build.rs` and `Package.swift` among them, so that the tool which decides is never judged by a gate it shortened; and a file in a language but Rust and Swift. It compares nothing until every path has passed those rules, so a refusal costs no build of doc-lint, which it builds as the `doc-lint` step does.

It also refuses each file that a test or a step it skips reads as text, comments included: `crates/wolf-core/src/nvim.rs`, which `tools/lint/nvim_probe_test.sh` reads; `crates/wolf-ffi/src/`, which `guard_rule.rs` and `generated_bindings.rs` read; `crates/wolf-ffi/generated/`, which `generated_bindings.rs` compares with what it generates; `crates/wolf-gnome/src/overlays/picker.rs`, which `overlays.rs` reads; and `crates/wolf-gnome/tests/`, which the source guards of `smoke_headless` read. A test that reads another source as text adds that source to the list.

No other test or build step reads a Rust or Swift comment. At commit `b5ee59b377c7ab72936951a10d9b06cf9b23166e`, no `include_str!` or `include_bytes!` names a `.rs` or `.swift` file, and a search of `crates/` for code that reads a `.rs` file found only those readers and the names of scratch files. The crates derive only the standard traits, `serde`'s and `thiserror`'s, none of which reads a doc comment, their `macro_rules!` pass one on as an attribute, and none calls `line!()`, `column!()` or `file!()`. The Swift tests read no source, and pass `#filePath` and `#line` only to report a failure.

The steps it skips only compile, run, package or probe the code: `build`, `writeback`, `webview-probe-test`, `page-cost-test`, `test`, `local-hop`, `nvim-probe-test` and the package steps on Linux, and `build`, `test`, `local-hop`, `nvim-probe-test`, `webview-probe-test` and `page-cost-test` on macOS. A comment can fail a compile, as a doc comment that documents nothing does, but `clippy` on Linux and `lint-rust` on macOS compile the same Rust targets, and Swift compiles no comment. The tests that read comments are the text checks, which run, and the readers above, whose files refuse.

Every other step runs. The format checks, the Markdown steps and `doc-lint` read comments, as do `wolf-gnome-wording`, `nvim-test-macro`, `falsifier-text`, `shared-helpers` and `macos-test-tmpdir`; `clippy`, `clippy-doc-lint`, `lint` and `lint-rust` lint doc comments, which a lint can demand, `rustdoc-links` resolves their links and `doctest` runs their tests. The other steps, the tests of the scripts under `tools/` and of doc-lint among them, compile none of the code and read nothing that a comment outside `tools/` can change.

Regina's macOS implementation gate still builds `WolfRelease` after such a change, since its line asks `markdown_only.sh` alone ([The release bundle](.claude-skills-regina-decisions.md#the-release-bundle)). Its test, the `comments-only-test` step on Linux and a member of `//tools/lint:check` on macOS, runs the helper on scratch repositories with doc-lint, and a copy of `gates.sh` with its tools stubbed.

Measured on the macOS worker over the change from commit `ee66cab65ee56c64d4db71b5c33b9da656e87bd2` to commit `fe41174478c0ea706d75e6a03711f6f064b1beb4`, in a clone checked out at the second, the helper refused `crates/wolf-gnome/tests/smoke_headless/edit_in_place_search.rs`. With that file, `runtime/nvim/init.lua` and `crates/wolf-core/tests/markdown_render.rs`, whose failure message changed, set back to the first commit's, it accepted the rest, 39 paths, 5 of them Rust files whose comments alone changed.

## Lockfiles

Every Bazel command a gate runs passes `--lockfile_mode=error`, and every cargo command that reads a lockfile passes `--locked`, so a gate fails on a lockfile it would rewrite rather than passing on the rewrite. Under regina the Linux gate runs in a remote snapshot, where a rewritten `Cargo.lock` never reaches the commit the gate passed.

`.bazelrc` keeps `--lockfile_mode=update` for a person's own commands, which refresh `MODULE.bazel.lock` after a dependency change, as [build.md](../build.md#repinning-a-vendored-asset) and the vendored-asset READMEs direct. `cargo fmt` reads no lockfile, and crate_universe already fails a build whose `Cargo.Bazel.lock` is out of date unless `CARGO_BAZEL_REPIN` is set, so neither takes a flag.

## Linux gates

`--all-targets` on clippy is what makes it lint `tests/*.rs` and every `#[cfg(test)] mod tests` rather than only the libraries and binaries.

The `test` step runs `cargo nextest run`, which runs each test in a process of its own, within the bounds of `.config/nextest.toml` that [Test threads](../crates/wolf-test-support/README.md#test-threads) describes. `--no-fail-fast` runs every test whatever fails. The step's time under each runner is in [the measured cost](crates-wolf-test-support-decisions.md#the-measured-cost).

nextest runs no doctests, so the `doctest` step runs `cargo test --doc` after `test`. It is a step of its own so that each log holds one runner's output, which the [failure excerpt](#failure-output) matches by that runner's patterns, and a failing doctest is named by its step. Like `test`, it is skipped for a change of Markdown alone.

The package steps stay on `cargo test`, because `print_packaged` copies libtest's result lines, which nextest does not print, and in their one process `CAGE_SLOTS` still bounds the packaged smokes. doc-lint is a Cargo workspace of its own, so `--workspace` never reaches it and its gates name its manifest; `test-doc-lint` runs its fast suite on `cargo test` too.

`wolf-core-deps` lists the graphs of `wolf-core` and [`wolf-test-support`](../crates/wolf-test-support/README.md) and feeds the checker crate names only: `{p}` prints a path dependency with its checkout path, which `cut` drops so that no pattern can match the worker's directory.

`--target all` is there because the one breach this rule has met, notify 8.2.1's `objc2-core-*` crates, is a macOS-only dependency that the Linux host-target tree never lists, at the cost of a cold registry also fetching the Windows and wasm crates in the lock. The checker's own test, which compiles nothing, runs as `wolf-core-deps-check-test` among the other `tools/lint` tests, and on macOS under `lint`.

`wolf-gnome-wording` runs [the wording check](../tools/lint/README.md#what-wolf_gnome_wording-checks) over the checkout, and `wolf-gnome-wording-check-test` runs its test. On macOS both are members of `//tools/lint:check`, so they run under `lint`.

`nvim-test-macro`, `falsifier-text`, `shared-helpers` and `macos-test-tmpdir` run [the test-source checks](../tools/lint/README.md#what-the-test-source-checks-check) over the checkout, and each step of the same name plus `-check-test` runs its checker's test. They read text and compile nothing, which is why the Swift checks run on Linux too. On macOS each is a member of `//tools/lint:check`, under `lint`.

`rustfmt-files-test` runs [the rustfmt fixer's test](../tools/lint/rustfmt_files_test.sh) with the devShell's `rustfmt`, since Linux has no Bazel to stage the rules_rust one. On macOS it is a member of `//tools/lint:check` too.

`dev-shell-test` runs [the dev shell check](../tools/lint/dev_shell_test.sh) in the shell `gates.sh` runs in, so it asserts what that shell's `PATH` holds. On macOS it is a member of `//tools/lint:check` as well.

`markdown-all-test` runs [the test of `markdown_all.sh`'s file list](../tools/lint/markdown_all_test.sh), which on macOS is a member of `//tools/lint:check`. So are the tests that `markdown-size-check-test`, `prettier-claude-test`, `regina-sections-check-test` and `rust-version-check-test` run, of `markdown_size_check.sh`, `prettier_claude.sh`, `regina_sections_check.sh` and `rust_version_check.sh`.

`nvim-probe-test` runs [the probe client's test](../tools/lint/nvim_probe_test.sh) against the shell's `WOLF_NVIM_BIN`. On macOS it is a gate step as well, and no member of `//tools/lint:check`, for the reason [the decisions of `tools/lint/`](tools-lint-decisions.md#checks-with-no-target) give.

`webview-probe-test` runs [the web-view probe's test](../tools/lint/webview_probe_test.sh) after `build`, whose output the probe's own Cargo build reuses in part ([measured](tools-decisions.md#the-web-view-probe)), and `page-cost-test` runs [the page-cost command's](../tools/lint/page_cost_test.sh) after it, for the same reason.

`rustdoc-links` runs `tools/lint/rustdoc_links.sh`, which denies `rustdoc::broken_intra_doc_links` alone, so an unresolved or ambiguous link fails. It passes `--document-private-items` because without it rustdoc drops a library's private items before resolving their links, so a broken link in a private item passes. `rustdoc-links-test` runs the script's test, `tools/lint/rustdoc_links_test.sh`. `env` scopes `RUSTDOCFLAGS` to this one step, since exported for the run it would also reach the rustdoc invocations of the `doctest` step.

`--no-deps` documents only the workspace's own crates, whose links are the only ones this repository can fix. With private items documented, a public doc's link to a private item resolves, so the script allows `rustdoc::private_intra_doc_links`, the warning such a link raises. A link to a private item in a private sibling module does not resolve even so, and rustdoc reports no item of that name in the module; making the item `pub(crate)` fixes it.

An outer `///` doc comment on a `mod` declaration makes rustdoc resolve the module's own `//!` intra-doc links in the parent's scope, so that a bare link to one of the module's items fails, and one to the parent's resolves. A module's summary belongs in its own `//!`.

The gate is Linux only because only Cargo builds wolf-gnome, the macOS dev shell has no `cargo`, and no Bazel target runs rustdoc.

`writeback` runs `sync` between `build` and `test`. Where the host's dirty limits allow it, a relinking build leaves 9–17 GB of host-wide dirty pages, mostly the relinked test binaries, and on regina's Linux secondary `TMPDIR`'s `/tmp` shares one ext4 journal with `target/` ([Temporary directory](#temporary-directory)). While the 45–100 s writeback drains, Neovim's and the tests' file creates, unlinks, chmods and page writes stall in the kernel for 25 s or more. A real-Neovim wait then runs out `FLUSH_TIMEOUT` before Neovim has acted on its input, though it waits on the right event.

After a relink, `commands.rs` and `drawer_last_pane.rs` run together failed 5 of 10 times, and 0 of 10 with `sync` first. `nav_history_live`'s `preview_file` RPC outlived `RPC_TIMEOUT_DEFAULT` in 1 of 20 runs after a relink, and in 0 of 20 with `sync` first.

On 2026-12-24 the secondary's `vm.dirty_bytes` was 1 GiB and its `vm.dirty_background_bytes` 256 MiB. After a relink with no `sync`, `Dirty` in `/proc/meminfo` read at most 194180 kB, a file create, chmod and unlink in `TMPDIR`, timed every 0.2 s for 90 s, took at most 20 ms, and the binaries of wolf-core's `commands.rs`, `drawer_last_pane.rs` and `editorconfig.rs` and wolf-ffi's `buffer_picker.rs` passed in 2 of 2 runs. The step stays, since those limits are the host's setting and not the repository's.

The step costs about 60 s net on a relinking run, since the same writeback otherwise slows the test step, 343 s against 318 s, and a build that relinks nothing leaves little to flush. A larger `FLUSH_TIMEOUT` would be sized to the backlog rather than to the tests' work. Turning fsync off gains nothing, since fsync is already a no-op on `/tmp`'s overlay.

The `test` step keeps such a volume out of its own run: its tests share one copy of each built binary they run from a path of their own ([why](crates-wolf-test-support-decisions.md#shared-copies-of-a-built-binary)).

## Package gates

The Linux gate ends with `package`, `package-layout`, `package-smokes`, `package-wolf` and `package-wolf-tests`. `package` runs `package_build`, which builds `.#wolf-gnome` and exports its store path as `WOLF_PACKAGE_OUT`. `package-layout` runs the `#[ignore]`d tests of `crates/wolf-gnome/tests/packaged_layout.rs` against that path, and `package-smokes` the `packaged::` smokes of `smoke_headless`, which launch its binary under `cage`.

`package-wolf` runs `package_wolf_build`, its copy for `.#wolf`, which exports `WOLF_PACKAGE_WOLF_OUT`, and `package-wolf-tests` runs `packaged_wolf.rs` against that path. `./tools/wolf-package-smoke.sh` runs the same tests as these steps on any Linux host.

No other step builds the package, so without these a `flake.nix` change would land unbuilt, its falsifiers resting on a person's run of the script. The tests stay `#[ignore]`d for a plain `cargo test`, for the reasons the header of `packaged_layout.rs` gives.

- `run` calls `package_build` and `package_wolf_build` in the current shell, so each `export` reaches the later steps.
- Each assigns the variable even when the build fails, so a value an earlier shell exported cannot stand in for the failed build. The packaged tests then panic on a variable that is set but empty, which names a failed build.
- It passes `--extra-experimental-features` as the outer run's `nix develop` does, because a host whose `nix.conf` lacks flakes reaches the inner run through that flag alone.
- The test steps pass `--workspace --test <binary>`, keeping `build`'s package selection, so cargo resolves the same features and reuses the test binaries `build` and `test` linked. `-p wolf-gnome` could resolve features differently and recompile.
- They pass no `--nocapture`, which would interleave test output with libtest's result lines. A failing test's output still lands in its `---- <test> stdout ----` block, which the [failure excerpt](#failure-output) catches.
- No `sync` follows the build: right after it the worker read 15 MB dirty, and `sync` took 0 s.
- They run last because they need `build`'s test binaries and nothing after them needs anything of theirs, so a whole gate cut short by `timeout` still reports every earlier step.

After each package step, passed or failed, `print_packaged` copies to stdout the step's `WOLF_PACKAGE_OUT=` or `WOLF_PACKAGE_WOLF_OUT=` line or libtest's `test … ok`, `test … FAILED` and `test result:` lines, prefixed with the step's name. A passing gate's output then names the package and each packaged test that ran. A filter that selects nothing passes with `0 passed`, which the copied `test result:` line shows.

Measured on regina's Linux worker at commit `c2c007a255645a6602fbb7f2c2eda09d2f9ff031`, with the packages' dependency build in the store, the `package` step's build takes about 25 s, compiling only wolf's own crates, and `package-wolf`'s about 22 s. At commit `4a4f2bb64e758529873baf7d5390b2be5a0436a1`, before the packages had a dependency build, they took 74 s and 58 s, each compiling every crate.

With `build`'s test binaries current, `package-layout` takes under 2 s and `package-smokes` 10–14 s, measured at commit `4a34c92c36c2f0db9395a84bbf0c54d96ef92e1b`, and the tests of `package-wolf-tests` finish in under a second in the gate's log.

When the worker image lacks the dependency build, the gate's dev shell entry builds it before any step. On that worker it took 48 s with the crate sources in the store and 83 s fetching them, and one `regina on linux` command that built it took 440 s on a loaded worker. Which changes leave the image without it is under [Dependency build](flake.nix.md#dependency-build).

On a host with a persistent store, an edit under `crates/` rebuilds wolf's crates on top of the dependency build, and only a change to `Cargo.lock` or a workspace manifest rebuilds the dependency build itself.

## Local hop

`local-hop` runs spike 1's benchmark, `crates/wolf-core/examples/local_hop.rs`, so that a change slowing the path from a keystroke through a session server to its flush fails the gate: every tab of either application takes that path. It runs optimized, `--release` on Linux and `-c opt` on macOS, because the budget was measured optimized ([Spike 1](crates-wolf-core-src-session-decisions.md#spike-1-the-local-hop)).

The routes, in process and through a server, take turns key by key with both cores alive, so a load on the worker reaches both alike. `HOP_LIMIT` is `HOP_BUDGET` doubled, for a worker loaded throughout a run, and a run over it is measured again, up to `ATTEMPTS` runs, for a worker loaded during part of one. A real regression, such as the 3 ms sleep per key measured below, is over the limit in every run, and a passing load is not.

Measured for session-c task 7 on its tree over commit `ce3641d03a5fd890f63252b034be320012bf3e2f`, idle, the hop was 341–416 µs on the macOS worker and 504–670 µs on regina's Linux worker, each run within the limit at its first attempt. With a `yes > /dev/null` per CPU running, it was 86, 1070 and 1519 µs on macOS, all under `HOP_LIMIT`, with 1070 and 1519 µs over `HOP_BUDGET`, and 96–134 µs on Linux, whose hop shrank under load. A 3 ms sleep before each key's `SendInput` in the client gave 3866–4950 µs, over the limit in every run on both workers.

On macOS the step runs after `test` because a `-c opt` command discards Bazel's analysis cache, as its log's `--compilation_mode has changed` warning says, so a default-configuration build after it configures every target again. It runs before the probes' tests, which stay last ([why](#macos-gates)), and on Linux before the package steps. It took 12 s in the macOS gate's log.

## macOS gates

`bazel test //...` runs every target not tagged `manual`: the `//tools/lint` checks, the crate tests, and `:Wolf` through `bundle_layout_test`. Prettier has no Bazel target, so `prettier` and `prettier-claude` are gates of their own. `regina-sections` and `rust-version` are too, since a Bazel target would need the agent definitions, or the root manifests, staged as data. The `:comments` target runs doc-lint per file, which checks no anchor, so what [doc-lint's rules](../tools/doc-lint/README.md#rules) mark as under `--root` runs only from the `doc-lint` gate's `--root`.

`lint` runs `//tools/lint:check` alone, so a lint failure is named as one, and `build` separates a compile failure from a test failure; `test` reuses both. `WolfRelease` and `InstallWolf` stay out: both are `manual`, and the first rebuilds the whole graph at `-c opt`. Regina's macOS implementation gate builds `WolfRelease` after `gates.sh`, but for a change of Markdown alone ([why](.claude-skills-regina-decisions.md#the-release-bundle)).

`lint-rust` builds `//...` under `.bazelrc`'s `lint` config, which applies `rust_clippy_aspect` and `rustfmt_aspect` to every Rust target: the `rust_test` targets, wolf-core's `wolf_core_lib_test` and the binaries as well as the libraries `lint` covers. An aspect over a pattern needs no list, so a new test is linted with no wiring, where a `rust_clippy` target naming the tests would miss the next one silently. The config requests only the `clippy_checks` and `rustfmt_checks` output groups, so the step builds no test binary.

`fmt-gnome` runs `fmt_gnome`, which names the `.rs` files under `crates/wolf-gnome/` to `//tools/lint:rustfmt_files.fix -- --check`, because the crate has no Bazel target for `lint-rust`'s `rustfmt_aspect` to reach. Without the step, a slip in a Linux-only file passes the macOS gate and fails Linux's `fmt` alone, which costs a second round of agents. `--check` writes no file, and a failure's log holds rustfmt's `Diff in` blocks, which the [failure excerpt](#failure-output) matches.

The function lists the files with `git ls-files --cached --others --exclude-standard`, as `markdown_all.sh` does, so a new file that the macOS implementation gate finds untracked is checked too, and it skips a file deleted from the worktree, which `rustfmt_files.sh` would refuse. `markdown_only_test.sh` runs the macOS branch with its tools stubbed and asserts the files the step names and that a failure prints the check's output.

The step and Linux's `fmt` run different rustfmt builds, the nightly `MODULE.bazel` pins and the devShell's stable one. At commit `e337ed39254bc1d10ab209bcd4db16ad14fc6fce` both passed over every wolf-gnome file, the step in 6 s on a warm Bazel server and 43 s on a cold one. A construct they format differently fails one of the two gates however it is formatted, until it is written in a form both agree on.

`bazelignore` fails when `//...` lists a probe package under `.worktrees/`, which [`.bazelignore`](../tools/lint/README.md#caveats) keeps out. `.bazelignore` names paths of the workspace, so the probe has to be a package of the checkout itself, gitignored like `target/gates` and the `bazel-*` links, and the script removes it on exit.

Why it is a gate step and not a target is in [the decisions of `tools/lint/`](tools-lint-decisions.md#checks-with-no-target). It runs just before `build`, which loads every package of `//...` anyway, so on the warm server the query adds only the probe and takes under a second.

`nvim-probe-test`, `webview-probe-test` and `page-cost-test` run last, after `test`, because each probe resolves what it runs through `bazel info`, after which the next Bazel build configures its targets again (measured on `//bazel/nvim:nvim_tree`, where a `cquery` alone does not). Anywhere before `build`, either step would cost `build` a re-analysis of `//...`.

`wolf-core-deps` queries `kind(rule, deps(//crates/wolf-core:wolf_core) + deps(//crates/wolf-test-support:wolf_test_support))`, and the `kind(rule, …)` wrapper is load-bearing. A bare `deps()` also returns every source file in the graph, and `libc` vendors its bindings under `src/new/glibc/…`, whose paths match the `glib` pattern, so the gate would fail on every run. crate_universe resolves only the darwin triples in `MODULE.bazel`, so this gate covers the macOS graph alone, and Linux's `--target all` covers every target.

`deps()` also follows rules_rust's exec and toolchain edges, so the listing holds rules_rust's own `@@rules_rust++i2+rrc__…` crates and `@rules_rust//…` labels beside core's crates. A match on one of those calls for narrowing the query, not editing the forbidden list. `--notool_deps` is not that narrowing for free: it also drops core's proc-macro and build-script crates, such as `serde_derive` and `cc`, which the Linux `cargo tree` lists.

`--keep_going` reports every failing target rather than the first. `--color=no`, `--curses=no` and a 30-second progress rate keep the log plain and bounded, and `--test_output=errors` copies each failing test's log into the gate log.

`--test_summary=short` lists every test target with its status, `(cached)` included, so `target/gates/test.log` shows that a given target ran and that the `external` swift-format targets executed. `terse` lists only the targets that did not pass, which left an agent reading `bazel-testlogs` to learn whether a target ran at all. The cost is that a failed `test` gate's 150-line tail is mostly that list, while the excerpt still carries the failure.

## Failure output

A remote regina worker returns only the gate's stdout and stderr, never `target/gates/`, so each failure must be diagnosable from stdout. A log of up to 150 lines is printed whole. A longer one is printed as an excerpt, then its last 150 lines: every line matching a pattern, with 40 lines of context, capped at 400.

The patterns are a failing cargo test's `---- <test> stdout ----`, rustc's and cargo's `error:` and `error[E…]:`, Bazel's `ERROR:` and `FAIL:`, Bazel's `==================== Test output for` block, rustfmt's `Diff in` and prettier's `[warn]`. Each gate reads `/dev/null`, so one that prompts fails instead of hanging.

nextest's are a failing test's status line, such as `FAIL`, `TIMEOUT` or a `SIG<name>`, right-aligned before ` [`, and its `  stderr` header, under which the test's panic message is. A test's own output is indented by four spaces, so it cannot match the header's pattern, which stops before the header's rule. A red log of nextest 0.9.146 on regina's Linux worker gave an excerpt holding the `FAIL` line, the header and the panic message.

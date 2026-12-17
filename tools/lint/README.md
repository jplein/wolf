# tools/lint

Lint and format targets for the macOS Bazel host, and the checks [`gates.sh`](../../gates.sh) runs on both platforms: clippy, rustfmt and swift-format, [a markdown checker](#what-markdown-checks) for the documentation rules in [CLAUDE.md](../../CLAUDE.md), [a wording check](#what-wolf_gnome_wording-checks) over wolf-gnome's sources, [checks over the test sources](#what-the-test-source-checks-check), and the comment checks of [doc-lint](../doc-lint/README.md). The rationale for the conventions below is in [the decisions of `tools/lint/`](../../notes/tools-lint-decisions.md).

These targets need Bazel and Xcode, neither of which the Linux devShell has. Linux runs the same checks directly in its verification gate — see [`build.md`](../../build.md#the-verification-gate). A check or test with no target runs as a step of `gates.sh` ([why](../../notes/tools-lint-decisions.md#checks-with-no-target)).

## Toolchains and binaries

- clippy comes from the toolchain `rules_rust` downloads, at the Rust version `MODULE.bazel` pins, which [`rust_version_check.sh`](rust_version_check.sh) keeps equal to the Linux devShell's. rustfmt comes from its separate toolchain, the nightly that `MODULE.bazel`'s `rustfmt_version` pins.
- `:fix` and `:rustfmt_files.fix` run that rustfmt toolchain's binary ([why](../../notes/tools/lint/BUILD.bazel.md#which-rustfmt)). Linux's `fmt` gate runs the devShell's stable rustfmt instead, and is the judge of wolf-gnome's formatting. `:rustfmt_files.fix -- --check` over every tracked `crates/wolf-gnome/*.rs` file exits 0, so the two agree on the tree as it stands. `testdata/rustfmt_files/formatted.rs` is the output of both, since its test runs under each.
- swift-format is the host Xcode binary, resolved at runtime by `find_swift_format` in `swift_format_lib.sh`.

## How each target works

The check targets are `:clippy`, `:rustfmt`, `:swift_format`, `:markdown`, `:comments`, `:wolf_gnome_wording` and the test-source checks. Each runs under `bazel test //...`, and any finding fails it. clippy runs with `-Dwarnings`, set in `.bazelrc`, as a build action of the `rust_clippy` targets, so a clippy warning fails `bazel build //...` as well.

The fix targets, `:clippy.fix`, `:rustfmt.fix`, `:rustfmt_files.fix` and `:swift_format.fix`, rewrite files in place under `$BUILD_WORKSPACE_DIRECTORY` through `bazel run`, and are tagged `manual`. `:check` runs every check and test here, and `:fix` runs rustfmt, `cargo clippy --fix` and `:swift_format.fix` in turn.

- `:rustfmt.fix` is the rules_rust writer `@rules_rust//:rustfmt`, which formats every `.rs` source file that a Rust target in `//...` lists directly, `data` included. Target patterns given as arguments narrow that scope. It looks one dependency level deep, so a file reached through a filegroup is out of its reach: a package whose Rust tests read `.rs` fixtures stages them that way, as [doc-lint does](../doc-lint/tests/README.md#fixtures).
- `:rustfmt_files.fix` formats the `.rs` files it is given outside any Bazel target, so it reaches `crates/wolf-gnome/` and the out-of-line modules a given file declares. With `--check` it also checks a file outside the checkout, but not the modules that file declares. It and `:swift_format.fix` resolve a relative path against the checkout root, never the shell's cwd.
- `:swift_format` runs `swift-format lint --strict`, which also reports the lint-only rules that `format`, and so `:swift_format.fix`, never applies: a `.forEach { }` the fixer leaves still fails `ReplaceForEachWithForLoop`. Check a fixed file with `xcrun swift-format lint --strict --follow-symlinks <file>`.
- `:clippy.fix` and `:fix` are not hermetic: `cargo clippy --fix` reaches crates.io and the host cc toolchain ([`clippy_fix.bzl`](clippy_fix.bzl)).

## Adding a package

Bazel forbids cross-package globbing, so every package collects its own files. A package with a `BUILD.bazel` loads `comment_srcs` from `//tools/lint:defs.bzl`, calls `comment_srcs()`, declares a `markdown_srcs` filegroup visible to this package, and is listed in both `:all_comment_srcs` and `:all_markdown_srcs`. doc-lint's `bazel-coverage` rule fails the `doc-lint` gate of [`gates.sh`](../../gates.sh) when a package is missing from either list.

`COMMENT_LINT_PATTERNS` in `defs.bzl` must name the same files as doc-lint's [languages](../doc-lint/README.md#languages): `:comments` silently skips a file type missing from it, which only the `--root` run of `gates.sh`'s `doc-lint` gate catches.

## Adding a test file

A new `<name>_test.sh` is wired into both platforms as [the rule for lint scripts](../../notes/test-discovery.md) says: an `sh_test` named `<name>_test` and listed in `:check`, and a `run` line in the Linux gates of `gates.sh`, its step named after the script with dashes. A new checker's test runs it over the fake checkouts in `testdata/<name>/` or scratch trees built from them, and asserts the exit status, the exact `FAIL:` lines and each error case's `ERROR:` line, with each case's reason in the script.

- A script that an `sh_test` runs without the client `PATH` runs under macOS `/bin/bash` 3.2 and BSD awk, which Bazel's test `PATH` gives.
- A test that runs a tool from the client `PATH`, such as git, bash 4, prettier or the dev shell's `python3`, sets `env_inherit = ["PATH"]` and the `external` tag.
- A target that runs `swift_format_check.sh` or `swift_format_fix.sh` lists `swift_format_lib.sh` in `data`, since each sources it from beside its own resolved path.
- `//tools/lint:comments` lexes the `.rs` and `.swift` fixtures under `testdata/`, so a comment in one keeps to the comment limits; nothing compiles them.
- No fixture is named `BUILD.bazel`, which would make it a package of `//...`; the `nvim_test_macro` fixtures hold a `BUILD.bazel.in`.

## What `:markdown` checks

The documentation rules live in [CLAUDE.md](../../CLAUDE.md); this target enforces the half a machine can see.

- `long-line` fails a line over `WOLF_MD_MAX_LINE` (800) characters, excluding table rows.
- `changelog` fails prose describing a delta from a past state rather than the present system. Files under a `notes/` directory are exempt.
- `allcaps` fails an all-caps word that is not an allowlisted acronym and contains no digit.
- `notes-header` fails a file under a `notes/` directory whose first line that is neither blank nor a heading is not ``Last verified at commit `<40-hex sha>`.``, or which has no such line.
- `big-file` warns of a doc over `WOLF_MD_MAX_BYTES` (50000) bytes.
- `big-readme` warns of a `README.md` other than the root's over `WOLF_MD_MAX_README_BYTES` (15000) bytes.

Text inside backticks and fenced code blocks is exempt from the `changelog` and `allcaps` rules, so a doc can name a banned word by writing it as code. There is no `:markdown.fix`, since shortening a paragraph is an authorial act ([CLAUDE.md](../../CLAUDE.md#markdown)).

`big-readme` takes the paths `README.md` and `./README.md` for the root's, so the checker runs from the checkout root, as both gates run it. `markdown_size_check.sh`, a gate step, holds a file to `big-file`'s limit and a README to `big-readme`'s too. It fails one that was over a limit in `HEAD` and grew, as `[big-file-grew]` or `[big-readme-grew]`, and a new or renamed one over it, as `[big-file-new]` or `[big-readme-new]`. It reads the limits from `markdown_check.sh --max-bytes` and `--max-readme-bytes`, so one number governs each.

The scope is every `.md` file except `CLAUDE.md`, the test fixtures, and `.claude/` outside `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/` ([why](../../notes/tools-lint-decisions.md#the-markdown-scope)). Under Bazel that is the union of every package's `markdown_srcs`, the root package's globbing those `.claude/` directories. On Linux, `markdown_all.sh` runs the checker over every such file git knows of, tracked or untracked, skipping any deleted from the worktree; with `--list` it prints that scope, one path per line, for `markdown_size_check.sh`, and runs no checker.

## What `:wolf_gnome_wording` checks

wolf-gnome's sources name the macOS front-end only where a seam diverges from its counterpart and links that counterpart, the rule [The pure seams](../../notes/crates-wolf-gnome-decisions.md#the-pure-seams) states. This target makes that rule a gate ([why](../../notes/tools-lint-decisions.md#the-wording-check)).

A hit is a line of a `*.rs` file under `crates/wolf-gnome/src/` that matches `macos`, `swift` or `appkit` case-insensitively, or `(^|[^[:alnum:]_])NS[A-Z]`. The second pattern is `\bNS[A-Z]` written so BSD and GNU grep agree: `NSOutlineView` is a hit and `DNSServer` is not. `crates/wolf-gnome/tests/` is out of scope.

An entry of `wolf_gnome_wording_allowlist.txt` is `<path>:<line text>`, the text trimmed of surrounding whitespace, one entry per matching line of a site, under a `#` line naming the site. Generate an entry from the checker's `FAIL:` line by dropping the line number, never by retyping it.

An edit to a listed line fails it, and an entry that matches no line fails as stale, so the list stays closed. An entry is admitted only for a divergence that links its counterpart, as each numbered `A` entry does; the `mouse.rs` lines that name the `scroll_direction_is_inverted_from_macos` test are admitted unlinked.

Its checker takes an allowlist after the root, by default the one beside it, and otherwise keeps [the test-source checkers' contract](#what-the-test-source-checks-check), exiting 2 on an unreadable allowlist too.

## What the test-source checks check

Each makes a rule of a test README a gate, on the model of `:wolf_gnome_wording`: an `sh_test` of its `<name>_check.sh` over `:all_comment_srcs`, and on Linux a gate step of the same name with dashes. A checker takes `[ROOT]`, defaulting to two directories above the script, not resolved through symlinks, so that under Bazel it is the runfiles tree. It prints `FAIL:` lines and a count, exiting 1, on a finding, and exits 2 with an `ERROR:` line on an extra argument or when the tree holds none of a kind of file it reads ([why](../../notes/tools-lint-decisions.md#empty-trees)).

### `nvim_test_macro`

A `.rs` file directly under `crates/wolf-core/tests/` or `crates/wolf-ffi/tests/` with a `mod common;` line fails unless its crate's `BUILD.bazel` has a column-0 `wolf_nvim_test(` call whose first `name = "…"` is the file's stem, and such a call fails without that file ([why](../../notes/crates-wolf-ffi-tests-decisions.md#testing-posture)).

Only a top-level file counts, since one in a subdirectory is a module of a test, and only a `mod common;` that opens its line. The names are per crate, since a wolf-ffi target stages nothing for a wolf-core file.

### `falsifier_text`

A disabling edit and its red belong to the plan and the coder's report, never the source, where both [go stale on the next change](../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#evidence).

- **Headers.** In a `.rs` file at any depth under `crates/*/tests/`, a comment-table header row, a `//`, `///` or `//!` row directly above a separator row, fails on a cell that is, in any case, `revert`, `edit`, `predicted red`, `measured red` or `measured`, or starts `falsif` or `expected red`. Body rows and `src/` tables are not read ([why](../../notes/tools-lint-decisions.md#the-test-source-checks)).
- **Records.** Any line of a `.rs` file under `crates/*/tests/` or `crates/*/src/` fails on a record label, case-sensitively: `FALSIFYING EDIT`, `Falsify:`, `Falsifier:`, `Falsifiers:`, `Falsifying edit:` or `Falsifying edits:`, `PREDICTED:` or `RED:` as a word, `Red-run revert` and `Measured red run`. It matches labels, never the word, so a lowercase mention, a `MEASURED:` reading and a bare `## Falsifiers` heading pass.

### `shared_helpers`

A helper of `tests/common/` or of a Swift helper file is not defined again in a test file. There is no allowlist: a helper with another contract takes another name, as `terminal.rs`'s `wait_for_tabpage_windows` does beside the module's `wait_for_window_count`.

- **Rust.** For each `crates/<c>/tests/common/mod.rs`, the covered names are its column-0 `pub fn`s and the lowercase names its `pub use` items re-export, after any `as`. A `.rs` file under that crate's `tests/`, outside `common/`, fails on an `fn` of a covered name at any indent, if it declares `mod common;`: only there is the helper in reach.
- **Swift.** Each directory under `crates/wolf-macos/Tests/` is a target, and a file of it with no `: XCTestCase` line is a helper file. A column-0 `func` in a test file fails, and so does a `func` at any indent named after a helper file's column-0 `func` that is not `private` or `fileprivate`. A helper file's type members are not covered names ([why](../../notes/tools-lint-decisions.md#the-test-source-checks)).

### `macos_test_tmpdir`

Under `crates/wolf-macos/Tests/`, a Swift line that does not open with `//` fails on `.temporaryDirectory` as an identifier, in any file ([why](../../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-renders-under-bazel-test)). It fails too on `"TEST_TMPDIR"`, quotes included, outside the helpers that read it: `WolfMacOSTests/LiveCore.swift`'s `LiveCore.scratchDirectory()`, and `WolfKeyMapTests/ScratchDirectory.swift`'s `scratchDirectory(_:)` for the target that does not compile `LiveCore.swift`.

The script holds both helper paths, and one that is missing or holds no read fails as stale, so the list stays true. `NSTemporaryDirectory()`, the helpers' fallback, passes.

## Caveats

- Two clippies. On macOS, `:clippy` covers only the library and binary targets its `rust_clippy` targets list, while the `lint-rust` gate step, `bazel build --config=lint //...`, covers every Rust target, `tests/` and `#[cfg(test)]` blocks included; neither sees wolf-gnome or code under `cfg(target_os = "linux")`. Linux's `clippy` and `clippy-doc-lint` gate steps run the same clippy release with `--all-targets`, and never see code under `cfg(target_os = "macos")`. So check a Rust change on both before the gate, on Linux with `cargo clippy -p <crate> --all-targets -- -D warnings`.
- `.bazelignore` keeps `.direnv`, `.workspace` and `.worktrees`, trees that are not this repository's source, out of `//...` ([why each](../../notes/tools-lint-decisions.md#bazelignore)). `bazelignore_check.sh`, a macOS gate step, checks the `.worktrees` entry.
- `rust_version_check.sh` counts every `rust-bin.` in `flake.nix`, comments included, so text naming one in a comment there fails the check as an unpinned toolchain.
- `prettier_claude.sh` checks the gated `.claude/` Markdown, which `.prettierignore` keeps from the tree-wide `prettier` step, with `--ignore-path .gitignore` ([why](../../notes/tools-lint-decisions.md#prettier-over-claude)).
- `regina_run_clean_test.sh` reaches no failing `git status` or `git worktree remove`, nor a lock that cannot be probed: nothing stubs git, and macOS cannot hide `python3`.

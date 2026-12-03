# tools/lint

Lint and format targets for the macOS Bazel host: clippy and rustfmt for Rust, swift-format for Swift, a markdown checker for the documentation rules in [CLAUDE.md](../../CLAUDE.md), a check that wolf-gnome's sources name macOS only at an accepted divergence, [checks over the test sources](#what-the-test-source-checks-check), and the comment checks of [doc-lint](../doc-lint/README.md). The gate scripts of [`gates.sh`](../../gates.sh), and tests of scripts kept elsewhere, sit beside the targets, each with an entry under [Files](#files).

Each tool has a check target (`bazel test`, reports and fails on violations) and, where a fixer exists, a fix target (`bazel run`, rewrites files in place under `$BUILD_WORKSPACE_DIRECTORY`).

These targets need Bazel and Xcode, neither of which the Linux devShell has. Linux runs the same checks directly in its verification gate — see [`build.md`](../../build.md#the-verification-gate). A script with no target runs as a step of `gates.sh`, which its entry names, and the entry gives the reason when a target could not run it.

## Policy: checks gate

Every check target runs under `bazel test //...`, and any finding fails it. clippy runs with `-Dwarnings` by default, set in `.bazelrc`, and runs as a build action of the `rust_clippy` targets, so a clippy warning fails `bazel build //...` as well. The fix targets are tagged `manual`, because they rewrite the developer's checkout and must run only when named by label.

## Toolchains and binaries

- clippy comes from the toolchain `rules_rust` downloads, Rust 1.96.1, the Linux devShell's version too, which [`rust_version_check.sh`](#rust_version_checksh) keeps equal. rustfmt comes from its separate rustfmt toolchain, a nightly that reports `rustfmt 1.9.0-nightly (57d06900fd 2026-05-27)`, which `MODULE.bazel`'s `rustfmt_version` pins so that a `rules_rust` bump leaves it alone.
- `:fix` and `:rustfmt_files.fix` run that rustfmt toolchain's binary, which `:rustfmt_files.fix` stages through `@rules_rust//rust/toolchain:current_rustfmt_toolchain` ([why](../../notes/tools/lint/BUILD.bazel.md#which-rustfmt)).
- swift-format is the host Xcode binary, resolved at runtime by `find_swift_format` in `swift_format_lib.sh`, and `:fix` reaches it through `:swift_format.fix`.

## Targets

| Purpose                            | Target                           |
| ---------------------------------- | -------------------------------- |
| clippy check                       | `:clippy`                        |
| clippy fix                         | `:clippy.fix`                    |
| rustfmt check                      | `:rustfmt`                       |
| rustfmt fix                        | `:rustfmt.fix`                   |
| rustfmt_files fix                  | `:rustfmt_files.fix`             |
| rustfmt fixer test                 | `:rustfmt_files_test`            |
| swift-format check                 | `:swift_format`                  |
| swift-format fix                   | `:swift_format.fix`              |
| markdown check                     | `:markdown`                      |
| markdown checker test              | `:markdown_check_test`           |
| markdown scope test                | `:markdown_all_test`             |
| markdown size checker test         | `:markdown_size_check_test`      |
| swift-format checker test          | `:swift_format_check_test`       |
| swift-format fixer test            | `:swift_format_fix_test`         |
| wolf-core deps checker test        | `:wolf_core_deps_check_test`     |
| wolf-gnome wording check           | `:wolf_gnome_wording`            |
| wolf-gnome wording checker test    | `:wolf_gnome_wording_check_test` |
| real-nvim declaration check        | `:nvim_test_macro`               |
| real-nvim declaration checker test | `:nvim_test_macro_check_test`    |
| falsifier text check               | `:falsifier_text`                |
| falsifier text checker test        | `:falsifier_text_check_test`     |
| shared helpers check               | `:shared_helpers`                |
| shared helpers checker test        | `:shared_helpers_check_test`     |
| macOS test tmpdir check            | `:macos_test_tmpdir`             |
| macOS test tmpdir checker test     | `:macos_test_tmpdir_check_test`  |
| comment check                      | `:comments`                      |
| dev shell check                    | `:dev_shell_test`                |
| regina clean test                  | `:regina_run_clean_test`         |
| .claude/ prettier test             | `:prettier_claude_test`          |
| regina sections checker test       | `:regina_sections_check_test`    |
| Rust version checker test          | `:rust_version_check_test`       |
| doc-lint scope test                | `:doc_lint_scope_test`           |
| all checks                         | `:check`                         |
| all fixes                          | `:fix`                           |

Internal targets: `:clippy_core`, `:clippy_ffi`, `:clippy_test_support`, `:clippy_vt` and `:clippy_doc_lint` (`rust_clippy`, built as `data` of `:clippy` so a clippy failure fails that test), `:rustfmt_core`, `:rustfmt_ffi`, `:rustfmt_test_support`, `:rustfmt_vt` and `:rustfmt_doc_lint` (`rustfmt_test`, aggregated by the `:rustfmt` and `:check` suites), `:all_markdown_srcs` and `:all_comment_srcs` (every package's filegroups), and this package's own `:markdown_srcs` and `:comment_srcs`.

## How each target works

A target's script has its entry under [Files](#files). This section holds the targets that have no script, or that span scripts.

- `:rustfmt` is a `test_suite` over the `rustfmt_test` targets (`rustfmt --check` on each crate).
- `:rustfmt.fix` is an `alias` to the rules_rust writer `@rules_rust//:rustfmt`, which formats every `.rs` source file that a Rust target in `//...` lists directly, `data` included, and skips targets tagged `no-format`, `no-rustfmt` or `norustfmt`. Target patterns given as arguments narrow that scope. It looks one dependency level deep, so a file reached through a filegroup is out of its reach: a package whose Rust tests read `.rs` fixtures stages them that way, as [doc-lint does](../doc-lint/tests/README.md#fixtures).

  No gate sees the writer reach those fixtures, so a `rules_rust` bump reruns [the fixture query](../../notes/tools/lint/BUILD.bazel.md#the-rustfmt-writers-fixture-query).

- `:nvim_test_macro`, `:falsifier_text`, `:shared_helpers` and `:macos_test_tmpdir` are `sh_test`s of their `<name>_check.sh` over `:all_comment_srcs`, with the rules [below](#what-the-test-source-checks-check). On Linux each script runs over the checkout as a gate step: `nvim-test-macro`, `falsifier-text`, `shared-helpers` and `macos-test-tmpdir`.
- `:nvim_test_macro_check_test`, `:falsifier_text_check_test`, `:shared_helpers_check_test` and `:macos_test_tmpdir_check_test` run each checker's `<name>_check_test.sh` over the fake checkouts in `testdata/<name>/` and scratch trees built from them, asserting the exit status, the exact `FAIL:` lines and each error case's `ERROR:` line. Each case's reason is in the script. They are sandboxed and also Linux gate steps, each its check's step name plus `-check-test`.

## Adding a package

Bazel forbids cross-package globbing, so every package collects its own files. A package with a `BUILD.bazel` loads `comment_srcs` from `//tools/lint:defs.bzl`, calls `comment_srcs()`, declares a `markdown_srcs` filegroup visible to this package, and is listed in both `:all_comment_srcs` and `:all_markdown_srcs`. doc-lint's `bazel-coverage` rule fails the `doc-lint` gate of [`gates.sh`](../../gates.sh) when a package is missing from either list.

`COMMENT_LINT_PATTERNS` in `defs.bzl` must name the same files as doc-lint's [language table](../doc-lint/README.md#languages). A file type missing from it is silently skipped by `:comments`, so `bazel test //...` passes and only the `--root` run of `gates.sh`'s `doc-lint` gate catches it.

## What `:markdown` checks

The documentation rules live in [CLAUDE.md](../../CLAUDE.md); this target enforces the half a machine can see.

| Rule           | Fails on                                                                                                                                                                                                                                               |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `long-line`    | A line over `WOLF_MD_MAX_LINE` (800) characters, excluding table rows.                                                                                                                                                                                 |
| `changelog`    | Prose describing a delta from a past state rather than the present system. Files under a `notes/` directory are exempt, since a note may record how the code came to be.                                                                               |
| `allcaps`      | An all-caps word that is not an allowlisted acronym and contains no digit.                                                                                                                                                                             |
| `entry-budget` | A `####` per-file entry over `WOLF_MD_MAX_ENTRY_WORDS` (250) words.                                                                                                                                                                                    |
| `notes-header` | A file under a `notes/` directory whose first line that is neither blank nor a heading is not ``Last verified at commit `<40-hex sha>`.``, or which has no such line.                                                                                  |
| `big-file`     | A doc over `WOLF_MD_MAX_BYTES` (50000) bytes. Warning only, since a directory with many source files needs a longer README. [`markdown_size_check.sh`](#markdown_size_checksh) fails a file over it that grows against `HEAD`, and a new file over it. |

Text inside backticks and fenced code blocks is exempt from the `changelog` and `allcaps` rules, so a doc can name a banned word by writing it as code.

`markdown_check.sh --entry-words <files>` prints one `<file>:<line>: <words>/<budget> words: <heading>` line per `####` entry, in file order, and nothing else. It counts as `entry-budget` does: the whitespace-separated words of every line after the heading, inline code and link targets included and fenced code blocks excluded, up to the next heading of level 1 to 4 or the end of the file. It runs no rule and exits 0 even for an entry over budget, so it is how to see how close an entry is before the check fails it.

`markdown_check.sh --max-bytes` prints the `big-file` limit, `WOLF_MD_MAX_BYTES` or else its default, and exits 0. `markdown_size_check.sh` reads its limit from there, so one number governs both.

`long-line` exists because `.prettierrc` sets `proseWrap: never` for Markdown: a paragraph is stored as exactly one line, so line length is paragraph length, and prettier will never split it. That is also why there is no `:markdown.fix` — shortening a paragraph is an authorial act, not a formatting one.

The scope is every `.md` file except `CLAUDE.md`, which quotes the changelog words it bans, the test fixtures, and `.claude/` outside `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/`. The rest of `.claude/` is `/orchestrate`'s scratch and Claude Code's own files. Here that is the union of every package's `markdown_srcs`, the root package's globbing those `.claude/` directories, which `prettier_claude.sh` checks too. On Linux, `markdown_all.sh` runs the checker over every such file git knows of, tracked or untracked, skipping any deleted from the worktree, and lists those directories apart from its `.claude/*` exclusion.

### Checker tests

`markdown_check_test.sh` runs the checker over `testdata/markdown/`, passing paths as `./notes/…` so a `notes/` match anchored at the start of the path would fail it.

| Fixture                   | Expected                                                                                      |
| ------------------------- | --------------------------------------------------------------------------------------------- |
| `notes/good.md`           | No findings: a valid header, and `now` in prose.                                              |
| `notes/missing.md`        | One `notes-header`, at line 3.                                                                |
| `notes/short-sha.md`      | One `notes-header`: a 7-digit SHA is not enough.                                              |
| `notes/no-h1.md`          | No findings: the header line is line 1.                                                       |
| `notes/nested/deep.md`    | No findings: a nested `notes/` file follows the same rule.                                    |
| `notes/empty-after-h1.md` | One `notes-header` at line 1, reported when the file ends.                                    |
| `other/changelog.md`      | One `changelog`: outside `notes/` the rule applies.                                           |
| `other/no-sha.md`         | No findings: outside `notes/` no header is needed.                                            |
| `other/allcaps.md`        | One `allcaps` at line 3, whose message suggests backticks; the code span on line 5 is exempt. |
| `other/entries.md`        | The `--entry-words` cases, which the script names.                                            |

## What `:wolf_gnome_wording` checks

wolf-gnome's sources name the macOS front-end only where a seam diverges from its counterpart and links that counterpart's README entry, the rule [The pure seams](../../notes/wolf-gnome-decisions.md#the-pure-seams) states. Anywhere else such a sentence describes code the crate does not own, and [retro-fixes-5](../../notes/retrospectives/retro-fixes-5.md) records a sweep of about 270 of them in which hand-run greps missed two sites. This target makes that sweep a gate.

A hit is a line of a `*.rs` file under `crates/wolf-gnome/src/` that matches `macos`, `swift` or `appkit` case-insensitively, or `(^|[^[:alnum:]_])NS[A-Z]`. The second pattern is `\bNS[A-Z]` written so BSD and GNU grep agree: `NSOutlineView` is a hit and `DNSServer` is not.

`src/README.md` is out of scope because a divergence is stated in its file's entry there, so its mentions are the rule at work. `crates/wolf-gnome/tests/` is out too: it holds about thirty mentions no sweep has reviewed.

An allowlist entry is `<path>:<line text>`, the text trimmed of surrounding whitespace, one entry per matching line of a site. A line number would break on any edit above the site, and the bare match would excuse every later `macOS` in the same file, while an edit to the listed line itself fails, which is the point. An entry that matches no line fails as stale, so the list stays closed. An entry is admitted only for a divergence that links its counterpart, as each numbered `A` entry does; the two `mouse.rs` lines that name the `scroll_direction_is_inverted_from_macos` test are admitted unlinked.

The checker exits 1 on a finding and 2, with an `ERROR:` line, when there is no `src/` directory, no `*.rs` file under it, or no readable allowlist. Under Bazel the sources arrive only through `data`, so a broken data list would otherwise pass an empty tree.

### Checker cases

| Case                              | Root           | Expected                                                           |
| --------------------------------- | -------------- | ------------------------------------------------------------------ |
| clean tree                        | `clean/`       | Exit 0: `DNSServer`, `_NSFoo` and a `src/README.md` are no hit.    |
| unlisted mentions                 | `unlisted/`    | Exit 1 with four exact `FAIL:` lines, one per pattern alternative. |
| NS at the start of a line         | `line-start/`  | Exit 1: a line-initial `NSView` is a hit.                          |
| allowlisted site                  | `allowlisted/` | Exit 0: an indented line matches its trimmed entry.                |
| allowlisted text in another file  | `wrong-file/`  | Exit 1 on the other file only: the key includes the path.          |
| stale allowlist entry             | `clean/`       | Exit 1 with a `FAIL: stale allowlist entry:` line.                 |
| symlinked source                  | scratch        | Exit 1: a symlinked `.rs` is scanned, as runfiles are.             |
| no Rust source, no src directory  | scratch        | Exit 2 and an `ERROR:` line each.                                  |
| missing allowlist, extra argument | `clean/`       | Exit 2 and an `ERROR:` line each.                                  |

## What the test-source checks check

Each makes a rule of a test README a gate, on the model of `:wolf_gnome_wording`. A checker takes `[ROOT]`, defaulting to two directories above the script, and prints `FAIL:` lines and a count, exiting 1, on a finding. It exits 2 with an `ERROR:` line on an extra argument or when the tree holds none of a kind of file it reads, since under Bazel a broken data list would otherwise pass an empty tree.

Each runs under macOS `/bin/bash` 3.2 and BSD awk.

### `nvim_test_macro`

A `.rs` file directly under `crates/wolf-core/tests/` or `crates/wolf-ffi/tests/` with a `mod common;` line fails unless its crate's `BUILD.bazel` has a column-0 `wolf_nvim_test(` call whose first `name = "…"` is the file's stem, and such a call fails without that file. The macro is what stages Neovim and drops the sandbox, so a wolf-ffi real-nvim test declared as a plain `rust_test` [fails for want of a Neovim](../../notes/wolf-ffi-decisions.md#testing-posture).

- Only top-level files: one in a subdirectory is a module of a test, with no target of its own.
- `mod common;` must open its line, so a doc comment quoting it does not count.
- The names are per crate, since a wolf-ffi target stages nothing for a wolf-core file.

### `falsifier_text`

A disabling edit and its red belong to the plan and the coder's report, never the source, where both [go stale on the next change](../../crates/wolf-gnome/tests/smoke_headless/README.md#smoke-conventions). Two rules keep them out.

- **Headers.** In a `.rs` file at any depth under `crates/*/tests/`, a comment-table header row, a `//`, `///` or `//!` row directly above a separator row, fails on a cell that is, in any case, `revert`, `edit`, `predicted red`, `measured red` or `measured`, or starts `falsif` or `expected red`. Only header rows, because a body cell may read `edit`; only tests, because a `src/` table may have a real `edit` column.
- **Records.** Any line of a `.rs` file under `crates/*/tests/` or `crates/*/src/` fails on a record label, case-sensitively: `FALSIFYING EDIT`, `Falsify:`, `Falsifier:`, `Falsifiers:`, `Falsifying edit:` or `Falsifying edits:`, `PREDICTED:` or `RED:` as a word, `Red-run revert` and `Measured red run`. It matches labels, never the word, because test-design prose names falsifiers too. So a lowercase mention, a `MEASURED:` reading and a record under another heading, such as a bare `## Falsifiers`, pass.

### `shared_helpers`

A helper of `tests/common/` or of a Swift helper file is not defined again in a test file. There is no allowlist: a helper with another contract takes another name, as `history.rs`'s `wait_for_nonzero_active_win` does, so one name means one contract in a crate's tests.

- **Rust.** For each `crates/<c>/tests/common/mod.rs`, the covered names are its column-0 `pub fn`s and the lowercase names its `pub use` items re-export, after any `as`. A `.rs` file under that crate's `tests/`, outside `common/`, fails on an `fn` of a covered name at any indent, if it declares `mod common;`: only there is the helper in reach.
- **Swift.** Each directory under `crates/wolf-macos/Tests/` is a target, and a file of it with no `: XCTestCase` line is a helper file. In a test file a column-0 `func` fails, because a file-scope function is shared by nature and belongs in a helper file. So does a `func` at any indent named after a helper file's column-0 `func` that is not `private` or `fileprivate`. A helper file's type members are not covered names: matched by name, members of unrelated types share names such as `shutdown` and `start`.

### `macos_test_tmpdir`

Under `crates/wolf-macos/Tests/`, a Swift line that does not open with `//` fails on `.temporaryDirectory` as an identifier, in any file, because the worker's Seatbelt profile [denies a write there](../../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-renders-under-bazel-test). It fails too on `"TEST_TMPDIR"`, quotes included so that a doc or a message naming the variable passes, outside the two helpers that read it: `WolfMacOSTests/LiveCore.swift`'s `LiveCore.scratchDirectory()`, and `WolfKeyMapTests/ScratchDirectory.swift`'s `scratchDirectory(_:)` for the target that does not compile `LiveCore.swift`.

The script holds both helper paths, and one that is missing or holds no read fails as stale, so the list stays true. `NSTemporaryDirectory()`, the helpers' fallback, passes.

## Caveats

- Two clippies. On macOS, under the toolchain [Toolchains and binaries](#toolchains-and-binaries) names, `:clippy` covers only the library and binary targets its `rust_clippy` targets list, while `bazel build --config=lint //...`, the `lint-rust` gate step, runs the same clippy and rustfmt over every Rust target, a crate's `tests/` and `#[cfg(test)]` blocks included. Neither sees wolf-gnome or code under `cfg(target_os = "linux")`. Linux's `clippy` and `clippy-doc-lint` gate steps run the same clippy release with `--all-targets`, and never see code under `cfg(target_os = "macos")`. Neither platform's run stands for the other, so check a Rust change on Linux with `cargo clippy -p <crate> --all-targets -- -D warnings` before the gate.
- `.bazelignore`. Each entry keeps a tree that is not this repository's source out of `//...`, which `bazel build`, `bazel test` and the rustfmt writer's (`:rustfmt.fix`) internal query expand. `.workspace` and `.worktrees` belong to the regina harness, [`.claude/skills/regina`](../../.claude/skills/regina/README.md).
  - `.direnv`: the nix and direnv symlink tree, whose links into the Nix store break the rustfmt writer's query.
  - `.workspace`: regina's run directories. The `state` link in each reaches the run's state root, which holds every task's full checkout.
  - `.worktrees`: regina's integration-branch worktrees, nested in the main checkout at `.worktrees/<branch>`. Each is a full copy of the repo with its own `BUILD.bazel` files, and after a build there it also holds Bazel's convenience symlinks into another output base's execroot, external repositories included. Without the entry, `//...` in the main checkout picks up duplicate targets and those of external repositories, such as rules_rust's integration tests, which fail. `bazelignore_check.sh` checks this entry.

## Files

#### `defs.bzl`

Purpose: `COMMENT_LINT_PATTERNS` and the `comment_srcs` macro every package calls.

#### `clippy_fix.bzl`

Purpose: the `clippy_fix` rule of `:clippy.fix` and the `fix_all` rule of `:fix`, which stage the toolchain `rules_rust` downloads and launch their fixers in the checkout.

**Gotchas** — the fixers are non-hermetic. `cargo clippy --fix` reaches crates.io (network) and the host cc toolchain. Cargo builds `wolf-vt` as `wolf-core`'s dependency, and its `build.rs` panics with no `WOLF_GHOSTTY_VT_DIR`, which macOS does not export. So `:clippy.fix` and `:fix` stage the Bazel-built archive, link it into a scratch prefix's `lib/` and export that prefix before the cargo step.

#### `clippy_fix_launcher.sh.tpl`

Purpose: the launcher template of `clippy_fix`, which runs `cargo clippy --fix --allow-dirty --allow-staged -p wolf-core -p wolf-ffi` in the checkout.

#### `fix_all.sh`

Purpose: the launcher template of `fix_all`, the `:fix` aggregate. It runs rustfmt over `wolf-core`, `wolf-ffi`, `wolf-test-support` and `wolf-vt`, then `cargo clippy --fix`, then `:swift_format.fix` with no arguments, all in place.

#### `clippy_gate.sh`

Purpose: the `exit 0` body of `:clippy`, whose `data` are the `rust_clippy` targets, so a clippy failure fails the test.

#### `swift_format_check.sh`

Purpose: the `:swift_format` body, `swift-format lint --strict --follow-symlinks` over the passed files, which the target takes from `//crates/wolf-macos:swift_format_srcs`.

#### `swift_format_check_test.sh`

Purpose: the `:swift_format_check_test` body, over `testdata/swift_format/` staged as runfiles symlinks. `misindented.swift` must fail with `Indentation` findings, `formatted.swift` must pass, and both together must fail on the misindented file alone. It is macOS only, since Linux has no swift-format.

#### `swift_format_fix.sh`

Purpose: the `:swift_format.fix` body, `swift-format format -i` over the given files, or over the wolf-macos sources and tests. Each path is absolute or relative to the checkout root, never to the shell's cwd, and must be a `.swift` file under the checkout; one refusal exits 1 before any file is formatted.

**Gotchas** — `:swift_format` runs `swift-format lint --strict`, which reports the pretty-printer's findings (`Indentation`, `AddLines`, `LineLength`) as well as the lint-category rules, so a file that `format` would re-indent or re-wrap fails it. `:swift_format.fix`, and `:fix` through it, run `format`, which applies no lint-only rule: a `.forEach { }` they leave still fails `ReplaceForEachWithForLoop`. After formatting a file with `bazel run //tools/lint:swift_format.fix -- <file>`, check it as the target does with `xcrun swift-format lint --strict --follow-symlinks <file>`.

#### `swift_format_fix_test.sh`

Purpose: the `:swift_format_fix_test` body, over a scratch checkout of `testdata/swift_format/` copies. A relative and an absolute argument each format only that file, no argument formats only the wolf-macos files, and each bad argument after a good one exits non-zero, names the bad argument and formats nothing. It is macOS only, like `:swift_format_check_test`.

#### `swift_format_lib.sh`

Purpose: `find_swift_format`, sourced and never run by `swift_format_check.sh` and `swift_format_fix.sh`, so it has no shebang and no executable bit. Each script sources it from beside its own resolved path, so a target that runs either script lists it in `data`.

#### `markdown_check.sh`

Purpose: the [documentation rule checks](#what-markdown-checks) over the passed files, and the `:markdown` body over `:all_markdown_srcs`.

#### `markdown_check_test.sh`

Purpose: the `:markdown_check_test` body, also a Linux gate step, with the cases of [Checker tests](#checker-tests).

#### `markdown_all.sh`

Purpose: with no argument, the checker over the Linux scope above, as the Linux `markdown` step. With `--list` it prints that scope, one path per line, and runs no checker; that is what `markdown_size_check.sh` reads on both platforms. It calls the host `git`, which the devShell inherits from the host `PATH` because it is not a pure shell.

#### `markdown_all_test.sh`

Purpose: the `:markdown_all_test` body, also the Linux gate step `markdown-all-test`. It runs a copy of `markdown_all.sh` in a scratch repository beside a stub checker that prints its arguments, and asserts the exact file list, failing each extra path with the reason it is out. Its git and the bash 4 that `mapfile` needs come from the client `PATH`, so the target fails outside the dev shell, like `:dev_shell_test`.

#### `markdown_size_check.sh`

Purpose: the `markdown-size` gate step on both platforms, run from the checkout root it finds from its own path. It compares each file `markdown_all.sh --list` prints, tracked or untracked, with the same file in `HEAD`, against the limit `markdown_check.sh --max-bytes` prints, so on a clean tree it checks nothing.

It fails a file over the limit in `HEAD` that grew (`[big-file-grew]`) and a file absent from `HEAD` that is over the limit (`[big-file-new]`), and exits 1 with a count. A file at or under the limit in `HEAD` may grow past it, which `big-file` then warns of. It exits 2 with an `ERROR:` line on an argument, a `HEAD` that does not resolve, a limit that is not a number, or an empty listing.

**Decisions** — it has no target, since a Bazel test action has no repository to run git in. The base size is `git cat-file -s`'s blob size, which equals `wc -c` of the checked-out file, as `big-file` measures it, only while no `.gitattributes` filter rewrites it.

**Gotchas** — a renamed file counts as new. Under regina only the macOS implementation gate gives it a change to judge ([why](../../notes/gates.sh.md#gate-order)).

#### `markdown_size_check_test.sh`

Purpose: the `:markdown_size_check_test` body, also the Linux gate step `markdown-size-check-test`. In a scratch repository per case, under a lowered `WOLF_MD_MAX_BYTES`, it runs copies of `markdown_size_check.sh`, `markdown_all.sh` and `markdown_check.sh`, and asserts the exit status, the exact finding line or none, and stderr. The cases are a file over the limit that grows, shrinks or stays; a new file over the limit, staged or untracked; a new file at the limit; a file at the limit that crosses it; a repository with no commit; and one with no Markdown. Its git and bash 4 come from the client `PATH`, as for `:markdown_all_test`.

#### `bazelignore_check.sh`

Purpose: macOS only, the `bazelignore` gate. It writes a probe package under `.worktrees/` of the checkout, creating `.worktrees` if absent, runs `bazel query --output=package //...`, and on exit removes the probe, and `.worktrees` too if it created it. It prints `FAIL: <package>` per package under `.worktrees/` and exits 1, whatever the query's status, and otherwise prints the package count and exits 0. It exits 2 with an `ERROR:` line on any argument, a probe it cannot write, or a query that failed or listed no package, and it must run under macOS `/bin/bash` 3.2.

**Decisions** — it has no target, since a test action can neither write its probe into the source tree nor query its own workspace, whose server is busy running that test.

#### `doc_lint_check.sh`

Purpose: the `:comments` body: `doc-lint --files` over the files it is passed, `:all_comment_srcs` under the target, by [doc-lint's rules](../doc-lint/README.md#rules).

#### `doc_lint_scope.sh`

Purpose: prints `--skip-doc-anchor` and `--skip-readme-entry`, one per line, when `WOLF_GATES_DOCS_PENDING` is exactly `1`, and nothing otherwise. `gates.sh` appends its output to the arguments of its `doc-lint` step, for the reason in [its notes](../../notes/gates.sh.md#doc-anchor). It must run under macOS `/bin/bash` 3.2.

#### `doc_lint_scope_test.sh`

Purpose: the `:doc_lint_scope_test` body, also the Linux gate step `doc-lint-scope-test`. It asserts `doc_lint_scope.sh`'s exact stdout, exit status and empty stderr with `WOLF_GATES_DOCS_PENDING` unset, `1` and `0`.

#### `wolf_core_forbidden_deps.txt`

Purpose: the patterns no entry of the dependency listing of `wolf-core` and `wolf-test-support` may contain, one per line, with `#` comment lines and blank lines skipped. Each is a case-insensitive substring, so a stem covers its variants: `gtk` covers `gtk4`, and `objc` covers the `objc2-core-*` crates an exact name would miss. It is the one copy both platforms' gates read.

#### `wolf_core_deps_check.sh`

Purpose: `wolf_core_deps_check.sh [LISTING]` matches a listing, the file or else stdin, against `wolf_core_forbidden_deps.txt` beside it. It prints a `FAIL: <line> matches forbidden pattern <pattern>` line per match and exits 1, or prints a count of the clean lines and exits 0. It exits 2 with an `ERROR:` line on a usage error, an unreadable listing or list, a list with no pattern, or a listing with no non-blank line, so a producer that printed nothing never passes. It has no target: the `wolf-core-deps` step of [`gates.sh`](../../gates.sh) runs it on both platforms.

#### `wolf_core_deps_check_test.sh`

Purpose: the `:wolf_core_deps_check_test` body, also a Linux gate step. With the real forbidden list, `clean.txt` must pass with every line counted, and `forbidden.txt` must fail naming `gtk4` and notify 8.2.1's `objc2-core-foundation` and none of the clean names. Each fixture runs as an argument and on stdin, and an empty stdin or a missing file must exit 2.

#### `wolf_gnome_wording_check.sh`

Purpose: `wolf_gnome_wording_check.sh [ROOT [ALLOWLIST]]` checks the root's `crates/wolf-gnome/src/` against the allowlist [above](#what-wolf_gnome_wording-checks). The root defaults to two directories above the script, not resolved through symlinks, so under Bazel it is the runfiles tree, and the allowlist to the one beside the script. It prints `FAIL: <path>:<line>: <text>` per unexcused hit and `FAIL: stale allowlist entry: <entry>` per stale entry, then a count. It is the `:wolf_gnome_wording` body and, over the checkout, the Linux `wolf-gnome-wording` gate step.

#### `wolf_gnome_wording_allowlist.txt`

Purpose: the accepted sites, each entry under a `#` line naming it. Generate an entry from the checker's `FAIL:` line by dropping the line number, never by retyping it.

#### `wolf_gnome_wording_check_test.sh`

Purpose: the `:wolf_gnome_wording_check_test` body, also a Linux gate step, with the [cases above](#checker-cases).

#### `nvim_test_macro_check.sh`

Purpose: `nvim_test_macro_check.sh [ROOT]`, the [`nvim_test_macro`](#nvim_test_macro) rule. It prints a `FAIL:` line naming the test file or the `BUILD.bazel` per unmatched side, wolf-core first.

#### `nvim_test_macro_check_test.sh`

Purpose: the `:nvim_test_macro_check_test` body, also a Linux gate step.

#### `falsifier_text_check.sh`

Purpose: `falsifier_text_check.sh [ROOT]`, the [`falsifier_text`](#falsifier_text) rules. It prints `FAIL: <path>:<line>: table header cell "<cell>"` or `FAIL: <path>:<line>: falsifier record: <line>`.

#### `falsifier_text_check_test.sh`

Purpose: the `:falsifier_text_check_test` body, also a Linux gate step.

#### `shared_helpers_check.sh`

Purpose: `shared_helpers_check.sh [ROOT]`, the [`shared_helpers`](#shared_helpers) rules. Each `FAIL: <path>:<line>:` line names the redefined helper and the file that provides it, or the file-scope Swift `func`.

#### `shared_helpers_check_test.sh`

Purpose: the `:shared_helpers_check_test` body, also a Linux gate step.

#### `macos_test_tmpdir_check.sh`

Purpose: `macos_test_tmpdir_check.sh [ROOT]`, the [`macos_test_tmpdir`](#macos_test_tmpdir) rule. It prints a `FAIL: <path>:<line>:` line per read, naming the helper to call, then a `FAIL: stale helper:` line per stale helper.

#### `macos_test_tmpdir_check_test.sh`

Purpose: the `:macos_test_tmpdir_check_test` body, also a Linux gate step.

#### `rustfmt_files.sh`

Purpose: `rustfmt_files.sh RUSTFMT [--check] FILE...`, the `:rustfmt_files.fix` body. It runs rustfmt over the `.rs` files given, outside any Bazel target, so it reaches `crates/wolf-gnome/`, which no target builds. Each path is absolute or relative to the checkout root, never to the shell's cwd. Each must be a regular `.rs` file under the checkout, and one refusal exits 1 before any file is formatted; no file at all, or no `BUILD_WORKSPACE_DIRECTORY`, exits 2.

`--check` reports without writing, with rustfmt's own exit status. It passes `--edition 2021`, as the workspace's `Cargo.toml` sets. rustfmt also formats the out-of-line modules a given file declares, so naming `lib.rs` reaches every `mod foo;` below it.

**Gotchas** — it runs the rules_rust nightly above, while Linux's `fmt` gate runs the devShell's `rustfmt 1.9.0-stable`, and the Linux gate is the judge of wolf-gnome's formatting. Run with `--check` over every tracked `crates/wolf-gnome/*.rs` file, the fixer exits 0 with no diff, so the two agree on the tree as it stands.

#### `rustfmt_files_test.sh`

Purpose: the `:rustfmt_files_test` body, also the Linux gate step `rustfmt-files-test`. It takes the rustfmt binary as its argument, or else the one on `PATH`, which on Linux is the devShell's. Over a scratch checkout of `testdata/rustfmt_files/` copies, a relative and an absolute argument each format only that file into `formatted.rs`, `--check` leaves a file unchanged and exits 1 only on a misformatted one, each bad argument after a good one exits 1 and formats nothing, and a missing file list, rustfmt or `BUILD_WORKSPACE_DIRECTORY` exits 2.

#### `dev_shell_test.sh`

Purpose: the `:dev_shell_test` body, also the Linux gate step `dev-shell-test`. The `python3` on `PATH` must be a `/nix/store` path that runs as Python 3, and on Linux `strace`, `pgrep` and `perl` must resolve to `/nix/store` paths too. The target fails by design when `bazel` runs outside the dev shell.

#### `regina_run_clean_test.sh`

Purpose: the `:regina_run_clean_test` body, also the Linux gate step `regina-run-clean-test`. It runs [`regina-run.sh clean`](../../.claude/skills/regina/README.md#regina-runsh) against throwaway repositories under a scratch `HOME`, with Bazel stubbed through `PATH`, a process holding a `regina.lock` and fake run wrappers.

**Gotchas** — no case reaches a failing `git status` or `git worktree remove`, or a lock that cannot be probed: nothing stubs git, and macOS cannot hide `python3`.

#### `prettier_claude.sh`

Purpose: `prettier --check` over `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/` Markdown, run from the checkout root it finds from its own path. The `prettier-claude` gate step runs it, and so do the documentation gates of [`regina.conf.template`](../../.claude/skills/regina/README.md#reginaconftemplate). `.prettierignore` holds `.claude/` for `/orchestrate`'s scratch, and with the default ignore files prettier 3.9.10 drops every match of its globs and still exits 0. So the script passes `--ignore-path .gitignore`, which keeps a gitignored file out, as `markdown_all.sh` does.

#### `prettier_claude_test.sh`

Purpose: the `:prettier_claude_test` body, also the Linux gate step `prettier-claude-test`. In a scratch repository, a misformatted file in a gated `.claude/` directory must fail the check by name, while misformatted files in the rest of `.claude/`, in a gitignored file and at the root must not.

#### `regina_sections_check.sh`

Purpose: the `regina-sections` gate step, which fails when two copies of a section shared by [regina's agent definitions](../../.claude/skills/regina/README.md#agents) differ. Its `check` lines name each `## ` section, or each paragraph by its first words, with the definitions that share it, and compare every copy with the first. It prints `FAIL: <section or paragraph> "<heading>" in <name>.md differs from its copy in <first>.md`, or a line starting `FAIL: <name>.md` for a missing definition or copy, and exits 1; otherwise one success line and 0. It must run under macOS `/bin/bash` 3.2 and BSD awk.

#### `regina_sections_check_test.sh`

Purpose: the `:regina_sections_check_test` body, also the Linux gate step `regina-sections-check-test`. Over scratch definitions, an unmutated set passes, and a change to some copies of a listed section or paragraph exits 1 with `FAIL:` lines naming it alone. A shared section renamed in every copy fails as missing from each.

#### `rust_version_check.sh`

Purpose: the `rust-version` gate step, which fails when `MODULE.bazel`, `flake.nix` and the Cargo manifests name different Rust versions, run from the checkout root it finds from its own path. It compares each version with the first it read, `MODULE.bazel`'s.

It prints `FAIL: <file> names Rust <version>, <first file> names <version>`, `FAIL: <file>: no <what>` for a missing declaration, or `FAIL: flake.nix: a rust-bin toolchain is not rust-bin.stable."<version>"`, and exits 1; otherwise one success line and 0.

**Gotchas** — it counts every `rust-bin.` in `flake.nix`, comments included, so that text in a comment there fails the check as an unpinned toolchain.

#### `rust_version_check_test.sh`

Purpose: the `:rust_version_check_test` body, also the Linux gate step `rust-version-check-test`. Agreeing versions pass, though decoy `versions` and `rust-version` lines sit outside the `rust.toolchain(` call and the tables the check reads; one source changed alone exits 1 with exactly the `FAIL:` lines that set it against `MODULE.bazel`; an unpinned or extra `rust-bin` toolchain fails; and a missing `rust-version` fails rather than passing as agreement.

#### `rustdoc_links.sh`

Purpose: the Linux `rustdoc-links` gate step: `cargo doc --workspace --no-deps --document-private-items` with broken intra-doc links denied, passing its arguments on to `cargo doc`. Why it documents private items is in [its notes](../../notes/gates.sh.md#linux-gates).

#### `rustdoc_links_test.sh`

Purpose: the Linux gate step `rustdoc-links-test`: runs `rustdoc_links.sh` over scratch crates, where a broken link in a private item must fail and links between a public and a private item must pass. It and `rustdoc_links.sh` are Linux only, with no target, since the macOS dev shell has no `cargo`.

#### `nvim_probe_test.sh`

Purpose: the `nvim-probe-test` gate step on both platforms, which runs [`tools/nvim-probe.sh`](../README.md#nvim-probesh) against the pinned Neovim and asserts each case's exit status and exact stdout, and for a case that must fail a fragment of its stderr.

**Decisions** — it has no target, since on macOS its probe builds and queries the pinned Neovim through Bazel, which a test action cannot do in its own workspace.

#### `testdata/markdown/`

Purpose: the fixtures for `markdown_check_test.sh`.

#### `testdata/rustfmt_files/`

Purpose: `misformatted.rs`, holding an `async fn`, and `formatted.rs`, its rustfmt output under both toolchains. `//tools/lint:comments` lexes them, so they carry no comments.

#### `testdata/swift_format/`

Purpose: the fixtures for both swift-format tests.

#### `testdata/wolf_core_deps/`

Purpose: the clean and forbidden listings for `wolf_core_deps_check_test.sh`, crate names plus one Bazel label.

#### `testdata/wolf_gnome_wording/`

Purpose: fake checkouts for `wolf_gnome_wording_check_test.sh`, each a `crates/wolf-gnome/src/` and its own `allowlist.txt`. `//tools/lint:comments` lexes their `.rs` files, so a plain `//` comment there keeps to the two-line limit; nothing compiles them.

#### `testdata/nvim_test_macro/`

Purpose: fake checkouts for `nvim_test_macro_check_test.sh`, each a wolf-core and a wolf-ffi with a `BUILD.bazel.in` that the test copies into scratch as `BUILD.bazel`. `.bazelignore` does not list `testdata/`, so a fixture named `BUILD.bazel` would be a package of `//...` calling an undefined `wolf_nvim_test`.

#### `testdata/falsifier_text/`

Purpose: fake checkouts for `falsifier_text_check_test.sh`, each a `crates/demo/` with `tests/` and `src/`. `//tools/lint:comments` lexes their `.rs` files, as it does the other fixtures here; nothing compiles them.

#### `testdata/shared_helpers/`

Purpose: fake checkouts for `shared_helpers_check_test.sh`: two Rust crates with their `tests/common/mod.rs`, and two Swift targets under `crates/wolf-macos/Tests/`. `//tools/lint:comments` lexes their `.rs` and `.swift` files; nothing compiles them.

#### `testdata/macos_test_tmpdir/`

Purpose: fake `crates/wolf-macos/Tests/` trees for `macos_test_tmpdir_check_test.sh`: clean, with misplaced reads, and with stale helpers. `//tools/lint:comments` lexes their `.swift` files; nothing compiles them.

# tools/lint

Lint and format targets for the macOS Bazel host: clippy and rustfmt for Rust, swift-format for Swift, a markdown checker for the documentation rules in [CLAUDE.md](../../CLAUDE.md), a check that wolf-gnome's sources name macOS only at an accepted divergence, [four checks over the test sources](#what-the-test-source-checks-check), a check that the dev shell supplies its own `python3`, tests of the regina harness's `regina-run.sh clean`, of the `.claude/` prettier script, of the check of regina's copied definition sections, of the check that every Rust version pin agrees and of the [Neovim probe client](../README.md#nvim-probesh), and the comment checks of [doc-lint](../doc-lint/README.md).

Each tool has a check target (`bazel test`, reports and fails on violations) and, where a fixer exists, a fix target (`bazel run`, rewrites files in place under `$BUILD_WORKSPACE_DIRECTORY`).

These targets need Bazel and Xcode, neither of which the Linux devShell has. Linux runs the same checks directly in its verification gate — see [`build.md`](../../build.md#the-verification-gate). The wolf-core dependency checker has no target of its own: the `wolf-core-deps` gate of [`gates.sh`](../../gates.sh) runs it on both platforms, and only its test is a target.

The same holds for `prettier_claude.sh`, `regina_sections_check.sh` and `rust_version_check.sh`, which the `prettier-claude`, `regina-sections` and `rust-version` gates run; the documentation gates of [`regina.conf.template`](../../.claude/skills/regina/README.md#reginaconftemplate) run `prettier_claude.sh` too. `doc_lint_scope.sh` has no target either: `gates.sh` runs it, and only its test is a target. `rustdoc_links.sh` and its test have no target either: they are the Linux `rustdoc-links` and `rustdoc-links-test` gate steps, since the macOS dev shell has no `cargo`.

The `.bazelignore` checker has neither: only the macOS `bazelignore` gate runs it, because Linux has no Bazel, and a test action can neither write its probe into the source tree nor query its own workspace, whose server is busy running that test. `nvim_probe_test.sh` has no target either, for that last reason: on macOS its probe builds and queries the pinned Neovim through Bazel, so it is the `nvim-probe-test` gate step on both platforms.

## Policy: checks gate

Every check target runs under `bazel test //...`, and any finding fails it. clippy runs with `-Dwarnings` by default, set in `.bazelrc`, and runs as a build action of the `rust_clippy` targets, so a clippy warning fails `bazel build //...` as well. `bazel build --config=lint //...`, the macOS `lint-rust` gate step, runs the same clippy and rustfmt over every Rust target, test targets included. The fix targets are tagged `manual`, because they rewrite the developer's checkout and must run only when named by label.

## Toolchains and binaries

- clippy comes from the toolchain `rules_rust` downloads, Rust 1.96.1, the Linux devShell's version too, which [`rust_version_check.sh`](#rust_version_checksh) keeps equal. rustfmt comes from its separate rustfmt toolchain, a nightly that reports `rustfmt 1.9.0-nightly (57d06900fd 2026-05-27)`, which `MODULE.bazel`'s `rustfmt_version` pins so that a `rules_rust` bump leaves it alone. The Darwin devShell ships no standalone cargo/rustc/clippy/rustfmt.
- `:fix` and `:rustfmt_files.fix` run that rustfmt toolchain's binary, which `:rustfmt_files.fix` stages through `@rules_rust//rust/toolchain:current_rustfmt_toolchain`. The `rust_toolchain`'s own `rustfmt` aborts at load time, unable to find its `librustc_driver`, and `@rules_rust//tools/upstream_wrapper:rustfmt` passes no `--edition`, so rustfmt's default of 2015 rejects `async fn`.
- swift-format is the host Xcode binary, resolved at runtime by `find_swift_format` in `swift_format_lib.sh`: `xcrun --find swift-format`, then `xcode-select -p`, then the canonical Xcode path, because Bazel test actions run with a scrubbed environment. `swift_format_check.sh` and `swift_format_fix.sh` source it, and `:fix` reaches it through `:swift_format.fix`.
- The host swift-format is not a Bazel input, so `:swift_format`, `:swift_format_check_test` and `:swift_format_fix_test` are tagged `external`, and Bazel reruns them on every `bazel test`. Without the tag an Xcode upgrade would leave a cached pass standing.
- The markdown checker, the wolf-core dependency checker, the wolf-gnome wording checker and the test-source checkers are bash, awk and grep only, so they need no toolchain and run sandboxed.
- doc-lint is built from `//tools/doc-lint` with plain `rules_rust` rules and has no dependencies.

## Targets

| Purpose                            | Target                           | Command                                                            |
| ---------------------------------- | -------------------------------- | ------------------------------------------------------------------ |
| clippy check                       | `:clippy`                        | `bazel test //tools/lint:clippy`                                   |
| clippy fix                         | `:clippy.fix`                    | `bazel run //tools/lint:clippy.fix`                                |
| rustfmt check                      | `:rustfmt`                       | `bazel test //tools/lint:rustfmt`                                  |
| rustfmt fix                        | `:rustfmt.fix`                   | `bazel run //tools/lint:rustfmt.fix [-- <target pattern>…]`        |
| rustfmt_files fix                  | `:rustfmt_files.fix`             | `bazel run //tools/lint:rustfmt_files.fix -- [--check] <file.rs>…` |
| rustfmt fixer test                 | `:rustfmt_files_test`            | `bazel test //tools/lint:rustfmt_files_test`                       |
| swift-format check                 | `:swift_format`                  | `bazel test //tools/lint:swift_format`                             |
| swift-format fix                   | `:swift_format.fix`              | `bazel run //tools/lint:swift_format.fix [-- <file.swift>…]`       |
| markdown check                     | `:markdown`                      | `bazel test //tools/lint:markdown`                                 |
| markdown checker test              | `:markdown_check_test`           | `bazel test //tools/lint:markdown_check_test`                      |
| markdown scope test                | `:markdown_all_test`             | `bazel test //tools/lint:markdown_all_test`                        |
| swift-format checker test          | `:swift_format_check_test`       | `bazel test //tools/lint:swift_format_check_test`                  |
| swift-format fixer test            | `:swift_format_fix_test`         | `bazel test //tools/lint:swift_format_fix_test`                    |
| wolf-core deps checker test        | `:wolf_core_deps_check_test`     | `bazel test //tools/lint:wolf_core_deps_check_test`                |
| wolf-gnome wording check           | `:wolf_gnome_wording`            | `bazel test //tools/lint:wolf_gnome_wording`                       |
| wolf-gnome wording checker test    | `:wolf_gnome_wording_check_test` | `bazel test //tools/lint:wolf_gnome_wording_check_test`            |
| real-nvim declaration check        | `:nvim_test_macro`               | `bazel test //tools/lint:nvim_test_macro`                          |
| real-nvim declaration checker test | `:nvim_test_macro_check_test`    | `bazel test //tools/lint:nvim_test_macro_check_test`               |
| falsifier text check               | `:falsifier_text`                | `bazel test //tools/lint:falsifier_text`                           |
| falsifier text checker test        | `:falsifier_text_check_test`     | `bazel test //tools/lint:falsifier_text_check_test`                |
| shared helpers check               | `:shared_helpers`                | `bazel test //tools/lint:shared_helpers`                           |
| shared helpers checker test        | `:shared_helpers_check_test`     | `bazel test //tools/lint:shared_helpers_check_test`                |
| macOS test tmpdir check            | `:macos_test_tmpdir`             | `bazel test //tools/lint:macos_test_tmpdir`                        |
| macOS test tmpdir checker test     | `:macos_test_tmpdir_check_test`  | `bazel test //tools/lint:macos_test_tmpdir_check_test`             |
| comment check                      | `:comments`                      | `bazel test //tools/lint:comments`                                 |
| dev shell check                    | `:dev_shell_test`                | `bazel test //tools/lint:dev_shell_test`                           |
| regina clean test                  | `:regina_run_clean_test`         | `bazel test //tools/lint:regina_run_clean_test`                    |
| .claude/ prettier test             | `:prettier_claude_test`          | `bazel test //tools/lint:prettier_claude_test`                     |
| regina sections checker test       | `:regina_sections_check_test`    | `bazel test //tools/lint:regina_sections_check_test`               |
| Rust version checker test          | `:rust_version_check_test`       | `bazel test //tools/lint:rust_version_check_test`                  |
| doc-lint scope test                | `:doc_lint_scope_test`           | `bazel test //tools/lint:doc_lint_scope_test`                      |
| all checks                         | `:check`                         | `bazel test //tools/lint:check`                                    |
| all fixes                          | `:fix`                           | `bazel run //tools/lint:fix`                                       |

Internal targets: `:clippy_core`, `:clippy_ffi`, `:clippy_test_support`, `:clippy_vt` and `:clippy_doc_lint` (`rust_clippy`, built as `data` of `:clippy` so a clippy failure fails that test), `:rustfmt_core`, `:rustfmt_ffi`, `:rustfmt_test_support`, `:rustfmt_vt` and `:rustfmt_doc_lint` (`rustfmt_test`, aggregated by the `:rustfmt` and `:check` suites), `:all_markdown_srcs` and `:all_comment_srcs` (every package's filegroups), and this package's own `:markdown_srcs` and `:comment_srcs`.

## How each target works

- `:clippy` is a trivial `sh_test` (`clippy_gate.sh`, `exit 0`) whose `data` are the `rust_clippy` targets. Bazel must build them, which runs clippy, to stage runfiles, so a clippy failure fails the test.
- `:clippy.fix` is the custom `clippy_fix` rule (`clippy_fix.bzl`): it resolves `@rules_rust//rust:toolchain_type`, stages the toolchain sysroot (cargo/cargo-clippy/clippy-driver/rustc/rust_std) as runfiles, and runs `cargo clippy --fix --allow-dirty --allow-staged -p wolf-core -p wolf-ffi`. It also stages `//bazel/ghostty-vt:libghostty_vt`, for the reason under [Caveats](#caveats).
- `:rustfmt` is a `test_suite` over the `rustfmt_test` targets (`rustfmt --check` on each crate).
- `:rustfmt.fix` is an `alias` to the rules_rust writer `@rules_rust//:rustfmt`, which formats every `.rs` source file that a Rust target in `//...` lists directly, `data` included, and skips targets tagged `no-format`, `no-rustfmt` or `norustfmt`. Target patterns given as arguments narrow that scope. It looks one dependency level deep, so a file reached through a filegroup is out of its reach: a package whose Rust tests read `.rs` fixtures stages them that way, as [doc-lint does](../doc-lint/tests/README.md#fixtures).

  No gate sees the writer reach those fixtures, so after a `rules_rust` bump, rerun this query and confirm that it prints `0`, meaning no `tools/doc-lint/tests/fixtures/` path appears:

  ```sh
  bazel query 'filter("^//.*\.rs$", kind("source file", deps(attr(edition, ".*", //...), 1)))' \
    | grep -c 'tools/doc-lint/tests/fixtures/'
  ```

  It is a superset of the writer's own query at the same `deps(…, 1)` depth: the writer, `tools/rustfmt/src/main.rs` in rules_rust, queries each edition and the unset one, and drops the tagged targets above and those with a `crate` attribute. If a bump changes that depth or target set, run the changed form instead.

- `:rustfmt_files.fix` is an `sh_binary` (`rustfmt_files.sh`) that runs rustfmt over the `.rs` files given, outside any Bazel target, so it reaches `crates/wolf-gnome/`, which no target builds. Each path is absolute or relative to the checkout root, never to the shell's cwd. Each must be a regular `.rs` file under the checkout, and one refusal exits 1 before any file is formatted; no file at all, or no `BUILD_WORKSPACE_DIRECTORY`, exits 2. `--check` reports without writing, with rustfmt's own exit status.

  It passes `--edition 2021`, as `fix_all.sh` does and as the workspace's `Cargo.toml` sets. rustfmt also formats the out-of-line modules a given file declares, so naming `lib.rs` reaches every `mod foo;` below it.

- `:rustfmt_files_test` runs `rustfmt_files_test.sh` over a scratch checkout of `testdata/rustfmt_files/` copies: a relative and an absolute argument each format only that file into `formatted.rs`, `--check` leaves a file unchanged and exits 1 only on a misformatted one, each bad argument after a good one exits 1 and formats nothing, and a missing file list, rustfmt or `BUILD_WORKSPACE_DIRECTORY` exits 2. It is sandboxed and also the Linux gate step `rustfmt-files-test`, where it runs the devShell's `rustfmt` from `PATH`.
- `:swift_format` is an `sh_test` (`swift_format_check.sh`, tagged `external` and `no-sandbox`) that runs `swift-format lint --strict --follow-symlinks` over the `//crates/wolf-macos:swift_format_srcs` filegroup. The inputs arrive as runfiles symlinks, and swift-format silently skips a symlink argument without that flag, so the check would lint nothing and pass.
- `:swift_format.fix` is an `sh_binary` (`swift_format_fix.sh`) running `swift-format format -i` over the paths given as arguments, each relative to the checkout root rather than the shell's cwd, or absolute. Each must be a `.swift` file under the checkout, and one refusal exits 1 before any file is formatted. With no arguments it formats every wolf-macos source and test.
- `:markdown` is an `sh_test` (`markdown_check.sh`) over `:all_markdown_srcs`. It has no fixer, by design — see below.
- `:markdown_check_test` runs `markdown_check_test.sh`, which runs the checker over `testdata/markdown/` and asserts each case's exit status and per-rule finding counts.
- `:markdown_all_test` runs `markdown_all_test.sh`, which runs a copy of `markdown_all.sh` in a scratch repository beside a stub checker that prints its arguments, and asserts the exact file list: the gated `.claude/` directories in, the rest of `.claude/`, `CLAUDE.md`, fixtures, a gitignored file and a deleted one out. Each extra path fails with the reason it is out, a listed non-Markdown file such as `flow.yaml` as one. Its git and the bash 4 that `mapfile` needs come from the client `PATH`, through `env_inherit`, so the target is `external` and fails outside the dev shell, like `:dev_shell_test`. It is also the Linux gate step `markdown-all-test`.
- `:swift_format_check_test` runs `swift_format_check_test.sh`, which runs the checker over `testdata/swift_format/` staged as runfiles symlinks: `misindented.swift` must fail with `Indentation` findings, `formatted.swift` must pass, and both together must fail on the misindented file alone. It is `external`, `no-sandbox` and macOS only, like `:swift_format`, and has no Linux `run` line in [`gates.sh`](../../gates.sh), because Linux has neither Bazel nor swift-format.
- `:swift_format_fix_test` runs `swift_format_fix_test.sh`, which runs the fixer over a scratch checkout of `testdata/swift_format/` copies: a relative and an absolute argument each format only that file, no argument formats only the wolf-macos files, and each bad argument (not Swift, a directory, missing, or outside the checkout) placed after a good one exits non-zero, names the bad argument and formats nothing. It is `external`, `no-sandbox` and macOS only, with no Linux `run` line, for the same reason as `:swift_format_check_test`.
- `:wolf_core_deps_check_test` runs `wolf_core_deps_check_test.sh`, which runs the checker with the real forbidden list over `testdata/wolf_core_deps/`, each fixture as an argument and on stdin. `clean.txt` must pass with every line counted, `forbidden.txt` must fail naming `gtk4` and notify 8.2.1's `objc2-core-foundation` and none of the clean names, and an empty stdin or a missing file must exit 2. It is sandboxed and also a Linux gate step.
- `:wolf_gnome_wording` is an `sh_test` (`wolf_gnome_wording_check.sh`) over the root package's `//:wolf_gnome_srcs` filegroup, since wolf-gnome has no Bazel package, and `wolf_gnome_wording_allowlist.txt`. The rule is [below](#what-wolf_gnome_wording-checks). On Linux the same script runs as the `wolf-gnome-wording` gate, over the checkout.
- `:wolf_gnome_wording_check_test` runs `wolf_gnome_wording_check_test.sh` over the fake checkouts in `testdata/wolf_gnome_wording/`, with the cases [below](#checker-cases). It is sandboxed and also the Linux gate step `wolf-gnome-wording-check-test`.
- `:nvim_test_macro`, `:falsifier_text`, `:shared_helpers` and `:macos_test_tmpdir` are `sh_test`s of their `<name>_check.sh` over `:all_comment_srcs`, with the rules [below](#what-the-test-source-checks-check). The sources each reads span packages, and `:all_comment_srcs` is the list doc-lint's `bazel-coverage` keeps whole, so no package can drop out of their data unnoticed. On Linux each script runs over the checkout as a gate step: `nvim-test-macro`, `falsifier-text`, `shared-helpers` and `macos-test-tmpdir`.
- `:nvim_test_macro_check_test`, `:falsifier_text_check_test`, `:shared_helpers_check_test` and `:macos_test_tmpdir_check_test` run each checker's `<name>_check_test.sh` over the fake checkouts in `testdata/<name>/` and scratch trees built from them, asserting the exit status, the exact `FAIL:` lines and each error case's `ERROR:` line. Each case's reason is in the script. They are sandboxed and also Linux gate steps, each its check's step name plus `-check-test`.
- `:comments` is an `sh_test` (`doc_lint_check.sh`) that runs `doc-lint --files` over `:all_comment_srcs`. `:all_markdown_srcs` is staged as data too, so the doc paths written in comments resolve in the runfiles tree. `--files` checks no anchor: the documentation gate's `doc-lint --root` does. The rules are in [doc-lint's README](../doc-lint/README.md#rules).
- `:dev_shell_test` runs `dev_shell_test.sh`, which asserts that the `python3` on `PATH` is a `/nix/store` path and runs as Python 3, and on Linux that `strace`, `pgrep` and `perl` resolve to `/nix/store` paths too. macOS has its own `/usr/bin/python3`, so the store prefix is what tells the dev shell's apart. The `PATH` is the client's, through `env_inherit`, and the interpreter is no Bazel input, so the target is `external` and fails by design when `bazel` runs outside the dev shell. It is also the Linux gate step `dev-shell-test`.
- `:regina_run_clean_test` runs `regina_run_clean_test.sh`, which runs [`regina-run.sh clean`](../../.claude/skills/regina/README.md#regina-runsh) against throwaway repositories under a scratch `HOME`, with Bazel stubbed through `PATH`, a process holding a `regina.lock` and fake run wrappers. Each case asserts the exit status, the stdout lines and what is left on disk. The root package exports the script as `data`, and the target is `external` because its `git` and `python3` come from the client `PATH`. It is also the Linux gate step `regina-run-clean-test`.

  No case reaches a failing `git status` or `git worktree remove`, or a lock that cannot be probed: nothing stubs git, and macOS cannot hide `python3`.

- `:prettier_claude_test` runs `prettier_claude_test.sh`, which runs a copy of `prettier_claude.sh` from outside a scratch repository holding formatted files in each gated `.claude/` directory and misformatted ones in the rest of `.claude/`, in a gitignored file and at the root. It first checks that this prettier flags each misformatted file, else the out-of-scope assertions would prove nothing. The clean scope must exit 0 with no `[warn]` or `[error]` line, and a misformatted file added to any of them must exit 1 naming it. prettier comes from the client `PATH`, through `env_inherit`, so the target is `external`. It is also the Linux gate step `prettier-claude-test`.
- `:regina_sections_check_test` runs `regina_sections_check_test.sh`, which runs a copy of `regina_sections_check.sh` over six scratch definitions, rebuilt before each case. An unmutated set passes, though its unlisted sections and the two worker versions differ; a change to some copies of a listed section or paragraph exits 1 with `FAIL:` lines naming it alone; and a shared section renamed in every copy fails as missing from each. It is sandboxed, under macOS `/bin/bash` 3.2 and BSD awk, and also the Linux gate step `regina-sections-check-test`.
- `:rust_version_check_test` runs `rust_version_check_test.sh`, which runs a copy of `rust_version_check.sh` over a scratch `MODULE.bazel`, `flake.nix` and pair of Cargo manifests, rebuilt before each case. It runs the copy from outside that checkout, so the check must find its sources from its own path. Agreeing versions pass, though decoy `versions` and `rust-version` lines sit outside the call and tables the check reads; one source changed alone exits 1 with exactly the `FAIL:` lines that set it against `MODULE.bazel`; an unpinned or extra `rust-bin` toolchain fails; and a missing `rust-version` fails rather than passing as agreement. It is sandboxed, under macOS `/bin/bash` 3.2 and BSD awk, and also the Linux gate step `rust-version-check-test`.
- `:doc_lint_scope_test` runs `doc_lint_scope_test.sh`, which runs `doc_lint_scope.sh` by its path, so a missing exec bit fails it; `gates.sh` ignores the script's status, and would silently drop the skips instead. With `WOLF_GATES_DOCS_PENDING` unset or `0` the script must print nothing, and with `1` exactly the two skip flags, one per line; every case must exit 0 with an empty stderr. Each case sets or unsets the variable itself, whatever the caller exports. It is sandboxed and also the Linux gate step `doc-lint-scope-test`.

- `:fix` is the custom `fix_all` rule: it stages the rust toolchain, the separate rules_rust rustfmt toolchain, `:swift_format.fix` and the libghostty-vt archive, then runs rustfmt over `wolf-core`, `wolf-ffi`, `wolf-test-support` and `wolf-vt`, then `cargo clippy --fix`, then that fixer with no arguments, which formats every wolf-macos source and test, all in place.

## Adding a package

Bazel forbids cross-package globbing, so every package collects its own files. A package with a `BUILD.bazel` loads `comment_srcs` from `//tools/lint:defs.bzl`, calls `comment_srcs()`, declares a `markdown_srcs` filegroup visible to this package, and is listed in both `:all_comment_srcs` and `:all_markdown_srcs`. doc-lint's `bazel-coverage` rule fails the `doc-lint` gate of [`gates.sh`](../../gates.sh) when a package is missing from either list.

`COMMENT_LINT_PATTERNS` in `defs.bzl` must name the same files as doc-lint's [language table](../doc-lint/README.md#languages). A file type missing from it is silently skipped by `:comments`, so `bazel test //...` passes and only the `--root` run of `gates.sh`'s `doc-lint` gate catches it.

## What `:markdown` checks

The documentation rules live in [CLAUDE.md](../../CLAUDE.md); this target enforces the half a machine can see.

| Rule           | Fails on                                                                                                                                                                 |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `long-line`    | A line over `WOLF_MD_MAX_LINE` (800) characters, excluding table rows.                                                                                                   |
| `changelog`    | Prose describing a delta from a past state rather than the present system. Files under a `notes/` directory are exempt, since a note may record how the code came to be. |
| `allcaps`      | An all-caps word that is not an allowlisted acronym and contains no digit.                                                                                               |
| `entry-budget` | A `####` per-file entry over `WOLF_MD_MAX_ENTRY_WORDS` (250) words.                                                                                                      |
| `notes-header` | A file under a `notes/` directory whose first line that is neither blank nor a heading is not ``Last verified at commit `<40-hex sha>`.``, or which has no such line.    |
| `big-file`     | A doc over `WOLF_MD_MAX_BYTES` (50000) bytes. Warning only, since a directory with many source files needs a longer README.                                              |

Text inside backticks and fenced code blocks is exempt from the `changelog` and `allcaps` rules, so a doc can name a banned word by writing it as code.

`markdown_check.sh --entry-words <files>` prints one `<file>:<line>: <words>/<budget> words: <heading>` line per `####` entry, in file order, and nothing else. It counts as `entry-budget` does: the whitespace-separated words of every line after the heading, inline code and link targets included and fenced code blocks excluded, up to the next heading of level 1 to 4 or the end of the file. It runs no rule and exits 0 even for an entry over budget, so it is how to see how close an entry is before the check fails it.

`long-line` exists because `.prettierrc` sets `proseWrap: never` for Markdown: a paragraph is stored as exactly one line, so line length is paragraph length, and prettier will never split it. That is also why there is no `:markdown.fix` — shortening a paragraph is an authorial act, not a formatting one.

The scope is every `.md` file except `CLAUDE.md`, which quotes the changelog words it bans, the test fixtures, and `.claude/` outside `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/`. The rest of `.claude/` is `/orchestrate`'s scratch and Claude Code's own files. Here that is the union of every package's `markdown_srcs`, the root package's globbing those `.claude/` directories, which `prettier_claude.sh` checks too. On Linux, `markdown_all.sh` runs the checker over every such file git knows of, tracked or untracked, skipping any deleted from the worktree, and lists those directories apart from its `.claude/*` exclusion.

### Checker tests

`markdown_check_test.sh` runs the checker over `testdata/markdown/`, passing paths as `./notes/…` so a `notes/` match anchored at the start of the path would fail it.

| Fixture                   | Expected                                                                                                                                                                                           |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `notes/good.md`           | No findings: a valid header, and `now` in prose.                                                                                                                                                   |
| `notes/missing.md`        | One `notes-header`, at line 3.                                                                                                                                                                     |
| `notes/short-sha.md`      | One `notes-header`: a 7-digit SHA is not enough.                                                                                                                                                   |
| `notes/no-h1.md`          | No findings: the header line is line 1.                                                                                                                                                            |
| `notes/nested/deep.md`    | No findings: a nested `notes/` file follows the same rule.                                                                                                                                         |
| `notes/empty-after-h1.md` | One `notes-header` at line 1, reported when the file ends.                                                                                                                                         |
| `other/changelog.md`      | One `changelog`: outside `notes/` the rule applies.                                                                                                                                                |
| `other/no-sha.md`         | No findings: outside `notes/` no header is needed.                                                                                                                                                 |
| `other/allcaps.md`        | One `allcaps` at line 3, whose message suggests backticks; the code span on line 5 is exempt.                                                                                                      |
| `other/entries.md`        | The `--entry-words` cases: each count printed, a fenced `####` line not an entry, a `###` heading ending one, and the count matching the `entry-budget` finding at a budget one below the largest. |

## What `:wolf_gnome_wording` checks

wolf-gnome's sources name the macOS front-end only where a seam diverges from its counterpart and links that counterpart's README entry, the rule [The pure seams](../../notes/wolf-gnome-decisions.md#the-pure-seams) states. Anywhere else such a sentence describes code the crate does not own, and [retro-fixes-5](../../notes/retrospectives/retro-fixes-5.md) records a sweep of about 270 of them in which hand-run greps missed two sites. This target makes that sweep a gate.

A hit is a line of a `*.rs` file under `crates/wolf-gnome/src/` that matches `macos`, `swift` or `appkit` case-insensitively, or `(^|[^[:alnum:]_])NS[A-Z]`. The second pattern is `\bNS[A-Z]` written so BSD and GNU grep agree: `NSOutlineView` is a hit and `DNSServer` is not. Write a pattern to a file with `printf '%s\n'`, never zsh's `echo`, which turns `\b` into a backspace.

`src/README.md` is out of scope because a divergence is stated in its file's entry there, so its mentions are the rule at work. `crates/wolf-gnome/tests/` is out too: it holds about thirty mentions no sweep has reviewed.

An allowlist entry is `<path>:<line text>`, the text trimmed of surrounding whitespace, one entry per matching line of a site. A line number would break on any edit above the site, and the bare match would excuse every later `macOS` in the same file, while an edit to the listed line itself fails, which is the point. An entry that matches no line fails as stale, so the list stays closed. An entry is admitted only for a divergence that links its counterpart, as each numbered `A` entry does; the two `mouse.rs` lines that name the `scroll_direction_is_inverted_from_macos` test are admitted unlinked.

The checker exits 1 on a finding and 2, with an `ERROR:` line, when there is no `src/` directory, no `*.rs` file under it, or no readable allowlist. Under Bazel the sources arrive only through `data`, so a broken data list would otherwise pass an empty tree. It lists files with `find -L`, because runfiles are symlinks.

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

Each lists files with `find -L`, because runfiles are symlinks, and tells `tests` from `Tests` by the path string, never a glob component, because the macOS file system resolves either spelling to the other. Each runs under macOS `/bin/bash` 3.2 and BSD awk.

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

- The fixers are non-hermetic. `cargo clippy --fix` reaches crates.io (network) and the host cc toolchain. `cargo clippy --fix` is scoped to `-p wolf-core -p wolf-ffi`, because wolf-gnome's GTK stack does not build on macOS. Cargo still builds `wolf-vt` as `wolf-core`'s dependency, and its `build.rs` panics with no `WOLF_GHOSTTY_VT_DIR`, which macOS does not export. So `:clippy.fix` and `:fix` stage the Bazel-built archive, link it into a scratch prefix's `lib/` and export that prefix before the cargo step.
- swift-format scope. Only hand-written `wolf-macos` Swift is covered: every file under its `Sources/` and `Tests/`. The machine-generated swift-bridge bindings under `crates/wolf-ffi/generated/` are excluded. The file list lives in `//crates/wolf-macos:swift_format_srcs` because Bazel forbids cross-package globbing.
- swift-format check and fix. `:swift_format` runs `swift-format lint --strict`, which reports the pretty-printer's findings (`Indentation`, `AddLines`, `LineLength`) as well as the lint-category rules, so a file that `format` would re-indent or re-wrap fails it. `:swift_format.fix`, and `:fix` through it, run `format`, which applies no lint-only rule: a `.forEach { }` they leave still fails `ReplaceForEachWithForLoop`. After formatting a file with `bazel run //tools/lint:swift_format.fix -- <file>`, check it as the target does with `xcrun swift-format lint --strict --follow-symlinks <file>`.
- Two rustfmts. `:rustfmt_files.fix` runs the rules_rust nightly above, while Linux's `fmt` gate runs the devShell's `rustfmt 1.9.0-stable`, and the Linux gate is the judge of wolf-gnome's formatting. Run with `--check` over every tracked `crates/wolf-gnome/*.rs` file, the fixer exits 0 with no diff, so the two agree on the tree as it stands.
- Two clippies. On macOS, under the toolchain [Toolchains and binaries](#toolchains-and-binaries) names, `:clippy` covers only the library and binary targets its `rust_clippy` targets list, while `bazel build --config=lint //...`, the `lint-rust` gate step, runs the same clippy and rustfmt over every Rust target, a crate's `tests/` and `#[cfg(test)]` blocks included. Neither sees wolf-gnome or code under `cfg(target_os = "linux")`. Linux's `clippy` and `clippy-doc-lint` gate steps run the same clippy release with `--all-targets`, and never see code under `cfg(target_os = "macos")`. Neither platform's run stands for the other, so check a Rust change on Linux with `cargo clippy -p <crate> --all-targets -- -D warnings` before the gate.
- `.bazelignore`. Each entry keeps a tree that is not this repository's source out of `//...`, which `bazel build`, `bazel test` and the rustfmt writer's (`:rustfmt.fix`) internal query expand. `.workspace` and `.worktrees` belong to the regina harness, [`.claude/skills/regina`](../../.claude/skills/regina/README.md).
  - `.direnv`: the nix and direnv symlink tree, whose links into the Nix store break the rustfmt writer's query.
  - `.workspace`: regina's run directories. The `state` link in each reaches the run's state root, which holds every task's full checkout.
  - `.worktrees`: regina's integration-branch worktrees, nested in the main checkout at `.worktrees/<branch>`. Each is a full copy of the repo with its own `BUILD.bazel` files, and after a build there it also holds Bazel's convenience symlinks into another output base's execroot, external repositories included. Without the entry, `//...` in the main checkout picks up duplicate targets and those of external repositories, such as rules_rust's integration tests, which fail. `bazelignore_check.sh` checks this entry.

## Files

#### `defs.bzl`

Purpose: `COMMENT_LINT_PATTERNS` and the `comment_srcs` macro every package calls.

#### `clippy_fix.bzl`

Purpose: the `clippy_fix` and `fix_all` toolchain-staging rules.

#### `clippy_fix_launcher.sh.tpl`

Purpose: launcher template for `clippy_fix`.

#### `fix_all.sh`

Purpose: launcher template for `fix_all` (the `:fix` aggregate).

#### `clippy_gate.sh`

Purpose: the `exit 0` body for the `:clippy` gate test.

#### `swift_format_check.sh`

Purpose: `swift-format lint --strict --follow-symlinks` over the passed files.

#### `swift_format_check_test.sh`

Purpose: the `:swift_format_check_test` body.

#### `swift_format_fix.sh`

Purpose: `swift-format format -i` over the given files, or over the wolf-macos sources and tests. It must run under macOS `/bin/bash` 3.2, which its test runs it with through Bazel's test `PATH`, so it reads lists with a `while read` loop, never `mapfile`.

#### `swift_format_fix_test.sh`

Purpose: the `:swift_format_fix_test` body.

#### `swift_format_lib.sh`

Purpose: `find_swift_format`, sourced and never run by `swift_format_check.sh` and `swift_format_fix.sh`, so it has no shebang and no executable bit. Each script sources it from beside its own resolved path, so a target that runs either script lists it in `data`. It must run under macOS `/bin/bash` 3.2.

#### `markdown_check.sh`

Purpose: the documentation rule checks over the passed files.

#### `markdown_check_test.sh`

Purpose: the `:markdown_check_test` body, also a Linux gate step.

#### `markdown_all.sh`

Purpose: Linux only: the checker over the Linux scope above. It calls the host `git`, which the devShell inherits from the host `PATH` because it is not a pure shell.

#### `markdown_all_test.sh`

Purpose: the `:markdown_all_test` body, also the Linux gate step `markdown-all-test`. It must run under macOS `/bin/bash` 3.2.

#### `bazelignore_check.sh`

Purpose: macOS only, the `bazelignore` gate. It writes a probe package under `.worktrees/` of the checkout, creating `.worktrees` if absent, runs `bazel query --output=package //...` with `--lockfile_mode=error`, as `gates.sh` does, and on exit removes the probe, and `.worktrees` too if it created it. It prints `FAIL: <package>` per package under `.worktrees/` and exits 1, whatever the query's status, and otherwise prints the package count and exits 0. It exits 2 with an `ERROR:` line on any argument, a probe it cannot write, or a query that failed or listed no package, and it must run under macOS `/bin/bash` 3.2.

#### `doc_lint_check.sh`

Purpose: the `:comments` body: `doc-lint --files` over the files it is passed.

#### `doc_lint_scope.sh`

Purpose: prints `--skip-doc-anchor` and `--skip-readme-entry`, one per line, when `WOLF_GATES_DOCS_PENDING` is exactly `1`, and nothing otherwise. `gates.sh` appends its output to the arguments of its `doc-lint` step, for the reason in [its notes](../../notes/gates.sh.md#doc-anchor). It must run under macOS `/bin/bash` 3.2.

#### `doc_lint_scope_test.sh`

Purpose: the `:doc_lint_scope_test` body, also the Linux gate step `doc-lint-scope-test`.

#### `wolf_core_forbidden_deps.txt`

Purpose: the patterns no entry of the dependency listing of `wolf-core` and `wolf-test-support` may contain, one per line, with `#` comment lines and blank lines skipped. Each is a case-insensitive substring, so a stem covers its variants: `gtk` covers `gtk4`, and `objc` covers the `objc2-core-*` crates an exact name would miss. It is the one copy both platforms' gates read.

#### `wolf_core_deps_check.sh`

Purpose: `wolf_core_deps_check.sh [LISTING]` matches a listing, the file or else stdin, against `wolf_core_forbidden_deps.txt` beside it. It prints a `FAIL: <line> matches forbidden pattern <pattern>` line per match and exits 1, or prints a count of the clean lines and exits 0. It exits 2 with an `ERROR:` line on a usage error, an unreadable listing or list, a list with no pattern, or a listing with no non-blank line, so a producer that printed nothing never passes. It must run under macOS `/bin/bash` 3.2.

#### `wolf_core_deps_check_test.sh`

Purpose: the `:wolf_core_deps_check_test` body, also a Linux gate step.

#### `wolf_gnome_wording_check.sh`

Purpose: `wolf_gnome_wording_check.sh [ROOT [ALLOWLIST]]` checks the root's `crates/wolf-gnome/src/` against the allowlist [above](#what-wolf_gnome_wording-checks). The root defaults to two directories above the script, not resolved through symlinks, so under Bazel it is the runfiles tree, and the allowlist to the one beside the script. It prints `FAIL: <path>:<line>: <text>` per unexcused hit and `FAIL: stale allowlist entry: <entry>` per stale entry, then a count. It must run under macOS `/bin/bash` 3.2.

#### `wolf_gnome_wording_allowlist.txt`

Purpose: the accepted sites, each entry under a `#` line naming it. Generate an entry from the checker's `FAIL:` line by dropping the line number, never by retyping it.

#### `wolf_gnome_wording_check_test.sh`

Purpose: the `:wolf_gnome_wording_check_test` body, also a Linux gate step.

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

Purpose: `rustfmt_files.sh RUSTFMT [--check] FILE...`, the `:rustfmt_files.fix` body. It must run under macOS `/bin/bash` 3.2.

#### `rustfmt_files_test.sh`

Purpose: the `:rustfmt_files_test` body, also a Linux gate step. It takes the rustfmt binary as its argument, or else the one on `PATH`.

#### `dev_shell_test.sh`

Purpose: the `:dev_shell_test` body, also a Linux gate step, where it checks the Linux shell's debugging tools as well. It must run under macOS `/bin/bash` 3.2.

#### `regina_run_clean_test.sh`

Purpose: the `:regina_run_clean_test` body, also the Linux gate step `regina-run-clean-test`. It must run under macOS `/bin/bash` 3.2.

#### `prettier_claude.sh`

Purpose: `prettier --check` over `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/` Markdown, run from the checkout root it finds from its own path. `.prettierignore` holds `.claude/` for `/orchestrate`'s scratch, and with the default ignore files prettier 3.9.10 drops every match of its globs and still exits 0. So the script passes `--ignore-path .gitignore`, which keeps a gitignored file out, as `markdown_all.sh` does.

#### `prettier_claude_test.sh`

Purpose: the `:prettier_claude_test` body, also a Linux gate step. It must run under macOS `/bin/bash` 3.2.

#### `regina_sections_check.sh`

Purpose: fails when two copies of a section shared by [regina's agent definitions](../../.claude/skills/regina/README.md#agents) differ. Its `check` lines name each `## ` section, or each paragraph by its first words, with the definitions that share it, and compare every copy with the first. It prints `FAIL: <section or paragraph> "<heading>" in <name>.md differs from its copy in <first>.md`, or a line starting `FAIL: <name>.md` for a missing definition or copy, and exits 1; otherwise one success line and 0. It must run under macOS `/bin/bash` 3.2 and BSD awk.

#### `regina_sections_check_test.sh`

Purpose: the `:regina_sections_check_test` body, also a Linux gate step.

#### `rust_version_check.sh`

Purpose: fails when `MODULE.bazel`, `flake.nix` and the Cargo manifests name different Rust versions, run from the checkout root it finds from its own path. It reads the one string of `versions` in `MODULE.bazel`'s `rust.toolchain(` call, every `rust-bin.stable."<version>"` in `flake.nix`, and `rust-version` in the root `Cargo.toml`'s `[workspace.package]` and in `tools/doc-lint/Cargo.toml`'s `[package]`, and compares each with the first it read, `MODULE.bazel`'s.

It prints `FAIL: <file> names Rust <version>, <first file> names <version>`, `FAIL: <file>: no <what>` for a missing declaration, or `FAIL: flake.nix: a rust-bin toolchain is not rust-bin.stable."<version>"`, and exits 1; otherwise one success line and 0. It must run under macOS `/bin/bash` 3.2 and BSD awk.

**Gotchas** — it counts every `rust-bin.` in `flake.nix`, comments included, so that text in a comment there fails the check as an unpinned toolchain.

#### `rust_version_check_test.sh`

Purpose: the `:rust_version_check_test` body, also a Linux gate step.

#### `rustdoc_links.sh`

Purpose: the Linux `rustdoc-links` gate step: `cargo doc --workspace --no-deps --document-private-items` with broken intra-doc links denied, passing its arguments on to `cargo doc`. Why it documents private items is in [its notes](../../notes/gates.sh.md#linux-gates).

#### `rustdoc_links_test.sh`

Purpose: the Linux gate step `rustdoc-links-test`: runs `rustdoc_links.sh` over scratch crates, where a broken link in a private item must fail and links between a public and a private item must pass. It must run under macOS `/bin/bash` 3.2.

#### `nvim_probe_test.sh`

Purpose: the `nvim-probe-test` gate step on both platforms, which runs [`tools/nvim-probe.sh`](../README.md#nvim-probesh) against the pinned Neovim and asserts each case's exit status and exact stdout, and for a case that must fail a fragment of its stderr:

- keys that set a variable print its value through `--eval`;
- typed text leaves the mode and line that `--mode` and `--lines` print;
- an `--ex` command's effect reads back through a `--lua` file's return value;
- a Lua file that raises exits 1 naming its error;
- keys beyond what `nvim_input` takes exit 1;
- a run outside the dev shell exits 2.

It must run under macOS `/bin/bash` 3.2.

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

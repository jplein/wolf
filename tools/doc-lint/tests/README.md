# doc-lint/tests

Integration tests for [doc-lint](../README.md). All are headless: no Neovim and no GUI, only the public API of the `doc_lint` library run against fixture files or trees written at run time.

```sh
cargo test --manifest-path tools/doc-lint/Cargo.toml   # Linux gate
bazel test //tools/doc-lint/...                        # macOS
```

## Adding a test file

Cargo discovers every `tests/*.rs`, but Bazel does not: a new file needs its own `rust_test` in [`../BUILD.bazel`](../BUILD.bazel). Files under `fixtures/` are data and are never compiled, since Cargo only looks for `main.rs` in a test subdirectory.

## Fixtures

- `fixtures/lang/<language>/` holds one or more files per language, each beside a `<file>.expected` sidecar. Each region of a fixture opens with a one-line `case:` comment naming what it covers, and those comments obey the limits themselves.
- `fixtures/lang/other/notes.txt` is the no-language control and has no sidecar.
- `fixtures/repo/` is a miniature repository for `check_root`. Its `docs/history.md` spells workflow references in Markdown, which must not be reported, beside the one in `src/history.rs`, which must. `notes/counts.md` holds counts in prose, which report, and in a code span and a fence, which do not; `notes/retrospectives/counts.md` and `docs/counts.md` hold counts outside the rule's Markdown scope. `src/a.rs` links `crates/x/Present.swift`, a missing `.swift` file and an absent anchor of the `notes/crates/x/Present.swift.md` mirror, which `crates/x/Present.swift` links by a present one.
- In `repo/`, `src/items.rs` holds item references that resolve by a basename, a longer path or a call, or only through `crates/x/src/items.rs`, the second candidate, beside spans that are no reference and broken ones, among them names declared only in a comment or a string. `docs/items.md` and `docs/ranges.md` hold a broken reference and a range in prose, which report, and in a fence, which do not, and `notes/retrospectives/refs.md` holds both, exempt.
- `fixtures/same_code/` holds `strip` and `same-code` pairs, each compared with `old.rs` or `old.nix`.
- `fixtures/cli/` holds inputs for `run()`. `workflow_ref.rs` mixes upper and lower case so the quoted match shows which copy it came from, `code_count.rs` plants one count, and `history_range.rs` a history phrase and a range.
- `fixtures/files_mode/` is a miniature repository root for the `--files` test. Its `src/notes/` is a decoy, not a mirror, and `src/refs.rs` holds an anchor that matches no heading, which `--files` leaves to `--root`.

A sidecar has one `LINE RULE` pair per line, such as `7 comment-lines`, and an empty sidecar means no findings. The comparison is exact, so a duplicate report is a mismatch.

**Decisions**

- No fixture is named `BUILD.bazel`, `BUILD`, `MODULE.bazel`, `Cargo.toml`, `flake.nix`, `.envrc` or `.gitignore`, and no fixture directory is named `target` or `.claude`, because Bazel, Cargo, Nix, direnv, git or Claude Code would treat it as a real one. `api.rs` tests those mappings instead.
- A fixture file cannot carry trailing whitespace, which editors and formatters strip, so `fixtures.rs` builds that case in code.
- Fixtures reach their tests through the `:fixtures` and `:files_mode_fixtures` filegroups in [`../BUILD.bazel`](../BUILD.bazel), never a glob in `data`, because [`:rustfmt.fix`](../../lint/README.md#how-each-target-works) rewrites every `.rs` file a Rust target lists directly, and a fixture's bytes are test input. A new test that reads fixtures takes them the same way.

## Files

#### `fixtures.rs`

Purpose: the data-driven runner over `fixtures/`, plus the repo-mode, `same-code` and CLI tests.

**Covers**

- Every `lang/` fixture against its sidecar through `lint_source`. It fails when there are no fixtures, a fixture lacks a sidecar, a sidecar is stray, a `Language` variant has no fixture, or the `notes.txt` control is missing.
- `check_root` over `repo/`: the exact `(path, line, rule)` set and each message's wording. Under `.claude/`, only the files of `repo_default()`'s `walk_prefixes` report, and such a walk never starts through a symlinked prefix or component of one.
- `strip_comments` and the `same-code` subcommand over `same_code/`; `run()` exit codes, the exact finding line, and path order.
- `--files` running `workflow-ref`, `code-count`, `history-word` and `registry-range` over `cli/`, quoting each match in its source case.
- `--root --skip-doc-anchor` passing a missing anchor that plain `--root` fails, but not a missing file.

**Gotchas**

- The fixture root comes from `DOC_LINT_FIXTURES` under Bazel, relative to the runfiles root, and from `CARGO_MANIFEST_DIR` otherwise. The CLI tests pass cwd-relative paths, relying on Cargo running tests from the package root.
- The repo test copies `repo/` to a scratch directory first, because Bazel runfiles are symlinks and the walk never follows them. It creates the paths a committed fixture cannot hold, such as `node_modules/`, a `.claude/` tree and symlinks, there at run time: Bazel runfiles or a global gitignore would drop them, and Claude Code would load a committed `.claude/skills/` as a skill.

#### `tables.rs`

Purpose: entry-by-entry tests of the word tables behind `code-count` and `history-word`, through `lint_source`: every number word before every plural noun, every ordinal before every singular noun, `the one` and the exceptions, and every history phrase.

**Decisions**

- Each test spells its own word lists as literals, never reading the table it checks, so an edit that drops or misspells an entry fails.

#### `files_mode.rs`

Purpose: `run()` in `--files` mode, checking that `doc-ref` targets resolve against the working directory and that no `doc-anchor` is reported, over `fixtures/files_mode/`.

**Decisions**

- It is a separate test binary holding one test, because the test changes the process cwd, which would race with any other test in the same process. Spawning the built binary instead would need `CARGO_BIN_EXE_doc-lint`, which only Cargo provides; Bazel would need the binary in `data` plus an env var.
- The fixture's `src/` holds a decoy of the missing target and lacks the present one, so resolving against the file's directory moves the one finding to another line rather than hiding it.

#### `structure.rs`

Purpose: `run()` under `--root` over trees of its own: `readme-entry`'s findings, each `--skip-` flag dropping its rule alone and a repeated or unknown one a usage error, and anchored paths in strings and plain-text files, with `tools/doc-lint/` strings and files holding a `\0` byte unread.

**Decisions**

- Every tree is written at run time under a scratch directory, because `readme-entry` must see files named `Cargo.toml` and `BUILD.bazel`, which no committed fixture may be.

#### `api.rs`

Purpose: `language_for` name mappings, `heading_slug`, the `workflow-ref` rule id, and `missing_coverage` against an inline stand-in for the lint package's `BUILD.bazel`. Needs no fixture data.

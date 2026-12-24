# doc-lint/tests

Integration tests for [doc-lint](../README.md). All are headless: no Neovim and no GUI, only the public API of the `doc_lint` library run against fixture files or trees written at run time.

```sh
cargo test --manifest-path tools/doc-lint/Cargo.toml   # Linux gate
bazel test //tools/doc-lint/...                        # macOS
```

## What the tests cover

Each file's `//!` doc says what it covers. Together they run each language's fixtures against their sidecars through `lint_source`, `check_root` over a miniature repository, `strip_comments`, `sentence_units` and `lost_sentences` over trees written at run time, and `run()` under `--root`, `--files`, `same-code` and `lost-sentences`, with its exit codes and output. They also check the word tables of `workflow-ref`, `code-count` and `history-word` entry by entry, and the public helpers `language_for`, `heading_slug` and `missing_coverage`.

## Adding a test file

Cargo discovers every `tests/*.rs`, but Bazel does not: a new file needs its own `rust_test` in [`../BUILD.bazel`](../BUILD.bazel). Files under `fixtures/` are data and are never compiled, since Cargo only looks for `main.rs` in a test subdirectory.

## Fixtures

- `fixtures/lang/<language>/` holds one or more files per language, each beside a `<file>.expected` sidecar. Each region of a fixture opens with a one-line `case:` comment naming what it covers, and those comments obey the limits themselves.
- `fixtures/lang/other/notes.txt` is the no-language control and has no sidecar.
- `fixtures/repo/` is a miniature repository for `check_root`, holding what each rule must report beside what it must not.
- `fixtures/same_code/` holds `strip` and `same-code` pairs, each compared with `old.rs` or `old.nix`.
- `fixtures/cli/` holds inputs for `run()`. `workflow_ref.rs` mixes upper and lower case so the quoted match shows which copy it came from.
- `fixtures/files_mode/` is a miniature repository root for the `--files` test. Its `src/notes/` is a decoy, not a mirror.

A sidecar has one `LINE RULE` pair per line, such as `7 comment-lines`, and an empty sidecar means no findings. The comparison is exact, so a duplicate report is a mismatch.

No fixture is named `BUILD.bazel`, `BUILD`, `MODULE.bazel`, `Cargo.toml`, `flake.nix`, `.envrc` or `.gitignore`, and no fixture directory is named `target` or `.claude`, because Bazel, Cargo, Nix, direnv, git or Claude Code would treat it as a real one. `api.rs` tests those mappings instead.

A fixture file cannot carry trailing whitespace, which editors and formatters strip, so `fixtures.rs` builds that case in code.

Fixtures reach their tests through the `:fixtures` and `:files_mode_fixtures` filegroups in [`../BUILD.bazel`](../BUILD.bazel), never a glob in `data`, because [`:rustfmt.fix`](../../lint/README.md#how-each-target-works) rewrites every `.rs` file a Rust target lists directly, and a fixture's bytes are test input. A new test that reads fixtures takes them the same way.

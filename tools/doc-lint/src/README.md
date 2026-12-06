# doc-lint/src

The library and binary behind [doc-lint](../README.md), which owns the rule definitions, each file's language and the CLI contract. `lib.rs` holds the public API and the drivers that combine the rule modules: `check_files`, behind `--files`, and `check_root`, behind `--root`. `lexer/` lexes each language into comments and string spans; it has no consumer outside this crate, so this README covers it.

## Decisions

- `language_for` in `lib.rs` decides a file's language from its name alone, never its contents, so the Bazel glob patterns can mirror it.
- `notes.rs` lexes a mirror's source itself rather than taking the walk's result, so a source inside an excluded prefix is still read.

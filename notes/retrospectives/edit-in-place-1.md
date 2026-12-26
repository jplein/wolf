# Retrospective: the Markdown unit table (edit-in-place e01)

Last verified at commit `184064079a98f3a5175fa24893a3fc125cdea75d`.

The task added `wolf_core::markdown::unit_table`, its tests in `crates/wolf-core/tests/markdown_units.rs`, and the settled unit rules in `notes/edit-in-place-plan.md`. It ran once through, with no rework: `architect-1`, `test-writer-1`, `coder-1`, the implementation gate, `technical-writer-1`, the documentation gate and `reviewer-1`, which approved review 1 with no notes pass. Every gate passed on its first run on both workers.

The task cost $14.38 in total (measured: each transcript's `result` record):

| Invocation           | Cost  | Turns | Minutes |
| -------------------- | ----- | ----- | ------- |
| `architect-1`        | $7.41 | 80    | 23.6    |
| `test-writer-1`      | $1.60 | 23    | 5.2     |
| `coder-1`            | $2.20 | 44    | 12.1    |
| `technical-writer-1` | $0.79 | 21    | 1.3     |
| `reviewer-1`         | $2.37 | 35    | 4.6     |

## What went well

- **A pure function over a pinned parser could be prototyped whole before handoff.** `architect-1` probed pulldown-cmark 0.12.2's events, measured Neovim's line count with `tools/nvim-probe.sh`, and ran a scratch prototype over 20,000 generated documents. Plan 1 then gave every expected table, every falsifier and the doc comment word for word. `coder-1` reported nothing significant that made the task harder, and each of the 21 falsifiers turned red where plan 1 said it would (measured: its report).
- **Per-owner diffs applied cleanly again.** Plan 1's `~~~diff coder` and `~~~diff technical-writer` blocks applied through `tools/plan-diff.sh extract … | git apply` with exit 0, and the architect had checked the note's diff with prettier, `markdown_check.sh` and `doc_lint --root` on a scratch tree. `technical-writer-1` took $0.79 and 78 s, and the documentation gate passed first time. [retro-fixes-5-2](retro-fixes-5-2.md) recorded the same, and this is one more instance worth keeping.
- **`notes/build-recipes.md` § "Compiling a scratch Rust probe" made the toolchain one step.** `architect-1` read `build.md`'s headings and then that section, and its first `bazel fetch` of the stable tools succeeded, about 70 s after the invocation began (measured: transcript timestamps). [prep-2](prep-2.md) lost a failed fetch and two queries to the same step before the section existed.
- **`crates/wolf-core` takes a headless test file with no ceremony.** The `rust_test` plan 1 gave was copied from `markdown_scene_breaks`, and the review confirmed the gate ran it on both workers (`//crates/wolf-core:markdown_units ... PASSED` on macOS, nextest on Linux, with no `[[test]]` list to edit).

## What did not go well

- **The recipe does not say how to link a probe against a crate.** P1 needed pulldown-cmark's rlib and its four dependencies. `architect-1` spent nine calls, about 85 s, on it: it built `pulldown_cmark` alone, which came from the disk cache and left the dependencies' output directories empty, so its first `rustc --extern` failed with `can't find crate`. It then built `bitflags`, `memchr`, `pulldown-cmark-escape` and `unicase` explicitly and passed each as `-L dependency=` (measured: its calls 22 to 30).
- **Prettier had silently rewritten the plan note's example.** The base commit's "Units" example sat in a ` ```markdown ` fence, and prettier had joined its annotations into the list lines, as `- item one unit: lines 1-2 continued` (measured: `git show` of the base, and plan 1's P4, a prettier run on a scratch copy). `.prettierrc` leaves `embeddedLanguageFormatting` at its default, which formats such a fence. The architect caught it and moved the example to a ` ```text ` fence, but nothing tells an author, and `notes/docs-refactor-plan.md` holds three more ` ```markdown ` fences.
- **Plan 1's oracle could be read two ways.** Its third oracle bullet, read literally, also reported an empty item that the second bullet reports, which would make U12's assertion (c) fail on every empty item. `test-writer-1` narrowed it and said so in its report, at no cost. This is plan wording, not the repository, so there is no recommendation for it.
- **Review 1's notes were not fixed, because no notes pass ran.** The reviewer approved outright, so no `check-*-notes` step or notes agent ran, and both notes stand:
  - U12 cannot catch a leaf split into two units: its oracle misses tight text resuming after a nested block (plan 1's P3: the converse failed in 636 of 20,000 documents), so only the case tests guard against splitting.
  - `crates/wolf-core/src/README.md` line 3 lists "the Markdown preview" among the directory's responsibilities but not the unit table, and `notes/crates-wolf-core-decisions.md` line 28 gives pulldown-cmark's purpose as the preview alone. Plan 1 deferred both to e09, the table's first caller.

## Recommendations

1. **Give the probe recipe a crate.** In `notes/build-recipes.md` § "Compiling a scratch Rust probe", add how to link a crate from `Cargo.lock`: build the crate and each of its dependencies' `@@rules_rust++crate+crates__<name>-<version>` targets by name, then pass `--extern <crate>=<rlib>` and `-L dependency=<dir>` for each. It would have saved `architect-1` its failed compile and about 85 s, and any later plan that measures pulldown-cmark, `serde_json` or another vendored crate will take the same path.
2. **Stop prettier rewriting Markdown inside fences.** Set `"embeddedLanguageFormatting": "off"` in the `*.md` override of `.prettierrc`, or, if code samples in other languages should still be formatted, add a line to `CLAUDE.md`'s "Markdown" section: write a literal Markdown example under ` ```text `. The plan note's example was mangled once already, and the fix to `.prettierrc` is a guess not measured here; check it against the three fences in `notes/docs-refactor-plan.md`.
3. **Carry review 1's notes into e09's and e10's task files.** For whoever writes those tasks: e09 should name the unit table in `crates/wolf-core/src/README.md` line 3 and in `notes/crates-wolf-core-decisions.md` line 28, and e10, which first depends on the table being exact, should decide whether U12's oracle tracks text runs as `unit_table` does, so that U12 can assert that every unit starts on a leaf.

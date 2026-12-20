# In-place-rest task 5: move the edit-in-place contract into `specs/edit-in-place.md`

Last verified at commit `aaf9422fd7af51ed2298d4612e505f47a7e124a7`.

The task created `specs/edit-in-place.md` and moved into it the refit, unit-mark, frame and presentation passages of `specs/architecture.md`, `specs/init-lua-contract.md` and `specs/markdown-stylesheet.md`. It retargeted every link into them across 28 files, and rewrote "Specs and docs to change" in `notes/edit-in-place-plan.md`. It carries [unit-window-3](unit-window-3.md) recommendation 1, [unit-window-4](unit-window-4.md) recommendation 5, [unit-window-5](unit-window-5.md) recommendation 3 and [unit-window-1](unit-window-1.md) recommendation 1, and met all four.

`specs/architecture.md` went from 47,982 to 45,923 bytes and `specs/init-lua-contract.md` from 46,444 to 41,025, both under their targets, and the new spec is 8,948 (measured: review 1 §1, `wc -c` at `HEAD`). There was no round trip: every gate passed on both workers on its first run. Review 1 approved with one note to fix, and the task took 46 minutes of wall time, from 14:50 to 15:36 (measured: file times).

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $9.55  | 114   | 19.9    |
| `test-writer-1`      | $0.45  | 8     | 0.5     |
| `coder-1`            | $1.10  | 21    | 7.5     |
| `technical-writer-1` | $0.89  | 21    | 1.5     |
| `reviewer-1`         | $2.97  | 62    | 5.3     |
| `technical-writer-2` | $0.31  | 9     | 0.9     |
| Total                | $15.26 | 235   | 35.6    |

Measured: each transcript's `result` record.

## What went well

- **`tools/plan-diff.sh` carried a 28-file move whole, again.** `architect-1` copied the tree to a scratch directory, made every edit there with `tools/plan-diff.sh replace`, ran `doc_lint --root` over the copy, then cut the result into three per-owner blocks with `plan-diff.sh cut` and applied them to a second copy (measured: its transcript). `test-writer-1`, `coder-1` and `technical-writer-1` each applied their block with `extract … | git apply` at exit 0, for $2.44 together, and review 1 §1 found every file byte for byte as planned but one, a cut the writer's report gives.
- **The size targets and anchors made "done" checkable.** The task named a byte target per spec and named each moved heading's anchor, so `architect-1` measured the targets on its scratch copy before writing the plan, and `coder-1` and review 1 confirmed them with one `wc -c` each (measured: plan 1 and `coder-1`'s report). doc-lint's `md-anchor` and `doc-anchor`, over the whole checkout on both workers, proved no link was left on a moved heading (measured: `documentation-1` and `documentation-2` logs).
- **`markdown_srcs` in the root `BUILD.bazel` globs `specs/**/*.md`.** The new spec reached `//tools/lint:markdown` with no wiring, which review 1 §3 checked in one look.

## What did not go well

- **"No sentence lost and none doubled" was proved three times, with three hand-made tools.** `architect-1` built plan 1's "Where each passage goes" table by hand, `coder-1` wrote a Python script that compares the sentences its diff removes with what it adds, links stripped, and `reviewer-1` wrote a Perl script that does the same over `git diff -U0` (measured: their transcripts). This is [split-frames-10](split-frames-10.md) recommendation 3, a `doc-lint` comparison of prose with link targets stripped, come up again; it was the core check of this task.
- **A comment-only code change ran the full Linux gate.** The code edits are all link targets in comments, yet `tools/lint/markdown_only.sh` refused the skip because `crates/wolf-core/src/nvim.rs` changed (measured: `implementation-1` log). The macOS gate took 1.3 minutes and the Linux gate ran its whole test and packaging suite, ending about 7.5 minutes later (measured: file times of `target/gates` and the gate logs).

  [regina-land-empty-state](regina-land-empty-state.md) recommendation 3 asked for a lighter gate for comment-only edits in the notes pass; this task shows the same cost in the main pass.

- **The architect was 63% of the cost, as in the tasks before it.** For a change with no behaviour, `architect-1` spent $9.55 and 20 minutes reading about 45 calls' worth of specs, READMEs and grep results, then drafting every byte (measured: `result` records and its transcript). That buys the cheap rest of the flow, and the earlier reports [edit-in-place-4](edit-in-place-4.md) and [doc-model-docs-15](doc-model-docs-15.md) record the same split; nothing in this task suggests the share is avoidable.
- **The notes pass fixed one link, at $0.31.** Review 1's note to fix was that the `specs/init-lua-contract.md` item of "Specs and docs to change" linked no plan section, which the task asked of each item. Plan 1's drafted list left it out, so the cause is the draft and not the repository (a guess: nothing in the transcript shows why).

  Only the technical writer had a note, so `test-writer-notes` and `coder-notes` cost nothing, and `check-implementation-notes` and `check-implementation-notes-last` were not on the path. `check-documentation-notes` did not skip its gate: `gate-documentation-notes` ran and passed on both workers.

- **Review 1's notes for the retrospective name two restatements the task left.** `crates/wolf-core/src/README.md:47` still restates the frame's naming rule that [The frame](../../specs/edit-in-place.md#the-frame) now owns; the task asked only the front-end READMEs, `pane-model.md` and the stylesheet to stop restating. `EditInPlaceActiveRangeTests.swift:9` links `#active-range` for a summary whose "a preview's page has none" lives in [Presenting frames](../../specs/edit-in-place.md#presenting-frames), as plan 1's decision 6 chose (measured: both lines at `HEAD`).

## Recommendations

1. **Give prose comparison a command.** [split-frames-10](split-frames-10.md) recommendation 3 came up again: a `doc-lint` subcommand beside `same-code` that takes the removed and the remaining Markdown and reports each removed sentence not found, links stripped, would have replaced `coder-1`'s Python and `reviewer-1`'s Perl and given the plan's table a command. The later tasks of this request add to and move within `specs/edit-in-place.md`, and each will make the same claim.
2. **Let a comment-only change skip the build and test steps.** Extend `tools/lint/markdown_only.sh`, or add a sibling step in `gates.sh`, so that a change whose code files `doc-lint same-code` proves comment-only against `WOLF_GATES_BASE` runs only `fmt`, `doc-lint`, `rustdoc-links` and the Markdown steps. This is [regina-land-empty-state](regina-land-empty-state.md) recommendation 3 come up again, outside the notes pass; it would have saved about 7.5 minutes of Linux gate here.
3. **Link the frame rule from core's README.** Review 1's first note: in `crates/wolf-core/src/README.md`, link `specs/edit-in-place.md#the-frame` for the naming rule and keep only `in_place_bodies` and the refit with no body at its tick. It is one sentence, and a later task that changes the frame rule would otherwise edit two places.
4. **Settle whether a test doc comment cites a second section.** Review 1's second note: decide, in `crates/wolf-macos/Tests/WolfMacOSTests/README.md` or `notes/test-discovery.md`, whether a test whose summary spans two specs' sections links both, before the scroll and click tasks of this request add more such tests.

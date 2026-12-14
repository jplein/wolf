# Retrospective: comment-only HTML blocks and one blank line between a scene end and a marker

Last verified at commit `d1b0bc1d59f7a5dd2aca8e3d2d66b749eb5f72fd`.

The task made `paragraph_neighbours` in `crates/wolf-core/src/markdown.rs` skip an HTML block of comments alone, and gave a scene end before a scene marker `wolf-precedes-p`, so the breaks' blank line is the only space above the marker. `specs/markdown-stylesheet.md`, `markdown_scene_breaks.rs`, both GNOME cage smokes in `preview_render.rs` and the markdown decisions note followed. The change is 7 files, 278 lines in and 69 out, in commits `a7ff41ff` and `d1b0bc1d`.

It went straight through: one plan, no rejection, no discrepancy, no resume, and both gates passed on their first run on both workers. Review 1 approved with no notes for the notes pass, so no notes pass ran and no `check-implementation-notes`, `check-implementation-notes-last` or `check-documentation-notes` was reached. The five invocations cost $13.70 (measured: `result` records): `architect-1` $6.59 (81 turns, 17 minutes), `reviewer-1` $2.15, `test-writer-1` $2.08, `coder-1` $1.73 and `technical-writer-1` $1.15.

## What went well

- **The task carried an earlier recommendation.** It is recommendation 4 of [source-fonts-2](source-fonts-2.md), the person's answer on the double space after a scene end, and plan 1 also took the HTML-comment question into the same rule change.
- **The plan's diffs applied unchanged again.** `coder-1` and `technical-writer-1` applied their blocks with `tools/plan-diff.sh extract … | git apply` and made no other edit; review 1 §1 matched the blob hashes. This came up in [source-fonts-2](source-fonts-2.md) too, and it is why the coder and the technical writer together cost $2.88 against the architect's $6.59.
- **Smoke constants were derived, not measured.** Plan 1 §3 derived every expected row from `base.css`, citing recommendation 3 of [source-fonts-2](source-fonts-2.md). The `<smoke> readings:` line let `test-writer-1`'s base run confirm the plan's fixture premise, the rule at 432 and inside the scan, before any code changed (its report).
- **No wiring.** Every new case joined an existing target, `//crates/wolf-core:markdown_scene_breaks` and the `smoke_headless` binary, so no `BUILD.bazel` edit was needed (plan 1 §8, review 1 §3).
- **`notes/known-flakes.md` let the coder recognise the flake below.** `coder-1` grepped it for `file_search` straight after the failed gate run, and `technical-writer-1` extended the existing entry and added one beside it.

## What did not go well

- **The macOS watcher flake cost a gate run for the second task in a row.** `coder-1`'s first implementation gate failed on five tests in `//crates/wolf-core:file_search_publish` and `//crates/wolf-core:file_search_rescan`, which the change does not reach. From the gate's start to the end of its passing rerun took about 7 minutes of the coder's 13, 3.4 of them the failed run and 3 the diagnosis (measured: transcript timestamps).
- **A retry would not have cleared that flake.** Alone with `--runs_per_test=3`, `file_search_rescan` failed 3 of 3 and then passed minutes later, so a retry inside one Bazel run would not have saved it (measured: `coder-1` report). The cause, FSEvents delivery stalling on the worker, is a guess; review 1's note for the retrospective asks for a decision on it.
- **The architect read pulldown-cmark's source again.** `architect-1` fetched pulldown-cmark 0.12.2 and read `firstpass.rs`, `parse.rs` and `scanners.rs` for R1 to R3, to learn how comment lines split into HTML blocks and what events they emit (measured: plan 1 §1 and about 5 of its 80 tool calls). That is recommendation 2 of [source-fonts-2](source-fonts-2.md) come up again, more cheaply than last time.
- **`base.css` is not prettier-clean, and no gate checks it.** `coder-1` saw `prettier --check` flag it and spent two commands showing the flag predates the change (measured: its report). The gates run prettier on `**/*.md` only (`gates.sh`).
- **The scene smoke's fixture had no room to grow.** The sampled band ends at row 600, so plan 1 §3 replaced the control paragraph U with S2 rather than add S2 and M3 beside it, and had to show a base-failing fixture stays inside the scan. It cost no rework here; whether the next preview smoke hits it is a guess, so nothing is recommended for it.
- **macOS layout is unmeasured again.** Review 1 §7 hands both cases on macOS to the person, as in [source-fonts-2](source-fonts-2.md); that is recommendation 5 of [review-1-5](review-1-5.md), come up again.
- `technical-writer-1`'s own documentation gate run failed once on doc-lint's `code-count` ("both tests") in its new flake entry, and the rewording passed. The check did its job, and nothing is recommended for it.

## Recommendations

1. **Make a watcher stall say so.** In the polling helper of `crates/wolf-core/tests/file_search_rescan.rs` and `file_search_publish.rs`, watch a control file in a fresh temp directory when a poll times out, and panic with a message that names an FSEvents stall when the control gets no event either. Point the `notes/known-flakes.md` entries at that message. Here it would have spared `coder-1` about 3 minutes and five diagnostic commands; it is review 1's note.
2. **Give the preview a command that prints pulldown-cmark's events.** This is recommendation 2 of [source-fonts-2](source-fonts-2.md), come up again: such a command would have answered R1 and R2 of plan 1 in one run each.
3. **Format the stylesheets and check them.** Run `prettier --write` on `crates/wolf-core/src/markdown/*.css` and add `"**/*.css"` to the `prettier --check` steps in `gates.sh`, so a coder reading prettier's output meets no stale finding. It would have saved `coder-1` two commands, and the next agent who touches `base.css` the same.

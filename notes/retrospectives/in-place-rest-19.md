# Retrospective: make room in the documents (in-place-rest r13b)

Last verified at commit `4410908d23950d1e210c0156a521af87a9c65f80`.

The task moved the page contract out of `specs/markdown-stylesheet.md` into `specs/edit-in-place-page.md`, moved the plan note's measurements into `notes/edit-in-place-measurements.md`, and cut five READMEs to at or under 13,500 bytes. It ran straight through: one plan, no rejection, no discrepancy, and every gate run exited 0 on both workers the first time. Review 1 approved with one minor note for the technical writer. The six invocations cost $20.08 (measured: `result` records):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $10.61 | 119   | 24.8    |
| `test-writer-1`      | $0.55  | 12    | 1.2     |
| `coder-1`            | $1.04  | 26    | 8.9     |
| `technical-writer-1` | $3.59  | 63    | 11.4    |
| `reviewer-1`         | $3.99  | 80    | 8.5     |
| `technical-writer-2` | $0.30  | 8     | 0.9     |

## What went well

- **Moving each heading whole kept every anchor's slug.** Plan 1 decision 1 kept each moved heading's text and level, so every link changed only its file name. One `git grep … | xargs perl -pi` sweep in plan 1 §3.2 rewrote 62 sites in 24 files, and `md-anchor` and `doc-anchor` proved it at both gates (measured: `coder-1`'s report, `documentation-1`). The reviewer checked the move by diffing the extracted landed range against the new spec, and found it byte for byte apart from four named links (review 1 §1).
- **The ownership table's row for a link a deleted file breaks prevented a gate failure.** It gives such a Markdown link to the coder, since `md-anchor` runs at the implementation gate. Plan 1 decision 2 applied it to the 13 Markdown files the sweep reached, so the implementation gate passed before the writer ran (measured: `implementation-1`, exit 0 on both workers).
- **One comparison script, run three times with the same answer.** The task instructions asked the plan for one script, and plan 1 §9 gave `lost_sentences.py`. `coder-1` ran it and got the four lost sentences the plan predicted. `technical-writer-1` and `reviewer-1` both got `93 lost` and `0 doubled` (their reports). This replaced the three hand-made tools of [in-place-rest-5](in-place-rest-5.md).
- **`doc-lint same-code` held the code side to a proof.** It printed `same` for every changed code file except the three plan 1 decision 5 names, each of which differs only in a path (measured: `coder-1`'s report). On that proof the plan let `coder-1` skip Linux, and it cost $1.04.
- **Byte targets in the instructions made done checkable.** Each target was one `wc -c`, as in [in-place-rest-5](in-place-rest-5.md). All were met: `specs/markdown-stylesheet.md` 26,559, `notes/edit-in-place-plan.md` 33,984, and the five READMEs from 12,818 to 13,495 (review 1 §5). The recommendations this task carried were [in-place-rest-8](in-place-rest-8.md) 3, [in-place-rest-9](in-place-rest-9.md) 6, [in-place-rest-10](in-place-rest-10.md) 8, [in-place-rest-11](in-place-rest-11.md) 7 and [in-place-rest-12](in-place-rest-12.md) 5, and each landed.

## What did not go well

**No round trip.** The only rework was the notes pass.

**The notes pass cost $0.30.** Review 1's one note to fix was the technical writer's: `technical-writer-1`'s cut of `crates/wolf-gnome/tests/smoke_headless/README.md` had turned "within the padding" into "within it", which made the rule vacuous. `technical-writer-2` restored "within its padding" for $0.30, and the test writer and the coder had no note and cost nothing. Nothing in the repository invited the slip (a guess).

`check-implementation-notes` skipped its gate, since `technical-writer-2`'s turn names `reviewer` as its sender. `check-documentation-notes` did not skip: `gate-documentation-notes` ran the documentation gate, exit 0 on both workers.

**The architect was 53% of the cost, and drafted the writer's move without handing it over.** `architect-1` drafted every byte on a scratch copy of the tree, and on a second copy also the writer's move of "Measurements", to predict the comparison script's output (plan 1 §9). But the plan gave the technical writer no diff, so `technical-writer-1` moved the section again with its own `move.py` (measured: both transcripts). The architect also wrote `lost_sentences.py` from scratch three times and edited it in about six more calls (measured: its transcript).

**Half of the plan was the moved passage, twice.** `plan-1.md` is 105,665 bytes, and 52,636 of its coder block's 65,450 are two file diffs: the new spec as added lines (23,716) and the same text deleted from the stylesheet spec (28,920) (measured: `awk` over the plan). Every later agent read the plan, review 1 says whole, yet the reviewer checked the move by extracting the landed range itself and not by reading the copy. What reading it cost is a guess.

**The implementation gate ran whole for a comment-only change.** `same-code` proved every code change a path in a comment or a string, and plan 1 §8 let the coder skip the builds, tests and smokes. Regina's gate still ran all of them, on both workers. About 9 minutes passed between `coder-1`'s exit at 18:21:24 and the gate logs at 18:30:20 (measured: file times). This is [in-place-rest-5](in-place-rest-5.md) recommendation 2, come up again.

**A stray command hung for two minutes.** `technical-writer-1` ran a `cat >` with no input, which blocked until the Bash tool's 120-second timeout (measured: its transcript's heartbeats). It then found the process with `ps -ax`, which also lists other tasks' processes, and killed its own. An unquoted list in a zsh variable also failed one `prettier` call, which the definitions already warn of. Nothing in the repository invited either (a guess).

**Review 1's notes for the retrospective.** Each is about room the later tasks of this request need:

1. `specs/architecture.md` ends at 46,499 bytes, one byte under the request's 46,500 target, after plan 1 decision 4 reworded a link to save 31 bytes. A task that adds to it must first move something out.
2. Two READMEs this task did not cut are close to 15,000: `crates/wolf-macos/Sources/WolfMacOS/README.md` at 14,903 and `crates/wolf-core/src/markdown/README.md` at 14,725. The search-match, tentative-match and click tasks are likely to add to both. Three of the five cut READMEs ended within 18 bytes of 13,500 (`technical-writer-1`'s report).
3. `notes/runtime-nvim-decisions.md` is at 29,291 bytes, having grown 555 from moved rationale, so the next addition probably splits it as `CLAUDE.md` says.
4. At `crates/wolf-core/src/markdown/active_range_metrics.rs:1498`, `Rule`'s doc reads "A section of specs/edit-in-place-page.md#active-range", but `Rule::Painting`'s section sits under "The projection". The sweep carried this unchanged, and it is the coder's file.

## Recommendations

1. **Commit the comparison script.** [in-place-rest-5](in-place-rest-5.md) recommendation 1 came up again: plan 1 §9's `lost_sentences.py` worked, and three agents got the same counts from it. Land it as a `doc-lint` subcommand beside `same-code`, or under `tools/` with a test in `tools/lint/`, so a plan names a command. It would have saved `architect-1` its three drafts and six edits of the script, and about 3,500 bytes of plan.
2. **Let a comment-only change skip the build and test steps.** [in-place-rest-5](in-place-rest-5.md) recommendation 2 came up again. A step in `gates.sh` that runs `doc-lint same-code` against `WOLF_GATES_BASE` and then runs only the format, lint and Markdown steps would have saved about 9 minutes of `implementation-1` here.
3. **Give `tools/plan-diff.sh` a move mode.** A block such as `move FILE FROM-HEADING TO-HEADING DEST AFTER-LINE`, applied before `extract`'s diff, would carry a whole-passage move in one line. Here it would have cut plan 1 from 105,665 bytes to about 53,000, and let the plan hand the writer the measurements move that `architect-1` had already drafted, so `technical-writer-1` did not do it again.
4. **Make room before the next tasks write there.** Review 1's notes 1 to 3 name the files: cut `crates/wolf-macos/Sources/WolfMacOS/README.md` and `crates/wolf-core/src/markdown/README.md` by the two-question test, and split `notes/runtime-nvim-decisions.md`, such as its "The scroll commands" as plan 1 §6 suggested. Move a section out of `specs/architecture.md`. This task exists because five reports asked for the same kind of room, each with less left.
5. **Fix `Rule`'s doc in `crates/wolf-core/src/markdown/active_range_metrics.rs`.** Review 1's note 4: "A section of specs/edit-in-place-page.md" is exact, since `Rule::Painting` names a section outside "Active range". It is one line for the coder.

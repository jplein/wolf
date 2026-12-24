# Retrospective: show the window whole for a `:` line and hold no option (`raw-cmdline`, task 3)

Last verified at commit `4ec05d6841d91a228b52fea0ada55acba25113b2`.

The task made a `:` line entered from a window that shows its page turn to the window shown whole once it previews or moves the view beyond the active range, and removed the held `'incsearch'` and `'inccommand'`: three commits, 18 files, 2,008 insertions and 360 deletions. It took nine invocations, $49.58 in all, with one round trip: `test-writer-1` disputed IS30's count. Every gate run Regina made passed first time on both workers, and review 1 approved with two notes to fix and two for the retrospective.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $20.34 | 154   | 49.2    |
| `test-writer-1`      | $9.16  | 102   | 30.6    |
| `architect-2`        | $3.06  | 38    | 8.4     |
| `test-writer-2`      | $1.12  | 24    | 3.5     |
| `coder-1`            | $3.20  | 54    | 34.9    |
| `technical-writer-1` | $5.33  | 84    | 12.9    |
| `reviewer-1`         | $6.67  | 56    | 9.2     |
| `test-writer-3`      | $0.36  | 10    | 0.7     |
| `coder-2`            | $0.34  | 11    | 6.9     |

## What went well

- **The test writer's run against the coder diff caught the wrong prediction before the coder started (measured: `test-writer-1` report, plan 2).** Inside one `regina on linux` snapshot it applied plan 1's coder block, ran every new case and probed IS30's refits, so the round trip cost `architect-2` and `test-writer-2` alone, $4.17. This is [in-place-rest-25](in-place-rest-25.md) recommendation 1 paying off again, as in [raw-cmdline-2](raw-cmdline-2.md).
- **The coder block survived both plans byte for byte (measured: plan 2 §Coder, `coder-1` report, review 1 §1).** Plan 2 cut it again with `tools/plan-diff.sh cut` and it equalled plan 1's; `coder-1`'s `tools/plan-diff.sh extract … | git apply` exited 0, and review 1 found the coder commit `37574272` byte-identical to it for every code and spec file.
- **A request rule carried from the first task's report prevented a review round (measured: plan 1 "Test plan and falsifiers", review 1).** Plan 1 listed the two rules the deleted IS7 reached and pinned each with a falsifier against a kept test (C6a against IS29, C4a against IS27), as [raw-cmdline-1](raw-cmdline-1.md) recommendation 1 asked. Review 1 found no gap.
- **The size limit caught an oversized note while it was drafted (measured: `technical-writer-1` report, review 1 §1).** Written as planned, `notes/edit-in-place-measurements-search.md` came to 56,250 bytes. The writer moved the measurements into `notes/edit-in-place-measurements-colon.md`, following the split [raw-cmdline-2](raw-cmdline-2.md) made, and no gate failed on size.
- **Falsifier IDs with whole-line quotes let three agents run the same rows (measured: the `test-writer-1`, `test-writer-2` and `coder-1` reports).** Each row named the one `runtime/nvim/init.lua` line it replaces, and each agent checked one match and a changed `sha256sum`. Every red landed where its row said, after plan 2 corrected C1b and C7b.

## What did not go well

**Round trip: `test-writer-1` rejected plan 1 over IS30's count of `wolf_refit` (measured: its output and report, plan 2).** Plan 1 predicted 2 frames from `:%s/zeta/X<CR>`, the whole frame and the landing, from M9's `tools/nvim-probe.sh` run. Under core the count was 3: after the substitute edits the buffer, core offers a new unit table, and Neovim refits for it at a new tick. The round cost $4.17 and about 12 minutes, and `test-writer-1` spent part of its 31 minutes on a throwaway probe to find the third frame.

- **The probe could not see the frame (measured: plan 2 M13).** `tools/nvim-probe.sh --wolf` runs Wolf's runtime and core's setup helpers but no core, so nothing answers an edit with a table. [`tools/README.md`](../../tools/README.md), under "The Neovim probe", says what `--wolf` sets up but not that a change's later answers from core never come. That a sentence there would have stopped `architect-1` trusting the count is a guess.
- **The assertion pinned a detail that was not its subject (measured: plan 2 "What was decided").** The task asked that no frame between the `<CR>` and the landing names the range the line opened from. A count cannot tell a frame after the landing from one between, so plan 2 recorded each frame's table lines, `whole` and `land` in Neovim and asserted the first two in order. IS17's count of 2 stands, because a search edits nothing.

**`architect-1` was 41% of the task's cost, and the two architects 47% (measured: `result` records, `architect-1` transcript).** It made 153 tool calls, and its first `tools/plan-diff.sh replace` came at call 73, on about 342,000 tokens of context; 74% of its context tokens were spent from there on, up to 576,000. This is [raw-cmdline-1](raw-cmdline-1.md) recommendation 6 and [raw-cmdline-2](raw-cmdline-2.md) recommendation 6 come up again, at 71% and 67% there.

**Both architects resolved the pinned Neovim by hand again (measured: `architect-1` tool calls 31 to 38, plan 2 Appendix B).** `architect-1` built `//bazel/nvim:nvim_tree` and read `tools/nvim-probe.sh` to point the probe at its scratch runtime, and `architect-2` wrote `probe.sh`, which builds three Bazel trees and runs a copied `tools/nvim-probe.lua` whose `../runtime` is the draft. This is [raw-cmdline-2](raw-cmdline-2.md) recommendation 5, after [in-place-rest-12](in-place-rest-12.md) recommendation 1, come up again.

**The falsifiers ran twice on Linux (measured: the `test-writer-1` and `coder-1` reports and their `regina on linux` commands).** Plan 1 asked the test writer to run each falsifier in its snapshot, and `test-writer-1` ran C1a to C11c there in one command of under three minutes. `coder-1` then ran the same rows, with C7c added, against the same coder block, with a runner of its own sent as a base64 tar, in three batches of about four and a half minutes. Its definition requires one red per ID of its own, so nothing let it cite the test writer's.

**The falsifier runner was written three times (measured: the `test-writer-1`, `test-writer-2` and `coder-1` reports).** Each wrote a script that matches the row's stripped line once, keeps its tabs, checks `sha256sum`, runs and restores. This is [raw-cmdline-1](raw-cmdline-1.md) recommendation 8 and [raw-cmdline-2](raw-cmdline-2.md) recommendation 4 come up again.

**The tests were written from prose again (measured: plan 1 "Diffs", the coder commit's stat).** Plan 1's test-writer diff was the unproven note's one-line link; the 1,424 lines the test writer added across four test files came from plan 1 §Test writer's prose. `test-writer-1` cost $9.16 over 31 minutes, against `coder-1`'s $3.20 with a diff. [raw-cmdline-2](raw-cmdline-2.md) found the same, and whether drafting the tests would cost the architect less than it saves is still a guess.

**Plan 2 overlaid plan 1's falsifier table (measured: `coder-1` report, "What made the task harder").** Plan 2 gave C1b, C7b and C7c and said every other row of plan 1's stands, so `coder-1` read the 86 KB plan 1 and plan 2 side by side to get its 27 rows. Review 1 had to state the same merge in its first paragraph.

**Plan 1's size for the measurement note was a bound, not a measurement (measured: plan 1 §Technical writer, review 1's second note for the retrospective).** It gave the note as "at most 47,000 after", and written as planned it came to 56,250. The task instructions' standing rule, "The plan gives each document's size, measured", from [in-place-rest-22](in-place-rest-22.md) recommendation 7 and [in-place-rest-28](in-place-rest-28.md) recommendation 1, was not met; the writer's split absorbed it at no extra round.

**Base64 filled the reviewer's prompt again (measured: `reviewer-1`'s system prompt and transcript).** Its system prompt was 126,128 bytes, of which 83,095 sat in six lines over 5,000 characters, the gzipped coder blocks of the `regina on linux` commands. Its first turn opened on 113,601 tokens of context, against 24,874 for `coder-1`. This is [raw-cmdline-2](raw-cmdline-2.md) recommendation 3 and [session-d-3](session-d-3.md) recommendation 3 come up again.

**A comment and its documents said one thing in two owners' files (measured: review 1 §2 and its second note to fix).** Plan 1 §Technical writer reworded "the refit that opens the line" to "the refit that shows the window whole" in `runtime/nvim/README.md` and the decisions note. Plan 1's coder block left the same phrase in `refit`'s comment in `runtime/nvim/init.lua`, which the coder owns.

**A doc-comment line of 125 columns reached review (measured: review 1 §5, `test-writer-3` report).** `test-writer-1` reflowed `wholeScript`'s doc comment in `crates/wolf-macos/Tests/WolfMacOSTests/EditInPlaceWholeTests.swift`, and `xcrun swift-format lint --strict` passed it. The instructions' standing rule asks for a measurement nothing runs. This is [edit-in-place-11](edit-in-place-11.md) recommendation 6 and [in-place-rest-25](in-place-rest-25.md) recommendation 4 come up again.

**The notes pass fixed both notes, for $0.70 (measured: the `test-writer-3` and `coder-2` reports, the prompt headers).** `test-writer-3` reflowed the Swift line for $0.36 and `coder-2` reworded the comment for $0.34; the technical writer had no note and did not run, at $0. `check-implementation-notes` skipped its gate between the test writer and the coder, since `coder-2`'s turn names `test-writer-notes` with `reason: passed`. `check-implementation-notes-last` ran it as `implementation-2`, and no documentation gate ran in the pass.

- **The macOS gate ran twice for one comment (measured: `coder-2` tool calls 7 and 8, `implementation-2`).** `coder-2` spent most of its 6.9 minutes on the implementation gate its definition requires, and Regina ran the same gate next. [app-state-fixes-2](app-state-fixes-2.md) found the same duplicate on Linux.

**An unmeasured edge may be a defect in the landed work (unmeasured: review 1 §2 and its first note for the retrospective).** `previews_beyond` in `runtime/nvim/init.lua` reads the active range from the cursor as it stands and the window's lines from the current view. With `'incsearch'` on and `'inccommand'` empty, a change that brings in range and pattern at once, such as `:<Up>` recalling `51s/zeta/X`, may read them after the search has moved both, so a range inside the match's unit never turns.

Review 1 §7 gives the probe, over a scratch directory `p` holding `zeta.lua` and `zetatable.lua` from "The scripts of a colon line" in `notes/edit-in-place-measurements-search.md`:

```sh
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only wolf_refit,win_viewport --lua "$p/zeta.lua" --lua "$p/zetatable.lua" --ex 'set inccommand= incsearch' --ex 'call histadd(":", "51s/zeta/X")' --keys 5G --eval '"go"' --keys ':<Up>' --eval '"esc"' --keys '<Esc>'
```

If the edge is real, it prints a `win_viewport` whose top line is near 51 and no `wolf_refit` whose `whole` is `true` before `"esc"`.

## Recommendations

1. **Say in `tools/README.md` what the probe's `--wolf` leaves out.** Under "The Neovim probe", state that no core runs, so nothing core sends in answer to a change, such as the unit table after an edit, reaches Neovim, and a count of notifications measured there holds only for a line that edits nothing. Here M9's count of 2 was true in the probe and false under core, which cost the round trip's $4.17; that the sentence would have prevented it is a guess.
2. **Have a test read the records it rules on, not their count.** In `crates/wolf-core/tests/README.md`, beside the conventions a new test follows: a case that rules out a frame between two events records each `wolf_refit` in Neovim, as IS30's `record_refits` does, and asserts their order. IS30's count failed the moment core sent one more frame after the landing, which no rule of the task forbade.
3. **Let the coder cite the test writer's red.** In `.claude/skills/regina/agents/coder.md`: when the test writer recorded a falsifier's red against the plan's coder block, and the coder's tree holds that block unchanged by `sha256sum`, the coder's entry cites it instead of running it again. Here `coder-1` re-ran C1a to C11c, three Linux batches of about four and a half minutes and the report entries they fed, that `test-writer-1` had run against the same block.
4. **A later plan restates the whole falsifier table.** In `.claude/skills/regina/agents/architect.md`: a plan that changes any falsifier row prints every row in force, not a diff against an earlier plan. `coder-1` had to merge plan 1's 27 rows with plan 2's three, and review 1 restated the merge; the table is a few kilobytes.
5. **Build the shared falsifier runner.** [raw-cmdline-1](raw-cmdline-1.md) recommendation 8 came up again, for the third task running: three agents wrote the same match, checksum, run and restore loop here.
6. **Let the probe run a scratch tree.** [raw-cmdline-2](raw-cmdline-2.md) recommendation 5 came up again: an option such as `--tree DIR` on `tools/nvim-probe.sh` would replace `architect-1`'s eight calls of resolving the pinned trees and `architect-2`'s Appendix B.
7. **Fail a changed doc-comment line over 100 columns.** [edit-in-place-11](edit-in-place-11.md) recommendation 6 came up again: a `tools/doc-lint` rule over the lines added since `WOLF_GATES_BASE`, Swift `///` included, would have failed `test-writer-1`'s line before review and saved `test-writer-3`'s $0.36 and a gate run.
8. **Keep base64 payloads out of the reviewer's prompt.** [raw-cmdline-2](raw-cmdline-2.md) recommendation 3 came up again, at 83 KB of a 126 KB prompt and a first turn four times `coder-1`'s.
9. **Measure `previews_beyond`'s edge in a later task.** Review 1's first note for the retrospective: run the probe above. If it shows the edge, read the active range from the line's opening cursor, as `active_range(win, buf, held_line.cursor[1])`, and the window's lines from before the move, with a falsifier of its own. That changes behaviour, so it is a task for the person who writes the task files.
10. **Measure a planned note's size in the scratch tree.** Review 1's second note for the retrospective: the standing rule of [in-place-rest-22](in-place-rest-22.md) recommendation 7 covers a note's growth, so a plan drafts what it adds to a note and gives the `wc -c` it measured. Here it would have planned the split that `technical-writer-1` made on its own.

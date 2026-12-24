# Retrospective: delete the tentative match (`raw-cmdline`, task 1)

Last verified at commit `7e95162aa2e4dba98f2216366550d7d00ec2310d`.

The task deleted the tentative match from `runtime/nvim/init.lua`, core, the page logic, the theme and both front-ends' tests, and left the held options in place: three commits, 47 files, 349 insertions and 2,693 deletions. It took 13 invocations, $49.95 in all, with two round trips: a review rejection for a missing `?` pin, and a coder dispute over one falsifier. Every gate run passed first time on both workers.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $25.46 | 241   | 43.5    |
| `test-writer-1`      | $1.40  | 34    | 10.4    |
| `coder-1`            | $2.24  | 53    | 37.0    |
| `technical-writer-1` | $1.93  | 42    | 3.7     |
| `reviewer-1`         | $7.65  | 72    | 9.7     |
| `architect-2`        | $2.18  | 31    | 5.9     |
| `test-writer-2`      | $0.68  | 16    | 1.2     |
| `coder-2`            | $1.08  | 28    | 6.6     |
| `architect-3`        | $1.88  | 29    | 5.2     |
| `test-writer-3`      | $0.36  | 9     | 0.8     |
| `coder-3`            | $0.44  | 15    | 3.6     |
| `technical-writer-2` | $0.42  | 12    | 1.2     |
| `reviewer-2`         | $4.23  | 44    | 4.7     |

## What went well

- **`tools/plan-diff.sh` carried a 2,700-line deletion without retyping (measured: `test-writer-1` and `coder-1` reports).** `extract` and `apply` laid plan 1's 1,686-line test-writer diff and the coder's diff and pairs onto the tree, with `git apply --check` clean each time. `test-writer-1` also applied the coder diff inside the `regina on linux` snapshot, from a base64 copy, and ran ten wolf-core binaries, wolf-ffi, `preview_root_style` and DG1 against it before the coder started.
- **Greps with an expected output per owner's step settled completeness cheaply (measured: plan 1 "Greps for deleted names", `coder-1` report, review 1 §1).** G1 and G5 named the exact lines left for the technical writer after the coder's step. `coder-1` matched them, and review 1 re-ran G1 to G6 on `HEAD` and found nothing to chase.
- **Measured document sizes held to the byte (measured: plan 1 "Documentation", review 1 §1).** Every "After" column matched `HEAD`. No size check or README limit cost a round, as earlier requests' riders asked.
- **Whole-line, unique falsifier quotes and checksums kept the reds through two plans (measured: `coder-1` report, plans 2 and 3).** `coder-1` recorded 17 reds, all inside the Linux snapshot, with `shasum -a 256` of the three edited files before and after. Plans 2 and 3 kept C1a to C5 without a rerun.
- **`tools/nvim-probe.sh` settled the dispute in one call (measured: `coder-2` report, plan 3).** `coder-2`'s M4 showed Neovim's own restore of `'inccommand'` with no Wolf code at all. `architect-3` reproduced it with a one-line probe, and the third round cost $2.68.
- **The pre-edited links kept the implementation gate green (measured: plan 1 "Test writer" and "Coder", `implementation-1`).** The test writer's and the coder's one-line link edits in the unproven note and the plan note ran before the heading went, as the `md-anchor` rider asks. `implementation-1` and `documentation-1` both exited 0 on both workers.

## What did not go well

- **Round trip 1: deleting IS2 removed the only pin of the `?` hold (measured: review 1 Finding 1).** IS2 typed `?alp` and waited for a tentative send, which only a held line made. Plan 1's "Test IDs" decision deleted it and kept IS6, which read `'incsearch'` for a `/` line alone, so dropping `?` from `HELD_TYPES` passed every suite. Plan 1 gave falsifiers to its new and renamed tests, but none to a rule the deleted tests had reached and the task kept.
- **The task's Tests section asked for a pin "as the suite pins today" that the suite did not hold (measured: IS6 at `60cf04c7`).** It asks for both options off during a `/`, `?` or `:` line and back after each way out, but the landed IS6 read only `line_read(&case, "/alp").incsearch` and `incsearch(&case)`. `architect-1` took the sentence as "keep IS6 and IS7", and `reviewer-1` took it as the full matrix of kinds, options and closes. This finding is for the person who writes the task files.
- **Round 1 cost $11.27 and about 29 minutes of agent time (measured: `result` records).** It added `architect-2` to `reviewer-2`, plus `implementation-2` and `documentation-2`, about seven minutes of gate time by the log times. A falsifier row in plan 1 for each kept rule of "The held options", such as the `HELD_TYPES` edit, would have found the gap, since no kept test went red under it. That fix is a guess: it would not have prevented round 2.
- **Round trip 2: plan 2's C6c could not go red (measured: `coder-2` report, plan 3).** C6c gave `'inccommand'` back empty in `release_line`, with "the coder" as its measurement. Neovim restores `'inccommand'` itself once `CmdlineLeave` has run, so IS6 stayed green on both workers. Plan 3 withdrew C6c and added premise P10, for $2.68 and about ten minutes across `architect-3`, `test-writer-3` and `coder-3`.
- **That was an unmeasured falsifier prediction again (measured).** It is [in-place-rest-21](in-place-rest-21.md) recommendation 4, after [in-place-rest-20](in-place-rest-20.md) recommendation 2. `architect-2` ran four probes for its other premises, while P10's probe, a hold with no give-back as review 2's first note proposes, is a single `tools/nvim-probe.sh` call. No note recorded the restore, as `coder-2` and plan 3's grep of `inccommand` both found.
- **`architect-1` was 51% of the task's cost, and the three architects 59% (measured: `result` records).** `architect-1` made 116 tool calls of reading before its first draft edit, and its 124 drafting and checking calls then ran at 347K to 585K tokens of context, 71% of its 79M cache-read tokens. The deletions went in through 24 `perl -0pi` region deletes beside 41 `tools/plan-diff.sh replace` calls, because `replace` takes the whole old text. Plan 1 came to 188 KB, 87 KB of which is deleted lines that `cut` wrote.
- **The instructions carried 12.3 KB of standing rules, of 28.8 KB (measured: `instructions.md`).** Many of them did not bear on a deletion, such as the viewports, the baseline grid and `Snapshot::in_place`. The architect read the file once, so what this cost is a guess, and small beside the drafting phase.
- **P10 states more than its probe measured (measured: review 2 §3 and its second note).** P10 in `crates/wolf-core/tests/edit_in_place_incsearch.rs` says Neovim gives `'inccommand'` back "as it stood before `CmdlineEnter`". The probe cannot tell that from a reset to the default, since both are `nosplit`, though no test depends on the difference. It stays unfixed, since no notes pass ran: review 2's notes were for the retrospective alone.
- **`release_line`'s `'inccommand'` give-back has no effect anyone can observe (measured: `coder-2`'s green C6c).** Plan 3 kept the line because the task names "the two `set_quietly` calls", and gave it no comment because the next tasks remove the hold. Whoever plans `c03-colon-whole-window` should know that this line already does nothing.
- **`technical-writer-2` ran for plans with no documentation (measured: its report, $0.42).** Plans 2 and 3 each said "Documentation: None", and the writer changed nothing. This widens [in-place-rest-32](in-place-rest-32.md) recommendation 3 from a plan that changes no file to a plan that changes no document.
- **The falsifier runner was written by hand again (measured: `coder-1` report, review 2 §4).** `coder-1` generated each edit from the hex of the plan's lines, and C5's line was also a substring of a deeper-indented line, which cost one wasted Linux run. `coder-2` wrote its own Perl runner. It is [in-place-rest-3](in-place-rest-3.md) recommendation 5, come up again.
- **Two of plan 1's trip predictions were wrong without a cost (measured: `coder-1` report).** C1e tripped IS12's cursor assertion first, because the case's own `ex_command` `:` lines are held too. `coder-1` added C1e-slash to show the counts assertion as well.

No notes pass ran: review 1 rejected, and review 2 approved with notes for the retrospective alone. So `check-implementation-notes`, `check-implementation-notes-last` and `check-documentation-notes` never ran.

## Recommendations

1. **Falsify the rules a deleted test reached.** In `.claude/skills/regina/agents/architect.md`, beside the falsifier table, say that a plan deleting a test lists each spec sentence that test reached and the task keeps, with a falsifier row against a kept test. Here "The held options" for a `?` line would have had the `HELD_TYPES` row, red under no kept test, and plan 1 would have extended IS6 before review. That would have saved most of round 1's $11.27.
2. **Write the test matrix out in a task's Tests section.** For the person who writes the task files: where a task asks for coverage "as the suite pins today", name the cases or the matrix of kinds, options and closes, and check it against the suite at the base. Here IS6 at `60cf04c7` read neither `'inccommand'` nor a `?` line, so the sentence had two readings.
3. **Probe each falsifier prediction that one probe call can measure.** [in-place-rest-21](in-place-rest-21.md) recommendation 4 came up again, and review 2's first note gives the method for a give-back: run the hold with no release. In `architect.md`, allow "the coder" in the measurement column only when no `tools/nvim-probe.sh` or `tools/webview-probe.sh` call can read the value. Here it would have saved round 2's $2.68.
4. **Give P10 a probe that tells a restore from a reset.** This is review 2's second note: run P10's probe with `set inccommand=split` before the line, and reword P10 in `crates/wolf-core/tests/edit_in_place_incsearch.rs` to what it then shows. `c02-search-whole-window` rewrites IS6, so it can carry this.
5. **Add a region delete to the plan diff.** Give `tools/plan-diff.sh` a mode, such as `delete FILE FROM TO`, that deletes from the line holding `FROM` through the line holding `TO`, each occurring once, with a case in `tools/lint/plan_diff_test.sh`. It would have replaced `architect-1`'s 24 `perl -0pi` region deletes, which matched by regex and were checked by hand. What it saves in cost is a guess.
6. **Shrink what the architect drafts.** [in-place-rest-32](in-place-rest-32.md) recommendation 7, [in-place-rest-31](in-place-rest-31.md) recommendation 4 and [in-place-rest-30](in-place-rest-30.md) recommendation 7 came up again, at 51% for `architect-1`. This task measures where the cost lies: 71% of `architect-1`'s context tokens were spent drafting, on a context that 116 reading calls built. So a smaller context under the drafting would cut it, by reading less or by drafting in a fresh one, and which of the two would is unmeasured.
7. **Skip the technical writer after a plan whose Documentation is None.** This widens [in-place-rest-32](in-place-rest-32.md) recommendation 3: in Regina's flow, or in `technical-writer.md`, let a round whose plan names no document go from the implementation gate to the documentation gate. Here it would have saved `technical-writer-2`, $0.42.
8. **Build the shared falsifier runner.** [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again. A script under `tools/` that takes a plan's falsifier rows, matches whole lines, checks the count and the checksums, runs, and restores would have spared `coder-1`'s wasted C5 run and both coders' own runners.

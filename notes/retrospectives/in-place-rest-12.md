# Visual mode's active range in edit-in-place panes (in-place-rest-12)

Last verified at commit `9532b4cec819295ba90900db62b1e80db3d06567`.

The task built step 7 of `notes/edit-in-place-plan.md`: in the Visual modes the active range runs from the selection's other end to the cursor, and each window holds its range's rows. It cost $49.48 over eight invocations, with one round trip: `coder-1` rejected two of the test writer's tests and one falsifier, and plan 2 upheld all three. Both gates passed at their first run on both workers, and review 1 approved with no note to fix.

## What went well

- **The Neovim probe's UI mode settled each dispute in one command.** `coder-1` showed W23's wrong premise with one `tools/nvim-probe.sh --ui 40x8 --wolf --only mode_change` run, and W27's doubled `ggVG` with one `--eval` run (measured: its report). The first command is now P12's cited premise in `crates/wolf-core/tests/edit_in_place_frames.rs`, so the claim can be rerun. Keep the `--ui` mode that [session-b-15](session-b-15.md) and three later reports asked for.
- **The new fixture needed no wiring.** `containers.markdown` fell under the `//crates/wolf-core:active_range_fixtures` glob, which wolf-ffi's `compile_data` takes, and every new case went into a file already wired (review 1, §3). AG1 read the fixture on `test-writer-1`'s base run with no code change (its report).
- **The standing rules kept each gate to one run.** `coder-1` ran the 15 GNOME smokes plan 1 listed on Linux, the XCTests, and clippy on both toolchains before it handed off. The implementation and documentation gates then each exited 0 on both workers at their first run (measured: `coder-1`'s report and the four gate logs).
- **Plan 2 kept the round small.** It named what stood, every file and every red but C12's, and gave each owner a diff that `tools/plan-diff.sh extract` applied with exit 0. It also told `coder-2` not to rerun the smokes, XCTests or clippy for a doc-comment edit, so `test-writer-2` cost $0.48 and `coder-2` $0.81 (measured: `result` records).

## What did not go well

**One round trip, $4.88.** `coder-1` returned `rejected` with three disputes, and `architect-2` ($3.59, 7 minutes), `test-writer-2` ($0.48) and `coder-2` ($0.81, 8 minutes) followed (measured: `result` records). No gate ran twice, since `coder-1` rejected before Regina's first gate run. The causes:

- **W23: an authoritative doc comment was wrong.** The doc comment of `Snapshot::is_visual_mode` in `crates/wolf-core/src/render.rs` said it "deliberately excludes `"visual_select"` (select mode)". `test-writer-1` read it (measured: its transcript) and asserted that Select mode's cursor mode is `visual_select`. Neovim's UI names it `visual` while `'selection'` is `inclusive`, as Wolf leaves it (plan 2, measurements 9 and 10), and `coder-2` corrected the comment.
- **W23's premise probe read another value.** P12's probe printed `mode(1)`, which was `s`, and not the `mode_change` event the assertion compares (`test-writer-1`'s report). A probe of the assertion's own reading would have shown `visual` before any code (a guess).
- **W27: a helper typed its caller's keys again.** `climb` typed `ggVG` after W27 had, and a second `V` ends Visual Line mode (plan 2, measurement 11). Nothing in the repository invited it (a guess: the transcript gives no reason).
- **Neither defect could show before the code.** Both tests first wait on a frame only the change produces, so a base run times out before the faulty assertion (`coder-1`'s report). A base run of each new case, [in-place-rest-11](in-place-rest-11.md) recommendation 2, would not have caught them.
- **C12: a falsifier prediction no one ran.** Plan 1 marked C6, C7, C10, C11, C13, C14 and C17 to C19 "measured" but not C12, whose edits also removed the refit that frames `2Gvj`, so W26 timed out in its setup. The task's standing rules say "A falsifier's prediction is measured before the plan states it." Since W23 and W27 forced plan 2 anyway, C12 added only `coder-1`'s C12b run and a row of plan 2.

**`architect-2` restated fixes `coder-1` had measured.** Plan 2 adopted `coder-1`'s three proposals as written: W23 expecting `visual`, `climb` starting from the caller's selection, and C12b's line. It added the doc-comment fix and measurements 12 and 13. This is [in-place-rest-9](in-place-rest-9.md) recommendation 2, which [in-place-rest-10](in-place-rest-10.md) and [in-place-rest-11](in-place-rest-11.md) also raised, come up again at $3.59.

**The architect was half the cost, and drove the probe by hand.** `architect-1` cost $24.81 and 52 minutes of the task's $49.48 (measured: `result` records), about 20 of them on the 20,000-line refit measurement of draft code (measured: timestamps). `tools/nvim-probe.sh` runs only the `init.lua` beside its own `nvim-probe.lua`. So `architect-1` wrote a `run.sh` that hard-codes the Bazel execroot's Neovim and treesitter paths to probe a scratch tree, and `architect-2` copied `tools/` and `runtime/` into a scratch directory for measurement 13 (measured: both transcripts).

**Falsifiers ran twice.** `architect-1` applied the edits plan 1 marks "measured" on its scratch tree, and `coder-1` applied all 32 again for the reds the review keys on (measured: plan 1 and `coder-1`'s report). This is [in-place-rest-3](in-place-rest-3.md) recommendation 5 come up again.

**Files at their ceiling.** After the task, `runtime/nvim/README.md` holds 14,983 bytes and `crates/wolf-core/tests/README.md` 14,979, against the 15,000-byte README target, and `notes/edit-in-place-plan.md` 49,461 against the size check's 50,000 (measured: `wc -c`). `technical-writer-1` cut three clauses from `crates/wolf-macos/Tests/WolfMacOSTests/README.md` and moved "The slice helper" out of the plan note to fit its additions (its report). This is [in-place-rest-9](in-place-rest-9.md) recommendation 6 come up again; this task's instructions did not carry it, so it is no miss.

**Weak checks the review found (review 1, §3 and its notes).**

- W30's checks after `o`, `<Esc>`, `gv` and `d` read a frame of the other window that nothing refits while the selection stands. They pass with the current-window test in `selecting` removed, and only the resize check discriminates.
- W24's "still 2-6 after `o`" would hold with no refit at all; the `j` steps after it are what prove the swap.
- The held range rows miss a fold or virtual lines made with no edit until a key change, reset or `OptionSet`. `specs/edit-in-place.md` states it, and Wolf makes neither today.

**No notes pass ran.** Review 1 approved with notes for the retrospective only, so the flow went from `reviewer-1` to this report, and no `check-implementation-notes`, `check-implementation-notes-last` or `check-documentation-notes` state ran.

## Recommendations

1. **Let the Neovim probe run another tree's runtime.** Add an option to `tools/nvim-probe.sh`, such as `--tree DIR`, that runs `DIR/tools/nvim-probe.lua`, and so `DIR/runtime/nvim/init.lua`, on the Neovim and treesitter trees it already resolves, and document it in `tools/README.md`. It would replace `architect-1`'s `run.sh` and `architect-2`'s copy, and make a falsifier's prediction one command, as C12's was not. It extends [harness-2-1](harness-2-1.md) recommendation 1.
2. **Have a premise's probe read what the assertion reads, over every key the test types.** In `.claude/skills/regina/agents/test-writer.md`, beside "An unverified premise about a dependency", add that the probe prints the value the assertion compares, such as the `mode_change` event and not `mode(1)`, and types the keys of the test and its helpers in order. The first half would have caught W23 and the second W27, which no base run could, and saved most of the $4.88 round (a guess).
3. **Let a coder's measured test fix go to the test writer.** [in-place-rest-9](in-place-rest-9.md) recommendation 2 came up a fourth time: `architect-2` cost $3.59 to adopt three fixes `coder-1` had measured.
4. **Build the shared falsifier driver.** [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again, with plan 1's measured falsifiers run on `architect-1`'s scratch tree and all 32 again by `coder-1`.
5. **Make room before the next task writes.** [in-place-rest-9](in-place-rest-9.md) recommendation 6 came up again, now with `runtime/nvim/README.md` 17 bytes and `crates/wolf-core/tests/README.md` 21 bytes under 15,000, and `notes/edit-in-place-plan.md` 539 bytes under 50,000.
6. **Make W30 discriminate after the resize (review 1, note 1).** In `a_second_window_keeps_its_own_range_through_a_selection`, refit the other window again inside the selection, such as with a second resize after `gv`, or drop the four checks that pass with C17's edit.
7. **Key the held rows on folds and virtual lines if Wolf makes them (review 1, note 2).** A task that adds folding or virtual lines to a page that edits in place adds a key to `held_rows` in `runtime/nvim/init.lua` that changes when those do.

# Retrospective: Neovim's search matches on the edit-in-place page (in-place-rest r14b)

Last verified at commit `8075e3fd8f682743b9215fdb01ae07d13f0f0345`.

The task had `runtime/nvim/init.lua` send each in-place buffer's search matches and core pair them with the body at their tick. It also had both front-ends hand core's string to the page's `paint()`, and drop what they record of a page at a kind change and a full load. It cost $60.50 over eight invocations, with one round trip, a test-writer rejection, and one notes pass. The implementation gate and both documentation gates passed on their first run on both workers.

| Invocation                   | Cost   | Turns | Minutes |
| ---------------------------- | ------ | ----- | ------- |
| `architect-1`                | $19.99 | 160   | 45      |
| `test-writer-1` (rejected)   | $10.94 | 121   | 24      |
| `architect-2`                | $4.84  | 53    | 14      |
| `test-writer-2`              | $1.09  | 26    | 4       |
| `coder-1`                    | $9.82  | 141   | 41      |
| `technical-writer-1`         | $6.35  | 88    | 11      |
| `reviewer-1`                 | $6.94  | 75    | 12      |
| `technical-writer-2` (notes) | $0.53  | 17    | 2       |

## What went well

- **The probes measured every Neovim premise in one command each.** `architect-1` measured M1 to M6 (events, cost, `matchbufline()` facts, the error toast, `v:hlsearch`, `CurSearch`) with `tools/nvim-probe.sh --ui`, `--wolf` and `--hl`, and the commands went into `notes/edit-in-place-measurements.md` as the record. No scratch program was written (measured: `architect-1`'s tool calls). Keep the probe's `--hl` and `--only` modes.
- **`tools/plan-diff.sh` carried both diffs cleanly.** The test writer's diff (the protocol pin, `snapshot_differences`) and the coder's four-spec diff each applied with `git apply` at exit 0 (`test-writer-1` and `coder-1` reports). Review 1 §1 compared the applied specs with the plan's diff line for line.
- **The smoke's view log made the false premise cheap to find.** `view_log_line` writes each forwarded view to the cage log as `wolf-page-view:` lines. `test-writer-1`'s base run read version 1 before `:WolfPreview` and version 2 after `:WolfEdit` from them (plan 2 M7). That settled the dispute without a new probe.
- **Earlier cleanups paid off.** r13b's room left `specs/architecture.md` at 46,838 bytes after this task's additions, so nothing had to move (plan 1 D4). The `settle(_:)` move into `EditInPlaceViewFixture`, from [in-place-rest-9](in-place-rest-9.md) recommendation 1, was done before the new macOS tests were written on it (`test-writer-1` run 2).

## What did not go well

**Round trip 1: plan 1's view-asks premise was unmeasured (measured).** Plan 1 D3 said that after `:WolfPreview` then `:WolfEdit` "the page answers the same view, which `ViewAsks` drops as a repeat", so `H` would show the drop. ES4c and SH7 rested on it. `test-writer-1`'s base runs found `H` already reached line 1 on both platforms, because the round trip brings a body of a new version (GNOME cage log). `architect-2` and `test-writer-2` added $5.93 to drop SH7 and ES4's `H` step and read the container's records instead.

- Plan 1 §5 named the check as a base run, but gave it to the coder and stated the premise as fact in D3. The task's rider from [in-place-rest-4](in-place-rest-4.md), "A premise the plan could not measure stays conditional", was met only halfway.
- `architect-1` read the kind-change code in `runtime/nvim/init.lua` and `crates/wolf-core/src/nvim.rs` but ran no kind change (measured: its tool calls). It could have read the version from the same smoke log, so the cause is a guess: the version rule was not where the architect looked.
- `specs/architecture.md` says a body's `version` "rises with every publish", and that core renders when `changedtick` or the colours change. No spec says whether a kind change publishes a body again, and so whether a page's view after the round trip repeats the one before (measured: `git grep` over `specs/`).
- What stands now is gap G4 in `notes/crates/wolf-gnome/tests/what-is-still-unproven-preview.md`: no test on either platform shows the drop rule's effect on a page.

**Falsifier predictions again went unmeasured (measured: review 1 note 1).** Plan 1's predictions for SM3a, ES3a, SH3a and SH4a were not run. Under ES3a and SH4a the named step stayed green, so `coder-1` added supplementary edits (`_ => return None` in `search_paint`, SM3a-step2) to show each step can fail. This is the pattern of [in-place-rest-9](in-place-rest-9.md) and [in-place-rest-12](in-place-rest-12.md) round 1. `coder-1` also wrote its own falsifier runner again (`runner.sh`, copied into five batch scripts).

**A 101-column doc-comment line stopped a running gate (measured: `coder-1` report and tool calls 121 to 126).** `coder-1` found a 101-column line in `PagePresentationSeam`'s type doc by its own `awk` check, after it had started the implementation gate. Stopping that gate took five calls of `kill` and `ps`, and the gate was started again. Nothing checks the width of a doc-comment line, which is [in-place-rest-9](in-place-rest-9.md) recommendation 7 come up again.

**Plan 1 named a field that already existed (measured: `coder-1` report).** Plan 1 §4 named the new GNOME field `painted`, which `PaneWidgets::painted` already is. `coder-1` named it `page_paint`, and nothing failed, since plan 2 had retired SH6a, the one falsifier that quoted the name. The compiler would have caught it at once, so nothing is recommended for it.

**The notes pass ($0.53, `technical-writer-2`).** Review 1 had two notes to fix, both the technical writer's, and none for the test writer or the coder. `check-implementation-notes` and `check-implementation-notes-last` skipped, since `technical-writer-2`'s turn names the reviewer as its sender. `check-documentation-notes` did not skip, and `documentation-2` passed on both workers. The owners' costs were: test writer $0, coder $0, technical writer $0.53.

- Note 1: `bound2.lua`, the script behind `MATCH_LIMIT`, was not in plan 1's Appendix A. It lived only in `architect-1`'s probe command, so `technical-writer-1` described it without its text (measured: its report). A plan that cites a measurement should carry every script it ran.
- Note 2: `technical-writer-1` restated the spec's `'smartcase'` cases in `runtime/nvim/README.md` as "after `*` or `#`", where plan 1 §6 named four commands. Nothing in the repository invited the slip, and the fix links the spec instead of restating it.

**Review 1's notes for the retrospective.** Note 1 is above. The others stand as findings, none fixed in this task:

- Note 3: the cost of `search_paint` on every wake, up to `MATCH_LIMIT` lookups per in-place window plus the FFI copy on macOS, is unmeasured, and there is no memo.
- Note 4: `notes/runtime-nvim-decisions.md` is at 29,291 bytes, so `technical-writer-1` linked the measurement note from the README instead of adding a decision there. This is [in-place-rest-19](in-place-rest-19.md) recommendation 4 come up again.
- Note 5: no test covers `:w`, which raises `changedtick` with no change to the text, and the pairing then relies on the body rendered at `BufWritePost`.

**The architect was 41% of the cost.** `architect-1` alone was 33%, for a 74,738-byte plan that the test writer, the coder and the reviewer each read alongside plan 2. [in-place-rest-7](in-place-rest-7.md) gives the earlier tasks' shares, 56% to 74%, so nothing new is recommended for it.

## Recommendations

1. **Say in a spec whether a kind change publishes a body again.** In `specs/edit-in-place.md`, beside the frame and the view, state what `:WolfPreview` then `:WolfEdit` does to the body version a page's view names, as plan 2 M7 measured on GNOME. Have a macOS test or probe read the version there too, since M7 did not. It would have kept D3's premise out of plan 1 and saved the $5.93 round.
2. **Make a plan's falsifier predictions runnable before the coder.** [in-place-rest-3](in-place-rest-3.md) recommendation 5, the shared falsifier driver, and [in-place-rest-12](in-place-rest-12.md) recommendation 1, `tools/nvim-probe.sh --tree DIR`, came up again. Here four predictions went unrun and `coder-1` hand-wrote its own runner again.
3. **Fail a changed doc-comment line over 100 columns.** [in-place-rest-9](in-place-rest-9.md) recommendation 7 came up again: a rule in `tools/doc-lint` over the diff against `WOLF_GATES_BASE` would have caught `coder-1`'s line before it started the gate, and saved a stopped gate run.
4. **Split `notes/runtime-nvim-decisions.md` before the next `runtime/nvim/` task.** [in-place-rest-19](in-place-rest-19.md) recommendation 4 came up again, as review 1 note 4. The tentative-match task, r15, changes `init.lua` next, and its first decision with a rationale would need the split (a guess).
5. **Have the architect's definition require each probe script a plan cites in its appendix.** In `.claude/skills/regina/agents/architect.md`, beside the measurement rules, require that each script behind a measurement the plan cites, such as `bound2.lua`, be given in full. It would have saved review 1's note 1 and the notes pass's $0.53.
6. **Add a wolf-core case for a write (review 1, note 5).** In `crates/wolf-core/tests/edit_in_place_search.rs`, after `/alpha<CR>`, `:w` and `/beta<CR>`, assert that `search_paint` names a body at the post-write tick holding `beta`'s ranges.
7. **Measure `search_paint`'s per-wake cost (review 1, note 3).** Time it at `MATCH_LIMIT` matches on one in-place window, and add a memo keyed on the matches' tick and the body version if it is not small beside a present.

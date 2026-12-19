# Retrospective: unit-window w03, the unit table held in Neovim as extmarks

Last verified at commit `08dd21f4d579dbe482d17fb4515e409cfbf680c0`.

The task gave `init.lua` a new helper, `wolf_set_unit_table`, which takes each unit table core publishes for a buffer edited in place and holds it as extmarks, and a lookup, `wolf_units_at`. It also made `render_source_body` read the tick with the lines. It ran straight through: one plan, no rejection, discrepancy, resume or failed gate. Review 1 approved with one minor note for the test writer, which `test-writer-2` fixed.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $14.42 | 116   | 37.1    |
| `test-writer-1`      | $4.47  | 67    | 11.8    |
| `coder-1`            | $2.15  | 47    | 15.4    |
| `technical-writer-1` | $1.91  | 42    | 2.6     |
| `reviewer-1`         | $4.58  | 60    | 8.3     |
| `test-writer-2`      | $0.25  | 6     | 0.4     |

The total is $27.78, of which the architect is 52%. That share went to measuring Neovim with `tools/nvim-probe.sh` and to drafting the code diff of about 600 lines on a scratch tree, which nobody had to redo. Nothing in the repository invited rework, because there was none.

## What went well

- **The plan's coder diff applied, compiled and passed clippy unchanged.** `architect-1` drafted it on a scratch copy and checked it there with `rustfmt_files.fix -- --check` and `doc_lint --root`. It then cut the diff into plan 1 with `tools/plan-diff.sh cut`. `coder-1` applied it with `tools/plan-diff.sh extract` and changed no line, so every line a falsifier quotes was the plan's (measured: `coder-1`'s report, review 1 §1). Keep `tools/plan-diff.sh` and the scratch-tree doc-lint run.
- **`tools/nvim-probe.sh` turned the task's premise into a measurement.** With it, `architect-1` showed that `nvim_buf_set_lines` on a buffer that is not current fires no `TextChanged`, and that a write raises `changedtick` before `BufWritePost`. Plan 1's decisions 1 and 2 rest on those two results. Its lookup table, ten edits with their answers, became M2 and M3's expected values unchanged (measured: plan 1, `coder-1`'s green runs).
- **A falsifier table that quotes unique lines made 24 reds cheap.** `coder-1` replaced each quoted line with a shell function that failed unless the line matched exactly once, and ran every red in four batched `regina on linux` commands. It cost $2.15 for the whole implementation and the reds (measured: its report). Review 1 §4 checked the reds against the command logs without rerunning one.
- **`lua_contract.rs` checks each `LuaHelper` name against a live `_G`.** Adding `SetUnitTable => "wolf_set_unit_table"` to `crates/wolf-core/src/lua_helper.rs` put the new helper under that check for free. Review 1 §5 needed no read of `init.lua` to confirm the name (measured: 16 passed in `coder-1`'s run).
- **w02's move of the test helpers paid off at once.** The task's tests used `hold_setting`, `set_setting`, `edit_in` and `first_pane` from `crates/wolf-core/tests/common/mod.rs`, and `shared-helpers` passed with three more helpers moved there (measured: `test-writer-1`'s report). The module doc's "from `hold_setting` to `first_pane`" range let the reviewer confirm placement by line numbers alone (review 1 §1).

## What did not go well

- **`specs/architecture.md` is 192 bytes under the 50,000-byte limit again.** This task took it from 49,425 to 49,808 bytes (measured: `wc -c` at `e127e96f` and `HEAD`), and plan 1 had to count bytes for a two-sentence paragraph. [fixes-6](fixes-6.md) found the file at 49,938, and [room-1](room-1.md) then cut it to 42,005; the requests since have used up that space. Several of w04 to w09 add a contract that crosses crates, such as the refit's frame and the body a frame names, so the next one to add a paragraph will fail `markdown_size_check.sh` or must cut text it was not planned to cut.
- **A test doc pointed at a plan outside the repository, which cost the notes pass.** Plan 1 told the test writer to cite "the measurements above as premises with the probe that took them". Since those measurements live only in the plan, `test-writer-1` wrote "as plan 1 of the task w03 records" into the `//!` doc of `edit_in_place_marks.rs` (review 1, note 1). No lint catches such a reference.
- **That one clause cost a full gate run.** `test-writer-2` fixed it for $0.25, but a `.rs` edit cannot take `markdown_only.sh`'s shortcut, so `implementation-2` built and tested everything on both workers, in about 5 minutes (measured: the prompts' and its log's timestamps). That a lint would have caught the reference first is a guess.
- **The same-body probe was hand-written a fourth time.** `test-writer-1` wrote its own Python hash over every column-0 `fn` under `crates/wolf-core/tests/`, as plan 1 asked, after `reviewer-1`, `architect-2` and `reviewer-2` of w02 each wrote one (measured: its transcript, its report). This is [unit-window-2](unit-window-2.md) recommendation 1, come up again. It found the same four pre-existing pairs, `ex`/`ex_command`, `settle`/`settle_for`, `canonical_cwd`/`server_cwd` and `press`/`term_key`, which review 1's fourth note leaves out of scope.

The notes pass, owner by owner: the test writer fixed its one note for $0.25 and handed off to no one. The coder and the technical writer had no note and did not run. `check-implementation-notes-last` found the tree dirty and ran the implementation gate, `implementation-2`, which passed on both workers; `check-implementation-notes` and `check-documentation-notes` did not run.

Review 1's other three notes for the retrospective are open questions for w04, and no agent of this task could settle them:

- `O` on a unit's first line puts the new line in the unit above. This follows from the mandated gravity, and review 1 worked it out from M3's measured row without measuring it.
- The cost of taking a table, one extmark per unit, is unmeasured on a long document.
- The lookup `wolf_units_at` is documented inside `wolf_set_unit_table`'s entry under "On-demand helpers" of `specs/init-lua-contract.md`, whose introduction says core drives these, though core never calls the lookup.

## Recommendations

1. **Make room in `specs/architecture.md` before w04 adds to it.** This is [fixes-6](fixes-6.md) recommendation 2, come up again after [room-1](room-1.md)'s cut was spent. Cut by `CLAUDE.md`'s "would it still be true if you deleted one crate" test, moving crate-local text to crate READMEs or a topic spec; the task file must name the spec. Without it, a task in w04 to w09 fails `markdown_size_check.sh` or makes an unplanned cut.
2. **Flag references to Regina's working files in code comments and docs.** A doc-lint rule over `crates/`, `runtime/` and `tools/` that matches "plan N", "review N" or "task wNN" in a comment would have failed `test-writer-1`'s draft at its own doc-lint run. That would have saved the notes pass and `implementation-2`. Alternatively, have `.claude/skills/regina/agents/architect.md` say that a premise a test cites names the probe and its command, never the plan.
3. **Settle the `O` question in w04's plan, with a measurement.** Review 1's first note: under the gravity the task mandates, a line opened above a unit's first line joins the unit above. w04's refit reads these marks, so its plan should measure `2GOx<Esc>` on `DOC_TEXT` through `tools/nvim-probe.sh` and decide which unit the cursor's new line belongs to. The same plan should measure taking a table on a long document (note 2) and give `wolf_units_at` an entry of its own in `specs/init-lua-contract.md` once core reads it (note 3).

# Retrospective: the tentative match while a search is typed (in-place-rest r15)

Last verified at commit `1a9c8c2a043be48806a7249158b671366dfaf0f0`.

The task had `runtime/nvim/init.lua` hold `'incsearch'` and `'inccommand'` off while a command line from a page window is open, and send the typed pattern's matches with a current one. Core adds a scroll command to the paint string, and the page scrolls to the match and back. It cost $64.74 over twelve invocations, with two round trips, both coder rejections, and one notes pass. The implementation gate and both documentation gates passed on their first run on both workers.

| Invocation                   | Cost   | Turns | Minutes |
| ---------------------------- | ------ | ----- | ------- |
| `architect-1`                | $16.86 | 142   | 44      |
| `test-writer-1`              | $12.26 | 127   | 31      |
| `coder-1` (rejected)         | $8.60  | 128   | 26      |
| `architect-2`                | $4.43  | 57    | 13      |
| `test-writer-2`              | $0.49  | 16    | 2       |
| `coder-2` (rejected)         | $4.09  | 63    | 22      |
| `architect-3`                | $3.89  | 48    | 10      |
| `test-writer-3`              | $0.50  | 16    | 2       |
| `coder-3`                    | $0.99  | 24    | 10      |
| `technical-writer-1`         | $5.19  | 78    | 12      |
| `reviewer-1`                 | $7.05  | 76    | 11      |
| `technical-writer-2` (notes) | $0.39  | 11    | 1       |

## What went well

- **The active-range checker named the broken rule, its spec anchor and the offset.** AM1 and AG1 each failed `tentative.markdown` with lines such as "element p `5-6` below the slot reads its top 98.25, 6.25 px off the 24 px grid from the body's top 20", tagged `specs/edit-in-place-page.md#the-slot` (measured: `coder-1`'s report). `coder-1` diagnosed the fixture in one run per engine, and `architect-2` planned its fix without a probe of its own. Keep the spec anchor and the measured offset in `active_range_metrics`' violation text.
- **The probes settled both disputes in one command each.** `coder-1` showed with `tools/nvim-probe.sh`, and no Wolf runtime, that plain Neovim drops keys typed after `<C-c>` closes a `/` line. Plan 2 M14 read the fixture's new layout with `tools/webview-probe.sh` on both engines, at 600 and 681 px. Both commands went into the record, as P8 in `crates/wolf-core/tests/edit_in_place_incsearch.rs` and in plan 2.
- **The code was written once.** `coder-1`'s code of plan 1 §5 stood through plans 2 and 3. Both rejections were mended in the test writer's files, and `coder-2` and `coder-3` changed no code (measured: their output documents list no file). `tools/plan-diff.sh` applied each round's test-writer diff at exit 0 (`test-writer-1` to `test-writer-3` reports).
- **The earlier room tasks left room.** Every README the task touched ended at or under 14,500 bytes and every spec under 50,000, the largest `specs/architecture.md` at 46,938 (review 1 §5). No document had to be cut or split first.

## What did not go well

**Round trip 1, dispute 1: IS6 typed its probe into a Neovim that drops keys (measured).** IS6's `<C-c>` round typed `probe_values`' `:call writefile(…)` right after `<C-c>`, and plain Neovim discards those keys until a request reaches it, so the test timed out on both workers (`coder-1`'s report). `probe_values`' panic said a timeout "usually means one of the probed expressions raised", so `coder-1` built a logging copy of `init.lua` before it probed plain Neovim. `test-writer-2` mended the test with a `list_buffers` query and the panic message with the cause.

- Plan 1's M11 typed `<C-c>` and then an `--eval`, which is a request, where IS6 types keys. So the probe could not see the drop. This task's rider from [in-place-rest-12](in-place-rest-12.md) recommendation 2, "types the keys of the test and its helpers in order", was missed by plan 1 and `test-writer-1`.
- No run before the code could catch it: the wolf-core tests do not compile before `TentativeMatch` and `PaintScroll` exist (plan 1 §8 step 1).

**Round trip 1, dispute 2: the page fixture was off the baseline grid (measured).** `test-writer-1` spaced the units of `tentative.markdown` with `<div style="height: 30.25px">` spacers to place its words, and measured their tops with `tools/webview-probe.sh`. Those tops, such as `Mid` at 547.75, were never compared with the 24 px grid that `rows::check_grid_below` holds every block below a slot to. The paragraph on fixtures in `crates/wolf-core/tests/README.md` asks for no image or link but says nothing of the grid, and plan 1 §6 did not name it.

- The fixture's paint steps use the `scroll …` words that only the coder's checker parses, so AM1 and AG1 could not run on it before the code (`coder-1`'s report, "no check of the grid rule ran before the code existed").
- This is [in-place-rest-13](in-place-rest-13.md)'s footnote finding come up again: a second fixture, a second way off the grid, and again nothing in the repository said so.
- Round trip 1 added `architect-2` and `test-writer-2`, $4.92, and `coder-2`'s rerun of five passing targets on both workers.

**Round trip 2: a falsifier no reading could turn red (measured).** Plan 1 predicted that TG1d, a `"back"` sent on `<CR>`, trips TG1's R4 and TE2's slot-in-view check. `coder-2` ran both and both stayed green, since the present after the retarget scrolls the slot into view from wherever the back left the page (plan 3 M15). Plan 3 dropped TG1d and TE2a, pinned "no back on `<CR>`" by IS5's count of `wolf_search_matches` sends, and added IS5c, TG1e and TE2b, for `architect-3`, `test-writer-3` and `coder-3`, $5.38.

- Six more of `coder-2`'s reds tripped an earlier wait or assertion than plan 1 named, and plan 3 D17 rewrote their rows.
- This is unmeasured falsifier predictions again, as in [in-place-rest-20](in-place-rest-20.md) recommendation 2, after [in-place-rest-9](in-place-rest-9.md), [in-place-rest-11](in-place-rest-11.md) and [in-place-rest-12](in-place-rest-12.md).
- `coder-3` redid `coder-2`'s `macred.sh` by hand, since it lived in `coder-2`'s scratch directory (its report). That is [in-place-rest-3](in-place-rest-3.md) recommendation 5, the shared falsifier driver, come up again.

**Plans 2 and 3 filtered a Rust target with `--test_filter` (measured).** `test-writer-2` and `test-writer-3` each found that rules_rust ignored it and ran all ten tests of `//crates/wolf-core:edit_in_place_incsearch` (their reports). `build.md` gives `--test_arg=--exact --test_arg=<name>` for one Rust test. It cost about 13 seconds a run, and the document was right, so nothing is recommended.

**The notes pass ($0.39, `technical-writer-2`).** Review 1 had one note to fix, the technical writer's, and none for the test writer or the coder, at $0 each. `runtime/nvim/README.md` restated the spec's rule for when the matches are sent, with an "only" that `release_line`'s `<CR>` path made false, while `specs/edit-in-place.md` was updated. The fix links the spec instead of restating it, so nothing more is recommended.

`check-implementation-notes` and `check-implementation-notes-last` skipped, since `technical-writer-2`'s turn names the reviewer as its sender. `check-documentation-notes` did not skip, and `documentation-2` passed on both workers.

**Review 1's notes for the retrospective,** none fixed in this task:

- Note 1: plan 1 D1 holds `'incsearch'` for a `:` line from a page window too, where the task says "only while a `/` or `?` command line" is open. The reason is M3, and `specs/edit-in-place.md#the-held-options` states it.
- Note 2: TG1's R2-slot and TE1's slot check during the line have no red. TG1c moved the cursor in Command-line mode, which fires no refit, so it tripped R2-view instead.
- Note 3: why the page runs a scroll command whose `seq` differs, rather than rises, is recorded nowhere in the tree. Its home, `crates/wolf-core/src/markdown/README.md`, is at 14,725 bytes, one of the three documents the request says have no room.
- Note 4: `current_match` picks among `matchbufline()`'s non-overlapping matches, so `/aa` at column 0 of `aaa` may differ from Neovim's own landing at column 1. That is read from the code and not measured.

**The architect was 39% of the cost.** `architect-1` alone was 26%, for a 72,147-byte plan that every later agent read beside plans 2 and 3. [in-place-rest-7](in-place-rest-7.md) gives the earlier tasks' shares, so nothing new is recommended for it.

## Recommendations

1. **State the baseline grid in the active-range fixtures' rule.** In `crates/wolf-core/tests/README.md`, in the paragraph that asks each fixture under `testdata/active-range/` for no image or link, say that every block below a slot must stand on the baseline grid, so a fixture holds no element of a set height and no footnote reference, and link `specs/edit-in-place-page.md#the-slot`. It would have kept the spacers out of `tentative.markdown`, half of round trip 1's $4.92, and the footnote of [in-place-rest-13](in-place-rest-13.md).
2. **Let a fixture's layout be judged before the code.** Give `tools/webview-probe.sh` an option that lists each `[data-wolf-unit]` element whose top is off `--wolf-baseline`'s grid from the body's top. `test-writer-1` already ran the probe over the fixture on both engines, so the same calls would have shown the offset (a guess that it would have been read).
3. **Probe a typed-keys premise with the test's keys.** [in-place-rest-12](in-place-rest-12.md) recommendation 2 came up again, and this task's rider carried it: M11 put an `--eval` after `<C-c>` where IS6 types keys. Put the rule beside the premise rules in `.claude/skills/regina/agents/architect.md` and `.claude/skills/regina/agents/test-writer.md`, where a rider reaches only one request. It would have saved `coder-1`'s logging build of `init.lua` and the IS6 half of round trip 1.
4. **Make a plan's falsifier predictions runnable before the coder.** [in-place-rest-20](in-place-rest-20.md) recommendation 2 and [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again. Here TG1d and TE2a stayed green and cost round trip 2's $5.38, six predicted trips were wrong, and `coder-3` rebuilt `coder-2`'s red script by hand.
5. **Ask the user to confirm the hold on `:` lines (review 1, note 1).** `specs/edit-in-place.md#the-held-options` and IS7 hold `'incsearch'` off for a `:` line from a page window, against the task's wording. If the user wants Neovim's own there, a task changes the spec and `hold_line` together.
6. **Give R2-slot and TE1's slot check a red (review 1, note 2).** Record a falsifier that retargets while the line is open, such as a cursor set followed by `refit_and_flush({ held.win })` in `send_tentative`, against TG1 and TE1.
7. **Record why a scroll `seq` need only differ (review 1, note 3).** A task that cuts `crates/wolf-core/src/markdown/README.md` by the two-question test adds the convention there, with plan 1 D7's reason, a Neovim restart counting from 1 again, in its decisions file. [in-place-rest-19](in-place-rest-19.md)'s finding that three documents have no room came up again.
8. **Measure the overlapping-match case (review 1, note 4).** Run `/aa` at column 0 of `aaa` through `tools/nvim-probe.sh --wolf` and compare the tentative current match with where `<CR>` lands. Name the difference in `runtime/nvim/README.md`'s Limitations if there is one.

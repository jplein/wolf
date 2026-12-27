# Retrospective: the page applies core's patch, and both front-ends patch a framed page

Last verified at commit `28d7bcd170a76dcb52b6763a8d7df68b07f9d0ec`.

The task added `patch(p)` to `ACTIVE_RANGE_SCRIPT`, the checks of `patch_metrics.rs`, and a patch path in each front-end. It took three round trips: `test-writer-1` rejected plan 1, the first Linux implementation gate failed on a flake, and review 1 rejected on three findings. Review 2 approved with one note to fix, which `technical-writer-3` fixed. The 14 invocations cost $107.08 in about 298 minutes, by their `result` records.

| Invocation           | Cost   | Minutes | Turns |
| -------------------- | ------ | ------- | ----- |
| `architect-1`        | $28.08 | 63.4    | 189   |
| `test-writer-1`      | $13.63 | 47.3    | 135   |
| `architect-2`        | $7.49  | 19.1    | 81    |
| `coder-1`            | $8.88  | 64.3    | 129   |
| `architect-3`        | $3.67  | 13.4    | 51    |
| `coder-2`            | $0.39  | 6.2     | 11    |
| `technical-writer-1` | $3.96  | 7.9     | 69    |
| `reviewer-1`         | $16.23 | 13.1    | 73    |
| `architect-4`        | $9.34  | 21.2    | 102   |
| `test-writer-2`      | $2.42  | 14.3    | 40    |
| `coder-3`            | $2.23  | 20.4    | 47    |
| `technical-writer-2` | $0.96  | 1.7     | 22    |
| `reviewer-2`         | $9.44  | 5.0     | 41    |
| `technical-writer-3` | $0.36  | 1.0     | 11    |

## What went well

- **The test writer's run over the coder diff caught plan 1's errors before the coder (measured: `test-writer-1`'s report, plan 2).** It applied `tools/plan-diff.sh extract plan-1.md coder`, gzipped to 25,484 bytes of base64, inside a Linux snapshot and found three defects and a falsifier that stayed green. Plan 2 changed two coder files and no test, so the round added `architect-2` alone, $7.49 and 19 minutes. This is the standing rule from [in-place-rest-25](in-place-rest-25.md) recommendation 1, which [raw-cmdline-8](raw-cmdline-8.md) also credits.
- **`notes/known-flakes.md`'s procedure made a flake cheap to settle (measured: plan 3, `coder-2`'s report).** Plan 3 showed with `git diff --stat` and `git grep` that the change reaches none of the failing code, and had the coder run the binary ten times alone. `architect-3` and `coder-2` cost $4.06, and the file now holds the binary's signature and cases, so its next failure is a lookup.
- **Diffs that applied unchanged kept the second round cheap (measured: review 2 §1, `coder-3`'s report).** `coder-3`'s commit is plan 4's coder diff exactly, and `technical-writer-2` applied plan 4's pairs for $0.96. With `test-writer-2` having run every Linux red over the coder diff, `coder-3` cost $2.23. Each documentation gate passed on its first run on both workers.
- **Recommendations that rode the instructions landed (measured: the tree at `HEAD`).** [raw-cmdline-7](raw-cmdline-7.md) recommendation 7, the README bullet cut to a link, and recommendation 11, a part that carries another key, are in `crates/wolf-core/src/markdown/README.md` and in `patch_metrics.rs`'s `refused` group. [raw-cmdline-8](raw-cmdline-8.md) recommendation 5 is in `moveLines`, which sets both a marker's `id` and its `data-line`.

## What did not go well

**Round trip 1: plan 1's coder diff carried three defects that macOS probes could read (measured: `test-writer-1`'s report, plan 2's M7 to M9).** PG1 failed on E6's whole-window case, whose range lands in a closed `<details>`, and PG6 on a painted case with no range, which never presents and so paints nothing. The new `patch` group of `tools/page-cost.js` left the page patched, so the next group threw and `page_cost_test.sh` failed. PG4a stayed green, since core answers no run at `parts`. Plan 2 reproduced the first three on macOS.

What invited it, measured from plan 1 and `architect-1`'s transcript: M2 ran the module's `HARNESS` on cases built from the draft's own `patch()`, at 800x600, and never on the cases `patch_metrics.rs` builds from core's patches. `architect-1` ran `tools/page-cost.sh` on the base tree alone. No command prints a check's `script(group)`, so plan 2's M7 rebuilt the cases with `mk.py`, a Python copy of `kinds()` and its edits, which the standing rule against mirroring Rust warns of. That printing the script would have caught the first two in plan 1 is a guess.

**`page-cost.js`'s groups share one page, and each must put the body back (measured: `test-writer-1`'s defect 3, plan 2 §2.3).** The convention is each group's own last `W.swap(html)`, and `window.__wolfPageCost(name)` restores nothing between groups. A group that left it out broke `replace`, a later group it does not touch, and only a whole run of the groups showed it.

**Round trip 2: the Linux implementation gate failed on a flake (measured: the first Linux implementation gate's log, plan 3, `coder-2`'s report).** Eleven cases of `wolf-core::edit_in_place_incsearch` timed out after `FLUSH_TIMEOUT` at their first wait after a typed `/` or `:` line, while 2,981 of 2,992 tests passed. The binary then passed 10 of 10 runs alone, and the second gate passed. The round cost $4.06 and about 20 minutes, plus a gate run on both workers.

Its cause is unknown, and the runs alone did not reproduce the workspace's load, so nothing in the repository is shown to have invited it. `coder-1`'s first macOS gate run also met the page-load flake, in `EditInPlaceActiveRangeTests` and `EditInPlaceScrollTests`, and its runs of each class alone added both to the entry (`coder-1`'s report, `notes/known-flakes.md`).

**Round trip 3: review 1 rejected on three findings (measured: review 1, plan 4).** It added `architect-4`, `test-writer-2`, `coder-3`, `technical-writer-2` and `reviewer-2`, $24.39 and about 63 minutes, and a run of each gate. The findings were GNOME's refused patch presenting to a page whose full load was in flight (2.1), a cost check that passed a refused patch (3.1), and a spec sentence on `patch()`'s cost that the code contradicted (5.1).

Finding 2.1 was specified by plan 1 §5.2, which had `evaluate_patch` call `present_page_frame(pane_id, true)`, a method with no guard of its own. Each caller repeats the filter instead: `p.loaded.get().is_some() && !p.full_load.get().in_flight()` stands at four sites of `crates/wolf-gnome/src/pane_view/preview.rs`, and `previewLoadedWins.contains(win)` with `previewLoadsInFlight` at three of `PaneContainerView+Preview.swift` (measured: `git grep` at `HEAD`).

Plan 1 gave the front-ends as prose, so `test-writer-1` could not run them. No passing test reached the path either, so a diff of that code would not have caught it, which is a guess.

Finding 3.1 came from the task's own falsifier, `patch()` made to call `swap()`, which pins a patch that does a swap's work and not one that does nothing; nothing in the repository invited it. Finding 5.1 was plan 1's spec pair stating what plan 1's chosen code, an index rebuilt over every part by its M3, did not do. Neither has a repository cause, so neither has a recommendation.

**Two kinds of invocation were half the cost again (measured: transcripts and system prompts).** `architect-1` cost $28.08, 26% of the task, its context peaked at 705,459 tokens, and 93% of its context tokens came after its first `tools/plan-diff.sh` call, against 85% in [raw-cmdline-8](raw-cmdline-8.md). The reviewers cost $25.67: base64 runs filled 445,980 of `reviewer-1`'s 495,225 system-prompt bytes and 468,300 of `reviewer-2`'s 525,991, and their first turns read 456,662 and 483,644 tokens.

**Falsifiers ran through hand-written runners again (measured: transcripts and reports).** `test-writer-1` wrote a script that checks each quoted line matches once, `coder-1` wrote three versions of `macbatch.sh`, and `coder-3` wrote `fals.sh`. `coder-1` also reported that a Linux run snapshots the local tree, so no macOS falsifier could edit it while a Linux command was in flight, and the two sets ran one after the other.

**A plan that mends another restated its whole diff (measured: plan 2, `coder-1`'s report).** Plan 2's diff, 68,001 bytes over ten files, replaced plan 1's to change two of them, beside plan 1's 152,902 bytes. `coder-1` reported that the coder's work was spread over plan 1 §5, §5.2, §5.3, §5.4, §8 and plan 2 §5, which it read separately. What it cost is unmeasured.

**What review 1's notes recorded and the tree does not (measured: review 1, `git grep` at `HEAD`).** Plan 2 §2.1 found by M8 that while a window is shown whole, a new body whose lines moved can put the kept range inside a closed `<details>`, and the window then draws over a box of no height; a swap does it too. Plan 2 kept it out of every document, and no file of the tree holds it, so this report is its record (review 1, note 3).

- `notes/crates-wolf-core-src-markdown-decisions-parts.md`, "The page's patch", cites plan 1's M3 readings "by a script in no tree", against the standing rule from [in-place-rest-13](in-place-rest-13.md) recommendation 1 (review 1, note 1).
- The task asked that whether a preview brings core a body be read under a running core. Plan 1 read it with `tools/nvim-probe.sh`, which runs no core, as [raw-cmdline-3](raw-cmdline-3.md) found, and from the code, so no command records it (review 1, note 2).
- In a document whose markup nests a part, the page refuses every patch, so each edit costs a patch script, a refusal and a whole swap (review 1, note 4).
- `crates/wolf-core/src/markdown/README.md` holds 14,998 bytes, 2 under its limit (review 1, note 5).

**Review 2's notes (measured: review 2).** The in-flight half of each refusal guard has no test and no falsifier. PF4 has no in-test premise that core answered a patch, which PS4-refused gives on GNOME, because the macOS harness has no active-range log. PJ7's reading with no `taken` has no red of its own, since PJ7c stops the test at the reading before it.

**The notes pass fixed figures the parts note held twice (measured: review 2 §5, `technical-writer-3`'s report).** "The page's patch" gives the painted patch's readings, then a paragraph restating them, and plan 4 §7 named only the readings to replace. Owner by owner: `technical-writer-3` fixed the one note for $0.36 in a minute, and the test writer and the coder had none and cost nothing.

The turn after `reviewer-2` was the writer's, from `reviewer` with `reason: passed`, so `check-implementation-notes` and `check-implementation-notes-last` skipped their gates, and `check-documentation-notes` ran its gate, which passed on both workers.

## Recommendations

1. **Print a check's script from a tree.** A `crates/wolf-core/examples/` binary that prints `script(group)` of `patch_metrics`, `call_metrics` or `part_metrics` would let a plan load the exact check a test runs with `tools/webview-probe.sh --js-file`, over its draft tree. Plan 1's M2 ran hand-built cases and plan 2's M7 a Python mirror, and the round trip cost $7.49 and a rerun of `test-writer-1`'s smokes. That it would have caught E6 and the painted case in plan 1 is a guess.
2. **Restore the page between `page-cost.js`'s groups.** `window.__wolfPageCost(name)` puts the original body back after each group, `W.deactivate(); W.swap(html)`, and the groups drop their own last swap. Plan 1's `patch` group broke `replace` by leaving it out (`test-writer-1`'s defect 3).
3. **One predicate per front-end for a page that may be presented (review 2, note 1).** On GNOME, a method of the pane's widgets that answers `loaded.get().is_some() && !full_load.get().in_flight()`, called at the four sites of `pane_view/preview.rs`; on macOS, one method in `PaneContainerView+Preview.swift` for its three. A unit test with a falsifier then pins the in-flight half, which no smoke can order, and finding 2.1's site would have had a method to call.
4. **Let the macOS tests read the page's answer to a patch (review 2, note 2).** An active-range log or an equivalent reading in the macOS harness would give PF4 the premise PS4-refused gives on GNOME. Today only `coder-3`'s PF4a red shows the path ran. Beside it, PJ7 in `crates/wolf-core/tests/markdown_call_metrics.rs` gains a reading with no `taken`, with its own red (review 2, note 3).
5. **State the painted patch's figures once.** In `notes/crates-wolf-core-src-markdown-decisions-parts.md`, "The page's patch", the paragraph that opens "Painting again is most of the painted case's cost" says so without the figures the readings above it hold. That removes the copy that cost the notes pass (review 2, note 4).
6. **Record the open problems in `notes/edit-in-place-plan.md` (review 1, notes 3 and 4).** For the person who writes the task files: the closed `<details>` a moved body can put a window shown whole into, and whether a front-end should stop asking for patches for a page that refuses them until its next full load. Both are recorded only here.
7. **Give the M3 readings a command (review 1, note 1).** A later task that edits "The page's patch" measures the index's `Map`, copy and read with a script it gives in full, and replaces "by a script in no tree".
8. **Cut `crates/wolf-core/src/markdown/README.md` before it gains a sentence (review 1, note 5).** It holds 14,998 bytes, and this is [raw-cmdline-6](raw-cmdline-6.md) recommendation 10 again, made when it had 9 bytes left.
9. **Carry the repeated recommendations.** [raw-cmdline-4](raw-cmdline-4.md) recommendation 2, shrink what the architect drafts on, here 93% of `architect-1`'s context tokens. [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, keep base64 out of the reviewer's prompt, here 90% of `reviewer-1`'s and 89% of `reviewer-2`'s. [raw-cmdline-1](raw-cmdline-1.md) recommendation 8, the shared falsifier runner, here written anew by three invocations.

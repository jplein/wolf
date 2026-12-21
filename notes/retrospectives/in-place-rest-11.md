# Retrospective: Vim's scroll commands against the edit-in-place page's viewport (in-place-rest task 11)

Last verified at commit `c12abd603e2c38d8e7ea5d718392639a67c25345`.

In a window that edits in place, `runtime/nvim/init.lua` remaps `Ctrl-E`, `Ctrl-Y`, the `z` alignments, `Ctrl-D` to `Ctrl-B` and `H`, `M`, `L` against the page's viewport. The page's `view()` gains `shows` and `grown`, which core hands to Neovim through `_G.wolf_set_page_view`. Neovim's running scroll counts ride the refit, the frame and the presentation to `present()`. Neither front-end gained code, and `PROTOCOL_VERSION` went to 20.

There were two round trips: `test-writer-1` rejected plan 1, which gave plan 2, and `coder-1` rejected the test writer's files, which gave plan 3. Both gates passed on both workers at their first run, and review 1 approved with no note to fix, so no notes pass ran and no `check-*-notes` state ran. The ten invocations cost $70.27 (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $17.65 | 120   | 46.0    |
| `test-writer-1`      | $13.11 | 105   | 31.4    |
| `architect-2`        | $3.63  | 31    | 12.1    |
| `test-writer-2`      | $1.50  | 33    | 3.7     |
| `coder-1`            | $16.94 | 203   | 39.7    |
| `architect-3`        | $3.11  | 48    | 6.3     |
| `test-writer-3`      | $0.44  | 14    | 1.2     |
| `coder-2`            | $1.78  | 40    | 12.9    |
| `technical-writer-1` | $5.50  | 98    | 8.6     |
| `reviewer-1`         | $6.61  | 68    | 8.8     |

## What went well

- **The thin front-end shape held with no exception.** The view rides the string a front-end forwards unread and the counts ride the presentation, so the task changed no file under `crates/wolf-macos/Sources/` or `crates/wolf-gnome/src/` (review 1 §1, `git diff --stat`). Both front-ends gained only tests, and the GNOME scenarios that drive the page passed on Linux at `coder-1` and in the gate.
- **The Neovim UI probe made every premise one command.** Plan 1's M1 to M6 are each a `tools/nvim-probe.sh --ui 40x12` line with its printed output. `test-writer-1` reran M4 to M6 verbatim as the new suite's premises P1 to P3 and added P4 in the same form (its report), and `technical-writer-1` copied them into `notes/runtime-nvim-decisions.md`.
- **A plan diff made the second rejection cheap to apply.** Plan 3 carried the test writer's edit as a fenced diff; `test-writer-3` applied it with `tools/plan-diff.sh extract plan-3.md test-writer | git apply`, ran AM1 and AG1 once, and finished in 1.2 minutes for $0.44 (its report).
- **Falsifier IDs limited the reruns.** Plan 3 named the 15 reds whose fixture or premise it changed, and `coder-2` cited the other 34 from `coder-1`'s report by ID (`coder-2`'s report, review 1 §4). `in-place-rest-9.md` found the same, and the IDs are worth keeping.
- **A rejection could carry its measured fix.** `coder-1` edited the fixture and the test inside the `regina on linux` snapshot alone and reran AG1 and VS12 there, so all three of its findings reached the architect with a measured replacement (its report). Plan 3 needed no new measurement but the two reruns it gave the test writer.

## What did not go well

**Round trip 1: plan 1's `Ctrl-D` round trip was false on the page it planned for.** VS9 claimed, as the task's test line does, that `Ctrl-D` then `Ctrl-U` returns the cursor to its line on one-line paragraphs. `test-writer-1` measured on both engines that such a paragraph renders 24 px tall while its slot draws two 24 px rows, the paragraph and its blank line, so under `specs/markdown-stylesheet.md`'s "Page rules" each pair drifts up a paragraph (its report, from GK's and EK's base runs). Plan 2 added `grown` to the view and amended D11.

- It cost `architect-2` and `test-writer-2`, $5.13 and 15.8 minutes, besides the part of `test-writer-1` that measured it.
- The rule that decides it was already in the spec: "a retarget's new slot therefore stands lower or higher than its rendered form stood". That `architect-1` read it without applying it to VS9 is a guess, from one match of the sentence in its transcript and none of the slot's height in plan 1's measurements.
- The same rejection found that KC1's edit could not trip at an identical repeat, a prediction read from plan 1's own verbatim lines and never run, and that GK had no exit band left in `main.rs`'s `exit_bands!`.

**Round trip 2: three findings in the test writer's files, each measured by `coder-1`.** It cost `architect-3`, `test-writer-3` and `coder-2`, $5.33 and 20.4 minutes, and `coder-2` re-recorded 15 falsifier reds on the changed fixture (its report).

- **VS12 read the wrong `in_place` list.** Its premise asserted `core.read_snapshot().in_place.contains_key(&case.win)` while the window shows `notes.txt`, but `Snapshot::in_place` holds only a window showing a named Markdown buffer (its doc in `crates/wolf-core/src/render.rs`). The list Neovim gets is `PaneModel::in_place_wins`, which is `pub(crate)` and named in no Markdown file (measured: `git grep`).
- That VS12 would have failed the same way on the base code is a guess, from that doc and the suite building clean there (`test-writer-1`'s report). Plan 1's order gave the test writer base runs of W3, GK and EK1 to EK3 only.
- **A fixture premise held on one engine's viewport.** `commands.markdown`'s step 2 premise `below` passed on WKWebView, whose viewport is 600 px, and failed on WebKitGTK, whose cage gives AG1 681 px (`coder-1`'s AG1 reading). Neither harness's doc nor `crates/wolf-core/tests/README.md` gives either height (measured: `git grep`), and GK's pane is a third, 537 px (`test-writer-1`'s R1).
- This is the second task running whose page geometry was set on macOS and broke under `cage`: [in-place-rest-10](in-place-rest-10.md) lost plan 2 to `sldoc.md`'s line 170 the same way.
- **KC6's edit left AM1 green.** Step 9 aligned past the maximum scroll with no cells, and the engine clamps that `scrollTo` itself, so removing the page's clamp changed nothing the checker read (`coder-1`'s run). No step before the coder could run a page falsifier, since the fixture's `commands` option is parsed by the checker the coder writes.

**Plan 1's page falsifiers were readings, unmarked.** Of plan 1's KC and VS predictions, four did not hold as written: KC1 did not trip, KC5 tripped through a `TypeError` rather than the rule, KC6 stayed green and VS2c tripped at `M` rather than `L` (`test-writer-1`'s and `coder-1`'s reports). The task's rule from [in-place-rest-4](in-place-rest-4.md), "A premise the plan could not measure stays conditional", was met only by plan 3, which marks KC7's prediction "a reading of D7 against the fixture, not a run". A green falsifier cost a plan in [in-place-rest-8](in-place-rest-8.md) too.

**The architect restated the coder's fixes again.** Plan 3 adopted `coder-1`'s three measured fixes and its departures and wrote them as a diff, for $3.11. [in-place-rest-9](in-place-rest-9.md) recommendation 2, a route from a coder's measured test fix to the test writer, came up again, in the fourth task running.

**The falsifier runner was written again.** `coder-1` wrote `red.sh`, `batch_mac.sh`, `batch_vs.sh`, `gen.sh` and `mkdiff.sh` in its scratch directory and drove 50 reds and KC6's green run through them, and `coder-2` wrote another scratch runner for its 15 (their transcripts and reports). [in-place-rest-3](in-place-rest-3.md) recommendation 5, the shared falsifier driver, came up again.

**An unmeasured reason landed in a spec.** `specs/edit-in-place.md`, "The page commands", gives "several keys in one input can flush more than once" as a reason for running counts. Plan 1's D6 cited M5 for it, but M5's printed output shows `jj<C-e>` reaching one `flush`. `technical-writer-1` raised it and review 1's third note recorded it; the sentence is not shown false, but nothing measured it, and the task's rule from [in-place-rest-4](in-place-rest-4.md) keeps such a premise out of documents.

**Four documents are now at their limits.** `runtime/nvim/README.md` is 14,952 bytes, `crates/wolf-core/tests/README.md` 14,979 and `crates/wolf-macos/Tests/WolfMacOSTests/README.md` 14,974, each within 50 bytes of the 15,000 target, and `notes/edit-in-place-plan.md` is 49,169, 831 under the size check (measured: `wc -c`). [in-place-rest-9](in-place-rest-9.md) recommendation 6 came up again, and Visual mode, the projection and clicks are still to be written into the same files.

**Review 1's other notes.** None cost a round trip, and none was a note to fix.

- After a Neovim restart in which a window kept its handle, a page that kept its `presented` would run no scroll command until `seq` passed the old value; nothing measured whether a page survives such a restart (note 1).
- Cells summed across a skipped presentation clamp once, so `<C-d>` then `<C-u>` at the maximum scroll does nothing when one presentation carries both (note 2).
- No test covers `held_view` discarding a view of another buffer, or `wolf_set_page_view` ignoring an unlisted window, though `specs/edit-in-place.md` states both (note 5).

**A known flake ran twice.** `//crates/wolf-core:file_search_rescan` flaked in `coder-1`'s suite run and in the implementation gate, where Bazel's retry passed it (`coder-2`'s report). `technical-writer-1` added both to `notes/known-flakes.md`; it cost no round trip.

## Recommendations

1. **Write each harness's viewport down, and check a fixture premise against all of them.** In `crates/wolf-core/tests/README.md`'s paragraph on `testdata/active-range/`, give the viewport height AM1 and AG1 run at, 600 px and 681 px, or have both harnesses' failure messages and `check`'s premise lines print it, as AG1's did. Plan 1's step 2 and [in-place-rest-10](in-place-rest-10.md)'s line 170 each cost a plan, about $5 apiece, for a height nobody had written down.
2. **Have the test writer run on the base code every new wolf-core case that builds there.** In `.claude/skills/regina/agents/test-writer.md`'s "What you may run", add a new case whose premises read only existing core state, such as VS12's. VS12's false premise would then have reached `architect-2` with the first rejection, which is a guess, rather than costing part of plan 3.
3. **Make the list Neovim gets readable by name.** Either document in `Snapshot::in_place`'s doc that it is not the list `wolf_set_in_place` receives, naming `PaneModel::in_place_wins` and the pane's `EditMode`, or give tests a public reader of that list. VS12's premise read the only public `in_place` and was false by design.
4. **Let a coder's measured test fix go to the test writer.** [in-place-rest-9](in-place-rest-9.md) recommendation 2 came up again: `architect-3` cost $3.11 to restate three fixes `coder-1` had measured.
5. **Build the shared falsifier driver.** [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again, with five scratch scripts in `coder-1` and one in `coder-2`.
6. **Replace the unmeasured reason in `specs/edit-in-place.md`.** Rewrite "several keys in one input can flush more than once" in "The page commands" to M5's measured reason, which `notes/runtime-nvim-decisions.md`'s "The running counts" already gives, or measure it with `tools/nvim-probe.sh` and cite the command (review 1, note 3).
7. **Make room before the next task writes.** [in-place-rest-9](in-place-rest-9.md) recommendation 6 came up again. Cut `runtime/nvim/README.md`, `crates/wolf-core/tests/README.md` and `crates/wolf-macos/Tests/WolfMacOSTests/README.md` by what fails the two-question test, and move `## Measurements` out of `notes/edit-in-place-plan.md` as plan 1 prepared (review 1, note 4).
8. **Settle the running counts across a restart (review 1, note 1).** Measure whether an edit-in-place page keeps `presented` across a Neovim restart; if it does, have `present()` reset its reference when a frame's `seq` falls below the one it drew.
9. **Cover the two untested guards (review 1, note 5).** Add a VS case that sends a view of another buffer than the window shows, and one that calls `wolf_set_page_view` for an unlisted window, each asserting `H` stays Neovim's own.

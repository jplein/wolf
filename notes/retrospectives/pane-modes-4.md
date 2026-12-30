# The page holds back a frame its slot does not fit (`a03-held-retarget`)

Last verified at commit `b3a2e4d1a73c74ef0686ea4e12bef5317bfe28f5`.

This was `a03-held-retarget`, task 4 of the `pane-modes` request. `present()` in `crates/wolf-core/src/markdown/active_range.rs` holds back a presentation of another range whose columns its slot would not fit, `metrics()` answers the held range's grid, and the page draws what it holds once core's `HOLD_MS` has passed. The DOM checker gained `columns grid`, `waits` and `lapse` and a hold model, judged over a new fixture, `held.markdown`, with EF17 on macOS and FR16 and FR17 on GNOME reading every presentation live.

There was one round trip, a coder dispute that went to the architect, and no review rejection, failed Regina gate or discrepancy (measured: the prompt headers, read in order). Regina's implementation 1 and documentation 1 gates each exited 0 on both workers on their first run. The eight invocations cost $48.97 over 174.3 agent minutes (measured: their `result` records):

| Invocation           | Cost   | Turns | Minutes | Why it ran                                 |
| -------------------- | ------ | ----- | ------- | ------------------------------------------ |
| `architect-1`        | $23.29 | 174   | 53.4    | plan 1                                     |
| `test-writer-1`      | $4.27  | 67    | 13.8    | plan 1's tests                             |
| `coder-1`            | $9.86  | 114   | 60.4    | plan 1's code and checker, then `rejected` |
| `architect-2`        | $2.68  | 42    | 7.0     | the dispute over R1, plan 2                |
| `test-writer-2`      | $0.35  | 10    | 0.7     | plan 2's one fixture line                  |
| `coder-2`            | $1.79  | 40    | 26.0    | R1 and the fixture's other reds again      |
| `technical-writer-1` | $1.77  | 42    | 3.5     | documentation                              |
| `reviewer-1`         | $4.96  | 54    | 9.5     | review 1, approved with no notes to fix    |

Review 1 approved with no minor notes, so no notes pass ran: no owner had a note, the pass cost nothing, and `check-implementation-notes`, `check-implementation-notes-last` and `check-documentation-notes` were not reached. This report's header names `reviewer` as its sender with `reason: passed`.

## What went well

- **The probes settled the design before any code (measured: plan 1 "Measurements", `technical-writer-1` report).** `tools/webview-probe.sh` with an `install.js` of the drafted script read P1's seven cases, P3's `reach` and P4's landing in `WKWebView`, and no later invocation changed a design decision. The technical writer ran P6 again on the landed tree and every reading matched but one, the bound's draw at 154 ms against the draft's 156.
- **A coder could measure a fix to a file it does not own (measured: `coder-1` report, "R1").** `coder-1` edited `held.markdown`'s step 5 in the `regina on linux` snapshot alone and showed AG1 green on the code and red under E-same. So plan 2 was one line decided by `architect-2` in 7 minutes for $2.68, and `test-writer-2` applied it for $0.35. Keep the snapshot writable for such probes.
- **The new fixture reached both engines with one list entry (review 1 §3).** `held.markdown` fell under `//crates/wolf-core:active_range_fixtures`' glob, and only its `ACTIVE_RANGE_FIXTURES` line in `crates/wolf-ffi/src/lib.rs` was added, with no `BUILD.bazel` change. [pane-modes-3](pane-modes-3.md) found the same of `geometry.markdown`.
- **`tools/plan-diff.sh extract` carried both diff blocks and the review's conformance check (review 1 §1).** The coder's and the technical writer's blocks applied cleanly, and the reviewer confirmed the changed code identical to plan 1's block by extracting it and comparing it with `git diff 29aaf2e2 6da5e43a`.
- **The test writer's base run read FR16's red before the code existed (measured: `test-writer-1` report).** With only the `page_presentation.rs` hunk applied in its Linux snapshot, FE failed FR16 at the four moves plan 1 predicted, and the run also measured the order of core's sends at M9, which plan 1 had marked unmeasured.
- **Regina's macOS gate reused the coder's test run (measured: `target/gates` step log times, `test` step).** `coder-2` ran the gate's command on the same tree, so the gate read `//crates/wolf-macos:WolfMacOSTests (cached) PASSED in 509.7s` and its macOS steps ran from 07:24:30 to 07:25:52.

## What did not go well

- **The round trip: R1's edit left AM1 green (measured: `coder-1` report, plan 2).** Step 5 of plan 1's drafted `held.markdown`, `present Delta 1 … columns 1`, drew the same single row and cursor as step 4, so a page that held it read as one that drew it. Plan 2 made it `present Delta 2`. The round trip cost `architect-2`, `test-writer-2` and `coder-2`, $4.82 and 33.7 minutes, plus the part of `coder-1` that ran R1 and measured the fix.
- **Nobody could run R1 before the coder (measured: `test-writer-1` report).** Plan 1 gave the checker as prose under "The checker (coder)", so `test-writer-1` wrote "I did not run AR19 or the fixture against the coder diff. The grammar they need is the checker the coder writes". The standing rule that the test writer runs its wolf-core tests against the coder diff had nothing to run. Had the checker been in the coder block, the snapshot run would have shown R1 green before `coder-1` started (a guess).
- **An unmeasured falsifier prediction again.** Plan 1's R1 row predicted "step 5 held, its rows and `Slot`" with no command behind it. [in-place-rest-23](in-place-rest-23.md) recommendation 2 and [pane-modes-3](pane-modes-3.md) recommendation 2 came up again: the architect's system prompt in this task still asks a falsifier only to name "the edit and the assertion it should trip".
- **One fixture line cost twelve reds again (measured: plan 2, `coder-2` report).** Plan 2 held that a red read on the earlier fixture is not its test's red, so `coder-2` recorded H1a to H1d, B1a, B1b, A1, M1, S1, F1, L1 and Q1 again, and read `lapsed` again. That is most of `coder-2`'s 26 minutes.
- **`lapsed` was read twice by editing the checker (measured: `coder-1` and `coder-2` reports).** Each coder made `check_lapsed`'s passing arm fail with `LAPSED-READ {ms}` and restored it, and `coder-2` had to edit by line number because `Some(_) => {}` occurs twice in `active_range_metrics.rs`. Plan 2 then had the technical writer compare three checksums before citing the values.
- **`architect-1` was 48% of the cost (measured: its `result` record and transcript).** Its 61.5M cache-read tokens over 174 turns average about 354,000 of context per turn, and it read `active_range.rs` 6 times and `active_range_metrics.rs` 5 times; `coder-1` read the latter 9 times. That file grew from 214,066 to 229,835 bytes in this task. This is [in-place-rest-30](in-place-rest-30.md) recommendation 7 again.
- **`regina on linux` took 2,713 seconds in 26 calls (measured: tool timestamps in the transcripts).** `test-writer-1` spent 275 s in 2, `coder-1` 1,944 s in 19 and `coder-2` 494 s in 5, and both coders reported hundreds of Nix build lines to filter on every call. This is [linux-gate-speed-2](linux-gate-speed-2.md) recommendation 1 again.
- **The page script was parsed by hand twice (measured: plan 1 "Measurements", `coder-1` report).** `architect-1` and `coder-1` each wrapped `ACTIVE_RANGE_SCRIPT` for `osascript -l JavaScript` with a duplicate-`let` control. This is [pane-modes-2](pane-modes-2.md) recommendation 5, from [pane-search-8](pane-search-8.md) recommendation 2, again.
- **D2 is untested, and the checker cannot test it (review 1 §3 and its first note).** The page's bound runs from the first presentation held since a draw, while the scenario's `handed` in `active_range_metrics.rs` is set at every present step and `check_lapsed` measures from it. A fixture with two `waits` steps before a `lapse` would fail a correct page.
- **Item 6 is asserted only by the checker (review 1 §3 and its second note).** FR16 leaves out `swap-present` and `patch-present` lines, so what GNOME shows while a held move waits over an edited body is printed by FR17 and asserted only at the checker's step 19. AM3 and AG3 gained the fixture with no falsifier row of their own.
- **A `wolfgrid` sentence reads two ways during a hold (review 1, third note).** `specs/edit-in-place.md` "The pane's grid" and `notes/crates-wolf-core-src-markdown-decisions-active-range.md` "The page's cell" say `present()` sends `wolfgrid` when "the columns that fit its slot" differ, where the slot meant is the held range's. The task did not open that spec section.
- **`crates/wolf-core/src/markdown/README.md` stays over 15 KB, at 15,926 bytes (review 1, fourth note; `technical-writer-1` report).** Plan 1 kept it from growing by cutting a listing of source files. This is [pane-modes-1](pane-modes-1.md) recommendation 4 again.
- **A recommendation this task could have carried went unexercised.** [pane-modes-3](pane-modes-3.md) recommendation 9 asked task 4 or 5 to name [pane-modes-2](pane-modes-2.md) recommendation 7's `restyle` step under "Tests" of `specs/edit-in-place-page.md` when it opens that section. This task changed that section, and `git grep -n restyle specs/edit-in-place-page.md` prints nothing; its instructions were written before that report and do not name it.
- **EF17 has one flake its test writer named and no run showed (`test-writer-1` report).** A front-end presenting a frame again after the bound's draw would be of the range that stands, drawn at once, and could read past the slot's edge.

## Recommendations

1. **Put the code a fixture's falsifiers run on in the coder block, or mark their rows unmeasured.** In `.claude/skills/regina/agents/architect.md`, beside the falsifier rules, ask a plan whose fixture is judged by checker code the coder writes to carry that code in its `coder` diff, so the test writer's snapshot run can apply each disabling edit. Otherwise its rows say "unmeasured" and name who runs them first, building on [in-place-rest-23](in-place-rest-23.md) recommendation 2, here its third time. R1 would have been disputed before `coder-1`, saving most of the $4.82 round trip (a guess).
2. **Make `lapse` measure from the first held step.** In `crates/wolf-core/src/markdown/active_range_metrics.rs`, keep `handed`'s time from the first `waits` step since a draw, as D2 has the page do, and add two `waits` steps before a `lapse` to `crates/wolf-core/tests/testdata/active-range/held.markdown`. That tests D2, which review 1 found untested, and every current fixture's first held step is also its latest.
3. **Print `lapsed` in a passing run.** Have `PreviewActiveRangeDomTests` and `crates/wolf-gnome/tests/smoke_headless/preview_active_range.rs` print each `lapse` reading under `--test_output=all --test_arg=--nocapture` and `-- --nocapture`. Both coders then edit and restore nothing to read it, and the notes can cite a command rather than a checksummed edit.
4. **Split `active_range_metrics.rs`.** This is [in-place-rest-30](in-place-rest-30.md) recommendation 7, come up again at 229,835 bytes: the hold model (`holds_back`, `check_held`, `check_lapsed`) would go beside `rows.rs` under `active_range_metrics/`. `architect-1` and `coder-1` read the file 14 times between them.
5. **Repeat recommendations, in the order to do them.** [linux-gate-speed-2](linux-gate-speed-2.md) recommendation 1, at 2,713 s here; [pane-search-8](pane-search-8.md) recommendation 2, parsing the page scripts in a test; [pane-modes-1](pane-modes-1.md) recommendation 4, cutting `crates/wolf-core/src/markdown/README.md` under 15 KB.
6. **For the person who writes the later task files.** Have a task that opens `specs/edit-in-place.md` "The pane's grid" reword it to "the columns `metrics()` answers", and correct "The page's cell" in the decisions note with it (review 1, third note). Have task 5 or later, when it opens "Tests" of `specs/edit-in-place-page.md`, carry the `restyle` step of [pane-modes-2](pane-modes-2.md) recommendation 7. A task that asserts item 6 on GNOME first measures the order of core's sends around FE's segment 9 (review 1, second note).

### Decisions this task made

Plan 1's, in full, as `coder-1`'s report repeats them; plan 2 added none:

- **D1.** The bound is core's `HOLD_MS`, 150 ms as in the trial, a `pub const` of `active_range.rs` written into the script through `concat!` and a `hold_ms!` macro, as `OVERSCAN_ROWS` is.
- **D2.** The bound runs from the first presentation held back since one was drawn: a later held presentation replaces the held one and keeps the timer. A person holding `j` across blocks of other sizes sees the page drawn at least once per `HOLD_MS`.
- **D3.** A search line's frame and a landing are held back by the same rule, since the grid follows during a search line (task 3's D6), and while a `:` line's window is shown whole the window stays drawn while the landing after it waits. A frame whose `whole` is set is never held.
- **D4.** A presentation that comes with a new body is held after the range that stands is applied to that body, as `reapply()` does. After an edit that moved lines, that slot can stand over other units than it did until the presentation is drawn, for one round trip. When the range that stands places no slot on the new body, the presentation is drawn at once.
- **D5.** The range that stands is compared by its first and last line. So a presentation of the same lines is never held, as when typing `#` makes a paragraph a heading, which draws one frame at the old count.
- **D6.** `view()` and `hit()` answer for the presentation drawn before while one is held. A press during a hold on the held slot's rows names that frame, so it does nothing.
- **D7.** The bound's draw asks no view of a front-end, which asks only after its own `present()`, at a scroll and at a grid answer.
- **D8.** A presentation whose range shares a line with no unit, or whose cell's face has not loaded, is drawn at once.
- **D9.** GNOME's page reading, `PAGE_READING_JS`, gains `reach`, how far the rightmost run of the standing slot's rows ends past its right edge, so the smokes can read every presentation.
- **D10.** The checker's grammar gains `columns grid`, `waits` and `lapse`, judged in a new fixture, `held.markdown`.
- **The orchestrator's choice**, as given: the page holds the frame before, and draws the frame it held when none comes within the bound.
- **`coder-1`'s departures in the checker**, which plan 2 kept and no person sees: `activate` and `deactivate` clear the model's `waiting`, correcting plan 1; a `waits` step the rule does not hold fails as a premise; and `LAPSE_CEILING_MS` is 5000 ms.

What a person must look at on a display, on macOS and on GNOME:

- Moving between a heading and a paragraph, by `j`, `k` and `:N`, draws no frame of rows past or short of the block's edge.
- Holding `j` across blocks of other sizes keeps the page moving (D2).
- A `/` search whose match moves between a paragraph and a heading, and `:N` onto a heading, which keeps the `:` line's window until the landing's rows fit (D3).
- A key that edits and moves to a block of another count, as `x2j` from a heading, and `dd` on a line above the cursor's block (D4).
- Typing `#` at a paragraph's start still shows one frame at the paragraph's columns (D5).
- On a shown macOS view, a held frame is drawn within about `HOLD_MS` when no fitting frame comes; the worker's never-shown `WKWebView` read 154 to 1,152 ms across plan 1, both coders and the technical writer, against 152 to 158 ms in WebKitGTK.

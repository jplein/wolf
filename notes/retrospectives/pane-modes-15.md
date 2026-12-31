# Retrospective: the active range's page in WebKit 22626.1.17.11.7 (pane-modes task 15)

Last verified at commit `5838368b0d138df9ed20fea695310f6fd7c25086`.

Task 15 of the pane-modes request, `h01-webkit-27-3-page`, ran between tasks 7 and 8 after the Mac was updated to macOS 27.3.1 and Xcode 27.3. It mended the two active-range fixtures the new WebKit failed: `release()` rebuilds an empty item the slot stood in, `check` judges a release where it happens, and the page sends `wolfcell` once a failed code face settles, which both front-ends and the `fail-face` step wait on. It also mended two worker-only failures of the macOS gate that the task file did not know of.

There were two plans. `coder-1` rejected plan 1 for those two failures, plan 2 added `RestartPrompt`'s `beginSheet` and `PreviewViewFixture.waitForSettledBody()`, and plan 1's work stood whole. `coder-2` landed the code and tests in `6576f149`, `technical-writer-1` the notes in `3a7c3b9e`, and the notes pass moved one block in `5838368b`. Every gate run passed at its first try on both workers: implementation-1, documentation-1 and documentation-2.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $36.58 | 273   | 85.5    |
| `test-writer-1`      | $1.62  | 27    | 9.2     |
| `coder-1`            | $5.95  | 117   | 53.2    |
| `architect-2`        | $9.65  | 102   | 23.5    |
| `test-writer-2`      | $0.57  | 11    | 1.4     |
| `coder-2`            | $1.27  | 30    | 32.3    |
| `technical-writer-1` | $4.82  | 72    | 9.6     |
| `reviewer-1`         | $8.13  | 57    | 8.7     |
| `technical-writer-2` | $0.40  | 12    | 1.1     |
| Total                | $68.99 | 701   | 224.2   |

Each figure is measured, from the invocation's `result` record.

The task file's "Done means" asks four things of this report, and they follow:

- **Both failures showed on a worker before the fix** (measured: plan 1 M1). `kinds.markdown` failed in every one of 20 runs of the task's suite command, in each theme. `cell.markdown` failed in 13 of the first 14 runs, in one to three of its six pages, and every one of the 20 runs failed. No person's run of the suite on the Mac was needed.
- **Sizes of each document the task changed**, in bytes, before at `529c6bb3` and after at `5838368b` (measured: `git cat-file -s`). Every document ends under its limit or no larger than it began.

| Document                                                               | Before | After  |
| ---------------------------------------------------------------------- | ------ | ------ |
| `specs/edit-in-place-page.md`                                          | 49,554 | 49,947 |
| `crates/wolf-macos/Tests/WolfMacOSTests/README.md`                     | 14,979 | 14,993 |
| `notes/crates-wolf-core-src-markdown-decisions-active-range.md`        | 29,994 | 29,991 |
| `notes/crates-wolf-core-src-markdown-decisions.md`                     | 34,406 | 34,290 |
| `notes/crates-wolf-core-src-markdown-decisions-active-range-check.md`  | 5,874  | 7,110  |
| `notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md` | 25,913 | 25,912 |
| `notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md`      | 12,685 | 13,082 |
| `notes/edit-in-place-measurements-slot.md`                             | 26,707 | 40,717 |
| `notes/preview-face-measurements.md`                                   | 5,339  | 22,896 |

- "Decisions this task made" and "What a person must look at" are in full at the end of this report.

## What went well

- **Every plan block applied by tool, with no edit by hand.** `test-writer-1`, `coder-1`, `test-writer-2` and `coder-2` each applied theirs with `tools/plan-diff.sh extract … | git apply`, exit 0 (measured: their reports). So the second round's two appliers cost $1.84 between them, and plan 1's code needed no reapplying after the rejection.
- **`tools/webview-probe.sh` reproduced the task file's probes byte for byte on the worker.** Plan 1 M3 printed the empty item's reading exactly as the Mac had, and the same tool ran the twelve variants that refuted the task's guess about `list-style-type: none` (measured: plan 1 M3). Keep its `--js-file` chaining, which M4 and M5 used to run the page logic and a marker sheet in one load.
- **The scenario's `record` hook took a stack in three lines.** Plan 1 step 8 named a temporary edit of `SCENARIO_HEAD` and `struct Call` in `crates/wolf-core/src/markdown/active_range_metrics.rs`, and `coder-1`'s run 4 printed the frame `moveTo@user-script:121:43:17`. That frame let `architect-2` trace the stray `scrollTo` to `PreviewScrollSeam.stateScriptJS()` by reading code (measured: `coder-1`'s report, plan 2 M14).
- **The Linux snapshot ran the checker's new judgement before the coder started.** `test-writer-1` applied the gzipped coder block in `regina on linux` and ran AG1 to AG5 and `markdown_active_range` over it, so D5 was known to need no narrowing for WebKitGTK for $1.62 (measured: its report). This is [pane-modes-7](pane-modes-7.md) recommendation 2's run, working as that report asks.
- **A scratch `swiftc` program answered an AppKit question the sandbox hid.** `lldb` could not attach and `log show` refused under Seatbelt, so `coder-1` and plan 2 M15 found the `NSAlert` trap and the plain sheet's behaviour by a scratch program each (measured: `coder-1`'s report). This came up in [split-frames-16](split-frames-16.md) too.

## What did not go well

### The one round trip: `coder-1` rejected plan 1

It cost `architect-2`, `test-writer-2` and `coder-2`, $11.49 and 57 minutes (measured), plus the part of `coder-1`'s $5.95 spent diagnosing (a guess: its calls 34 to 58 and its step 8 loop). It had two causes, neither in the change: both showed on the landed tree.

- **`RestartPromptTests` ended the whole `WolfMacOSTests` process.** On the updated worker, ordering an `NSAlert`'s panel traps with `SIGTRAP`, and the test log ends at the test's `started` line with no reason; 28 classes after it never ran (measured: `coder-1`'s step 5 and its `git archive 529c6bb3` run). The orchestrator's `./gates.sh` outside a worker had passed that class, so the task file knew of only one failing suite.
- **Why the plan missed it** (measured: `architect-1`'s transcript). Every `bazel test` `architect-1` ran carried `--test_filter=PreviewActiveRangeDomTests`, eight in all, and it ran no `./gates.sh`. The task file asked it to measure "each of these" on a worker, its list being the suite command and two probes, so the narrow reading was the literal one. One whole run of `WolfMacOSTests`, about 540 s as `coder-2` ran it, would have found the trap before planning.
- **`raw-text.markdown` failed step 1 in a quarter of runs.** Plan 1 M2 saw it in 3 of 14 base runs, left its cause unmeasured and routed a recurrence to a `rejected` with stacks; `coder-1` met it in 5 of 20 (measured). Plan 2 M14 traced it: a preview reload a wake armed before the scenario ran during it, and `__wolfUpdate`'s `moveTo` was charged to the page logic.
- **A doc comment stated the false premise.** `PreviewViewFixture.evaluateInPage`, `runInPage` and `EditInPlaceViewFixture.evaluateInPage` said "No render wake runs meanwhile, so no reload replaces the page", which plan 2 rewrote (measured: plan 2's sweep). That it steered plan 1 away from the harness is a guess: plan 1 names no reason for leaving the cause unmeasured.

### The architect took 53% of the task's cost

`architect-1` cost $36.58 in 85 minutes. About 56 runs of the suite command at about 45 s each account for some 40 of those minutes (a guess, from the run counts of plan 1 M1, M2 and M13 and the run times of plan 2 M14). The twenty base runs measured the failure rate the task asked for; the twenty draft runs repeated what `coder-1`'s twenty runs measured again.

Its Linux readings came from a scratch C program against WebKitGTK, since its definition allows "no `cargo` command that compiles or fetches" and `tools/webview-probe.sh` needs a built example (measured: `architect-1`'s system prompt, plan 1 "What was measured"). So plan 1 said "the notes cite no Linux reading of this plan", and `coder-1` took L1 to L6 again with the probe. This is [drag-and-scroll-6](drag-and-scroll-6.md) recommendation 3, come up again, here as readings done twice.

### Review 1's notes for the retrospective

- **Note 1: AM5 and AG5 do not stage the lag they guard.** Neither rebuilds the page's styles before its failing face, and plan 1 M6 and M7 found the lag only after a rebuild. AG5 passed on the base tree (measured: `test-writer-1`'s base run). Plan 1 says AM5 "fails on the base code by design", and `test-writer-1` repeated it as its reason to skip the macOS base run, but nobody ran it; that it passes there is the review's guess.
- **Note 2: a `wolfcell` that may never come.** With the code face already failed and another face loading, both reactions can find the load unsettled, and `metricsJS`, which D3 leaves unbounded, then waits for good. No fixture stages it and nothing measured it, so whether a pane can reach it is a guess.
- **Note 3: no test orders the app's alert.** `RestartPrompt.alertSheet` rests on PC10 alone, and `AppDelegate.swift`, `TextDialogs.swift` and `WolfWindowController.swift` also show an `NSAlert` (measured: `git grep -l NSAlert -- crates/wolf-macos`). A test that reaches one of them ends the target silently, and the README bullet "No alert's panel" is the one guard.

### The notes pass

Review 1 had one note to fix, the technical writer's: a command block in `notes/preview-face-measurements.md` sat under the sentence it did not back. `technical-writer-2` fixed it for $0.40 in 12 turns. The test writer and the coder had no note and cost nothing. `check-implementation-notes` and `check-implementation-notes-last` skipped their gates, since `technical-writer-2`'s turn names `reviewer` as its sender; `check-documentation-notes` ran the documentation gate, documentation-2, which passed on both workers.

Nothing in the repository invited the misplaced block beyond a long section that interleaves several readings' commands, so nothing is recommended for it.

### Space that later tasks need

- **The macOS tests README has 7 bytes of room.** `crates/wolf-macos/Tests/WolfMacOSTests/README.md` ends at 14,993 bytes, and `technical-writer-1` cut only what paid for its own bullet. This is [pane-modes-7](pane-modes-7.md) recommendation 3 a fourth time, and tasks 8 and 10 must add their toolbar tests there.
- **A measurements note grew past four fifths of the size limit.** `notes/edit-in-place-measurements-slot.md` went from 26,707 to 40,717 bytes, where plan 1 expected about 37,000, and the next task that adds a slot reading there has under 10 KB left.

### The reviewer's prompt was mostly base64

`reviewer-1`'s system prompt was 216,460 bytes, and six lines of it, the `regina on linux` commands of `architect-1`, `test-writer-1` and `coder-1` with their payloads, held 185,704 of them, 86% (measured: line lengths of that prompt). This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, which [pane-modes-7](pane-modes-7.md) recommendation 4 raised again.

## Recommendations

1. **Have a task after a system update measure the whole gate in a worker first.** In `.claude/skills/regina/agents/architect.md`, where a plan measures its premises, say that a plan whose task follows an OS, Xcode or WebKit update runs the implementation gate's macOS command whole once on the landed tree before it designs. Here one run of about 540 s in `architect-1` would have put the `RestartPromptTests` trap in plan 1 and saved the $11.49 round trip. The orchestrator's run outside a worker cannot stand in for it, since the trap shows only under Seatbelt.
2. **Give every alert of the macOS app the seam `RestartPrompt` has.** Route the `NSAlert`s of `AppDelegate.swift`, `TextDialogs.swift` and `WolfWindowController.swift` through an injectable begin, as `RestartPrompt.BeginSheet` does, so a test can begin a plain sheet in their place (review 1 note 3). The next test to reach one of them would otherwise cut `WolfMacOSTests` short with no line in its log, as `coder-1` met, and cost a scratch program to diagnose.
3. **Have the active-range scenario fail on a body change rather than on its symptom.** Plan 2 added the premise "must take no body while its scenario runs" in `PreviewActiveRangeDomTests.assertFixtureHolds` only. Whether GNOME's runner in `crates/wolf-gnome/tests/smoke_headless/preview_active_range.rs` can take a reload during a scenario is unmeasured; a test writer could check its preview's reload route and add the same premise, so a reload shows as a premise failure and never as a page rule's.
4. **Make AM5 and AG5 stage the lag** (review 1 note 1). Have each run a `restyle`, as `cell.markdown`'s step does, before it appends the failing face, and run AM5 once on the base `metricsJS` to show it red. Today only PP7's literal holds macOS's script to `wolfcell`.
5. **Decide whether `metricsJS` bounds its wait** (review 1 note 2). Stage the case the review describes in a probe with `tools/webview-probe.sh`, and should `wolfcell` not come, bound the macOS ask as `SETTLE_CEILING_MS` bounds the checker's or have the page read the load again at its next `ready`.
6. **Have a test writer run a new test on the base code wherever it compiles.** In `.claude/skills/regina/agents/test-writer.md`, say that a plan's "fails on the base code by design" is a prediction, run with a filter of the new test alone, even when other tests of its target already fail there. `test-writer-1` skipped AM5's base run because AM1 to AM4 failed, and the claim it skipped is the one review 1 doubts.
7. **Repeat recommendations, in the order to do them.**
   - Make room in the macOS tests README before task 8: [pane-modes-7](pane-modes-7.md) recommendation 3, with 7 bytes left.
   - Let the architect compile on Linux, so its WebKitGTK readings come from `tools/webview-probe.sh` and reach the notes: [drag-and-scroll-6](drag-and-scroll-6.md) recommendation 3.
   - Keep base64 payloads out of the reviewer's prompt: [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, here 86% of it.

### Decisions this task made

Plans 1 and 2's decisions, in full, as `coder-2`'s report repeats them, with no narrowing of D5:

- **D1. An empty item the slot stood in is rebuilt at its release, and only it.** `release()` gives it `display: none !important` for one style resolution and restores its `style` attribute. A person sees the item keep its line and its bullet and the text below it stay put; no other item changes (M4).
- **D2. The bullet stays hidden by `list-style-type: none`.** M3 measured that property leaving no trace; `display: block` would rebuild the item too, but would take it out of its list's numbering (unmeasured).
- **D3. The page sends `wolfcell` once the code face's load settles after a measurement found it unsettled**, read at each upright face's own load end and at `document.fonts.ready`. Both front-ends' grid asks and the checker's `fail-face` step wait on it instead of on `document.fonts.ready`, with no bound on the callers' side, since M7 and M9 read the event within 2 ms of a failed load. A person sees nothing on a page whose faces load; on one whose code face fails, the pane's grid comes to fit the page's cell in the fallback face, where it kept the size it had.
- **D4. What counts as a failed load is unchanged**: `error` while `document.fonts.status` does not read `loading`. A rule counting a face whose own `loaded` promise rejected was drafted and dropped, since M7 read the set `loaded` at every rejection and no test could tell the two apart.
- **D5. `check_released` leaves out what would fail a correct page for another cause**: a `deactivate`, judged by `check_hidden`; a `swap-present`, with no reading with nothing active since its swap; a tag whose box holds the new slot, an ancestor item no fixture has; a tag not displayed with nothing active; and the top of a tag below the new range, moved by what the new slot changed of the body's height. WebKitGTK failed no other fixture, so nothing was narrowed further.
- **D6. `kinds.markdown` gains `present @20 1`, `present kilo 1` and `deactivate` at its end**, so a `present()` releases the empty item, for a range above it.
- **D7. `SETTLE_CEILING_MS` is 5000 ms**, the `fail-face` step's bound on the wait, as `LAPSE_CEILING_MS` bounds a `lapse` step; AM5's `settledCeilingMs` and AG5's `GRID_POST_CEILING_MS`, 5000 ms each, bound their polls the same way.
- **D8. Each front-end's own script is driven past a failed load in a test.** AM5 runs `PagePresentationSeam.metricsJS` in a preview page's `WKWebView` through `PreviewViewFixture`, and AG5 asks `PAGE_GRID_JS`'s report through `ASK_GRID_JS` in a view from `new_preview_view` under `cage`, catching its post in the page. Neither drives the pane's resize from that answer, `pageGridAnswered(win:web:answer:)` and `PaneInner::on_page_grid`, which is for a person.
- **D9. The probe scripts and their readings go in two measurements notes**, `notes/preview-face-measurements.md` and `notes/edit-in-place-measurements-slot.md`, which "Measuring the cell", "Face loading" and "Hiding in place" link, since neither decisions file may grow.
- **D10. Room in `specs/edit-in-place-page.md`** comes from cutting the fractional-scroll paragraph's history and figures, the probe paragraph's clause "and `metrics()` would then answer `null` again", which its next sentence restates, and the sentence of "Tests" on how wolf-macos puts a theme's style into its page, which `PreviewActiveRangeDomTests.swift`'s doc comment holds.
- **D11. The GNOME smokes' and the wolf-core tests' READMEs stay as they are**: AG5 is listed in its file's table, and neither README's sentence on these tests becomes false.
- **D12. `RestartPrompt` takes how its sheet begins, `beginSheet`, which is the alert's own sheet, `RestartPrompt.alertSheet`, but in a test.** `RestartPromptTests` begin a plain window's sheet through it, since ordering an `NSAlert`'s panel traps the test process in the macOS worker on macOS 27.3.1 (M15). A person sees the same prompt; that the alert's sheet answers as the tests' plain one does is PC10's.
- **D13. The active range's page tests run their scenario on a page that holds core's body with no reload left to come.** `PreviewViewFixture.waitForSettledBody()` drains a reload a wake armed, over `reloadDrain`, three times `PickerRefreshCoalescer.refreshInterval`, and `assertFixtureHolds` fails as a premise when the page takes a body during the scenario (M14). A person sees nothing of it.
- **The orchestrator's choices**: none was given for this task.

### What a person must look at on a display

In each theme, on macOS on this Mac and on GNOME:

- An empty list item edited in place and left, by `j`, `k`, a click elsewhere and Edit: it keeps its line and its bullet, and the text below it stands where it stood.
- An item with text, a nested item and a numbered item, each edited in place and left: each shows its bullet or number again, since plan 1 M4 measured the marker's line, not its paint.
- An edit-in-place pane's first load, on a page whose code face nothing used before: the grid takes the page's columns once that face has loaded, with no key pressed, through each front-end's own answer path, which no test drives past the script (D8).
- On macOS, the Restart Session prompt's sheet, clicked and with its window closed under it, as PC10 in `notes/crates-wolf-core-src-session-decisions-spikes.md` walks it: no test orders the alert's panel (D12).

The orchestrator also runs `./gates.sh` on the Mac outside a worker, as "Done means" says, which covers what only the worker measured: the plain sheets of `RestartPromptTests` and `waitForSettledBody()`.

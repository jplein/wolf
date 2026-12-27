# Retrospective: macOS forwards the edit-in-place page's view (in-place-rest task 9)

Last verified at commit `385335145c1f05f3b18c6a655e9574cff6575696`.

The macOS front-end asks an edit-in-place page for its `view()` on the page's scroll message, after each present and after a size change that keeps the grid, and hands the answer to core through a new wolf-ffi bridge method, `page_view`. `PagePresentationSeam.ViewAsks` keeps one ask out at a time and drops a repeat. The tests are the new `EditInPlaceScrollTests.swift` (ES1 to ES8), IP9 to IP11 in `EditInPlacePageTests.swift` and PP11 to PP13 in `PagePresentationSeamTests.swift`.

There was one round trip: `coder-1` rejected plan 1's falsifier ES1a, which gave plan 2. Every gate passed on both workers at its first run, and review 1 approved with one note to fix, which the notes pass fixed. The nine invocations cost $37.89 (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $20.24 | 179   | 40.6    |
| `test-writer-1`      | $5.09  | 69    | 11.2    |
| `coder-1`            | $1.98  | 40    | 13.0    |
| `architect-2`        | $1.81  | 30    | 3.3     |
| `test-writer-2`      | $0.39  | 12    | 1.0     |
| `coder-2`            | $1.26  | 31    | 13.6    |
| `technical-writer-1` | $2.60  | 56    | 5.2     |
| `reviewer-1`         | $4.19  | 59    | 6.8     |
| `test-writer-3`      | $0.33  | 7     | 0.4     |

## What went well

- **The plan's coder diff applied and built at the first try, again.** `coder-1` applied plan 1's diff with `tools/plan-diff.sh extract … coder | git apply` (exit 0), regenerated the bindings, and built both macOS test targets and wolf-ffi with no warning, though `architect-1` had compiled none of it (measured: `coder-1`'s report). Review 1 §1 found the landed code to be that diff line for line. [in-place-rest-1](in-place-rest-1.md) and [in-place-rest-2](in-place-rest-2.md) record the same.
- **The web-view probe overturned a premise of the task in one call.** Plan 1's M1 ran `tools/webview-probe.sh --markdown scroll.md --js …` and read `[500,0,1]`: offscreen, `window.scrollTo` fires no `scroll` event, and a dispatched one reaches the page's listener. The task had said `scrollTo` "fires the page's scroll event as a gesture does", so every ES test dispatches the event itself (plan 1 D5). `test-writer-1` reran the command and quoted it in the class doc of `EditInPlaceScrollTests` (measured: its report), as in [in-place-rest-7](in-place-rest-7.md).
- **A new test file needed no wiring.** `//crates/wolf-macos:WolfMacOSTests` globs its directory (`crates/wolf-macos/BUILD.bazel:269`), so `EditInPlaceScrollTests.swift` ran with no `BUILD.bazel` edit (plan 1 §3, review 1 §3).
- **Falsifier IDs let plan 2 rerun only what its change touched.** Plan 2 §5 named the 14 falsifiers whose tests' setup it changed and had `coder-2` cite the other 9 reds from `coder-1`'s report by ID. Review 1 §4 accepted the split after checking that those tests were textually unchanged.

## What did not go well

**Round trip 1: ES1a left ES1 green, because ES1 scrolled while a present of the setup's was still to come (measured).** Plan 1's D2 makes every present ask the page its view. ES1 scrolled as soon as `blockFixture()` saw core's frame and the slot, and a present that came after the scroll asked the scrolled page and forwarded its view in the scroll handler's stead. `coder-1` traced it with `NSLog`s: the view at `top` 49, the scroll's, went to core after a present with no scroll message, and ES4, which settles after the setup, failed under the same edit (measured: `coder-1`'s report).

The round cost `architect-2` $1.81, `test-writer-2` $0.39 and `coder-2` $1.26, $3.46 in all, plus the part of `coder-1` that traced the race. `coder-2`'s 13.6 minutes went on 14 falsifier reruns and the implementation gate, which was owed anyway. Plan 2 took the fix `coder-1` proposed, a `settle(fixture)` at the end of `blockFixture()`, and changed no code.

What invited it is a guess. Nothing in the suite says that a wait for a frame or a slot can return with a present still to come. `settle(_:)`, 1.5 s of render wakes (`EditInPlaceViewFixture.settle`), is a private helper of `EditInPlaceScrollTests`, and `ExtrasRestoreTests`, `OpenRequestFlowTests`, `ViewportCaptureTests` and `ZoomPaneTests` each define a private `settle` of their own; plan 1 gave ES4 an "unconditional `settle`" after the setup and ES1 none.

**No agent could run a falsifier before the coder.** The request's standing rules say "A falsifier's prediction is measured before the plan states it". ES1a's test calls the coder's new API, so `architect-1` compiled nothing (plan 1 §4) and `test-writer-1` compiled its tests only against `fatalError()` stubs of that API, which it then deleted (measured: its report). The first run of ES1 under ES1a was `coder-1`'s. [in-place-rest-8](in-place-rest-8.md) lost its round the same way, to AM1b, and there too plan 2 adopted `coder-1`'s measured fix.

**Two hand-written falsifier runners in one task (measured: transcripts).** `coder-1` wrote a Python runner, `fals.py`, for its 23 falsifiers, and `coder-2` wrote a separate shell `run.sh` for its 14. That is [in-place-rest-3](in-place-rest-3.md) recommendation 5 come up again. Both coders also had to write each new file's disabling hunk from a saved copy, since `git diff` shows nothing for an untracked file (their reports); that is [edit-in-place-3](edit-in-place-3.md) recommendation 1 come up again, and plan 2 §5 had to say it because the coder's definition does not.

**The architect was 53% of the cost.** `architect-1` spent about 26 minutes reading and measuring M1 to M4 and 12 drafting the coder diff on a scratch tree with `tools/plan-diff.sh replace`, swift-format and doc-lint (measured: transcript timestamps). [in-place-rest-7](in-place-rest-7.md) gives the shares of the earlier tasks of this request, 56% to 74%, so nothing new is recommended for it here.

**M3's command cannot be rerun from the tree (review 1, note 2; measured).** M3, that Neovim answers `nvim_ui_try_resize_grid` before it reports the resized grid, needed a scratch copy of `tools/nvim-probe.lua` whose `--resize` step prints the request's answer and skips its drain, since the probe drains each step before it prints. The decisions note's `## The page's view` cites that copy, `probe2.lua`, which no commit holds, against the request's rule "Probes are commands". [in-place-rest-6](in-place-rest-6.md) found a scratch C program cited the same way.

**The spec's size clause is narrower than the code (review 1, note 4).** Plan 1's coder diff wrote in `specs/edit-in-place.md`, "The slice", that a front-end asks "after a change of the pane's size that leaves the pane's grid at the size `metrics()` answers". `askPageGrid` also asks when the page answers no size or the pane has no bound grid. `technical-writer-1` saw it but did not edit the spec, which plan 1 gave the coder (its report), and review 1 left it to this report, so it landed; behaviour does not differ, but GNOME's forwarding will follow the sentence.

**The view record survives a page turning into a preview's (review 1, note 1).** `syncPreviewWebViews` drops `pageGridSizes` and `pageShapesAsked` when a window's page stops being edit-in-place (`PaneContainerView+Preview.swift:188-192`), but `pageViews` only in `removePreviewWebView`. After `:Preview` and `:Edit` on the same web view, an unchanged view is not sent again, and whether that leaves rows empty is unmeasured.

**The documents the next tasks edit are at their limits (review 1, note 3).** `crates/wolf-macos/Tests/WolfMacOSTests/README.md` is 14,986 bytes, 14 under the 15,000 target, and `crates/wolf-macos/Sources/WolfMacOS/README.md` is 14,904 (measured at `HEAD`). `notes/edit-in-place-plan.md` is 49,083 bytes, 917 under the 50,000 that `markdown_size_check.sh` fails on growth. `technical-writer-1` cut four sentences and two clauses from the tests README to add 42 net bytes (its report). [in-place-rest-8](in-place-rest-8.md) recommendation 3 came up again; this task did not carry it.

**The notes pass.** Review 1's one note to fix was a 139-column line in `EditInPlaceActiveRangeTests`'s class doc comment, left by `test-writer-1`'s edit. swift-format `lint --strict` and doc-lint passed it, since `comment-width` exempts doc comments and swift-format wraps none. [edit-in-place-11](edit-in-place-11.md) recommendation 6, fail a changed doc-comment line over 100 columns, came up again, after the same note in [edit-in-place-6](edit-in-place-6.md), [gnome-tabs-preview-8](gnome-tabs-preview-8.md) and others.

The pass, owner by owner:

- **Test writer, $0.33.** `test-writer-3` rewrapped the paragraph, and the note is fixed.
- **Coder, $0.** No note.
- **Technical writer, $0.** No note.

`test-writer-3` handed off to no one, so neither the coder nor the technical writer ran. `check-implementation-notes-last` did not skip its gate, since the rewrap left a file dirty: the implementation gate's second run took about five and a half minutes on both workers for a comment and exited 0 (measured: prompt and gate log times). `check-documentation-notes` was not reached.

## Recommendations

1. **Give the edit-in-place fixture a shared settle, and say when a test needs it.** Move `settle(_:)` from `EditInPlaceScrollTests.swift` into `EditInPlaceViewFixture`, beside its `settle` constant, and say in its doc comment and in "Fixtures" of `crates/wolf-macos/Tests/WolfMacOSTests/README.md` that a wait for a frame or a slot can return before the present it brings, so a test that acts on the page settles first. It would have saved round trip 1, $3.46, which is a guess. The other private `settle` helpers named above could then call it.
2. **Let a coder's measured test fix go to the test writer.** In `.claude/skills/regina/flow.yaml` and `.claude/skills/regina/agents/coder.md`, give a rejection whose fix is a test edit the coder measured, as `coder-1`'s settle was here, a route to the test writer with the coder's report, skipping the architect. Plan 2 adopted `coder-1`'s fix here, as plan 2 of [in-place-rest-8](in-place-rest-8.md) copied its coder's edit, so it would have saved `architect-2`, $1.81 here and $1.20 there. It extends that report's recommendation 1 from a replaced falsifier to a test fix.
3. **Let the Neovim probe print a request's answer before its drain (review 1, note 2).** Add an option to `tools/nvim-probe.sh` and `tools/nvim-probe.lua`, documented in `tools/README.md`, that prints each request's answer when it arrives, then rewrite M3's command in `notes/crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md`, "The page's view", to use it. `architect-1` had to copy and patch the probe to measure M3, and the note cites a file no reader has.
4. **Correct the spec's size clause in the GNOME forwarding task (review 1, note 4).** For whoever writes that task's file: it opens `specs/edit-in-place.md`, "The slice", so have it say the front-end asks after a change of the pane's size that sends no resize, which is what `askPageGrid` does. GNOME's port will otherwise follow the narrower sentence.
5. **Decide whether `pageViews` is dropped with the page's kind (review 1, note 1).** For the next macOS task of this request: run review 1 §7's optional check, scrolled to a tall block's middle then `:Preview` and `:Edit`, and if rows stay empty, clear `pageViews[win]` where `syncPreviewWebViews` clears `pageGridSizes` and `pageShapesAsked`.
6. **Make room before the remaining tasks write.** [in-place-rest-8](in-place-rest-8.md) recommendation 3, moving the plan note's "Measurements" out, came up again with 917 bytes left; add to it a cut of `crates/wolf-macos/Tests/WolfMacOSTests/README.md`, 14 bytes under its target, which the macOS tasks for Visual mode, the projection and clicks each add coverage to.
7. **Fail a changed doc-comment line over 100 columns.** [edit-in-place-11](edit-in-place-11.md) recommendation 6 came up again, here for Swift; a rule over the diff against `WOLF_GATES_BASE` in `tools/doc-lint` would have caught it at `test-writer-1`'s own doc-lint run and saved the notes pass and a gate run.
8. **Build the shared falsifier driver.** [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again, with two runners written in this task alone. Have it print each edit's hunk against its saved copy, which covers an untracked file and is [edit-in-place-3](edit-in-place-3.md) recommendation 1.

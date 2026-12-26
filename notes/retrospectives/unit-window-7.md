# Retrospective: unit-window w07, macOS presents each frame and sizes the grid in page cells

Last verified at commit `50c1139eed5e0901605e7b8e7134e8032535eb64`.

The task bridged `WolfCoreHandle::in_place_frame` and `FfiInPlaceFrame` in wolf-ffi, dropped `FfiUnit` and `FfiPushedBody::unit_at_line`, and replaced the `WolfKeyMap` seam `PageActivationSeam` with `PagePresentationSeam`. The container now presents each frame on a wake and sizes an edit-in-place pane's grid from the page's `metrics()`. Two plans: `coder-1` rejected plan 1 over one existing test, IP1, and plan 2 changed it. Review 1 approved with one note to the coder, which `coder-3` fixed in the notes pass.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $20.77 | 157   | 43.5    |
| `test-writer-1`      | $6.04  | 76    | 14.3    |
| `coder-1`            | $4.85  | 96    | 23.0    |
| `architect-2`        | $2.13  | 43    | 4.6     |
| `test-writer-2`      | $0.40  | 11    | 1.1     |
| `coder-2`            | $0.68  | 22    | 5.7     |
| `technical-writer-1` | $2.00  | 39    | 2.9     |
| `reviewer-1`         | $5.85  | 71    | 7.7     |
| `coder-3`            | $0.37  | 10    | 3.9     |

The total is $43.09 over about 125 minutes of wall clock. Every gate Regina ran passed on both workers at its first try: implementation 1 and 2, and documentation 1.

## What went well

- **Findings carried in the task instructions landed without a failed step.** Plan 1 §4 put `PagePresentationSeam.swift` into `wolf_key_map`'s `srcs` list, as [edit-in-place-7](edit-in-place-7.md) recommendation 1 asked, and no build failed on it. The WolfMacOS decisions file was split (30,138 to 27,065 bytes, with a new terminal part) and the WolfMacOSTests README cut (14,975 to 14,710) before anything was added, as [edit-in-place-11](edit-in-place-11.md) recommendation 8 asked (measured: `technical-writer-1`'s byte table).
- **Premises fail loudly.** Every premise in the kept and new edit-in-place tests is an `XCTFail("premise: …")`, as [edit-in-place-11](edit-in-place-11.md) recommendation 7 asked (review 1 §3).
- **`tools/plan-diff.sh` made the documentation step cheap.** `coder-1` and `technical-writer-1` applied plan 1's drafts with `git apply` cleanly, and `technical-writer-1` cost $2.00 and 2.9 minutes for eleven files, its own work being one corrected overstatement and the checks. [unit-window-6](unit-window-6.md) credits the same tool.
- **The globbed Swift test targets wired the new files.** `PagePresentationSeamTests.swift` and `EditInPlaceFrameTests.swift` needed no `BUILD.bazel` edit (`test-writer-1`'s report, review 1 §3). The one wiring was the `wolf_nvim_test` stanza for `crates/wolf-ffi/tests/in_place_frame.rs`, which plan 1 §4 drafted.
- **`tools/nvim-probe.sh --eval` turned a premise into one command.** P4, the pinned Neovim's `guicursor`, is one command a reader can rerun, and it is cited as such in the test.
- **Stubs let the test writer compile before the code existed.** `test-writer-1` built both Swift test targets against throwaway stubs of `PagePresentationSeam` and `in_place_frame`, and ran Linux clippy on a stubbed wolf-ffi, so the coder met no compile error in a test file (measured: `test-writer-1`'s report, `coder-1`'s runs).

## What did not go well

**One existing test contradicted the task, which cost a second plan.** IP1, `EditInPlacePageTests.testThePageHoldsItsBuffersRenderedTextAndAnEdit`, asserted that the whole of `document.body.textContent` holds no `# Probe`. That was true while the slot was empty, and false once the cursor's unit shows raw. Its subject is that the page holds rendered text and an edit reaches it; the absence of raw source anywhere in the body was a detail of the earlier pane. Plan 1 §7 listed `EditInPlacePageTests` among the classes expected green, and `coder-1` found IP1 red on two runs and returned `rejected`.

The round trip added `architect-2`, `test-writer-2` and `coder-2`, $3.21 and about 11 minutes, and IP1 came to read the body with each `.wolf-slot` removed. `architect-1` had read the file (its transcript shows two reads of `EditInPlacePageTests.swift`), and plan 1 §4 swept the tree for behaviour words with a pattern including `no raw source`. IP1's message says "not its raw `# Probe` source line", which that pattern does not match (measured: the pattern run over the landed file finds nothing). Nothing else in the repository marks a test as reading what the slot shows.

**The web-view probe was hand-written again.** P1 to P3, how a `WKWebView` reports its size after a frame change, that `requestAnimationFrame` never fires offscreen, and how `callAsyncJavaScript` returns arrays and `null`, came from scratch `xcrun swiftc` programs. `architect-1` first searched `notes/build-recipes.md` for `WKWebView` and found nothing, then wrote three probe programs, about 5 KB of command text (measured: transcript).

This is the third task to do so after [edit-in-place-10](edit-in-place-10.md) and [unit-window-6](unit-window-6.md). The architect is again about half the task's cost, $20.77 of $43.09; how much of it the probe took is a guess.

**The notes pass fixed a duplicate the coder wrote.** `resetAfterRestart()` cleared the four new maps twice. `coder-1` added the four lines with a `perl` one-liner chained to a second edit, then added them again with the Edit tool after reading the file (measured: transcript); why it redid the first edit is a guess. No lint flags a repeated statement, and `technical-writer-1` saw the duplicate first and passed it to the reviewer. Nothing in the repository invited it, and nothing is recommended.

The pass cost `coder-3` $0.37 and its own macOS gate run, then implementation gate 2 on both workers; the test writer and the technical writer had no note and were not invoked. `check-implementation-notes-last` did not skip: implementation gate 2 ran and passed. No document changed, so the documentation gate did not run again.

**Two small misses cost `coder-1` one command each.** A comma-separated `--test_filter`, which `build.md` already says matches nothing. And `//tools/lint:swift_format_files.fix`, which does not exist: the Rust per-file fixer is `:rustfmt_files.fix` and the Swift one `:swift_format.fix`, and that the asymmetry invited the guess is itself a guess (transcript, `coder-1`'s report).

**Review 1 left two notes for the retrospective, both still open.**

- In `reloadDirtyPreviews`, `crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift`, the skip of a framed edit-in-place window comes after `handle.pushed_body(...)` and after `previewSelections[win] = nil`. So while the newest body leads the frame's, as while typing, each coalesced pass copies the whole body across the bridge for nothing and drops the cached selection that Copy reads (verified at `HEAD`: lines 333, 341 and 353). Moving the skip changes behaviour, so it needs a decision.
- The present from `WolfWindowController.windowDidBecomeKey` and `windowDidResignKey` has no automated test, because the controller's key handlers cannot run offscreen. EF10 drives focus through a wake instead, and the key change is a person's check in the WolfMacOSTests README.

**A recommendation of the previous task was not carried here in full.** [unit-window-6](unit-window-6.md) recommendation 5 asked w07 and w08 to close review 1's three gaps of that task. Plan 1 D3 argues that macOS never reaches the first, the leftover rows, because every present follows a swap to the named body, but no fixture step holds that. The other two, a core case comparing each run's cells with its highlight and a face in `error` counting as loaded, were not in this task's instructions; they remain for whoever writes w08's or a later task file.

## Recommendations

1. **Document the web-view probe in `notes/build-recipes.md`.** This is [edit-in-place-10](edit-in-place-10.md) recommendation 3 and [unit-window-6](unit-window-6.md) recommendation 2, come up a third time. A recipe with the offscreen `WKWebView` program, which loads a page, sets a frame and evaluates through both `evaluateJavaScript` and `callAsyncJavaScript`, would have replaced `architect-1`'s three probe programs and given P1 to P3 a command to cite. w08's GNOME counterpart would want a WebKitGTK recipe beside it.
2. **Give the edit-in-place page tests a shared reading of the rendered text.** IP1's `renderedText`, the body with each `.wolf-slot` removed, is private to `EditInPlacePageTests.swift`. Moving it into `EditInPlaceViewFixture.swift`, and having the WolfMacOSTests README say a page test reads text outside the active range through it, would keep the next change to what the slot shows from meeting another whole-body check. It would have spared this task's $3.21 round trip; w08 meets the same question for GNOME's page tests.
3. **Decide where the reload pass skips a framed window.** Review 1's first note: hoist the skip in `reloadDirtyPreviews` above `pushed_body` and the selection drop, or bridge a `has_frame`-style read so the skip builds no presentation, and decide whether the cached selection survives. It saves a full body's copy across the bridge on each coalesced pass while typing.
4. **Make the window controller's key change testable offscreen.** Review 1's second note: a seam or harness that calls `presentPageFrames()` the way `windowDidBecomeKey` and `windowDidResignKey` do, under an offscreen window, would let EF10 cover the hollow cursor on a key change and take it off the person's checklist.

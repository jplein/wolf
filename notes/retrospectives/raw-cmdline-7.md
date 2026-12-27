# Retrospective: the page logic reads the document through its parts

Last verified at commit `160d70d7a4bc6d1c95db40f5c551eadeca465b2b`.

The task made `ACTIVE_RANGE_SCRIPT` find a range's and the viewport's parts by halves and a point's part from the engine's caret, kept the cell's probe in the key's span, painted `StaticRange`s, and added `call_metrics.rs` with a cost check and a swap check on both engines. It ran in one attempt with one round trip: `test-writer-1` rejected plan 1. Review 1 approved with three minor notes, which the notes pass fixed. Every gate Regina ran exited 0 on both workers, and there was no discrepancy and no resume.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $28.17 | 181   | 90.0    |
| `test-writer-1`      | $9.07  | 112   | 51.0    |
| `architect-2`        | $9.46  | 96    | 27.2    |
| `test-writer-2`      | $1.04  | 22    | 9.0     |
| `coder-1`            | $6.05  | 85    | 47.7    |
| `technical-writer-1` | $5.52  | 77    | 8.6     |
| `reviewer-1`         | $18.54 | 84    | 13.9    |
| `test-writer-3`      | $0.33  | 8     | 0.4     |
| `coder-2`            | $0.46  | 16    | 2.6     |
| `technical-writer-2` | $0.38  | 10    | 1.0     |
| Total                | $79.02 |       |         |

## What went well

- **The coder diff ran on Linux before the coder.** `test-writer-1` decoded plan 1's gzipped coder diff, 19,724 bytes of base64, in each `regina on linux` snapshot and ran every Linux falsifier against it, as the standing rule from [raw-cmdline-2](raw-cmdline-2.md) asks. It found five predictions that differed (DG7d, DG8b, DG8c, DG10b, FX1) and the D19 dispute before `coder-1` started, so the round trip redid no coder work and `coder-1` ran once.
- **The plan-diff tool applied both plans cleanly.** `coder-1` applied plan 1's coder pairs with `tools/plan-diff.sh apply` and plan 2's diff with `tools/plan-diff.sh extract … | git apply`, both exit 0 the first time, and the test writer did the same for its diff.
- **A draft of the page logic could be measured without a build.** `architect-1` ran 45 `tools/webview-probe.sh` calls, and `architect-2` measured the new `past` row (M11) and DG8c's new edit (M12) in a loaded page through the `install.js` step that `notes/edit-in-place-measurements-whole-page.md`, "The scripts", gives. Each of those predictions held on macOS in `coder-1`.
- **The large-file rule held.** No architect, coder or reviewer read `active_range_metrics.rs`, `markdown.rs` or `active_range.rs` in slices: `architect-1` read each file it opened once, against six to eight slices in [raw-cmdline-2](raw-cmdline-2.md) and [raw-cmdline-4](raw-cmdline-4.md).
- **The notes pass was cheap.** Its three invocations cost $1.17 together.

## What did not go well

**Round trip 1: D19 rested on a probe that did not read what the test reads (measured).** Plan 1's D19 read a painted range's pixels from `PreviewViewFixture`'s snapshot, on the instructions' premise that `WKWebView` draws a `StaticRange`'s highlight.

That premise came from a scratch `swiftc` program that registered its highlights from a page script while the page parsed. Plan 2's M10 found that a `WKWebView` snapshot draws no highlight registered after the page loads, of either kind, which is how the app registers its ranges, and `test-writer-1` read 0 of 1,380 magenta pixels in the app's view. Plan 1 marked D19a "unmeasured; TW", so the first run of the test was the test writer's.

- What it cost: `architect-2` and `test-writer-2`, $10.50 and 36 minutes, and the D19 runs, stubs and debug edits in `test-writer-1`, about 5 of its 51 minutes (from the transcript's timestamps). D19 and its helpers, `paintScript`, `snapshot(of:)` and `magentaCount`, were written by `test-writer-1` and deleted by `test-writer-2`.
- What invited it: `tools/webview-probe.sh` can run a script but not read a pixel, as `tools/README.md`, "The web-view probe", lists no snapshot. So the instructions' premise, plan 2's M10 and its `variants.swift` were all scratch programs, though the standing rule "Probes are commands" asks for a command a test can cite. With a snapshot step, plan 1 could have measured D19's premise in one call, as the rule "Probe each falsifier prediction that one probe call can measure" asks.

**Round trip 1, continued: four falsifiers predicted only a narrow or a wrong red (measured).** DG7d's edit read 1.6 to 7% past its bounds on WebKitGTK and 6 to 33% on macOS, and `landing` stayed green, because the layout of a change grows with the parts and hides `apply()`'s search.

Plan 2 answered with a `past` row that isolates the search, read at 8.41 of 2 on Linux. DG8b and DG8c went red at more groups than predicted, and DG10b at the probe's premise rather than at `check`. Nothing in `architect.md` asks that a predicted red clear its bound by a margin, though the coder's rule keeps a green under its bound divided by 1.25.

**The macOS suite ran past Bazel's default timeout inside `coder-1` (measured).** `coder-1`'s first run of the implementation gate failed with `WolfMacOSTests` at `TIMEOUT in 300.0s` and no hang: its cases summed to 299.7 s, about 282 s of them from before the task and about 17 s from the page tests this task adds.

`coder-1` gave the target `timeout = "long"` in `crates/wolf-macos/BUILD.bazel`, and the second run passed at 301.8 s. That cost a gate run of about 30 minutes inside `coder-1`'s 47.7. Nothing in the repository records how near the suite stands to its timeout, so no plan could check it (review 1, retrospective note 6).

**The reviewer's prompt opened at 481,000 tokens (measured).** Of `reviewer-1`'s 519 KB system prompt, about 472 KB is base64 inside the list of commands agents had Regina run, one copy of the gzipped coder diff per `regina on linux` call. That made `reviewer-1` the second dearest invocation, $18.54 for 13.9 minutes, and its context reached 764,000 tokens. This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5 again, which [raw-cmdline-6](raw-cmdline-6.md) recommendation 4 also raised, so it has come up in three tasks of this request.

**The architect drafted on a large context again (measured).** `architect-1` cost $28.17, 36% of the task, in 181 turns over 90 minutes, and its context reached 700,000 tokens. Most of its 159 shell calls drafted and measured the plan: 45 probe calls, 36 plan-diff calls, 42 heredoc'd files. This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 2, raised in [raw-cmdline-5](raw-cmdline-5.md) and [raw-cmdline-6](raw-cmdline-6.md) recommendation 3, and it came up again.

**The test writer could not run the macOS tests it wrote (measured).** D15 and D16 call `wolf_ffi_calls_script` and `wolf_ffi_calls_check`, which the coder diff adds to `crates/wolf-ffi/src/lib.rs` and whose generated bindings the coder regenerates. So `test-writer-1` built the Swift tests against a temporary `TWStubs.swift` and left every macOS falsifier, D15a to D18c, to `coder-1`, whose report spends most of its 661 lines on them. The Linux falsifiers, by contrast, ran in the test writer's snapshot with the coder diff applied.

**Review 1's three notes, and the notes pass (measured).** All three were fixed, and their owners' reports give no note left.

- Note 1, the test writer, $0.33: the doc comment of `measureScript` in `PreviewStylesheetDomTests.swift` said every test measures its page with it, which `test-writer-1`'s own departure, a `prefix` for `assertFixtureHolds`, made false. A claim about every caller invited it (a guess).
- Notes 2 and 3, the coder, $0.46, and the technical writer, $0.38: the same sentence, that a point's part is found by halves, stood in `specs/edit-in-place-page.md` and in `crates/wolf-core/src/markdown/README.md`. Plan 1 drafted both sentences wrong while its own summary had the point's part from the engine's caret, and the README restates the spec's rule rather than linking it, so one error cost two owners.
- The checks: `check-implementation-notes` skipped its gate after `test-writer-3`, since `coder-2`'s turn names `test-writer-notes` with `reason: passed`. `check-implementation-notes-last` ran the implementation gate after `coder-2`, and `check-documentation-notes` the documentation gate after `technical-writer-2`, each exit 0 on both workers.

**`crates/wolf-core/src/markdown/README.md` has 49 bytes left (measured).** `architect-1` cut it from 14,991 to 14,896 bytes to make room for the task's convention, and note 3's fix brought it to 14,951 of its 15,000. This is [raw-cmdline-6](raw-cmdline-6.md) recommendation 10 again: the next task that adds to it pays for a cut first.

## Recommendations

1. **Give `tools/webview-probe.sh` a snapshot step.** A step that takes the view's snapshot after the scripts and prints, for a box the script answers, how many pixels match a colour, on both engines, would have let the orchestrator and `architect-1` measure D19's premise in one call. It would have saved round trip 1's $10.50 and the scratch `swiftc` programs, and put pixel premises under the rule "Probes are commands". Document it in `tools/README.md`, "The web-view probe".
2. **For the person who writes task files: a premise's probe registers what the app registers when the app does.** The instructions' pixel probe set its highlights while the page parsed, where the app sets them from a content world after the load. "A premise's probe reads what the assertion reads" binds the instructions' own appendix too.
3. **A predicted red clears its bound by a margin.** In `.claude/skills/regina/agents/architect.md`, beside the falsifier table's rule: a predicted red that reads within 1.25 times its bound, as DG7d's did, is not a falsifier, and the plan finds an edit or a row that isolates the cost, as plan 2's `past` row did. That would have caught DG7d in plan 1 from `architect-1`'s own macOS readings, which read 6 to 33% past.
4. **Record or split the macOS suite's time.** `WolfMacOSTests` runs at 301.8 s under the gate as one target. Either split it into `swift_test` targets by area, such as the page tests of `PreviewStylesheetDomTests` and `PreviewActiveRangeDomTests` apart, or have `gates.sh` print each test target's time against its timeout, so a plan that adds 17 s of tests can see the room left. Either would have saved `coder-1`'s 30-minute gate run; that a split also runs faster is a guess.
5. **Keep base64 payloads out of the reviewer's prompt.** This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, raised in three tasks: list each `regina on linux` command with its arguments cut, as the log path already holds them. Here it was about 472 KB of a 519 KB prompt.
6. **Shrink what the architect drafts on.** This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 2 again, here at a context of 700,000 tokens and 36% of the task's cost.
7. **Let the README link the spec's rule.** The bullet of `crates/wolf-core/src/markdown/README.md` that starts "No function of the page logic but `swap()` walks the body" restates how each function finds its parts, which `specs/edit-in-place-page.md`, "Active range", owns. Cut it to the convention and a link: that saves review notes 2 and 3's double fix next time the rule changes, and bytes the README needs ([raw-cmdline-6](raw-cmdline-6.md) recommendation 10, again).
8. **Pin one fresh live range per call (review 1, retrospective note 1).** DG8 and D16 see a live range left behind only with a whole-body walk added, since one fresh range per `formOf` call added 5 ms to a swap after a hundred `view()` calls (plan 1's M4). A swap check over many more `view()` calls would pin `keptRange()` alone; how long the check may run is a decision for a person.
9. **Time the best of several swaps in D16 (review 1, retrospective note 2).** One passing macOS run read `paint` 80 ms against a `before` of 45, 1.78 of `SWAP_BOUND`, with `SWAP_RUNS` at 1 in `call_metrics.rs`. Five more runs read 40 to 53 ms, so the outlier could fail a gate where nothing changed.
10. **Give `hit-slot` a falsifier or drop the row (review 1, retrospective note 3).** It read 0.001 ms in both bodies on Linux, at the loop's `MOST_CALLS` cap, and the slot's path never walked the body, so no edit can turn it red.
11. **Make the key check in `reindex()` reachable (review 1, retrospective note 4).** A document's own `</wolf-part>` always leaves a non-part among the body's children, so `authored-part.markdown` falls back whatever `reindex()` does with a part's key, and no falsifier pins `getAttribute('data-wolf-part') === key`. A fixture or a unit test that builds a body of parts with one wrong key would.
12. **Decide `caretRangeFromPoint`'s branch (review 1, retrospective note 5).** "Page rules" says the page logic makes no live `Range` but one it keeps, while "What is under a point" keeps `caretRangeFromPoint`, which hands `hit()` a live range on an engine without `caretPositionFromPoint`. Neither engine takes it (`test-writer-1` read both `"function"`). A person should drop the branch or state the exception in `specs/edit-in-place-page.md`.

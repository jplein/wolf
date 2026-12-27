# Retrospective: the page's view, the slice and the user's acts (in-place-rest task 8)

Last verified at commit `e9b753b640029170d2ba550413d27677db765c8d`.

The task built the core of the edit-in-place plan's step 6. The page logic gained `view()`, which core takes as `InputEvent::PageView` and fuses per window. For an active range taller than the window, core asks Neovim for the slice the viewport covers through `_G.wolf_show_slice`. The refit gained a twelfth scalar, `act`, so `present()` follows the cursor only when the user acted, and core leaves the rows Neovim marks with `<<<` and `@@@` empty.

There was one round trip: `coder-1` rejected plan 1's falsifier AM1b, which gave plan 2. Every gate passed on both workers at its first run, and review 1 approved with two notes to fix, which the notes pass fixed. The nine invocations cost $43.66 (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $18.19 | 157   | 40.5    |
| `test-writer-1`      | $6.09  | 67    | 14.9    |
| `coder-1`            | $8.04  | 114   | 20.1    |
| `architect-2`        | $1.20  | 14    | 1.2     |
| `coder-2`            | $0.66  | 18    | 6.7     |
| `technical-writer-1` | $3.87  | 65    | 5.9     |
| `reviewer-1`         | $4.86  | 58    | 9.1     |
| `test-writer-2`      | $0.35  | 9     | 0.5     |
| `technical-writer-2` | $0.40  | 12    | 0.9     |

## What went well

- **The Neovim probe measured the plan's premises as commands.** `architect-1` measured M1 to M6 with `tools/nvim-probe.sh --ui --wolf` and a scratch `--lua` step in place of the helper, and plan 1 §8 step 10 gave the coder a command that reruns M1 through the real helper. `test-writer-1` measured PR7's focus premise and PR6's `<<<`/`@@@` rows with the same probe, quoting the commands in the module docs. `technical-writer-1` reran step 10's command and the Visual-mode command into `notes/edit-in-place-plan.md` (measured: their reports).
- **The web-view probe found the falsifier's fault in one call.** `coder-1` ran `tools/webview-probe.sh --markdown p.md --js '…performance.now()…'` and read `[78,78,78,78,78]`, which settled why AM1b stayed green. It also gave the WebKitGTK cost of `present()` on Linux (median 5 ms) with plan 1's script unchanged, so no scratch WebKit program was written, unlike [in-place-rest-4](in-place-rest-4.md) and [in-place-rest-6](in-place-rest-6.md).
- **One DOM checker and one fixture list covered both engines.** `slice.markdown` went into wolf-core's `tests/testdata/active-range/*.markdown` glob and wolf-ffi's `ACTIVE_RANGE_FIXTURES`, which `active_range_bridge` compares with the directory, so no `BUILD.bazel` changed. AM1 ran it on WKWebView and AG1 on WebKitGTK with no front-end file touched (review 1 §3). [in-place-rest-7](in-place-rest-7.md) found the globs doing the same.
- **The rejection kept the finished work.** `coder-1` left every file of plan 1 in place, all green on both workers, and measured the replacement edit before it returned. Plan 2 changed one falsifier and no file, and `coder-2` spent most of its 6.7 minutes on the implementation gate, which was owed anyway (measured: its transcript, 04:40 to 04:45 polling the gate). [application-state-1](application-state-1.md) and [preview-dom-1](preview-dom-1.md) record the same.

## What did not go well

**Round trip 1: AM1b's premise was never measured (measured).** Plan 1 §6 made AM1b add `at: performance.now()` to `view()`'s answer, expecting the two calls of one `view` step to differ. WKWebView coarsens `performance.now()` to whole milliseconds, so they did not, and AM1 passed (`coder-1`'s Bazel run). The task's standing rules say "A falsifier's prediction is measured before the plan states it", and `architect-1`'s system prompt says a premise a test rests on "is measured, or marked unmeasured".

The clock's resolution was in `architect-1`'s own M7 output, where every median, p90 and maximum is a whole number (measured: its transcript). Nothing in the repository said it: at the landed commit `git grep -i coarsen` finds nothing, and the `webview-probe.sh` section of `tools/README.md` gives no timer resolution. `notes/edit-in-place-plan.md` "Presenting a screenful" records 3 ms medians from that clock without saying they are whole milliseconds.

**The coder's definition turned a measured one-token fix into a round trip.** `coder-1` had the replacement edit, `at: Math.random()`, measured red with the checksums restored. Its definition forbids "an edit of your own put in its place", so it returned `rejected`, and plan 2 copied its edit verbatim. The round cost `architect-2` $1.20 and the part of `coder-2` that reran the same red, about three minutes of wall clock (measured: transcript times 04:38 to 04:40).

A green falsifier cost a plan in [preview-dom-1](preview-dom-1.md) and [application-state-6](application-state-6.md) too, while in [application-state-7](application-state-7.md) review 1 accepted a coder's own replacing edit.

**A hand-written falsifier runner, again.** `coder-1` wrote its own `run.sh` (call 85), which checksums, replaces one line, runs the test, restores and reruns, and drove all 20 reds through it in five minutes. Its report adds that the Linux runs had to wait for the macOS reds, since `regina on linux` would have snapshotted a falsified file. This is [in-place-rest-3](in-place-rest-3.md) recommendation 5, the shared falsifier driver, come up again; the serialised Linux runs are new, and what they cost is a guess.

**The plan note and two READMEs are at their limits (measured: file sizes at `HEAD`).** `notes/edit-in-place-plan.md` is 48,991 bytes, 1,009 under the 50,000 that `markdown_size_check.sh` fails on growth, and `technical-writer-1` cut two passages to land under plan 1's 49,000 ceiling. `crates/wolf-core/tests/README.md` is 14,963 bytes against the 15,000 target, and `runtime/nvim/README.md` 14,631. The request's remaining tasks, the front-ends' forwarding, the scroll commands, Visual mode, the projection and clicks, each add measurements and an "Order" line to that note.

**The architect still could not measure WebKitGTK.** Plan 1 measured `present()` on WKWebView only and left the Linux figure to `coder-1`, which read a median of 5 ms and a maximum of 8 ms against an 8.3 ms threshold. It cost nothing here, since the median decided. `architect-1`'s system prompt names no `webview-probe` (0 hits), so [in-place-rest-4](in-place-rest-4.md) recommendation 1 came up again.

**Two slips in plan 1 that cost nothing.** It named `PageView`'s fields without `pub` while D10 had the tests build views with them, and `test-writer-1` and `coder-1` each assumed `pub` until plan 2 §2 confirmed it. Its fixture note said the last present composes act 3 where its own rule gives 2 (`test-writer-1`'s report). Nothing in the repository invited either.

**The notes pass.** Review 1's two notes to fix cost $0.75, and both were fixed:

- **Test writer, $0.35.** W17's failure message printed the current frame's rows as "the code block's" rows. Nothing in the repository invited it.
- **Technical writer, $0.40.** The decisions note's "The slice request" claimed the frame the pump reads "has seen the keys sent ahead of the view", which `nvim_input`'s answer before Neovim runs the keys makes false. Before this task no note or spec said when `nvim_input` answers, and plan 1 D4 named only keys in the same batch; that this invited the claim is a guess. The fixed paragraph now says it.
- **Coder, $0.** No note.

`test-writer-2` handed off to the technical writer, so no coder ran in the pass. The check before the technical writer did not skip its gate: the implementation gate's second run, about five minutes for a changed format argument, exited 0 on both workers. `check-documentation-notes` did not skip its gate either: the documentation gate's second run exited 0 on both workers.

**Review 1's notes for the retrospective** are recommendations 5 to 8 below. Its note 1 also describes a user-visible consequence of the task's own rule (review 1 §2): with `scrolloff` 0, a cursor on the window's first or last row while rows lie beyond it sits on an empty row, showing only its glyph, until each front-end forwards the view.

## Recommendations

1. **Let the coder carry a measured replacement falsifier.** In `.claude/skills/regina/agents/coder.md`, where a plan's falsifier edit leaves its test green, allow the coder to replace the same line with an edit of its own. It would record the plan's green run, its own red and the checksums under the plan's ID, say so in the report and return `passed`, for the reviewer to judge. Plan 2 copied `coder-1`'s edit verbatim, so this would have saved `architect-2` and a coder restart, about $1.50 (a guess at `coder-2`'s share).
2. **Record WKWebView's timer resolution.** In the `webview-probe.sh` section of `tools/README.md`, say that `performance.now()` answers whole milliseconds in WKWebView, with `coder-1`'s probe command. In `notes/edit-in-place-plan.md`, "Presenting a screenful", say its WKWebView figures are whole milliseconds. Plan 1's AM1b would have read it, and a later timing below 1 ms would not be read as 0.
3. **Move the plan note's measurements out before the next task adds to it.** Split `notes/edit-in-place-plan.md`'s "Measurements" section into its own note, such as `notes/edit-in-place-measurements.md`, linked from the plan, and cut what fails the two-question test from `crates/wolf-core/tests/README.md` to leave room under 15,000. `technical-writer-1` already cut text to fit, and each remaining step of this request adds measured output to the note.
4. **Build the shared falsifier driver, with a Linux mode.** [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again. What this task adds is the Linux side: a driver that applies an edit inside the `regina on linux` snapshot, not the working tree, would let a coder run Linux suites while the macOS reds run. Naming `tools/webview-probe.sh` in `.claude/skills/regina/agents/architect.md` is [in-place-rest-4](in-place-rest-4.md) recommendation 1, also come up again.
5. **Decide what the marker rule leaves blank (review 1, note 1).** For whoever writes the front-end forwarding tasks: the rule in the task and in `specs/markdown-stylesheet.md` leaves the cursor's own row blank at the window's edges. Review 1 offers three ways out: narrow it to rows Neovim marks (row 0 only while `skipcol > 0`, the last only while its line is cut), present a marker row the cursor is on, or a `scrolloff` of half the overscan. A task must open the spec to choose one.
6. **Pin `view()`'s members (review 1, note 2).** In `Rule::View` in `crates/wolf-core/src/markdown/active_range_metrics.rs`, check that the answer's keys are exactly `frame`, `top` and `height`, so the spec's "It names the range and not its anchor or `act`" has a test. The task that adds r11's or r16's members must then say how the rule treats them.
7. **Measure and test a slice Neovim moves (review 1, note 3).** With the cursor on the first cell of a view that starts inside a wrapped line, Neovim drops `skipcol` to 0. Measure it with `tools/nvim-probe.sh --ui` and add a case beside PR6 in `crates/wolf-core/tests/edit_in_place_presentation.rs`, since PR6's anchor check holds trivially today.
8. **Settle the view's session role (review 1, note 4).** `PageView` takes `input_role`'s `DriverRole::Other`, so a client that does not drive can move the driver's slice and cursor. `specs/sessions.md`, which this task did not open, should decide it before the front-ends send views.

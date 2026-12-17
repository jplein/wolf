# Retrospective: retro-fixes 6, orphan terminal names, GNOME's empty refusals and the macOS restart sheet

Last verified at commit `1a167f64686c1fc7290d46e7007631c085843787`.

The task fixed three defects that the version-restart retrospectives found. macOS orphans are carried as the `FfiAppTab` that launch read, written back whole through the new `wolf_ffi_app_state_add_loaded_tab`. GNOME's `Attach` is split into `LocalAttach` and `RemoteAttach`, so the two empty-reason arms do not exist. A new `RestartPrompt` answers Cancel when the prompt's window closes.

It ran once through: one plan, no rejection, discrepancy or resumed turn, and every gate passed on its first run on both workers. Review 1 approved with one note, which `test-writer-2` fixed. The six invocations cost $27.79:

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $17.45 | 177   | 35.6    |
| `test-writer-1`      | $3.34  | 55    | 6.6     |
| `coder-1`            | $2.08  | 43    | 9.3     |
| `technical-writer-1` | $1.09  | 23    | 1.8     |
| `reviewer-1`         | $3.44  | 64    | 6.1     |
| `test-writer-2`      | $0.39  | 10    | 0.8     |

## What went well

- **Whole diffs in the plan made every later agent cheap.** Plan 1 carried a complete `~~~diff` block for each owner, and `tools/plan-diff.sh extract` applied every block cleanly. `coder-1` made no code edit beyond its block and the regenerated bindings, `technical-writer-1` applied eight Markdown files in 23 turns, and review 1 §1 found all 20 files byte-identical to the plan's result.
- **Offscreen AppKit could be measured before any code was written.** Item 3 asked whether a closed window leaves a `wolf` command waiting. `architect-1` answered that with scratch `swiftc` programs on the macOS worker (plan 1 P1 to P3), then compiled `RestartPrompt.swift` against stubs of `EndSessionSeam.Prompt` and `RestartSeam` and ran all four scenarios (P4). `RestartPromptTests` then drove real AppKit offscreen, and each of RP1a to RP4a went red on its first try (`coder-1`'s report).
- **`build.md` § Reading a crate's source answered a bridge question in four commands.** `architect-1` fetched `swift-bridge-ir` 0.1.59 and read its codegen test to confirm that `fn f(arg: &FfiAppTab)` generates a `FfiAppTabRef` parameter (plan 1 P5). The bindings `coder-1` regenerated matched P5 exactly.
- **The test writer definition's Swift stub guidance gave a green first gate.** `test-writer-1` wrote a temporary `RestartPrompt` stub into `WolfMacOSTests` and got only the expected `.loaded` errors, which no stub could supply. Its Linux clippy ran with the coder's block applied in the snapshot. The first implementation gate passed on both workers.
- **Test wiring was clear.** Plan 1 named the `rust_test` target `orphan_tab.rs` needed, after the rule in `crates/wolf-ffi/tests/README.md`, and both Swift files were picked up by the glob. Review 1 §3 confirmed every new test ran in the gate.

## What did not go well

- **The architect was 63% of the cost again.** `architect-1` spent about 21 minutes reading and probing, then about 14 minutes drafting the diffs in a scratch tree with roughly 65 `perl` and Python replace commands (measured from its transcript's timestamps). Most of the reading was route tracing. It read `AppDelegate.swift` (2,308 lines) in five slices and `coordinator.rs` (2,763 lines) in three reads plus greps. `reviewer-1` then traced `restartSession`, `answerFailure` and `closeGroup` in `AppDelegate.swift` again, in three more slices.
- **An AppKit probe never exited.** `architect-1`'s third probe stayed running. The Bash tool moved it to the background after 120 seconds, and the architect then found its pid and killed it, which cost about two minutes (measured). The later probes spun the main run loop to a deadline and exited by themselves. That the third one hung because it ran the app's own run loop with no way to stop is a guess: the transcript shows the hang, not its cause.
- **The test writer smuggled the coder's diff into the Linux snapshot.** The definition says to add `todo!()` stubs inside the remote command. Plan 1 instead held the coder's whole diff, and the plan file is outside the workspace that `regina on linux` snapshots. So `test-writer-1` wrote the diff to `crates/wolf-ffi/tests/testdata/coder.diff`, a path it may write, applied it in the snapshot and deleted it afterwards. It worked, but if that file had been left behind it would have landed in the test writer's commit.
- **The notes pass existed for one provenance phrase.** Review 1's only note was `RestartPromptTests.swift`'s class doc saying its premises were "measured offscreen on the worker by the plan that added these tests". The notes pass cost `test-writer-2` $0.39, with no coder or technical writer invoked since neither had a note. It also cost a second implementation gate on both workers, about 10 minutes (measured from the log times). `check-implementation-notes-last` did not skip: `gate-implementation-notes-last` ran, and no documentation gate ran in the pass.
- **doc-lint's workflow-reference rule misses this wording.** [Workflow references](../../tools/doc-lint/README.md#workflow-references) matches `from the plan` and `per the plan`, but not `by the plan`. The same wording is already in the tree: `crates/wolf-core/tests/terminal_list.rs:8` and `terminal_show.rs:9` say "measured … by the plan's probes" (measured by `git grep`).
- **Two routes are type-checked only.** This is review 1's note for the retrospective. Neither the macOS wiring from `restartSession` through `RestartPrompt` to `answerFailure`'s `item.answer_refused`, nor GNOME's path from `carry_out_remote` to `land_remote_command`, is reached by a test. Testing either end to end would need a seam that stands in for the session restart or the broker.

## Recommendations

1. **Add `by the plan` to doc-lint's workflow references.** Put it in `tools/doc-lint` and in the list in `tools/doc-lint/README.md#workflow-references`, and in the same change rewrite `terminal_list.rs:8` and `terminal_show.rs:9`. Do not add `the plan's` alone: `window.rs:658` and `app_state_seam.rs` use "the plan" for GNOME's open plans. With the pattern in place, `test-writer-1`'s phrase would have failed its own `doc_lint` run, saving the notes pass: $0.39 and a 10-minute gate on both workers.
2. **Name the attach and restart routes where `grep` finds them.** This is recommendation 4 of [regina-land-version-restart](regina-land-version-restart.md), come up again. In this task, `architect-1` and `reviewer-1` read eight slices of `AppDelegate.swift` between them to trace the restart route.
3. **Say how a test writer applies the plan's coder block in the Linux snapshot.** This extends recommendations 2 and 3 of [regina-land-version-restart](regina-land-version-restart.md). In `.claude/skills/regina/agents/test-writer.md`, where it gives the `todo!()` stub command, add the case where a plan's `coder` block is a whole diff. Either name a scratch path to carry it in, with the rule to delete it before handing off, or have `regina on linux` accept a patch on standard input. Without that, every such task improvises as `test-writer-1` did, and a forgotten file lands in a commit.
4. **Write down how to probe AppKit offscreen.** Add a short paragraph to `notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md`, or wherever P1 to P3 are recorded: a scratch `swiftc` program that spins `RunLoop.main` to a deadline and exits, never `NSApplication.run()`. It would have saved `architect-1` the hung probe, about two minutes. The saving is small, so this ranks last.
5. **Decide whether the restart and remote routes deserve seams.** This is review 1's note for the retrospective, and it is a design decision for a person, not a cleanup edit. A `RestartSeam`-style stand-in for the session restart and the broker would let a test reach both routes end to end.

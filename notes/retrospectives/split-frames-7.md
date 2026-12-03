# Retrospective: move the sidebar and picker views into `WolfMacOS/Sidebar/` and `WolfMacOS/Pickers/`

Last verified at commit `84566bb8a49b4579330e89dea38536cb66611cf6`.

The task moved 15 Swift files, byte-identical, into two new subdirectories of `crates/wolf-macos/Sources/WolfMacOS/`, and their 15 `####` entries whole into two new READMEs. The parent README went from 52,322 to 37,326 bytes, `Sidebar/README.md` is 7,212 and `Pickers/README.md` 9,455, so none gets a `big-file` warning. It carries out [round-3-7](round-3-7.md) recommendation 4.

There was no rejection, discrepancy, resume or failed gate, and no notes pass: review 1 approved with no note for the retrospective. Both gates passed on their first run on both workers.

The five invocations cost $7.73 and about 22 minutes of agent time (measured: their `result` records). `architect-1` cost $4.47 (68 turns, 13 minutes), `reviewer-1` $1.58, `technical-writer-1` $0.73, `coder-1` $0.58 and `test-writer-1` $0.37.

## What went well

- **The recursive globs in `crates/wolf-macos/BUILD.bazel` made the move need no build edit.** `wolf_macos_lib` and `swift_format_srcs` both glob `Sources/WolfMacOS/**/*.swift`, and plan 1 proved with a `bazel query` that the moved files stay in both. [round-3-7](round-3-7.md) recommendation 4 had said to add a glob for the new directory, which is not needed; plan 1 measured that instead of following it.
- **`Terminal/README.md` and `Preview/README.md` were a shape to copy.** The task instructions pointed at them for the `## Subdirectories` line, and plan 1 took the H1, lead, module sentence and `## Files` from `Terminal/README.md`. Review 1 §1 checked both new READMEs against that shape and found nothing to argue.
- **The ownership table's bare-heading row again spared a round trip.** A Rust `//!` comment and its verbatim copy in `tools/lint/wolf_gnome_wording_allowlist.txt` link `Sidebar/README.md#searchviewswift`, and `doc-ref` fails at the implementation gate on a README that does not exist. Plan 1 measured that failure (its M2) and had `coder-1` write a three-line skeleton, as [split-frames-6](split-frames-6.md) did.
- **A rehearsal with an entries check made every later step mechanical.** `architect-1` applied the whole change to a `git archive` copy, ran every doc lint with planted faults, and gave the writer a Python check that prints each changed link and any changed text. `coder-1`, `test-writer-1` and `technical-writer-1` each report no departure, and the writer's check printed exactly the 7 planned `LINK` lines (measured: their reports).

## What did not go well

- **The rehearsal is 58% of the cost, as in the last two tasks.** `architect-1` spent $4.47 of $7.73, against $1.68 for the three agents that made the change. [split-frames-5](split-frames-5.md) and [split-frames-6](split-frames-6.md) recorded the same split, and this task had no rework for it to prevent. Its transcript also shows six earlier retrospectives read in one command, then two of them read again; that it bought nothing here is a guess, since no step failed to test it.
- **The task again had to override the ownership table to retarget retrospectives.** `coder-1` edited paths in `notes/retrospectives/round-3-7.md` and `notes/retrospectives/sidebar-toggles-1.md`, which the table in `.claude/skills/regina/README.md` gives to "the retrospective agent, its own task's alone". Plan 1 §3 justifies the edits only by the task instructions. This is [split-frames-6](split-frames-6.md) recommendation 2, come up again and still not carried out.
- **A retrospective keeps a dead path.** `notes/retrospectives/application-state-7.md` names `…/WolfMacOS/SearchView.swift:133`, which no longer exists, because the task exempts line-numbered references. `doc-ref` does not read a backticked path in a note, so nothing will report it (measured: the `doc-ref` row of `tools/doc-lint/README.md`).
- **`crates/wolf-macos/Tests/WolfMacOSTests/README.md` is now 44 bytes under the size warning.** A retargeted link added 8 bytes, leaving it at 49,956 (measured: `technical-writer-1`'s byte table), and plan 1 had to forbid any other edit to it. `crates/wolf-gnome/src/README.md` is over the warning at 52,932. This is [split-frames-6](split-frames-6.md) recommendation 4, come up again for two more files.
- **One lead in the new `Sidebar/README.md` understates its coverage.** It credits `WolfMacOSTests` with `FileTreeView`'s rows and `SearchRows`' decoding only, but `SidebarToolbarTests.swift` also exercises `SidebarContainerView` (review 1 §3). The sentence is true, the plan wrote it, and the review raised no note.

## Recommendations

1. **Add the retrospective-retarget row to the ownership table.** This is [split-frames-6](split-frames-6.md) recommendation 2, needed by this task too: two retrospective edits here rested on a hand-written override in the task instructions. It would spare the next move's instructions and plan that paragraph.
2. **Split `crates/wolf-macos/Tests/WolfMacOSTests/README.md` before its next entry.** At 49,956 bytes, any new test entry crosses 50,000, and the task that adds it will have to plan a split it did not ask for. This extends [split-frames-6](split-frames-6.md) recommendation 4 to this file and to `crates/wolf-gnome/src/README.md`.

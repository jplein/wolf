# Retrospective: the macOS preview theme label, its menu, and Manuscript on the editor's cells

Last verified at commit `a26fa7ae6486710dfb1fd05ed69fa82e215f4d39`.

The task added `PreviewThemeLabel` to `WolfKeyMap`, a theme label and chevron to a preview pane's title strip with an `NSMenu` over a new `pane_set_theme`, and `wolf_ffi_editor_cell_properties`, which puts the editor's cells on a Manuscript page's root. It ran once, in one plan, with no rejection, no failed gate, no discrepancy and no resume. Review 1 approved it with two minor notes, which the notes pass fixed.

The task cost $29.11 over about 1 h 42 min, from 03:26 to 05:08 (measured: the `result` records and the prompt times). The first pass was $28.36: `architect-1` $17.91 (158 turns, 38 min), `test-writer-1` $3.82 (11 min), `coder-1` $1.67 (21 min), `technical-writer-1` $1.19 and `reviewer-1` $3.77. The notes pass was $0.74.

## What went well

- **The plan's diffs were built and checked on a scratch tree, so the coder only applied them.** `architect-1` copied the tree, wrote every draft there through `tools/plan-diff.sh`, and ran `rustfmt_files.fix -- --check`, `xcrun swift-format lint --strict`, prettier and `doc_lint --root` over it (measured: its transcript). Review 1 §1 found `coder-1`'s commit byte-identical to the plan's coder diff, and the first implementation gate passed on both workers. This is most of `architect-1`'s $17.91, which bought a $1.67 coder and no round trip, as in [preview-themes-5](preview-themes-5.md).
- **The `swift_test` globs wired both new Swift test files with no `BUILD.bazel` edit.** `Tests/WolfKeyMapTests/*.swift` and `Tests/WolfMacOSTests/*.swift` picked up `PreviewThemeLabelTests.swift` and `PreviewThemeMenuTests.swift`, and the Rust cases went into targets already wired (measured: review 1 §3 and `test-writer-1`'s report).

## What did not go well

**No round trip.** The task's only rework is the notes pass below.

**The notes pass, owner by owner.**

- **The coder: review 1 note 1, $0.38, 11 turns, 2.1 min. Fixed.** `hit(x:y:)`'s doc in `PreviewThemeLabel.swift` said "in the coordinates of the span's left edge", which reads as relative to `spanLeft`, in wording plan 1's coder diff drafted; nothing in the repository invited it. `coder-2` ran the implementation gate itself, and Regina ran it again on both workers, about 6 more minutes for one doc comment (measured: the prompt and log times). That is [session-d-4](session-d-4.md) recommendation 1, come up again.
- **The technical writer: review 1 note 2, $0.37, 13 turns, 1.1 min. Fixed.** The new decisions part said "With no screen, as on the worker,", which names a Regina worker no reader of the repository can place. The phrase is in plan 1's drafted part (measured: plan 1, line 1119), and `technical-writer-1` applied it as drafted.
- **The test writer had no note and no invocation.** No note was left unfixed.
- **The checks did not skip their gates.** `technical-writer-2`'s sender is `gate-implementation-notes` and this invocation's is `gate-documentation-notes`, both with `reason: zero`, so `check-implementation-notes` and `check-documentation-notes` ran theirs. `check-implementation-notes-last` did not run, since an owner followed the coder.

**"On the worker" is already the repository's idiom for the Regina sandbox.** `crates/wolf-macos/Tests/WolfMacOSTests/README.md` line 34, `TabCloseGateTests.swift` line 38 and `notes/crates-wolf-test-support-decisions.md` line 67 use it so at `HEAD`. That the architect took note 2's phrase from them is a guess; that they remain is measured.

**Three documents the task touched sit at their ceilings, and the task had to cut to fit.** The measurements are from `git show 24726127` and `wc -c` at `HEAD`.

- `crates/wolf-macos/Tests/WolfMacOSTests/README.md` was 14,920 bytes; plan 1 added three edits and cut four sentences to reach 14,886. This is [preview-themes-9](preview-themes-9.md) recommendation 6, come up again.
- `crates/wolf-macos/Sources/WolfMacOS/README.md` went from 13,998 to 14,778 bytes, 222 bytes under the target.
- `notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md` was 30,453 bytes, already over `CLAUDE.md`'s 30 KB, and grew to 30,633. The task put its rationale in a new part, `-decisions-theme-label.md`, rather than splitting the main file.

**The test writer stubbed an API the plan held whole.** Plan 1 carried the complete coder diff, which later applied byte-identical, yet `test-writer-1` wrote two `ZZPlanStubs.swift` files and three Linux `perl` stubs to type-check its tests (measured: `test-writer-1`'s report). Its definition gives only the stub recipe. This is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 4, come up again; what share of the $3.82 the stubs took is a guess.

**Review 1's note for the retrospective: nothing tests that the file name gives way to the label.** No test pins `paintStatusbar`'s use of `PreviewThemeLabel.nameWidth`, so a painter that kept `textWidth` would draw the file name under the label in a narrow pane with every test green. Only the person check on a display would see it. The review says GNOME's port, the next task, will meet the same question.

## Recommendations

1. **Test that a narrow preview strip truncates the file name before the label** (review 1's note). Add a pixel case to `crates/wolf-macos/Tests/WolfMacOSTests/PreviewThemeMenuTests.swift` beside U1: a long file name in a strip narrower than name and label together, checking that no file-name ink falls in the gap before the label's rect. The GNOME task should plan its counterpart in the same way, so that both rest on a test and not on a person's check.
2. **Name the condition, not the sandbox, where the repository says "on the worker".** Rewrite `crates/wolf-macos/Tests/WolfMacOSTests/README.md` line 34, the doc at `TabCloseGateTests.swift` line 38 and `notes/crates-wolf-test-support-decisions.md` line 67 to say what holds there, such as a Seatbelt profile, no screen or `/tmp` on another device. A drafting agent then finds no example to copy, which cost review 1 note 2 and the technical writer's $0.37.
3. **Split `notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md`, which is over 30 KB.** Move its largest topics into parts beside `-decisions-scrollbar.md` and `-decisions-theme-label.md`, and link them from the main file, as `CLAUDE.md` asks. The next macOS task will otherwise grow it again, as this one did by 180 bytes.
4. **Recommendations that came up again, with nothing new to add but this task's evidence.** Trimming `crates/wolf-macos/Tests/WolfMacOSTests/README.md`, [preview-themes-9](preview-themes-9.md) recommendation 6, which plan 1 worked around by cutting four sentences. Type-checking against the plan's coder block instead of stubs, [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 4. A notes pass measured from the commit the last gate passed, [session-d-4](session-d-4.md) recommendation 1, which ran the full implementation gate twice for one doc comment.

# Retrospective: the preview-themes follow-ups, a narrow strip, a session client and the webfonts

Last verified at commit `907506797686921fc6f9d356e59e9d25e382c9d2`.

The task added U4, a macOS pixel case showing that a long file name gives way to the preview theme label. It said in G2's and M1's docs that their theme reloads run on a session client. It made `ia_writer_mono_tree_test` compare the committed iA Writer Mono S webfonts with the pinned archive, and added `## Reading a vendored archive` to `build.md`. It ran once with no rejection, no failed gate, no discrepancy and no resume: `architect-1`, `test-writer-1`, `coder-1`, `technical-writer-1`, `reviewer-1` (approved with one minor note) and `technical-writer-2` for the notes pass.

The task cost $15.40 over about 50 minutes, from 00:11 to 01:01 (measured: the `result` records and the prompt times). `architect-1` was $9.38 (119 turns, 21 min), 61% of it. The rest: `test-writer-1` $1.11, `coder-1` $1.05, `technical-writer-1` $0.80, `reviewer-1` $2.63 and `technical-writer-2` $0.43.

It carried three earlier recommendations: [preview-themes-5](preview-themes-5.md) recommendation 3 (the webfonts), [preview-themes-9](preview-themes-9.md) recommendation 7 (a session client) and the macOS half of [preview-themes-10](preview-themes-10.md) recommendation 1 (a narrow strip).

## What went well

- **A plan drafted and checked on a scratch tree made every later step cheap.** `architect-1` copied the checkout to a scratch tree, applied every block there and ran swift-format `--strict`, rustfmt, prettier, `markdown_check.sh` and `doc_lint --root` on it (measured: its transcript). The test writer, the coder and the technical writer each applied their block with `tools/plan-diff.sh extract` and made no edit beyond it but one invited rewording, for $0.80 to $1.11 each (measured: their reports and `result` records).
- **The plan measured its premises before the code existed.** P1 compared the four committed webfonts with the fetched archive by `cmp`, P3 measured U4's name width with a scratch `swiftc` program, and P5 ran the drafted tree test against a hand-built runfiles tree, red and green. The one premise it left unmeasured, P4 (Bazel staging runfiles paths with spaces), had a named fallback, and `coder-1`'s first run settled it.
- **Extending the existing `sh_test` needed no new wiring.** Checks (f) to (i) went into `ia_writer_mono_tree_test.sh`, so `build.md`'s `//bazel/...` row and the README's bump step 8 stayed true, and review 1 §3 found nothing to wire. This rests on the `sh_test`'s `data` list, which took both filegroups.
- **The falsifiers quoted unique lines and checksummed what they touched.** C-U4, C-W1 and C-W2 each went red with the message the plan predicted, and the plan's procedure of checksumming `MODULE.bazel.lock` across C-W2 worked as written (measured: `coder-1`'s report, which says nothing made the task harder).

## What did not go well

**`architect-1` was the task's largest cost again, for a small change.** The diff is 163 lines, most of them test code and docs, and the plan was 40,055 bytes.

About a quarter of its tool calls traced D2's session path: `cage_command`, `session_ui::attaches_sessions`, `core_start`, `tab_core::start`, `LiveCore` and `wolf_ffi_start_served` (measured: its transcript). That the tests run on a session client was nowhere in a test's doc; G2's and M1's docs now say it. The architect was the largest cost in [preview-themes-11](preview-themes-11.md) and [preview-themes-10](preview-themes-10.md) too. Here no rework followed, so whether a cheaper plan would have cost a round trip is a guess.

**The instructions asked for a GNOME test that already existed.** They asked for U4's counterpart "where the GNOME label's painting is tested", but [preview-themes-11](preview-themes-11.md) had already added TP1 in `crates/wolf-gnome/src/pane_view/paint.rs`, and its "What went well" says so. `architect-1` spent calls confirming TP1 and its falsifier C-TP1a (measured: its transcript).

The cost was small, and nothing in the repository invited it. It is a note for whoever writes task files from [preview-themes-10](preview-themes-10.md) recommendation 1, whose GNOME half was already done.

**The webfont file names are kept in four places.** A webfont's name or path is spelled in the overlay's `webfonts` filegroup in `bazel/ia-writer-mono/extensions.bzl`, in the tree test's `entry` table and glob, in `crates/wolf-core/BUILD.bazel`'s `ia_writer_mono_webfonts`, and in step 6 of `bazel/ia-writer-mono/README.md`. Review 1's note to fix exists because the bump steps did not say the filegroup follows a moved file, and `technical-writer-2` found the test's glob needed naming too (measured: its report). No rework came of it in this task; that a later repin pays for it is a guess.

**The notes pass, owner by owner.** Review 1 left one note to fix, the technical writer's, and handed off to it directly, so the test writer and the coder were not invoked and `check-implementation-notes` and `check-implementation-notes-last` did not run. `technical-writer-2` fixed the note for $0.43 (12 turns), adding a paragraph to step 6 because appending to it put the line at 687 characters. `check-documentation-notes` did not skip: `gate-documentation-notes` ran the documentation gate, which exited 0 on both workers.

**Review 1's note for the retrospective: a caller count in `TabCore.start`'s doc.** `crates/wolf-macos/Sources/WolfMacOS/TabCore.swift` line 178 says `TabCore.start` is the only caller of `wolf_ffi_start_served`, in capitals. It is a count, which `CLAUDE.md` bans, and it is false: `LiveCore.swift` in the tests calls it too, as M1's new paragraph says. It predates this task and is still there at `HEAD`.

## Recommendations

1. **Reword `TabCore.start`'s doc in `crates/wolf-macos/Sources/WolfMacOS/TabCore.swift` without the caller count** (review 1's note for the retrospective). Name what the call makes, an empty tab's core and an unattached folder tab's, and drop the count. This is the same kind of fix as [review-1-5](review-1-5.md) recommendation 8 and [split-frames-8](split-frames-8.md) recommendation 3, come up again; a sweep for "only caller", in any case, in doc comments across `crates/` would settle them together.
2. **Derive the tree test's webfont list from what the filegroup stages.** `ia_writer_mono_tree_test.sh` could pair each `iAWriterMonoS-*.woff2` it finds under `@ia_writer_mono//:webfonts` with its committed copy by a name mapping, and fail when the counts of the two filegroups differ, rather than spelling out each face and the archive's path. A repin that moves a webfont would then edit the overlay and `crates/wolf-core/BUILD.bazel` only, and step 6's new paragraph from `technical-writer-2` could lose its mention of the script.

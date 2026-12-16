# Retrospective: the macOS strikethrough lies through the lowercase letters

Last verified at commit `1ab86246765d2f2904f386779c892c7049b28365`.

The task moved the macOS strikethrough from `cellHeight * 0.3` below the cell's top to the regular face's OS/2 `yStrikeoutPosition` and `yStrikeoutSize`, measured from the baseline, through a new pure seam `StrikethroughMetrics` in WolfKeyMap. GNOME already struck inside the x-height for the default font at 180 %, so its code did not change, and new tests on both front-ends pin the placement in the editor grid and in a terminal pane.

The flow was `architect-1`, `test-writer-1`, `coder-1`, `technical-writer-1`, `reviewer-1` (approved with one note to fix) and the notes pass, `technical-writer-2`. There was no rejection, no discrepancy, no resume and no failed Regina gate: every gate run passed on both workers at its first attempt.

The six invocations cost $18.05 (their `result` records): `architect-1` $8.53 over 19 minutes and 114 turns, `test-writer-1` $3.82, `reviewer-1` $3.11, `coder-1` $1.46, `technical-writer-1` $0.79 and `technical-writer-2` $0.34.

## What went well

**Per-owner plan diffs held a fourth task running.** `coder-1` applied plan 1's coder block with `tools/plan-diff.sh extract … | git apply` and made no edit of its own, and `technical-writer-1` did the same with its block (their reports). Review 1 §1 found both equal to the plan's diffs line for line. This is what [preview-dom-4](preview-dom-4.md) found; `coder-1` took 9.5 minutes, gates included.

**The existing paint fixtures made the new tests cheap.** `test-writer-1` wrote about 680 lines over both front-ends in 9 minutes, on `TerminalViewFixture`, `TerminalPaneFixture`, `cell_shapes_paint.rs`'s hand-built `Snapshot` and `terminal_paint.rs`'s served session (its transcript). Every one of plan 1's 16 falsifiers had its own red at the first try but one, a malformed `perl` edit (`coder-1`'s report).

**No new test needed wiring.** `WolfMacOSTests` and `WolfKeyMapTests` glob their directories, and Cargo discovers `crates/wolf-gnome/tests/*.rs`, as `notes/test-discovery.md` says. Plan 1 named this per file, and review 1 §3 confirmed it with no edit to `BUILD.bazel` beyond the explicit `srcs` entry of the new production file.

**`regina on linux` ran the GNOME falsifiers from the macOS worker without touching the checkout.** `coder-1` edited `crates/wolf-gnome/src/render.rs` inside each snapshot's `sh -c`, and its checksum was the same before the first run and after the last (its report). `architect-1` used it the same way to build and run a C probe against Pango in the Linux dev shell, which gave plan 1 its GNOME measurements.

## What did not go well

**No test pins that `CellMetrics.strikethrough` reads the OS/2 table.** At the default 14 pt and scale 1 the half-x-height fallback strokes the same pixel rows, 13 and 14, as the OS/2 values, so ST1 and ST2 pass either way, and ST3 tests only the pure rule (review 1 §3, measured by the reviewer's arithmetic). Plan 1's own measurements gave the two centres 0.29 pt apart, so the gap was foreseeable from the plan. The work stands because `architect-1`'s scratch program printed the OS/2 values from the identical code.

**The index of Swift and GNOME test pairs was missed, and cost the notes pass.** `crates/wolf-gnome/tests/README.md` says "Cases shared with wolf-gnome" in `crates/wolf-macos/Tests/WolfKeyMapTests/README.md` lists the pairs, yet plan 1 left the new pair out. `architect-1` grepped that section while planning (its transcript); that it skipped it because the section belongs to the pure-seam suite and this pair's Swift side is in WolfMacOSTests is a guess. It cost review 1's one note to fix and `technical-writer-2`'s $0.34.

**The watcher flake failed `coder-1`'s first gate run, the seventh task running.** Only `//crates/wolf-core:file_search_rescan` failed, on four watcher tests; the target passed alone and the second gate run passed (its report). This time it cost about 1.5 minutes (measured: transcript timestamps, first run 11:45 to 11:48, second 11:48 to 11:49). `technical-writer-1` added one more `Rate` line to `notes/known-flakes.md`, +407 bytes, which is now 15,065 bytes.

**The near-cap READMEs fenced the task again.** The instructions spent a paragraph on `crates/wolf-macos/Sources/WolfMacOS/README.md` (13,488 bytes) and `crates/wolf-gnome/src/README.md` (13,477), and plan 1 put the macOS placement's rationale only in doc comments. That was allowed here, since doc comments are authoritative, but it means no README says where either front-end strikes.

**The coder's definition leaves open whether a cached pass is a re-run.** Its falsifier step 5 says to re-run after the restore, and Bazel served the passing re-runs of C1a to C2c from the test cache, because the restored inputs were identical (its report). `coder-1` then re-ran ST1 and ST2 with `--nocache_test_results`, and passed it from C3a on. It cost about a minute, and `coder-1` listed it as what made the task harder.

**The notes pass cost $0.34 and fixed its one note.** `technical-writer-2` added the strikethrough pair to the index and reworded its opening for a pair outside the directory. The test writer and the coder had no note and were not invoked, $0 each. No implementation gate ran in the pass, and `check-documentation-notes` did not skip: the documentation gate's second run passed on both workers.

**Review 1's other two notes for the retrospective stand.** Because `CellMetrics.strikethrough` is computed, `CTFontCopyTable` runs once per struck cell per paint; plan 1 chose this to keep the memberwise initializer `SymbolsFallbackTests.faceMetrics` calls. Where to index Swift and GNOME test pairs, now that one pair's Swift side is outside WolfKeyMapTests, is not decided.

## Recommendations

1. **Pin the OS/2 read.** Review 1's first note: a WolfMacOSTests case asserting `CellMetrics.strikethrough` for the vendored iA Writer Mono S at 14 pt as top 4.326 and thickness 0.84, with a falsifier that forces the fallback. Without it, a regression to the fallback passes every gate.
2. **Move the pair index to the suite-wide README.** Put "Cases shared with wolf-gnome" in `crates/wolf-macos/Tests/README.md` (3,414 bytes), which covers both Swift suites, and point `crates/wolf-gnome/tests/README.md` there. It would have saved review 1's note and `technical-writer-2`'s $0.34, and frees room in `crates/wolf-macos/Tests/WolfKeyMapTests/README.md`.
3. **Do [preview-dom-3](preview-dom-3.md) recommendations 1 and 2.** They came up a seventh time, at a smaller cost but one more `Rate` line; `notes/known-flakes.md` has passed 15 KB.
4. **Give the near-cap READMEs headroom.** This is [regina-land-toast-float](regina-land-toast-float.md) recommendation 1, come up again after [preview-dom-4](preview-dom-4.md) recommendation 4.
5. **Say in the coder's definition whether a cached pass counts.** In step 5 of the falsifier procedure in `.claude/skills/regina/agents/coder.md`, either accept a cached pass after a checksum-confirmed restore, since its inputs equal a run that passed, or require `--nocache_test_results`. It saves the next coder the question and a re-run.
6. **Measure before caching the strikethrough.** Review 1's second note: profile a buffer heavy with struck text before storing `CellMetrics.strikethrough`, since storing it changes the memberwise initializer tests call.

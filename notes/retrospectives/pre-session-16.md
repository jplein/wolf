# Retrospective: pre-session task 16, C11's GNOME `eprintln!` and command-line rows

Last verified at commit `23f89406af9d04c87288f83aa6f317c2420e6aab`.

The task routed every `eprintln!` in `crates/wolf-gnome/src/` through a crate-local `stderr_line!` macro and denied clippy's `print_stderr` and `print_stdout` at both crate roots. It drew the GNOME command line on grid cells through a new pure seam, `cmdline_ui::cmdline_view`, and `render::draw_cmdline_row`, scrolling a long line so its caret stays on the strip.

The task ran straight through: one plan, one invocation of each agent, every gate green on its first run on both workers. Review 1 approved with one note to fix, which the notes pass fixed. The seven invocations cost $19.22, measured from each transcript's `result` record, and `architect-1` was $9.57 of it (108 turns, 25 minutes).

## What went well

- **The Linux `clippy` gate step already covered wolf-gnome, so the check was two attributes.** Plan 1 chose `#![deny(clippy::print_stderr, clippy::print_stdout)]` over a script under `tools/lint/`, which would have needed its own test, fixtures, `BUILD.bazel` and `gates.sh` wiring. Falsifiers G1a, G1b and G1c went red on their first run in `coder-1`, at both the lib and the bin root (its report).
- **The crate had already decided that overlays draw on cells.** `notes/crates-wolf-gnome-src-pane_view-decisions.md` and `cmdline_ui`'s "Widths are cells" gave the toast and the popup `draw_cells`, so plan 1 extended the same seam to the strip instead of designing a caret measure. Every falsifier, V1a to P1b, failed where plan 1 §4 said, with no plan change (`coder-1`'s report, review 1 §4).
- **`cell_text_paint.rs` had the pieces a pixel test needed.** Its `probe_metrics`, `INK_TOLERANCE_PX` and the premise guard `a_pango_run_of_the_line_outgrows_the_toast_box` gave T4 and its premise T4p a pattern to copy. `test-writer-1` wrote both and ran T4p on base code in 5.5 minutes for $1.50.
- **Cargo discovers wolf-gnome's tests.** The crate has no `BUILD.bazel`, so `cmdline_strip.rs` needed no wiring (plan 1 §2, review 1 §3).
- **`build.md`'s "Reading a crate's source" made the gtk4 and glib reads cheap again.** `architect-1` fetched both with `bazel fetch --repo=…` and read their trampolines in about two minutes (measured: transcript timestamps 10:34:43 to 10:36:44), which became plan 1's M1. This came up in [pre-session-15](pre-session-15.md) too: keep that section.

## What did not go well

- **The gap list turned an entry away again.** `notes/crates/wolf-gnome/tests/what-is-still-unproven.md` is 49,993 bytes, 7 under the limit `markdown_size_check.sh` enforces. `technical-writer-1` folded plan 1's new gap into an existing bullet to fit, and review 1 §3's gap, that no test runs `draw_cmdline` on a line wider than the strip, is recorded nowhere (measured: its report, review 1's first retrospective note). This is [pre-session-1](pre-session-1.md) recommendation 4 come up again, after [pre-session-3](pre-session-3.md) and [pre-session-4](pre-session-4.md).
- **The stderr rule was restated in many places, and the plan missed one.** Plan 1 found three non-doc comments to cut and three doc comments to keep, and listed `notes/wolf-gnome/frame-time-instrumentation.md` as staying unchanged. `technical-writer-1` found that note restating the same rationale and made it link `#stderr-writes` instead (its report, review 1 §1). Nothing failed, but a convention restated across comments, doc comments and a note is one a sweep has to hunt for; the task now states it once in `crates/wolf-gnome/src/README.md`.
- **Overlay docs had drifted from `tab_view.rs`, and the code half is still wrong.** `technical-writer-1` corrected "the window's `gtk::Overlay`" to the tab page's in `crates/wolf-gnome/src/pane_view/README.md` and its decisions file.

  The module doc of `crates/wolf-gnome/src/pane_view/cmdline.rs` still says the surfaces are "handed to `app.rs`", and the doc comments of `PaneHandle::toast_widget` and `pum_widget` in `pane_view.rs` say "the app's editor overlay", while `tab_view.rs` adds both to the tab page's overlay. This is review 1's second retrospective note, left alone as out of scope (measured: `git grep` at the commit above).

- **BSD `sed` has no `\b`, and a sweep silently did nothing.** `coder-1`'s first rename, `sed -i '' 's/\beprintln!(/stderr_line!(/g'`, changed no file, and its post-sweep grep caught it before perl did the job (its report). The cost was a command or two. [cleanup-9](cleanup-9.md) met the same trap, and its recommendation 5 added only zsh's `[` to the worker shell notes, which still say nothing of `sed`.
- **The notes pass was one doc sentence.** Review 1's note: `cmdline_columns`' doc still counted "from the strip's left edge", which the scroll makes the line's first cell. Plan 1 §3 dictated that doc's last two lines but not its first, and the coder followed it to the letter (a guess, from plan 1's text).

  Owner by owner: `coder-2` $0.43 (16 turns, 95 seconds), `technical-writer-2` $0.26 (7 turns, no note of its own). `check-implementation-notes` did not skip, so the implementation gate ran again on both workers; `check-documentation-notes` skipped, since `technical-writer-2` changed nothing. Nothing in the repository invited the note.

## Recommendations

1. **Split `notes/crates/wolf-gnome/tests/what-is-still-unproven.md` by subject, then record review 1 §3's gap.** This is [pre-session-1](pre-session-1.md) recommendation 4, itself [split-frames-17](split-frames-17.md) recommendation 7 and [regina-land-gnome-tabs-preview](regina-land-gnome-tabs-preview.md) recommendation 8, come up again with 7 bytes left. After the split, add that no test runs `PaneInner::draw_cmdline` on a line wider than the strip, so nothing shows that the strip's real width reaches `cmdline_view`.
2. **Make the overlay doc comments match `tab_view.rs`.** In `crates/wolf-gnome/src/pane_view/cmdline.rs`'s module doc and the doc comments of `PaneHandle::toast_widget` and `pum_widget` in `crates/wolf-gnome/src/pane_view.rs`, name the tab page's `gtk::Overlay`, as the READMEs now do. This is review 1's second retrospective note; it is a few lines, and the next agent to read those docs would otherwise trust them.
3. **Add BSD `sed`'s missing `\b` to the worker shell notes in Regina's mechanics.** Beside the zsh notes, say that macOS `sed` has no `\b` and no `-i` without an argument, and that `perl -pi -e` works the same on both workers. It would have spared `coder-1` the silent no-op here and in [cleanup-9](cleanup-9.md).

# The projection, its painter and the search colours (in-place-rest-13)

Last verified at commit `539d0f387df9d631d82a52b0c0183b399c81ffcb`.

The task built the first part of step 8 of `notes/edit-in-place-plan.md`. Core gained `wolf_core::markdown::projection`, which maps source ranges to a unit's rendered text and back, and `ACTIVE_RANGE_SCRIPT` gained `paint(s)`, which paints them with the CSS Custom Highlight API, and `swap(html)`. The search highlights take `Search`'s and `CurSearch`'s colours. It cost $71.55 over eight invocations (measured: `result` records), with no review rejection and no failed gate, and a notes pass of two test-doc notes.

## What went well

- **The swap's parse has one source.** The task carried [in-place-rest-7](in-place-rest-7.md) recommendation 1, and it landed: macOS's `__wolfUpdate`, GNOME's `preview_swap_script` and the active-range checker's scenario all call the page logic's `swap(html)` (review 1 §1). AR7, F17a and F17b pin it, each with a recorded red (`coder-1`'s report). A later task that changes the swap edits one place.
- **A conditional premise cost one call per engine.** Plan 3 left U1, whether WebKitGTK answers the two `::highlight()` probes as WKWebView does, to the test writer, as [in-place-rest-4](in-place-rest-4.md) asked. `test-writer-1` ran the plan's `--js` unchanged through `tools/webview-probe.sh` on Linux and read the macOS answers (its report), so the spec diff applied as written.
- **The new fixture needed one line of wiring.** `paint.markdown` fell under the `tests/testdata/active-range/*.markdown` glob, and `ACTIVE_RANGE_FIXTURES` in `crates/wolf-ffi/src/lib.rs` took one entry; both engines' DOM tests enumerate fixtures from it (review 1 §3). This is the same finding as [in-place-rest-12](in-place-rest-12.md)'s; keep the glob.
- **The standing rules kept each gate to one run.** `coder-1` ran the 21 GNOME smokes plan 3 §8 listed, the XCTest filters and clippy on both toolchains before it handed off (its report). `implementation-1` and `documentation-1` then exited 0 on both workers at their first run (measured: the four gate logs).
- **The spec text was checked before the coder saw it.** `architect-3` drafted the spec edits in a scratch copy of the checkout and ran prettier, the markdown checker and `doc_lint --root` over it with a placeholder `projection.rs` (its transcript). `coder-1` applied the diff with `tools/plan-diff.sh extract` unchanged (its report), and the documentation gate passed first time.

## What did not go well

**The org's spend limit cost a whole plan and 32 hours.** `architect-1` ran 141 turns and 37 minutes for $17.08, then stopped on the organisation's monthly spend limit (an `api_error_status` of 429) before it wrote `plan-1.md`, and Regina sent a `discrepancy` (measured: its `result` record). `architect-2` met the same limit on its first turn. The task waited from 07:01 on 21 December to 15:11 on 22 December, when `architect-3` resumed ($18.02, 39 minutes).

- `architect-3` recovered `architect-1`'s probes and draft spec text from its transcript in about eight tool calls, since its scratch tree under another worker's `TMPDIR` was gone (measured: its transcript). It still read every document and source file again, which no record could save.
- Nothing in the repository invited it, and [review-1-8](review-1-8.md) records the same limit. Recommend nothing for it.

**One notes-pass round: a premise named its probe but not its command.** Review 1's two notes to fix were test docs that cited `tools/webview-probe.sh` with no runnable command, against the request's standing rule "A premise a test cites names the probe that measured it and its command". `test-writer-2` fixed both for $0.58 in two minutes, and `implementation-2` then ran on both workers for a doc-comment change (measured: `result` record, gate logs).

- What invited it, measured: `test-writer-1` measured a footnote's paragraph height with `--markdown crates/wolf-core/tests/testdata/active-range/paint.markdown`, then removed the footnote from that fixture (its report). The command could no longer reproduce the reading, so the doc dropped it. `test-writer-2`'s command writes its own document to a scratch directory, which no fixture edit can break.
- The rule lives only in the request's task files. The test writer's definition says to state a premise and have it measured, but not to quote the command (measured: `test-writer-1`'s system prompt). [in-place-rest-1](in-place-rest-1.md) recorded the same rule met in part by its review's first note.

**The unproven note keeps the elided measurement.** Review 1 named it under its notes for the retrospective only, so no owner of the notes pass fixed it. `notes/crates/wolf-gnome/tests/what-is-still-unproven-preview.md` still reads "Measured on macOS with `tools/webview-probe.sh --markdown` over a page holding a reference", with no command. It also says "a definition's label does the same", but `test-writer-2`'s command read the definition's paragraph at 24 px on both engines (its report). That claim rests on the WebKitGTK check's failure alone; whether it is wrong is a guess.

**A footnote in the page fixture broke the baseline grid.** Plan 3 put a footnote reference into `paint.markdown` and predicted a base run that passes, or fails on the image or the link. AG1 failed on every block from the footnote on, 10.66 px off the 24 px grid, because `base.css` has no rule for `sup` (measured: `test-writer-1`'s report). It cost one extra Linux AG1 run, about four minutes, and a departure: the case moved to core as PJ4. Nothing in the repository said that a footnote is off the grid.

**The architect still could not run the web-view probe on Linux.** On Linux `tools/webview-probe.sh` runs `cargo build --locked --workspace --example webview_probe`, which the architect's definition forbids there, so U1 waited for the test writer (plan 3 §3). `architect-3`'s system prompt holds no `webview-probe` (0 hits). It cost nothing here, since both engines agreed. [in-place-rest-4](in-place-rest-4.md) recommendation 1 came up again, after [in-place-rest-7](in-place-rest-7.md) and [in-place-rest-8](in-place-rest-8.md).

**What agents learned stayed in a task's home.** `architect-3` saved that the Linux probe compiles and how to recover an interrupted architect's probes, and `coder-1` that a red script's `AR` variable breaks `cc-rs` builds, as Claude memories. Those live under this task's home directory, which no later task reads (measured: their path).

**Each coder writes its own red driver again.** `coder-1`'s `red` shell function lost request 9, a whole Linux batch, to a variable named `AR`, which the dev shell exports as the archiver, so `libsqlite3-sys` failed to build. Request 14's `perl` pattern missed a row rustfmt had wrapped (its report). Each cost under a minute (measured: command log times). Plan 3's F2d edit also had to be widened, since a binary search puts its cover test in three comparisons. [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again.

**One colour pair touches files in three crates.** The two search groups' four properties went into `PreviewColours`, `preview_colour_properties`, `themes/default.css`, `COLOUR_READINGS` and `PALETTE` in `dom_metrics.rs`, and the `PreviewColours` literals of five test files in two crates and the Swift rows (plan 3 §5). Plan 3 §8 had to order the test writer's base run before the GNOME literals changed, since they stop compiling before the code lands. `markdown_dom_metrics.rs` re-types the tables on purpose, as an independent oracle. It cost no round trip, so recommend nothing.

**Files at their ceiling.** `specs/markdown-stylesheet.md` grew from 42,532 to 48,711 bytes, 1,289 under the size check's 50,000, and r14 and r15 write there next. `notes/edit-in-place-plan.md` holds 49,414, `runtime/nvim/README.md` 14,983, `crates/wolf-core/tests/README.md` 14,925 and `crates/wolf-core/src/markdown/README.md` 14,731 (measured: `wc -c` at `HEAD`). The decisions file passed 30 KB, and `technical-writer-1` split the projection into `notes/crates-wolf-core-src-markdown-decisions-projection.md` (its report). [in-place-rest-9](in-place-rest-9.md) recommendation 6 came up again.

**What review 1 left for later.**

- `specs/architecture.md` says `highlights: HighlightTable` is "the `hl_id` table plus the editor defaults", which omits the `Search` and `CurSearch` ids it now holds. The task opened that spec for one sentence only.
- P16's cleared-`CurSearch` case reads the same if `CurSearch`'s id were never decoded, since id 0 also resolves to `Normal` (§3).
- PJ1 generates footnote labels `1` and `2` only, and no backslash escapes.
- `reapply()`'s repaint has no falsifier, and the F10 reds ran on WebKitGTK alone, so no red shows the macOS run of the paint fixture failing.

**The notes pass, owner by owner.** The test writer fixed both notes for $0.58. The coder and the technical writer had no note and did not run, at $0. `test-writer-2` gave no handoff, so `check-implementation-notes` did not run, and `check-implementation-notes-last` ran its gate as `implementation-2`, which exited 0 on both workers. No `check-documentation-notes` and no documentation gate ran in the pass.

## Recommendations

1. **Put the premise-command rule in the test writer's definition.** In `.claude/skills/regina/agents/test-writer.md`, beside "State any premise about how Neovim, GTK or the compositor behaves", say that the doc quotes the whole command, runnable from the repository root over a file the tree holds or one the command writes itself, and what it printed. It would have saved review 1's two notes, `test-writer-2` and `implementation-2`, and it came up in [in-place-rest-1](in-place-rest-1.md).
2. **Give the unproven note's footnote entry its command.** In `notes/crates/wolf-gnome/tests/what-is-still-unproven-preview.md`, "No DOM fixture holds a footnote", quote the command `markdown_projection.rs`'s module doc now holds, or link it, and measure the definition's label with a command or drop that clause.
3. **Put `sup` on the baseline grid (review 1).** A task of its own adds a rule for `sup` to `base.css` that keeps a footnote reference's and a definition label's line at the grid's height, then adds a footnote to `paint.markdown`. It would have saved `test-writer-1`'s second AG1 run and the PJ4 departure.
4. **Let the architect run the web-view probe on Linux.** [in-place-rest-4](in-place-rest-4.md) recommendation 1 came up again, as in [in-place-rest-7](in-place-rest-7.md) and [in-place-rest-8](in-place-rest-8.md). Also say in the `webview-probe.sh` section of `tools/README.md` that its Linux run builds the `webview_probe` example under `target/`, which `architect-3` had to learn and could only keep in a task-local memory.
5. **Build the shared falsifier driver.** [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again. A driver owned by the tree would fix its own variable names and match an edit against the formatted text, which cost `coder-1` requests 9 and 14.
6. **Make room in the stylesheet spec before r14 writes.** [in-place-rest-9](in-place-rest-9.md) recommendation 6 came up again, with `specs/markdown-stylesheet.md` 1,289 bytes under 50,000 and the next two tasks of the request adding to it.
7. **Complete the snapshot's `highlights` line (review 1).** A task that opens `specs/architecture.md` adds to its `highlights: HighlightTable` bullet that the table also holds the ids `hl_group_set` names for `Search` and `CurSearch`.
8. **Harden the projection's tests (review 1).** Give P16 a cleared `CurSearch` that `Normal`'s colours alone cannot satisfy, add backslash escapes and ten or more footnotes to PJ1's generator, and record one F10 red on WKWebView.

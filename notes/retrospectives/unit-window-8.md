# Retrospective: unit-window w08, GNOME presents each frame and sizes the grid in page cells

Last verified at commit `75a4c89e44d50bc6ea89d51470d9e8f1506ae850`.

The task replaced GNOME's `page_activation.rs` with `page_presentation.rs`, so an edit-in-place page is presented each window's frame and its pane's grid takes the page's `metrics()` answer through a new `wolfPageGrid` handler. Core's `present()` came to drop its rows when it places no slot, the active-range checker gained a `cut` step, and `markdown::unit_at_line` was deleted. One plan, no rejection: review 1 approved with two minor notes, which `test-writer-2` and `technical-writer-2` fixed in the notes pass.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $16.66 | 147   | 32.3    |
| `test-writer-1`      | $9.70  | 100   | 23.9    |
| `coder-1`            | $8.05  | 107   | 36.0    |
| `technical-writer-1` | $3.18  | 64    | 4.7     |
| `reviewer-1`         | $4.85  | 61    | 6.9     |
| `test-writer-2`      | $0.31  | 7     | 0.5     |
| `technical-writer-2` | $0.40  | 11    | 1.1     |

The total is $43.15 over about 123 minutes of wall clock. Every gate Regina ran passed on both workers at its first try: implementation 1 and 2, and documentation 1 and 2.

## What went well

- **The plan listed the Linux smokes and the coder ran them, so the Linux gate passed first time.** Plan 1 §6 named the three new smokes and the six existing ones that read the edit-in-place page, as [unit-window-4](unit-window-4.md) recommendation 1 asked, and `coder-1` ran all nine plus every falsifier on Linux before it handed off (its requests 4, 5 and 15, about 47 and 48 seconds a batch). Implementation gate 1's Linux log is all 0.
- **The page tests could not meet unit-window-7's IP1 problem.** Plan 1 §6 checked that each OCR term of the `edit_in_place_page` smokes lies outside the unit under the cursor, and `technical-writer-1` wrote that rule into `crates/wolf-gnome/tests/smoke_headless/README.md`. Those smokes stayed green with the slot showing raw source (measured: `coder-1`'s request 5). This is the GNOME half of [unit-window-7](unit-window-7.md) recommendation 2, done as a convention instead of a shared helper.
- **Stubs and the base run let the test writer measure before any code existed.** `test-writer-1` put `todo!()` stubs of `page_presentation` into the Linux snapshot alone, ran clippy, then ran FA, FB and FC on the base code (its requests 2 to 5). That run caught the plan's wrong `winnr('l')` (below) before the coder started, and `coder-1` met no compile error in a test file.
- **Cargo and `exit_bands!` wired the new tests with no `BUILD.bazel` edit.** `tests/page_presentation.rs` is a Cargo test target by being there, and `smoke_headless/main.rs` took the new module and its exit bands, which the macro's overlap guard checks (review 1 §3).
- **`tools/plan-diff.sh` applied the spec diff cleanly**, as in [unit-window-6](unit-window-6.md) and [unit-window-7](unit-window-7.md) (`coder-1`'s report). `specs/architecture.md` ended at 47,667 bytes, so the instructions' cut-first rule was not needed.
- **`notes/known-flakes.md` turned a red macOS gate into a two-minute rerun.** `coder-1` matched its first run's failures to the `session_server` and `file_search_rescan` entries by signature and reran it (measured: transcript timestamps, the first run about 4.5 minutes, the second about 1.7).

## What did not go well

**No round trip.** No agent rejected, no gate Regina ran failed, and there was no discrepancy or resume. What follows are the notes pass, a fact the plan gave unmeasured, and small misses.

**The notes pass fixed a task-relative phrase in a test doc again.** Review 1's note 1: FA's premise in `edit_in_place_frames.rs` said it was measured "on the base code, which hid the cursor's unit behind a slot of editor cells", which is history. The instructions carried [unit-window-3](unit-window-3.md)'s rule against naming a plan, review or task, but "base code" names none, and doc-lint's `history-word` and `workflow-ref` lists hold neither phrase (`tools/doc-lint/README.md`). It cost `test-writer-2` $0.31 and implementation gate 2 on both workers, about 5.5 minutes for a `///` change.

**Two task-relative premises landed.** FB's premise in the same file still reads "Measured on the base code" and "the same base run's band read it" (lines 956 and 961 at `HEAD`). `test-writer-2` saw line 956 and left it, since the review named no note there (its report). The instructions also asked that "a premise a test cites names the probe that measured it and its command", and neither FA's nor FB's measured premise names a command.

**Review 1's other note was a missing `[why]` link.** Note 2: the new bullet in `crates/wolf-gnome/src/preview/README.md` saying a framed page takes only the body a frame names was the file's one decision bullet with no link to its rationale. `technical-writer-2` added it for $0.40, and documentation gate 2 ran for it. Nothing checks that a README decision links its decisions-file heading; this is a convention a reviewer enforces, and nothing is recommended.

**The notes pass, owner by owner.** `test-writer-2` $0.31 for note 1; the coder had no note and was not invoked; `technical-writer-2` $0.40 for note 2, $0.71 in all. Neither `check-implementation-notes` nor `check-documentation-notes` skipped its gate: `technical-writer-2`'s turn came from `gate-implementation-notes` and this one from `gate-documentation-notes`, both exit 0 on both workers.

**Plan 1 named a window by `winnr('l')` without measuring it.** FB was to read the preview's window as `win_getid(winnr('l'))`, but `test-writer-1`'s base run showed it names the source window: Neovim sees no window to its right while the preview stands right of it on screen. That cost one more Linux smoke run, about 47 seconds, and a rewrite to find the window by its buffer's name. `specs/architecture.md` decision 7 already says the front-end owns the split layout under `ext_multigrid`, so nothing in the repository invited the guess, and nothing is recommended.

**The coder tried to repeat a red the test writer had measured.** Plan 1 §7 asked `coder-1` to "show the new tests red before the code exists". Its request 14 tried `git checkout` of the landed commit in the Linux snapshot and failed with `fatal: unable to read tree`, because the snapshot holds no git history; it then cited `test-writer-1`'s base runs (its report). One command lost; the coder definition says what a snapshot leaves out, but not that it has no history.

**The architect was again the largest share**, $16.66 of $43.15, after $19.86 in [unit-window-6](unit-window-6.md) and $20.77 in [unit-window-7](unit-window-7.md). Its transcript is 135 shell reads, mostly `sed` slices of `pane_view.rs` (1,811 lines), `pane_view/preview.rs` (1,410) and `active_range_metrics.rs` (1,596); no web-view probe was written this time. That file size drives the cost is a guess.

**The `session_server` bundle-copy flake failed a coder's gate run a fourth time.** `coder-1`'s first macOS run failed `a_bundled_server_runs_from_a_copy_that_outlives_its_replaced_bundle` at `session_server.rs:861`, with `file_search_rescan`'s watcher cases `FLAKY` beside it. That is [edit-in-place-2](edit-in-place-2.md) recommendation 4 and [unit-window-6](unit-window-6.md) recommendation 3, come up again, after the same hit in [unit-window-4](unit-window-4.md).

## Recommendations

1. **Add `base code` and `base run` to doc-lint's `workflow-ref` patterns.** List them in `tools/doc-lint/README.md`'s "Workflow references" and in doc-lint's pattern table, beside [unit-window-3](unit-window-3.md) recommendation 2's "plan N" and "review N", which is still open. `test-writer-1`'s own doc-lint run would have failed FA's and FB's premises, saving review 1's note 1, `test-writer-2` and implementation gate 2, and the two phrases that landed. The test writer would then cite a probe's command, as the instructions asked.
2. **Rewrite FB's premises in `edit_in_place_frames.rs`.** A later task touching the file replaces "Measured on the base code" and "the same base run's band read it" with what was measured and the smoke command that measures it, as FA's premise was fixed in the notes pass.
3. **Cover the grid ask after a root-style change.** Review 1's first note for the retrospective: removing `apply_preview_frame`'s `ASK_GRID_JS` turns nothing red. A `:WolfFullWidth` step in FA asserting the grid takes the wider page's answer, with a falsifier that drops the ask, would cover the instructions' "again when … the buffer's full-width flag … changes".
4. **Measure whether WebKitGTK reports a superseded load's finish.** Review 1's second note: `full_load_pending` (plan 1 D4) has no observable and no test, and the plan chose a bool over a count because this is unmeasured. A smoke that starts a second full load before the first finishes and logs each finish would settle it.
5. **Smoke an edit-in-place pane through the launch restore.** Review 1's third note: such a pane's readiness waits on the page's answer when no native size was requested first, since `ready_seam::grid_settled(None, …)` is false. Whether the restored view applies at the native size or the page's is unmeasured.
6. **Say in `.claude/skills/regina/agents/coder.md` that a `regina on linux` snapshot holds no git history.** One sentence beside "what git ignores left out" would have spared `coder-1`'s request 14, and points the coder at the test writer's base runs for a red before the code.

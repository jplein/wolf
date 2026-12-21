# Retrospective: GNOME forwards the edit-in-place page's view, with a restore smoke (in-place-rest task 10)

Last verified at commit `4ae83eaf8df7b0fb6bc63913a2e8aa8d0ef07abf`.

The GNOME front-end asks an edit-in-place page for its `view()` when the page reports a scroll, after each present and when the page's grid answer sends no resize, and hands the answer to core as `InputEvent::PageView`. `page_presentation::ViewAsks` keeps one ask out and drops a repeat. A test-only `app.` action, `smoke-page-script`, armed by `WOLF_SMOKE_PAGE_SCRIPT`, lets a smoke run a script in the page, and the new `smoke_headless/edit_in_place_view.rs` holds the scroll scenario and the launch-restore scenario that `unit-window-8.md` recommendation 5 asked for.

There was one round trip: `coder-1` rejected a premise of scenario A, which gave plan 2. Every gate passed on both workers at its first run, and review 1 approved with no note to fix, so no notes pass ran and no `check-*-notes` state ran. The eight invocations cost $37.04 (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $16.43 | 138   | 36.7    |
| `test-writer-1`      | $6.27  | 77    | 14.1    |
| `coder-1`            | $2.13  | 34    | 14.6    |
| `architect-2`        | $2.16  | 29    | 4.7     |
| `test-writer-2`      | $0.46  | 12    | 0.8     |
| `coder-2`            | $1.54  | 33    | 11.7    |
| `technical-writer-1` | $3.38  | 68    | 5.8     |
| `reviewer-1`         | $4.67  | 60    | 6.4     |

## What went well

- **A diff nobody could compile applied and built first time.** `architect-1` may not compile on Linux, where alone wolf-gnome builds, yet plan 1's coder diff over five files applied with `tools/plan-diff.sh extract … | git apply` and passed `cargo clippy --workspace --all-targets -- -D warnings` at `coder-1` (its report). The architect had checked it in a scratch copy with `rustfmt_files.fix -- --check` and `doc_lint --root` (its transcript). Plan 2's test-writer diff, by the same route, cost `test-writer-2` $0.46.
- **The web-view probe settled a WebKitGTK premise in one call.** Plan 1 left W1, whether `scrollTo` fires `scroll` under `cage`, conditional and gave it to the test writer, as `in-place-rest-4.md` asked. `test-writer-1` ran `tools/webview-probe.sh` on Linux and read `[500,1,2]`, against macOS's `[500,0,1]`, so the scripts dispatch no event of their own; the module doc quotes the command.
- **A test-only hook had a template.** `smoke-page-script` copies the shape of `smoke-move-tab`: an env variable in `coordinator.rs`, an install in `app.rs`, and `gdbus` over the cage's bus as `tab_move.rs` drives it (plan 1 D5). Review 1 found no defect in it.
- **Shared smoke helpers were reused, not copied.** `test-writer-1` made `FrLog`, `parse_fr_line`, `FR_HELPERS`, `FR_TOLERANCE_PX`, `TM_APP_ID` and `TM_APP_PATH` `pub(crate)` as plan 1 §3 asked, and `tools/lint/shared_helpers_check.sh` passed (its report). Review 1 §1 found every changed line in `edit_in_place_frames.rs` and `tab_move.rs` differs by `pub(crate)` alone.
- **The task's conditional fix was decided before any code.** Scenario B reads only the active-range log and readbacks (plan 1 D7), so `test-writer-1` ran it on the landed code and it passed, with the restored view at the page's grid size. The task's "fix the order" needed no design.
- **The rule to run GNOME smokes on Linux before the gate held.** `coder-1` ran the eight existing edit-in-place smokes and both new scenarios on Linux, and the implementation gate, whose Linux `test` step runs the new smokes under nextest, passed at its first run (review 1 §7).

## What did not go well

**The round trip: a fixture's geometry came from macOS unmeasured.** Plan 1 took `sldoc.md` and its fitting unit, `After paragraph 23.` on line 170, from macOS's `EditInPlaceScrollTests.lines`. Under `cage` the `fit` script's target for that unit was 3584 px, past the page's maximum `scrollY` of 3511, so the scroll clamped and SL5's premise failed on every run (measured: `coder-1`'s R8 reading, `{slot top 61, scrollY 3511}`, on eight runs). Review 1's third note says the same.

- It cost `architect-2`, `test-writer-2` and `coder-2`, $4.16 and 17.2 minutes, and `coder-2` re-recorded seven of `coder-1`'s falsifier reds, whose runs all failed on that premise whatever the edit (plan 2 §4).
- No step before the coder could reach R8 (measured: plan 1 §6 predicted, and `test-writer-1`'s base run showed, that scenario A stops at its first page script with exit 16, since the action is coder code).
- The base run did read R1's premises from the active-range log, but `PAGE_READING_JS` in `crates/wolf-gnome/src/preview/page_presentation.rs` answers `scroll`, `viewport` and each unit's `tops` and no document height, so no maximum scroll could be computed from it (measured: the script's fields). `architect-2` worked the maximum out only from `coder-1`'s clamped reading.
- `architect-1` could not run the web-view probe on Linux: the workspace holds no built `webview_probe` and its definition forbids compiling there (plan 1 §1). [in-place-rest-4](in-place-rest-4.md) recommendation 1 came up again. Whether the probe would have caught this is a guess, since its viewport is not the pane's 537 px.

**The architect restated the coder's fix.** `coder-1`'s rejection proposed `SL_FIT_LINE = 144` with its arithmetic; plan 2 adopted it and added one premise clause, `scrolled_to("R8")`, for $2.16. [in-place-rest-9](in-place-rest-9.md) recommendation 2, a route from a coder's measured test fix to the test writer, came up again, in the third task running after [in-place-rest-8](in-place-rest-8.md).

**The falsifier runner was written again, twice.** `coder-1` and `coder-2` each applied every edit with a one-match `perl -0pi` and a `grep -nF` inside `regina on linux -- sh -c`, and `coder-2` moved the lines into `env OLD=… NEW=…` to keep Rust out of shell quoting (their reports). Both name the snapshot's missing git history as the reason, which [unit-window-8](unit-window-8.md) recommendation 6 covers. [in-place-rest-3](in-place-rest-3.md) recommendation 5, the shared falsifier driver, came up again.

**The same list of smoke variables lives in two READMEs.** `crates/wolf-gnome/src/README.md` lists the test-only `*_ENV` hooks and `crates/wolf-gnome/README.md` lists the same variables by value. Plan 1 §5 named only the first; `technical-writer-1` found the second, and also the false wheel sentence in `notes/wolf-gnome/present-limitations.md`, which §5 missed too (its report, review 1 §1). Neither cost a round trip.

**Planning is the bulk of the cost.** `architect-1` spent $16.43 of $37.04, 138 turns, writing a compile-ready coder diff and the pure tests without a compiler: it fetched the `javascriptcore6` crate through Bazel to check `Value::is_string`, and read about fifty ranges of source (its transcript). It caused no rework; why it cost this much is a guess, and nothing here recommends a change for it.

**A GNOME limitation rests on a macOS measurement.** The new `<C-e>` sentence in `notes/wolf-gnome/present-limitations.md` links the macOS decisions file's measurement; `technical-writer-1`'s report says it was not measured on GNOME. Review 1 §5 accepted it, since the cause lies in core and the page logic.

**Room is running out.** `notes/edit-in-place-plan.md` is 49,042 bytes, 958 under the size check's limit, and `crates/wolf-gnome/tests/smoke_headless/README.md` is 14,504, 496 under its 15,000 target (review 1 §5). [in-place-rest-9](in-place-rest-9.md) recommendation 6 came up again, and the remaining tasks for Visual mode, the projection and clicks each add GNOME smokes.

**Review 1's other notes.** Its first note: GNOME keeps `view_asks` when a page becomes a preview's, as macOS keeps `pageViews`, so [in-place-rest-9](in-place-rest-9.md) recommendation 5 now spans both front-ends. Its second: scenario B reads the restored page from its last present's log line, which holds only while nothing scrolls a page after its present.

## Recommendations

1. **Put the document's height in the page reading.** Add `document.documentElement.scrollHeight` to `PAGE_READING_JS` in `crates/wolf-gnome/src/preview/page_presentation.rs`, and have a plan that sets a scroll target check it against the base run's height less `viewport`. `test-writer-1`'s base run read R1's premises from that log and would have shown line 170's clamp, saving plan 2, $4.16, which is a guess (review 1, note 3).
2. **Let a coder's measured test fix go to the test writer.** [in-place-rest-9](in-place-rest-9.md) recommendation 2 came up again: plan 2 adopted `coder-1`'s line and arithmetic, and `architect-2` cost $2.16.
3. **Let the architect build the web-view probe on Linux.** [in-place-rest-4](in-place-rest-4.md) recommendation 1 came up again: plan 1 §1 measured no WebKitGTK premise for want of a built `webview_probe`.
4. **Build the shared falsifier driver.** [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again, with two more runners for edits inside the Linux snapshot.
5. **Keep one list of wolf-gnome's smoke variables.** Have `crates/wolf-gnome/README.md` link the test-only hooks bullet of `crates/wolf-gnome/src/README.md` rather than list the variables again. Plan 1 §5 missed the copy, and the next hook would have to find both.
6. **Decide both front-ends' record on a kind change in one task (review 1, note 1).** For whoever writes the macOS task that settles [in-place-rest-9](in-place-rest-9.md) recommendation 5: have it also clear `view_asks` in GNOME's `sync_preview_view` if it clears `pageViews`, or the front-ends drift.
7. **Read the restored page live in scenario B (review 1, note 2).** Arm `WOLF_SMOKE_PAGE_SCRIPT` in `a_restored_edit_in_place_pane_shows_its_cursors_unit_under_cage` and read the page at M2, so SL8 no longer rests on nothing scrolling the page after its present.
8. **Make room before the remaining tasks write.** [in-place-rest-9](in-place-rest-9.md) recommendation 6 came up again; add to it a cut of `crates/wolf-gnome/tests/smoke_headless/README.md`, 496 bytes under its target.

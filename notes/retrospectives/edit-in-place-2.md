# Retrospective: an edit pane's mode and the edit-in-place setting (edit-in-place e02)

Last verified at commit `93703879bcc135a94e38bce2228c1082030e7cdf`.

The task added `SettingsStore` on a `settings` table of `wolf.sqlite`, an edit pane's mode (`EditMode`, published as `PaneBinding::edit_mode`), `toggle_edit_in_place` and the checkmark accessor `is_edit_in_place_active` on `CoreApi` and the Swift bridge, `PROTOCOL_VERSION` 12, four new test targets and the spec text the task named. It took three plans and two reviews: `coder-1` disputed a test, and review 1 rejected for a coverage gap.

Review 2 approved with no notes to fix, so no notes pass ran, and no `check-implementation-notes`, `check-implementation-notes-last` or `check-documentation-notes` step ran. Every gate run passed on both workers: implementation 1 and 2, documentation 1 and 2.

The task cost $40.90 (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes | Round            |
| -------------------- | ------ | ----- | ------- | ---------------- |
| `architect-1`        | $17.16 | 160   | 32.5    | first pass       |
| `test-writer-1`      | $4.59  | 70    | 10.1    | first pass       |
| `coder-1`            | $2.10  | 44    | 14.4    | first pass       |
| `architect-2`        | $1.96  | 43    | 4.1     | `T7-s` dispute   |
| `test-writer-2`      | $0.44  | 13    | 0.9     | `T7-s` dispute   |
| `coder-2`            | $0.92  | 30    | 4.7     | `T7-s` dispute   |
| `technical-writer-1` | $2.60  | 53    | 4.0     | first pass       |
| `reviewer-1`         | $4.60  | 53    | 7.1     | first pass       |
| `architect-3`        | $2.16  | 33    | 5.5     | review 1 finding |
| `test-writer-3`      | $0.51  | 11    | 0.9     | review 1 finding |
| `coder-3`            | $0.72  | 22    | 3.5     | review 1 finding |
| `technical-writer-2` | $0.45  | 10    | 0.8     | review 1 finding |
| `reviewer-2`         | $2.69  | 43    | 3.3     | review 1 finding |

## What went well

- **Per-owner plan diffs applied as written, in every round.** `coder-1` applied plan 1's `coder` diff with `tools/plan-diff.sh extract … | git apply` at exit 0 and made no hand edit to code beyond it (measured: its report and review 1 §1). Plans 2 and 3 carried only a `test-writer` diff, and review 2 found plan 3's identical to the commit, so the two rework rounds' test writers cost $0.44 and $0.51. [edit-in-place-1](edit-in-place-1.md) and [retro-fixes-5-2](retro-fixes-5-2.md) recorded the same; it is worth keeping.
- **The `_through_server` twin convention caught a vacuous test before review.** Every case of `edit_in_place_modes.rs` and `edit_in_place_toggle.rs` is one body generic over `C: CoreApi`, run on a `WolfCore` and on a `SessionClient`, as `notes/crates-wolf-core-tests-decisions.md` asks. Under the `T7` falsifier the in-process `T7` went red and its twin `T7-s` stayed green, which is how `coder-1` found the gap below (measured: `coder-1`'s report).
- **`notes/known-flakes.md` now holds the `session_server` bundle-copy flake** that cost `coder-2` a second gate run. `technical-writer-1` added it with its signature and a cause marked as a guess, so the next coder to meet it can cite it rather than rerun.

## What did not go well

- **`sync_settle` settles nothing in the server, and nothing said so (rework 1, $3.32).** `crates/wolf-core/tests/common/mod.rs`'s `sync_settle` is generic over `CoreApi`, and its doc said it advances the pane model "as a front-end's wakes would". Through a `SessionClient` it only compares the replica's version, and the server runs its core's `sync_panes` only in `Server::on_wake`, so after a request that reaches Neovim in nothing no settle runs. `T7-s`'s negative check therefore could not fail (measured: `coder-1` on Linux, with and without a provoked `redraw!`).
  - The round cost `architect-2`, `test-writer-2` and `coder-2`. Plan 2 added a `wait_for_flush` of `:redraw!` to `T7` and a paragraph to `sync_settle`'s doc. Review 2 lists this under its notes for the retrospective.
- **The fix is a warning, so the next generic negative check can fall into the same gap.** Of the `sync_settle` callers under `crates/*/tests`, only those in the two new edit-in-place files have `_through_server` twins (measured: `git grep 'sync_settle('`). Each future one must read the doc paragraph and remember to provoke a report.
- **The task's Tests bullet was read two ways (rework 2, $6.53).** The task asked for "the checkmark's accessor in each of those states". Plan 1 read the states as the table's rows and the preview, and review 1 as everything the previous bullet names, the drawer and several edit panes included. No test told "the active pane" from "the only pane" (measured: plan 1's `K1`/`K2`, review 1's Finding 1).
  - Plan 1's "Not covered" did not name the two states, so nobody had decided to leave them out. The round cost `architect-3`, `test-writer-3`, `coder-3`, `technical-writer-2` and `reviewer-2`, plus both gates again. The cause is the task file's wording and the plan's mapping of it, not the code.
- **An unrelated macOS flake cost a second full gate run.** `coder-2`'s first run of the implementation gate failed on `session_server`'s `a_bundled_server_runs_from_a_copy_that_outlives_its_replaced_bundle`, which the task does not reach, and passed on the second (measured: `coder-2`'s report). Its cause is still a guess, recorded in `notes/known-flakes.md`, and review 2 lists it among its notes for the retrospective.
- **`architect-1` was 42% of the task's cost.** It ran 147 shell calls, about 70 of them drafting and checking the coder's and the specs' edits in a scratch tree with `tools/plan-diff.sh replace`, and wrote a 79 KB plan (measured: its transcript). That bought a diff that applied cleanly and a cheap `coder-1`, so this is the defined process working, and there is no recommendation for it here. Every later agent read plan 1 in parts, three to four times each; [round-4-4](round-4-4.md)'s finding on plan size comes up again.
- **Two decisions review 1 raised are deferred to e03, and must reach its task file.** Through a `SessionClient`, `is_edit_in_place_active` is a blocking request per call, where its precedent `is_full_width_active` reads the replica. And `SettingsStore::open` is not bridged to Swift, which the macOS empty tab needs. Plan 3's Decision 4 assigned both to e03, and review 2 repeats them under its notes for the retrospective.
- **`coder-1` could not record a disabling edit with `git diff`** while the file was untracked or carried the uncommitted plan diff, and used a diff against a backup (measured: its report). No cost was measured, and nothing is recommended for it.

## Recommendations

1. **Make `sync_settle` drive a settle through a server itself.** In `crates/wolf-core/tests/common/mod.rs`, have `sync_settle` provoke a Neovim report before its loop, as plan 2's `waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || ex_command(&core, "redraw!"))` does in `T7`, and drop that line from `T7` and the doc's warning. A generic negative check would then mean the same on a `WolfCore` and a `SessionClient` without the author knowing the server's wake rule. It would have saved the $3.32 `T7-s` round.
   - That `redraw!` disturbs none of the in-process callers in `pane_model_focus.rs`, `pane_model_zoom.rs`, `pane_model_layout.rs` and `saved_tab.rs` is a guess; check them against the change.
2. **Have the architect map each Tests bullet to cases.** In `.claude/skills/regina/agents/architect.md`, item 4 "Test plan", add: when the task has a Tests section, the plan names, for each of its bullets and for each state a bullet names by reference, as "each of those states", the case IDs that cover it, or lists it under "Not covered" with the reason. Review 1's one finding was such a state, and the round it sent back cost $6.53. A reviewer could then check the mapping rather than rebuild it.
3. **Carry review 2's two e03 notes into e03's task file.** For whoever writes it: e03 should decide whether the menu item validates once per menu opening or the checkmark rides the session state, per `notes/wolf-core/threading.md#which-calls-block`, and should bridge `SettingsStore`'s read and flip to Swift for the macOS empty tab.
4. **Measure the `session_server` bundle-copy flake.** Its entry in `notes/known-flakes.md` guesses that `fingerprint` in `crates/wolf-core/src/bin/wolf/versions.rs` hashes the times of entries that change under the bundle's resources between two servers' starts. A cleanup round could log both fingerprints' inputs on failure and confirm or drop the guess. It cost `coder-2` one full macOS gate run here, and will cost a run in any task that meets it before a fix.

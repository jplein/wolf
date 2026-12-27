# Retrospective: placing an opened file by the active pane's kind (edit-in-place e05)

Last verified at commit `4cfde8119030d4d9c818933151b8c813ff05371e`.

The task replaced the four-item list of `specs/cli-and-file-open.md` §5.2 with a rule the active pane decides: an active editor pane opens the file, an active preview pane previews it through `WolfCore::preview_file` and falls back to a plain open there, and otherwise the old leftmost-editor, leftmost-preview and whole-tab-split order holds. A `wolf --wait` open is never previewed. It ran once through: one plan, no rejection, no dispute, no discrepancy and no retry, and the implementation and documentation gates each passed on their first run on both workers.

Review 1 approved with no notes to fix, so no notes pass ran: `check-implementation-notes`, `check-implementation-notes-last` and `check-documentation-notes` did not run, and no owner was invoked a second time.

The task cost $22.68 (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $11.74 | 127   | 20.5    |
| `test-writer-1`      | $3.84  | 68    | 8.7     |
| `coder-1`            | $2.01  | 45    | 14.9    |
| `technical-writer-1` | $1.30  | 31    | 2.3     |
| `reviewer-1`         | $3.78  | 54    | 5.2     |

## What went well

- **The placement rule is a pure function with a table test.** `choose_pane` in `crates/wolf-core/src/file_open.rs` reads a `TabContent` and answers a `PaneChoice`, and `crates/wolf-core/tests/file_open_pane.rs` checks it row by row with no Neovim. The rule change was 22 lines of `file_open.rs`, and each of the falsifiers T1a to T7a ran its test in about 0.1 s (measured: `coder-1`'s report). Keep `choose_pane` free of IO.
- **Every route that places a file goes through `WolfCore::place_file`.** The front-ends and a session server's unattached `open` and `Call::PlaceFile` all call it, so no front-end code changed and the GNOME and macOS edits were text in test messages only (measured: review 1, section 2, and the diff).
- **`CoreApi` let one body test both routes.** Each live case of the new `file_open_placement.rs` is generic over `C: CoreApi` and runs on `start_panes` and on `start_served_panes`, so the session-server route the task named was tested for no extra test code (measured: the file, and review 1's coverage section).
- **e02's `settle_modes` needed nothing.** The plan found that each route already lands on the right mode rule, and falsifiers C1b to C1e and C3c proved it on the new paths (measured: plan 1's "The mode" decision and `coder-1`'s reds).
- **A plan diff checked in a scratch tree applied cleanly.** `architect-1` drafted the coder's whole diff in a copy of the tree and ran rustfmt and `doc_lint --root` on it; `coder-1` applied it with `tools/plan-diff.sh` and edited nothing by hand, for $2.01 (measured: both transcripts). This is most of why the architect is half the task's cost, and it bought a coder step with no rework.
- **`notes/known-flakes.md` let `coder-1` dismiss the `file_search_rescan` failure at once**, as in [edit-in-place-3](edit-in-place-3.md) and [edit-in-place-4](edit-in-place-4.md).

## What did not go well

- **The task instructions held a false premise.** They say "`wolf FILE:LINE` gives `place_file` a position", but `bin/wolf/` parses no `:LINE` and the `open-file` request carries no position (measured: plan 1's "The line" decision, confirmed by review 1's note 1). `architect-1` spent about four calls establishing it and wrote what a position does for `place_file`'s other callers instead. It is the second false premise in this request's task files, after the `SettingsStore` path of [edit-in-place-3](edit-in-place-3.md).
- **The spec list's item numbers were copied into tests and notes.** Seventeen sites in `file_open_pane.rs`, `split_commands.rs`, GNOME `smoke_headless/file_open.rs`, `OpenRequestFlowTests.swift`, `api.rs` and two notes cited §5.2 as "rule 1" to "rule 4", and replacing the list meant a tree-wide sweep (measured: plan 1's sweep table). About twenty of `architect-1`'s 126 tool calls went to that sweep and to the front-end tests behind it, though some of those also checked that no assertion asserted the replaced rule (counted in its transcript). Every site now names the case instead.
- **The edit-in-place test helpers were copied once more.** [edit-in-place-4](edit-in-place-4.md) recommendation 3 predicted it. Plan 1 dictated `file_open_placement.rs` "modelled on `edit_in_place_modes.rs`", and `test-writer-1` copied `SETTING_LOCK`, `hold_setting`, `set_setting`, `mode_for`, `mode_of`, `in_previews` and `first_pane` byte for byte, and `wait_mode` with another signature (measured: a comparison of the two files). `SETTING_LOCK`, `hold_setting` and `wait_mode` are now in four files, and `preview_source` is in `file_open_placement.rs` and `wolf_wait.rs`.
- **An unrelated macOS flake cost a second whole gate run.** `coder-1`'s first run of the implementation gate failed in `session_daemon`'s `a_daemon_outlives_its_starter_and_a_signal_to_its_process_group`, a `kill` of a process group answering `EPERM`, which passed 8 of 8 runs alone (measured: `coder-1`'s report). Its new `notes/known-flakes.md` entry guesses the cause. In four of this request's five tasks, a coder's own macOS run met an unrelated flake: `session_server` in e02, `close_waiting` in e03, `file_search_rescan` from e03 on, and `session_daemon` here.
- **`coder-1`'s report is 56,757 bytes**, over the 50,000 bytes a reader can take whole, and review 1 read it in parts. It holds 27 falsifiers, each with its command, checksums, disabling diff and verbatim panic. Its scratch helper first saved `git diff` of each edit, which carries the whole uncommitted change, and it rebuilt every diff against the restored copy instead (measured: its "What made the task harder"). That is [edit-in-place-3](edit-in-place-3.md) recommendation 1, which came up again.
- **No front-end test drives a preview placed by `place_file`.** Both of plan 1's "Checks only a person can run" stand, as review 1 lists them: `wolf other.md` with a preview pane active, on each front-end, and `GIT_EDITOR="wolf --wait"` with one active. A session server's unattached `open` with a preview pane active is not driven by a test either, though it reaches the same `core.place_file` (review 1, section 3).

## Recommendations

1. **Cite a spec's list item by what it says, never by its number.** Add a bullet to "Never document" in `CLAUDE.md`: a comment, test message or note names a spec rule by its case or its heading anchor, not "rule 3", since renumbering the list makes every copy false and nothing checks them. Here it cost a seventeen-row sweep in plan 1 and edits in three test suites; the next change to a numbered spec list, such as §5.1's, would need none.
2. **Move the edit-in-place test helpers into `crates/wolf-core/tests/common/mod.rs`.** This is [edit-in-place-4](edit-in-place-4.md) recommendation 3 again, now with a fourth copy: move `SETTING_LOCK` with `hold_setting`, `set_setting`, `mode_for`, `mode_of`, `wait_mode`, `in_previews`, `first_pane` and `preview_source`, and delete the copies in `edit_in_place_modes.rs`, `edit_in_place_saved.rs`, `edit_in_place_toggle.rs`, `file_open_placement.rs` and `wolf_wait.rs`. Do it before e06, so that plans name helpers rather than dictate copies; `shared_helpers` would then fail the next copy.
3. **Check each premise of the remaining task files against the code.** For whoever writes e06 to e11: a sentence that says some route "gives" or "carries" a value, as this task's `wolf FILE:LINE` did, is checked with a `git grep` before the task is handed out. A later request that wants `wolf FILE:LINE` needs `bin/wolf/` to parse it and the `open-file` request to carry it first, as review 1's note 1 says.
4. **Measure the `session_daemon` flake.** In `crates/wolf-core/tests/session_daemon.rs`, when a `kill` of the signal loop fails, record the pid and state of each member of the group before the assertion panics, so that the next hit confirms or drops the zombie-group guess in `notes/known-flakes.md`. It cost a whole macOS gate run here.
5. **Recommendations that came up again, with nothing new to add.** A macOS red recorded against its saved copy, [edit-in-place-3](edit-in-place-3.md) recommendation 1. A measured cause for the `session_server` flake, [edit-in-place-2](edit-in-place-2.md) recommendation 4, belongs with recommendation 4 above.

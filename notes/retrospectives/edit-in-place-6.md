# Retrospective: the page core publishes for an edit-in-place pane (edit-in-place e06)

Last verified at commit `66b7c05721213acd96eee47493f6b0bd849293f3`.

The task made core publish `Snapshot.in_place`, one `InPlaceInfo` per window of an edit pane that edits in place on a named Markdown buffer, and a shared body in `Snapshot.preview_bodies`. Core tells `init.lua` the in-place windows through the new `wolf_set_in_place`, `wolf_windows` gained `filetype` and `in_place`, `wolf_markdown_cursor` gained `win`, and `PROTOCOL_VERSION` went to 14. The change is 34 files, 1,759 lines in and 157 out, in commits `da844447`, `7981a8e0` and `66b7c057`.

It took two plans and one review. `coder-1` disputed a test that pinned the old protocol version, and review 1 approved with one note to fix, which `coder-3` fixed in the notes pass. Every gate run Regina made passed on both workers at its first try: implementation 1 and 2, documentation 1.

The task cost $36.18 (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes | Round           |
| -------------------- | ------ | ----- | ------- | --------------- |
| `architect-1`        | $16.59 | 146   | 28.1    | first           |
| `test-writer-1`      | $4.93  | 66    | 10.1    | first           |
| `coder-1`            | $4.83  | 87    | 20.4    | first           |
| `architect-2`        | $1.32  | 22    | 2.2     | version dispute |
| `test-writer-2`      | $0.38  | 12    | 0.5     | version dispute |
| `coder-2`            | $0.72  | 26    | 5.7     | version dispute |
| `technical-writer-1` | $2.05  | 52    | 3.2     | first           |
| `reviewer-1`         | $4.95  | 68    | 7.3     | first           |
| `coder-3`            | $0.41  | 11    | 4.4     | notes pass      |

The notes pass cost the coder $0.41 for review 1's one note to fix. The test writer and the technical writer had no note and were not invoked, for $0. `check-implementation-notes-last` ran its gate, implementation 2, which passed on both workers; no second documentation gate ran, since the pass changed no Markdown.

## What went well

- **The rejection kept the finished code and its reds.** `coder-1` implemented all of plan 1 and recorded the reds of C1a to C18a before it rejected, and plan 2 kept both, so the dispute round was a one-line test edit and a two-sentence doc edit for $2.42 (measured: plan 2's summary, `coder-2`'s report). [regina-land-gnome-tabs-preview](regina-land-gnome-tabs-preview.md) records the same pattern.
- **The fold is pure, so the entry's rule had headless tests.** `redraw_fold.rs` drives `fold.rs` with hand-built `WindowReport`s, so F1 to F4 pin each condition of the entry with no Neovim, and C14a to C14d showed each condition load-bearing (measured: review 1, section 3).
- **Appending to the `wolf_windows` tuple kept every consumer working.** Consumers read it by index, so the two new elements needed no change to the readers that predate them (plan 1 decision 2; both workers' gates passed).
- **`CoreApi` let one body test both routes again.** Every case of `edit_in_place_page.rs` but I11 runs on `start_panes` and `start_served_panes`, so the task's replica bullet cost no test of its own (measured: review 1, section 3). [edit-in-place-5](edit-in-place-5.md) records the same.
- **`tools/nvim-probe.sh` made the Neovim premises measurable.** `architect-1` measured P-a to P-e with it, such as that `:set filetype` fires only `FileType`, which made C4a's `FileType` event a measured need rather than a guess (measured: plan 1, "Premises, measured").
- **Per-owner plan diffs applied as written.** `coder-1`, `test-writer-2` and `coder-2` applied their blocks with `tools/plan-diff.sh extract … | git apply` at exit 0 (measured: their reports).

## What did not go well

- **Raising `PROTOCOL_VERSION` needs an edit in a test file the plan forgot.** `frozen_messages_are_the_contracts_bytes` in `crates/wolf-core/tests/session_protocol.rs` asserts the version as a literal, while the constant is in `crates/wolf-core/src/session/protocol.rs`. Plan 1 raised the constant and gave the test writer no edit to the pin, and `coder-1` failed on it on both workers and rejected. The round cost `architect-2`, `test-writer-2` and `coder-2`, $2.42 and 8.4 minutes (measured: their `result` records).
- **Nothing pointed from the constant to its pin.** The constant's doc says when to raise it but not that a test pins it, and plan 1's sweep searched wording, not the literal `PROTOCOL_VERSION, 13` (measured: plan 2 decision 1, and the doc at `protocol.rs:34`). `test-writer-1` grepped `frozen` in that file and saw the pin's message line, but changed only what the plan listed (measured: its transcript). This request raised the constant in e02, e03 and e06, each time editing both files (measured: `git log -G` on both).
- **A doc comment over 100 columns passed every gate again.** `coder-1` left `crates/wolf-core/src/preview.rs:6` at 138 columns and `api.rs:923` at 102, and only review 1 found them; the fix cost `coder-3` $0.41 and a second implementation gate on both workers, about 10 minutes (measured: review 1 note 1, the gate log times). Doc comments are exempt from doc-lint's `comment-width` and rustfmt does not wrap them. [regina-land-gnome-tabs-preview](regina-land-gnome-tabs-preview.md) recorded the same finding and made no recommendation.
- **The cursor notification's shape is restated in many places.** Plan 1's two wording sweeps found the tuple `(bufnr, line, char_col)` or "previewed buffer only" in about 30 places: doc comments in `markdown.rs`, `nvim.rs`, `decode.rs`, `fold.rs`, `render.rs`, `preview.rs` and `api.rs`, comments in `init.lua`, `markdown_cursor.rs`, three notes and two specs (measured: plan 1's sweep hit list). Each had to be found, assigned and rewritten. That this drove much of `architect-1`'s 146 turns is a guess; 20 of its 111 Bash calls were `git grep` (measured: its transcript).
- **`Event::MarkdownCursor`'s `win` has no session round-trip case.** Review 1's note 1 for the retrospective: S1 round-trips the new `WindowReport` fields and the `in_place` entry but no `MarkdownCursor` record, so no falsifier guards `win` on the wire. `test-writer-1` named the gap; it could not write a falsifier quoting a `decode.rs` line the coder had yet to write (measured: its report). Plan 1's C17a and C17b covered the other two new fields and not this one.
- **A non-current in-place window's cursor after an edit elsewhere is undecided.** Review 1's note 2, unmeasured: Neovim shifts every window's cursor when lines above it change but fires `CursorMoved` only for the current window, so a second pane's entry may keep a stale line until its next `wolf_windows` report. It matches this task's "keeps the cursor it last had", but e11, which activates the cursor's unit in each pane, may need the shifted value.
- **A plan premise was taken from a coder's guess.** Plan 2 decision 1 says "after a restart the rebound layout can equal the published one", from `coder-1`'s departure, but `check_restart` does not reset `next_id`, so rebound panes take fresh ids (measured: `technical-writer-1`'s report, review 1 note 3). `notes/wolf-core/pane-model.md#a-restart-starts-the-model-over` already says so, so nothing in the repository invited it, and the behaviour is right either way.
- **A fifth copy of the setting-lock helpers.** `edit_in_place_page.rs` defines `SETTING_LOCK`, `hold_setting` and `set_setting` as `edit_in_place_modes.rs`, `edit_in_place_saved.rs`, `edit_in_place_toggle.rs` and `file_open_placement.rs` do (measured: `git grep`). This is [edit-in-place-4](edit-in-place-4.md) recommendation 3 and [edit-in-place-5](edit-in-place-5.md) recommendation 2 come up again.
- **A red recorded by `git diff` again.** `coder-2` found that `git diff` cannot show C19a's edit, which sets `PROTOCOL_VERSION` back to its `HEAD` value, and took the diff against a saved copy (measured: its report). `coder.md` in its system prompt still does not say so: this is [edit-in-place-3](edit-in-place-3.md) recommendation 1 come up again.

## Recommendations

1. **Tie the version pin to the constant.** Either delete the version assertion from `frozen_messages_are_the_contracts_bytes`, whose own message says the frozen bytes do not depend on the version, or add to `PROTOCOL_VERSION`'s doc in `crates/wolf-core/src/session/protocol.rs` that the test pins it, so a plan that raises it gives the test writer that line. Either would have spared the dispute round, $2.42 here; deleting the pin also ends a two-owner edit that every raise needs.
2. **Check doc-comment width in doc-lint.** Give `tools/doc-lint` a rule that flags a Rust or Swift doc-comment line over `MAX_COMMENT_WIDTH`, leaving the two-line limit exempt as now, and say so in `CLAUDE.md`'s "Code comments". It would have caught `preview.rs:6` and `api.rs:923` at the coder's own gate run and spared the notes pass, $0.41 and a second implementation gate, and the 103-column line of [regina-land-gnome-tabs-preview](regina-land-gnome-tabs-preview.md). Check first how many lines the rule finds on `main`.
3. **Let code docs link the notification's shape rather than restate it.** In the doc comments of `markdown.rs`, `nvim.rs`, `decode.rs`, `fold.rs` and `render.rs`, the module doc of `markdown_cursor.rs` and the `init.lua` comments that plan 1's sweep hit, replace the restated tuple and gate with a link to `specs/init-lua-contract.md`'s entry for `wolf_markdown_cursor`. The next change to the notification then edits the spec and the decoder, not about 30 sentences; how much of `architect-1`'s cost it would save is a guess.
4. **Round-trip a `MarkdownCursor` record in S1.** Review 1's note 1: add an `Event::MarkdownCursor` with `win: Some(..)` to `every_server_message_round_trips` in `crates/wolf-core/tests/session_protocol.rs`, with a falsifier of `#[serde(skip)]` on `win`, as C17b is for `WindowReport::in_place`.
5. **Record the non-current cursor question for e11.** Add review 1's note 2 to "Smaller questions" under "Open questions" in `notes/edit-in-place-plan.md`, beside "Autocmd coverage", so that e11's architect meets it before it activates a unit from an entry's cursor. For whoever writes e10 and e11: name it in their task files.
6. **Recommendations that came up again, with nothing new to add.** The edit-in-place helpers in `tests/common/mod.rs`, [edit-in-place-4](edit-in-place-4.md) recommendation 3, now with a fifth copy. A macOS red recorded against its saved copy, [edit-in-place-3](edit-in-place-3.md) recommendation 1.

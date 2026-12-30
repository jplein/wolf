# Retrospective: Edit in Place as a kind of pane (`b01-edit-in-place-command`)

Last verified at commit `5d236fcf2d66352f8396d5a837c2f81c9f51199c`.

Task 6 of the `pane-modes` request: Edit in Place becomes a kind of pane reached by an Edit in Place command, Edit runs from a pane in place, and Toggle Edit in Place, its checkmark, its toast and `SettingsStore` go. The change touched 122 files on all four crates. It took one rejection (`coder-1`, falsifier SP2a), a second plan, and a notes pass of two owners after review 1 approved with four notes, and no gate ever failed. The nine invocations cost $87.75 over about 3 h 40 min of wall time.

| Invocation                        | Cost   | Turns | Minutes |
| --------------------------------- | ------ | ----- | ------- |
| `architect-1`                     | $32.87 | 279   | 52.4    |
| `test-writer-1`                   | $22.95 | 229   | 46.6    |
| `coder-1` (rejected)              | $7.22  | 107   | 50.6    |
| `architect-2`                     | $3.95  | 47    | 9.4     |
| `coder-2`                         | $1.60  | 35    | 7.6     |
| `technical-writer-1`              | $2.56  | 45    | 3.9     |
| `reviewer-1`                      | $15.50 | 91    | 9.9     |
| `coder-3` (notes pass)            | $0.77  | 29    | 13.3    |
| `technical-writer-2` (notes pass) | $0.33  | 11    | 0.9     |

## What went well

- **The compiler was the sweep's check, and it held.** Plan 1 removed `hold_setting`, `set_setting`, `mode_for`, `flip` and `SettingsStore`, so every test site that still used them failed to compile. `test-writer-1`'s first two compiles found only its own slips, and its final sweep grep listed no test file (measured: its report's runs). A removed helper is a cheaper sweep than any grep, so keep the test helpers few and named.
- **`tools/plan-diff.sh` carried 113 KB of drafted code and two pairs blocks without a miss.** `coder-1` applied the coder diff with `git apply` and the pairs with `plan-diff.sh apply`, both cleanly, and edited only the items the plan left to it (measured: its edits were `preview_ui.rs`, the two examples and its own scratch files). `technical-writer-1` applied its block with exit 0 and every size matched plan 1's "after" column, for $2.56.
- **The test writer ran its tests against the coder's draft on Linux.** `test-writer-1` gzipped the coder block into a `regina on linux` snapshot, so every new wolf-core, wolf-ffi and wolf-gnome test passed before `coder-1` started (measured: its report's runs). No coder invocation changed a test.
- **Pure seams made the gate rules cheap to test.** `PaneModeSeam` on macOS and `preview_ui::offers_edit` and `offers_edit_in_place` on GNOME hold the rules as functions of three booleans, so MK1 and GU1 are tables that run in under a second (plan 1, `coder-1`'s runs). Keep that shape for the toolbar tasks 8 and 9, which read the same thing.
- **The implementation gate passed at its first run on both workers**, `implementation-1`, after `coder-1` had run the macOS gate command once itself before any red.

## What did not go well

- **SP2a was a prediction, and a wrong one (measured: `coder-1`'s run).** Plan 1's edit, `#[serde(rename = "EditInPlac")]`, left `every_client_message_round_trips` green, since the test compares `call_name`, a Rust `match`, with `CALL_NAMES`, and a serde rename round-trips. `coder-1` measured `#[serde(skip)]` instead and returned `rejected`. The round trip cost `architect-2` and `coder-2`, $5.55 and 17 minutes.
- **The architect ran no test at all (measured: `architect-1`'s transcript, no `bazel test` or `cargo test` among 266 shell calls).** Every one of plan 1's falsifier rows was marked unmeasured. wolf-core's tests run under Bazel on macOS, so SP2a and the E-series rows could have been run on the architect's scratch tree; whether that fits in its budget is a guess.
- **Twenty falsifier IDs were run, then retired (measured: plan 2's list).** E1a's edit, the default mode, was reused for E3, E4, E5, E6, E8, E9, SM8 and L3, and E7a for L1. Each red landed at `turn_in_place`'s premise "pane … is plain before Edit in Place" in `crates/wolf-core/tests/common/mod.rs`, before its case's subject. `test-writer-1`'s report predicted every one of these and still returned `passed`, and `coder-1` ran them all and called them "red, so none is a dispute".
- **The definitions read that red two ways.** The test writer's definition makes "a failure at another point" than the plan predicts a `rejected`, but `test-writer-1` had not run a falsifier, and `coder-1` treated a red at a helper's premise as a red. A shared helper whose premise asserts the very default an edit breaks will catch every edit to that default first: here that coupling cost one replan.
- **One fact was kept in ten doc comments, and two sweeps missed some (review 1, notes 2 to 4).** Edit's behaviour is stated in `Command::Edit`, `EDIT` in `discriminants.rs`, `case edit` in `CommandSeam.swift`, both `editSource()` docs, `AppShell::edit_source`, `UiAction::EditSource`, `api.rs`, `core_handle.rs` and `nvim.rs` (measured: `coder-3`'s report). Plan 1's sweep searched for the toggle's names and the setting, not for "Navigate from a preview pane", so seven files stayed stale until the notes pass.
- **A `cut -c1-300` hid a hit the writer's grep found (measured: `technical-writer-1`'s transcript).** Its sweep for `edit-in-place setting` over `*.md` printed `crates/wolf-core/tests/README.md:20`, but the match sits past column 300 of that one-line paragraph, and the report says the grep found nothing. Plan 1's pairs had changed "Toggle Edit in Place" on the same line and left the setting. This is [gnome-tabs-preview-8](gnome-tabs-preview-8.md) recommendation 6, come up again, now for a writer's sweep.
- **The task's macOS `validateMenuItem` test was not written, and nobody stopped (review 1 §3).** The instructions ask what `validateMenuItem` answers for the three items over each kind of pane. Plan 1 replaced it with MK1 on the seam and MM2 and IP6 on its inputs without saying the asked test could not be written, and `test-writer-1` did not return `rejected`. `AppDelegate`'s `controllers` is a private `[WolfWindowController]` (measured: `AppDelegate.swift`), so no test can hand it a stand-in.
- **The plan and the reviewer's prompt were large.** Plan 1 is 170,485 bytes, 113,497 of them diff blocks, and `test-writer-1` read it in eight `Read` calls (measured: transcripts). `reviewer-1`'s system prompt is 352,077 bytes, of which about 320,000 are base64 payloads in the list of commands agents had Regina run, and it cost $15.50. That is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, come up again.
- **The test writer's sweep was all by hand.** Plan 1 carried no test-writer diff, and `test-writer-1` edited some 60 files through 61 `python3` and 24 `perl` scripts in 47 minutes, for $22.95 (measured: its transcript). The cause in the tree is measured: 23 start helpers across 19 wolf-core and wolf-ffi test files each get a pane in place their own way, and each moved from `set_setting(true)` to `turn_in_place`.
- **The falsifier driver was written by hand twice more**, by `coder-1` and `coder-2`, and `coder-1`'s restored with `cp -p` once and reused a stale build for one closing run (its report). This is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, come up again.
- **Plan 1 miscounted the smokes.** It listed 25 scenarios in the nine modules where there are 29, and `coder-1` ran all 29 (its report). Nothing was lost, but a count the plan wrote by hand from a `grep -A1` was wrong.

### The notes pass

Review 1 listed four notes to fix, and all four were fixed. The test writer had no note and was not invoked, at $0. `coder-3` fixed notes 2 to 4, doc comments in seven files, for $0.77 in 13.3 minutes, most of it, as a guess, its own run of the macOS gate command. `technical-writer-2` fixed note 1, one clause of `crates/wolf-core/tests/README.md`, for $0.33.

No check skipped its gate. `check-implementation-notes` ran `implementation-2` on both workers for comment-only changes, since `markdown_only.sh` and `comments_only.sh` measure from `refs/regina/integration` and found `crates/wolf-core/BUILD.bazel` changed earlier in the task (measured: the `implementation-2` run's log), and it took about 12 minutes by the file times. `check-documentation-notes` ran `documentation-2` on both workers. This is [pane-modes-5](pane-modes-5.md) recommendation 1, come up again.

What invited the notes is in the findings above: the ten copies of Edit's doc, and the hidden grep hit.

### Notes for the retrospective, review 1

- No test calls `AppDelegate.validateMenuItem` over each kind of pane; recommendation 3 below.
- Removing `hold_setting`'s lock lets the cases of the edit-in-place binaries run concurrently, and D14 kept each `size = "medium"` unmeasured. Both gates were green; a new flake in those binaries should be read with this in mind. Recommendation 6 below.
- The sweeps missed phrasings of the fact; recommendation 2 below.
- macOS's `RefusalSeam.sourceNotEdited` and GNOME's `edit_press` reason say "the active pane is not a preview", which stays true but names one of the two kinds Edit runs from. This is a design choice for a later task; recommendation 7 below.
- The falsifier driver was written by hand again; recommendation 8 below.

## Recommendations

1. **Run a falsifier's red before a plan reuses its edit for another case.** In `.claude/skills/regina/agents/architect.md`, beside the falsifier rules, ask that an edit shared by several rows be traced through each case's shared helpers, and that a row whose helper asserts the edited behaviour as a premise get an edit of its own. In the test writer's and the coder's definitions, say that a red at a shared helper's premise is "a failure at another point", a `rejected`. Plan 2's edits K, E6w, E9r, SM8m, E7n, L1o and I11t are the model; this would have saved `architect-2` and `coder-2`, $5.55.
2. **State Edit's behaviour once and link it.** Have `EDIT` in `crates/wolf-ffi/src/discriminants.rs`, `case edit` in `crates/wolf-macos/Sources/WolfKeyMap/CommandSeam.swift` and `UiAction::EditSource` in `crates/wolf-gnome/src/command_action.rs` link `Command::Edit`'s doc or `specs/pane-model.md#the-edit-in-place-command` in a line, rather than restate it. The same holds for each command those three registries mirror. It would have left review 1 notes 2 and 4 with one site each.
3. **Give `validateMenuItem` a stand-in.** In `crates/wolf-macos/Sources/WolfMacOS/AppDelegate.swift`, have the View menu's gates read a small protocol, the active pane's `isPreviewActive`, `isMarkdownActive` and `activePaneEditsInPlace`, that `WolfWindowController` adopts and a test can supply. Tasks 8 and 9 put the same three reads behind a toolbar, so the same seam would let them test their buttons' enabling too.
4. **Print a matching line around its match, never cut to a width.** This is [gnome-tabs-preview-8](gnome-tabs-preview-8.md) recommendation 6, now for every agent: in each definition that asks for a sweep, say to print `git grep -n -o -E '.{0,80}<pattern>.{0,80}'` or `-l`. `technical-writer-1` would have caught note 1 itself.
5. **Give the edit-in-place tests one start helper.** In `crates/wolf-core/tests/common/mod.rs`, a `start_in_place` that starts a core on a written Markdown file and turns its first pane in place would replace most of the 23 per-file start helpers. A later change to how a pane goes in place, as task 7 may make, would then edit one function, not 19 files; how much of `test-writer-1`'s $22.95 that is is a guess.
6. **Measure the edit-in-place binaries without the lock.** Run each of the sixteen `crates/wolf-core/BUILD.bazel` targets D14 left at `size = "medium"` under Bazel, record its time, and drop to `small` where it fits. Check `notes/known-flakes.md` for any of them in the next few tasks, since their cases now run concurrently (review 1).
7. **For the person who writes the later task files.** Task 7 changes Edit in Another Pane, which `edit_press` still serves on GNOME (D9). Have its task file say whether `RefusalSeam.sourceNotEdited` and `edit_press`'s reason name both kinds of pane Edit runs from (review 1, fourth note).
8. **Repeat recommendations, in the order to do them.**
   - Ship one falsifier driver under `tools/`: [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1.
   - Keep base64 payloads out of the reviewer's prompt: [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, here about 320 KB of a 352 KB prompt.
   - Measure a notes pass's skip from the commit the last gate passed: [pane-modes-5](pane-modes-5.md) recommendation 1, here a comment-only pass that ran both workers' whole gate.
   - Let the notes-pass coder skip the gate Regina runs next: [pane-modes-3](pane-modes-3.md) recommendation 4, since `coder-3` ran the macOS gate command before Regina ran it again.

### Decisions this task made

Plan 1's decisions, in full; plan 2 changed none and added three of its own about falsifiers.

- **D1. The registry retires 42.** `Command::ToggleEditInPlace` goes, `Command::EditInPlace` is appended last (Rust position 41), `command_kind::EDIT_IN_PLACE = 43`, `RETIRED` becomes `[21, 42]`, and Swift's `CommandKind.editInPlace` decodes 43. A stale build that still sent 42 would be refused, never run as Edit in Place.
  - A stored palette recency of `toggle_edit_in_place` matches no row's `mru_key`, so it ranks nothing: the Edit in Place row starts with no recency, and the old key sits in `command_mru` until `COMMAND_MRU_LIMIT` prunes it.
- **D2. Core answers a `bool`.** `WolfCore::edit_in_place() -> bool` answers whether it made the pane edit in place or bound a preview's source into it. `EditInPlaceToggle`, the two toast constants, `InputEvent::Echo`, `EditMode::from_setting`, `EditMode::flipped` and `PaneModel::flip_active_mode` go.
- **D3. Core decides "whose buffer is Markdown" by `Snapshot::is_markdown_active`**, Neovim's current buffer's filetype, the read the front-ends' Preview gate already makes. The active pane and Neovim's current window differ only while a focus request is in flight.
- **D4. A preview pane's ask is kept on its binding.** `Bound` gains `asked_in_place: bool`, which `forget_mode` does not clear. Edit in Place sets it, runs Edit's `wolf_edit_source` query, and clears it when that answers `0`. `settle_modes` takes it at the first settle that finds the pane an edit pane, ahead of any inherited mode.
- **D5. Edit from a pane in place answers the buffer its window shows**, as Edit from a preview answers its source's, so macOS's `editSource()` shows no refusal. It publishes the layout and saves the tab.
- **D6. One session request.** `Call::EditInPlace` replaces `Call::ToggleEditInPlace`, and `Call::IsEditInPlaceActive` goes with the checkmark. The bridge gains `FfiPaneLayout::pane_in_place() -> Vec<bool>`, the front-ends' only new read.
- **D7. The gates.** Edit in Place is offered from a preview pane and from a plain edit pane whose buffer is Markdown; Edit from a preview pane and from a pane that edits in place; Preview is unchanged. Edit in Another Pane stays preview-only until task 7. The rules are `PaneModeSeam.offersEdit` and `offersEditInPlace` on macOS, `preview_ui::offers_edit` and `offers_edit_in_place` on GNOME.
- **D8. GNOME refuses with a toast; macOS shows nothing.** GNOME's `AppShell::edit_in_place` asks `preview_ui::edit_in_place_press`, liveness first as its siblings do, and refuses with `source not edited in place: {reason}`. On macOS a refused Edit in Place, from the palette or the Ex command, does nothing and shows nothing.
- **D9. GNOME's Edit refusal text stays.** `edit_press` is unchanged and still serves Edit in Another Pane, and Edit's handler opens its gate by `offers_edit`. Its reason stays true for every pane Edit refuses.
- **D10. macOS drops the View menu's delegate role.** `InstalledMenus.view`, `AppDelegate.viewMenu`, its delegate assignment, `AppMenu.checkEditInPlace` and `menuNeedsUpdate`'s View branch go. The item is titled "Edit in Place", sits right after Edit where the toggle sat, and carries no checkmark.
- **D11. `editInPlace()` does not call `onRenderWake()`.** It calls `handle.edit_in_place()` then `applyLayout()`. For a preview, the redraw of the window's new buffer flushes, and its wake runs `onRenderWake()`; this is unmeasured on a shown window.
- **D12. Saved state.** No migration and no drop: a `settings` table and its `schema` row stay as an older Wolf left them, unread. The saved tab's format is unchanged.
- **D13. Tests named for the toggle are renamed**, to `edit_in_place_command.rs` in wolf-core and wolf-gnome and `EditInPlaceCommandTests.swift`. `crates/wolf-ffi/tests/edit_in_place.rs` keeps its name and becomes the command's and column's bridge test.
- **D14. The lock comments go and the sizes stay.** Each target in `crates/wolf-core/BUILD.bazel` whose comment named `hold_setting`'s lock keeps `size = "medium"` with no comment, since no run has measured it without the lock. `in_place_theme` keeps a comment of its own, for the `STORE_LOCK` `test-writer-1` added.
- **The orchestrator's choices this task touches, as given:** a new edit pane is plain; Edit runs from an Edit in place pane and makes it plain where it stands; Edit in Place is not offered where it would change nothing, and does nothing there, with no message on macOS and the siblings' refusal on GNOME; the settings store goes with its only setting, and an existing `settings` table is left unread; a split of a pane in place edits in place, and a restored tab keeps each pane's saved kind.
- **Plan 2's decisions**, about falsifiers alone: SP2a's edit is `#[serde(skip)]` on `Call::EditInPlace`; twenty IDs whose reds landed at a helper's premise are retired; and the mode a pane forgets has two guards, `Bound::forget_mode` and `settle_modes`'s default, with one falsifier each.

What a person must look at on a display, on macOS and on GNOME:

- The View menu (macOS) offers Edit in Place right after Edit, with no checkmark. It is enabled over a preview and a plain Markdown pane, and greyed over a pane in place, a plain pane on a text file, a terminal pane and the drawer. Edit is enabled over a preview and a pane in place; Preview is as before. No test covers `validateMenuItem`'s wiring of these.
- Edit in Place from a plain Markdown pane shows the page where the grid was, with the cursor's block raw and typing reaching it at once.
- Edit in Place from a preview shows the source's page in that pane with no further key or click, the keyboard focus in the pane (D11).
- Edit from a pane in place shows the plain grid where it stands, with no refusal toast.
- On GNOME, Edit in Place over a pane in place, a text file's pane, a terminal and the drawer shows `source not edited in place: …` in the toast. On macOS it shows nothing.
- A new tab's first pane is plain, also on a machine whose `wolf.sqlite` held the toggle's setting on. A split of a pane in place edits in place, and a restored tab keeps each pane's mode.
- The command palette offers "Edit in Place", and where "Toggle Edit in Place" was recent the new row is not ranked by that.
- A tab of a remote session: Edit in Place and Edit act there as in a local tab.

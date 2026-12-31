# Retrospective: Edit in Another Pane from a pane that edits in place (pane-modes task 7)

Last verified at commit `e3179477f9d70d39abb79332d02fc1bf7ce12db8`.

Task 7 of the pane-modes request, `b02-other-pane-commands`, made Edit in Another Pane run from an Edit in place pane. The pane it lands in is always plain, and the command stays refused from a plain pane, a terminal pane and the drawer. `coder-1` landed the code, the specs and the test writer's tests in `2db536f2`, and `technical-writer-1` the notes in `e3179477`.

The flow ran straight through, with no round trip: one plan, one test writer, one coder, one writer and one approving review with no notes to fix. Both gates passed on both workers on their first run. So no notes pass ran, and no notes check was reached.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $18.56 | 166   | 42.8    |
| `test-writer-1`      | $9.96  | 110   | 31.3    |
| `coder-1`            | $3.70  | 56    | 32.6    |
| `technical-writer-1` | $1.53  | 27    | 2.8     |
| `reviewer-1`         | $6.98  | 58    | 10.7    |
| Total                | $40.73 | 417   | 120.2   |

## What went well

- **A plan whose code was checked before it was handed on.** `architect-1` drafted the whole coder block, 43,459 bytes, in a scratch copy of the tree and ran rustfmt, `xcrun swift-format lint --strict` and `doc-lint --root` over it (its calls 142 to 160). `coder-1` applied it with `tools/plan-diff.sh` and needed no fix (its report), and review 1 found its diff equal to the block. The implementation gate then passed on both workers on its first run (measured: the gate logs), which is why the coder cost $3.70.
- **The premises were measured with the repository's own tools.** `tools/nvim-probe.sh --wolf` measured P1 to P3, what a split of a window in place keeps and what reaches core before `wolf_barrier`, in three calls. `build.md`'s recipe for reading a crate's source let the architect read nvim-rs's `handler_loop` and settle the barrier's ordering. Review 1 §2 accepted that design on this evidence, with no probe of its own.
- **The test writer ran its tests against the plan's code before the coder did.** `test-writer-1` sent the coder block gzipped into `regina on linux` and ran `edit_in_place_modes` and `other_pane` there. That run found E13a's premise race (see below) and the fix landed before `coder-1` started, whose first Linux run passed 39 of 39 (measured: `test-writer-1`'s report and `coder-1`'s narrow runs).
- **[pane-modes-6](pane-modes-6.md) recommendation 3 was carried out.** Plan 1 D8 moved `validateMenuItem`'s switch into `validateCommandItem(_:keyController:)` over a `MenuValidationReads` protocol. MM3 tests the macOS menu gate over every kind of pane in 0.002 s (measured: `coder-1`'s times), where before no test could reach it. Its recommendation 7 was met too: the task file's item 3 kept the refusal texts, and plan 1 D7 said why.
- **Moving the test writer's Swift ahead of the coder's.** MM3 and MC4 call types only the coder block adds, and `test-writer-1` compiled them against a temporary stub file of those signatures, then deleted it. Both passed on `coder-1`'s first run. This is the stub pattern of [application-state-4](application-state-4.md), here in Swift.

## What did not go well

- **A defect landed, and four agents handed it on.** `PaneModel::set_mode_of` in `crates/wolf-core/src/pane_model.rs` changes only a pane that already has a mode. A pane bound into while it still holds a split's pending `inherit` takes that mode at its first settle, not `Plain`, against item 2's "whatever it was". This was measured: `test-writer-1`'s E13a failed in some of three Linux runs, and its served twin in five of five, when the premise read the snapshot's `previews` before the model had settled.
  - `test-writer-1` strengthened E13a's premise with a new `FOUND_SETTLE` so the case waits out the window, and wrote the finding "for the reviewer". `coder-1` and `technical-writer-1` each repeated it in their reports, and review 1 put it in its note R1 for this report. So the test that found the case now steps around it, and nobody decided it.
  - Two documents set the test writer's runs differently. Its definition's "What you may run" allows base runs and probes "and nothing more", and makes an outcome the plan did not predict a `rejected`. The task file's standing rules and plan 1 had it run its tests against the coder block on Linux, which the definition does not name, so it treated E13a's failure there as its own to fix. Its report shows the conflict: "GS1 itself was not run against the coder block, which 'What you may run' does not allow" (measured: its system prompt and report).
  - Both front-ends sync on every flush, so the window is under a frame (review 1 §2). The gate in `init.lua` has the same lag: a pane in place that has just come to show a terminal stays on Neovim's in-place list until the next sync.
  - Cause, a guess: a pane's mode is now asked for through three slots, `Bound::inherit`, `Bound::asked_in_place` and `PaneModel::split_plain`, plus `set_mode_of` for a pane already classified, and each covers only its own path. The trial's single `wanted` map, applied in `settle_modes`, would have covered this case. No unit test drives `settle_modes`: the only `#[cfg(test)]` module under `pane_model` is in `restore.rs` (measured: `grep`).
- **One sentence of the task file read two ways.** Item 1's "each pane's saved view and history are those of the pane it shows as" can mean pane identity or role (review 1 note R2). Plan 1 D3 chose identity, as the trial did: the left plain pane keeps the old history, and the right pane in place starts a new one with the default theme. It cost no rework, but it leaves a check for the person, listed below.
- **A full README kept a true sentence out.** `technical-writer-1` added Edit in Another Pane to "Panes" in `crates/wolf-macos/Tests/WolfMacOSTests/README.md`, which put the file at 15,001 bytes, so it reverted the edit. The file is at 14,979 bytes. This is [edit-in-place-7](edit-in-place-7.md) recommendation 5 again, as [edit-in-place-11](edit-in-place-11.md) recommendation 8 already said.
- **Most of the reviewer's prompt was base64.** `reviewer-1`'s system prompt was 145,507 bytes, and 107,247 of them were the seven `regina on linux` commands of `test-writer-1`, each carrying the gzipped coder block. This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5 again, which [pane-modes-6](pane-modes-6.md) also repeated.
- **GNOME's handler drops a refusal silently.** `AppShell::edit_in_other_pane` in `crates/wolf-gnome/src/shell.rs` runs `let _ = core.edit_in_other(target)`. So if the gate before it were opened over a plain pane, core would answer `0` and nothing would show, and every test would stay green (review 1 §3 and note R4). The task asked GNOME for no such test.
- **`specs/edit-in-place.md`, "Which windows edit in place", does not list the helper's gate** among what the in-place list decides (review 1 note R3). No sentence is false, and `specs/init-lua-helpers.md` states the gate and links that section. The task did not open the spec, so it stayed.
- **Another private start helper.** `test-writer-1` added `doc_in_place` to `crates/wolf-core/tests/edit_in_place_modes.rs`, which starts a core on `DOC` and turns its first pane in place. This is the `start_in_place` of [pane-modes-6](pane-modes-6.md) recommendation 5, written again in one more file.
- **The falsifiers were run by hand again.** `coder-1` ran its 32 reds as 17 single-edit `regina on linux` and Bazel commands, with checksums before and after. It cost little here, but this is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1 once more. Its report also says that `regina on linux` prints the dev shell's Nix build lines on stderr after stdout, so a `tail` of the output showed only those, and it read Regina's per-command logs instead.
- **The plan cost more than the rest together.** `architect-1` took 46% of the task's cost, most of it in reading `init.lua`, `api.rs`, `pane_model.rs` and the GNOME smokes by line ranges, and in drafting and checking the coder block. That work is what made the later steps cheap, so no cause in the repository is named for it.

## Recommendations

1. **Make a bound pane plain whatever it holds pending.** In `crates/wolf-core/src/pane_model.rs`, have `set_mode_of` also replace a pending `inherit`, or replace `inherit`, `asked_in_place` and `split_plain` with one asked mode per window that `settle_modes` applies, as the trial's `wanted` did. Add a `#[cfg(test)]` test of `settle_modes` that binds into a pane with a pending `inherit`, then drop E13a's `FOUND_SETTLE` premise so the end-to-end case covers it again. That closes review 1 R1, and keeps the next mode ask from adding a fourth slot.
2. **Put the run against the plan's code in the test writer's definition.** In "What you may run" of `.claude/skills/regina/agents/test-writer.md`, name the run of new tests against a plan's coder block in the Linux snapshot, which task files of this request ask for, and hold it to the plan's prediction as the other runs are. Say that a premise strengthened so that a test waits out behaviour the task names is a `rejected`, never the test writer's own fix. Here a `rejected` from `test-writer-1` would have sent R1 to the architect before `coder-1` ran, instead of through four reports.
3. **Make room in the macOS tests README.** This is [edit-in-place-7](edit-in-place-7.md) recommendation 5 a third time. Cut from `crates/wolf-macos/Tests/WolfMacOSTests/README.md` what fails the two-question test, so that tasks 8 and 10, whose toolbar tests it will describe, can add a line.
4. **Keep base64 payloads out of the reviewer's prompt.** This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5 again, here 74% of the prompt.
5. **Show core's refusal on GNOME.** In `AppShell::edit_in_other_pane`, toast the `edit_press` reason when `core.edit_in_other` answers `0`, and add a seam-level test of that path (review 1 R4). A later GNOME task could carry it.
6. **For the person who writes the later task files.**
   - A task that opens `specs/edit-in-place.md` adds Edit in Another Pane's gate to "Which windows edit in place" (review 1 R3).
   - Word a condition on "the pane it shows as" by role or by identity, as R2 asks, and have a person confirm D3 on a display.
7. **Repeat recommendations, in the order to do them.**
   - Give the edit-in-place tests one start helper: [pane-modes-6](pane-modes-6.md) recommendation 5, now with `doc_in_place` as a start.
   - Ship one falsifier driver under `tools/`: [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1.

### Decisions this task made

Plan 1's decisions, in full, as `coder-1`'s report repeats them:

- **D1. The helper holds the gate, and core holds none.** `wolf_edit_in_other` answers `0` before any split unless the current buffer is a preview scratch or the current window is in Neovim's in-place list. The list is the one core last sent, since the query runs behind queued input. The window judged is the one Neovim runs the helper in. A person sees no difference from a core gate.
- **D2. From a window that edits in place, the document is that window's buffer, whatever it is.** That includes a text file the pane shows as a grid and an unnamed or special buffer. The trial refused the last two, and the front-ends offer the command over every pane in place, so a person sees it work there rather than refuse.
- **D3. Which window is new: the trial's arrangement, as from a preview.** The window the command ran from becomes the plain editor on the left and keeps that pane's navigation history. The split's new window, on the right, edits in place as any split of the pane does. Its history starts at the document, it takes the default theme at its first page, and its saved view is the cursor and top line `:vsplit` copies (P1).
  - A person sees Back in the left pane go where the in-place pane's history went, and Back in the right pane do nothing at first.
  - The right page's theme is the one chosen last, which differs from the old pane's only when another pane's theme was set since.
  - Each pane saves as the kind it shows: the left plain with no theme, the right `in_place` with its theme.
- **D4. The helper ends with `wolf_sync_windows`, on every path.** This replaces its scheduled windows emit, and the preview path's answer comes one barrier later.
- **D5. Core makes the landing pane plain.** A pane bound into is plain when `edit_in_other` returns. On the split path the pane the command ran from is plain only as the model applies the split, so the new pane inherits the mode first. No published layout holds the left pane in place beside the new one.
- **D6. The cursor is carried on the bind path alone.** It is the line and column, and the top line is Neovim's. On the split path both windows keep the cursor and top line `:vsplit` copies.
- **D7. The refusals' texts stay.** These are macOS's `RefusalSeam.sourceNotEditedInOtherPane` and GNOME's `edit_press` reason, as item 3 asks. Both say "the active pane is not a preview", which stays true of every pane the command is refused from.
- **D8. macOS's command gates read a stand-in.** `validateCommandItem(_:keyController:)` takes any `MenuValidationReads`, so a test hands it the key controller's reads. A person sees no difference.
- **D9. Each front-end names Edit in Another Pane's gate on its own** (`offersEditInOtherPane`, `offers_edit_in_other_pane`), answering as Edit's does.
- **D10. `specs/pane-model.md`, "Opening a file and the other pane", does not change.** Its rule does not say where a command runs from.
- **D11. No session protocol change.** `Call::EditInOther` keeps its shape.
- **The orchestrator's choices this task touches, as given:** Edit in Another Pane always lands in a plain Edit pane, from a preview too; it stays refused from a plain Edit pane; a split of an Edit in place pane edits in place, here the new right pane; a restored tab keeps each pane's saved kind, unchanged.

### What a person must look at on a display, on macOS and on GNOME

- **The macOS View menu.** Edit in Another Pane is enabled over a preview and over a pane in place, on Markdown or not, and greyed over a plain pane, a terminal pane and the drawer. MM3 tests `validateCommandItem`, not how `validateMenuItem` finds the key controller.
- **From a lone pane in place.** The plain grid appears on the left with the focus and the keyboard. The right shows the page within a moment, in the default theme (D3), and the left shows nothing of an in-place page.
- **From a pane in place, with a pane to bind into of each kind** (preview, plain, in place). That pane shows the plain grid at the cursor where it stood, and takes the focus. The pane in place keeps its page.
- **From a preview into a pane in place.** That pane goes plain.
- **Preview in Another Pane from a pane in place.** The preview opens on the right or in the right pane, and the focus and the page stay.
- **The refusals.** Over a plain pane, from the palette or `:WolfEditInOtherPane`, macOS shows "Source not edited in another pane: the active pane is not a preview" and GNOME `source not edited in another pane: …`. From the drawer, macOS says the active pane is not an editor pane of the pane tree.
- **The history of each pane after the split (D3, review 1 R2).** Back in the left plain pane goes where the in-place pane's history went, and Back in the right pane does nothing at first.
- **A remote session's tab** acts as a local one, and **a relaunch** after the split keeps the left plain and the right in place.

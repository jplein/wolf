# Retrospective: the font size commands on GNOME (pane-modes task 13)

Last verified at commit `8f4396df80309f7bea03353f326bece63aa64ba3`.

The task gave GNOME Increase, Decrease and Reset Font Size, per tab, from the palette, the Ex commands, `Ctrl+=`, `Ctrl+-` and `Ctrl+0`, and the primary menu. It took twelve invocations and $74.41: three plans, two rejections, one review approved with three notes, and a notes pass. Every gate run passed first time on both workers. `architect-1` alone cost $26.66 over 234 turns, and `reviewer-1` $15.51.

### Decisions this task made

These are plan 1 §3 and plan 2 §3, in full, as the instructions ask.

- **D1. A tab's font size is its pane view's.** `PaneInner` holds the tab's `TabFont`, the cell and the strip's layout and fonts made from it, and beside it the `TabFont` of the launch cell, which Reset returns to. A pane the tab gains later, a split's, a terminal's or the drawer's, is at the tab's size by construction, and a Neovim restart and a move to another window keep it. A new tab opens at the launch size, and nothing saves a size.
- **D2. The step, the bounds and the clamp are `FontSizeSeam`'s: 1 point, 6 to 72.** A launch size outside the bounds is where Reset returns, and the first Increase or Decrease from it lands inside them. A step at a bound changes nothing and lays nothing out.
- **D3. `Ctrl+=`, `Ctrl+-` and `Ctrl+0` are bound to the three commands.** Each gives up only the Ctrl alias of a key Neovim reads as bare, and in a terminal pane what the chord sent the program.
- **D4. Chord matching stays exact on Shift.** On a layout that types `=` or `-` with Shift, the chord reaches Neovim, and Increase and Decrease are reached from the menu, the palette and their Ex commands alone. Neither `Ctrl+Shift+=` nor the keypad's `Ctrl++` changes the size.
- **D5. The primary menu gains a section of its own**, after the Back, Forward, Toggle sidebar and Terminal section: Reset, Increase and Decrease Font Size, titled by the registry, with their chords shown.
- **D6. A change lays the tab out at once, from the action, with no key and no wake.** The window keeps its size while every pane's floor fits. Whether GTK grows a window whose floors no longer fit is unmeasured.
- **D7. A page in Traditional or Modern keeps its zoom at 1**, and its column, capped in the editor's columns, follows the cell until task 14.
- **D8. A picture keeps its intrinsic size at every font size on GNOME, in every theme**, narrowing only to a narrower column. This is unmeasured.
- **D9. The completion popup over an edit-in-place page asks the page for its cell again after a change.**
- **D10. The palette lists the three commands**, with no change to the palette.
- **D11. Neovim's outer grid is the whole editor area's from launch on**, the command line's strip included, in every drawer state and after every step.
- **The orchestrator's choices this task touched:** Reset Font Size comes with the two the person named. The size is the tab's: a command changes the selected tab's alone, a new tab opens at the launch size, and no size is saved. The chords are `Ctrl+=`, `Ctrl+-` and `Ctrl+0`, and the primary menu lists the three. A Manuscript page follows the size through the editor's cells, and a Traditional or Modern page stays at a scale of 1 on GNOME until task 14.

### What a person must look at on a display

On a GNOME desktop, outside `cage`, as plan 1 §10 lists:

- The three from the primary menu and by chord, in a window with two tabs, a split, a terminal pane and a Manuscript preview: only the selected tab changes, and the other is as it was on a switch.
- Glyphs at a large size and a small one, Nerd Font icons included, with no stale pixels after a step.
- A chord pressed in a terminal pane: the size changes and the shell reads nothing.
- The window keeping its size on a step, and whether GTK grows it with three panes stacked at 72 points (D6).
- A Traditional and a Modern preview at a raised size (D7), and a picture in each theme (D8).
- An edit-in-place pane in Manuscript while a block is edited: its rows and the popup over it follow a step (D9).
- On a layout that types `=` with Shift, such as German: the chord reaches Neovim, and the menu and the palette still step (D4).
- A tab dragged into another window after a step keeps its size, and a new tab opens at the launch size.

## What went well

- **Plan blocks applied by tool, to the byte (measured: `test-writer-2`, `technical-writer-1` and review 1).** `tools/plan-diff.sh extract … | git apply` applied plan 2's test and coder blocks cleanly, and `tools/plan-diff.sh apply` applied both plans' writer blocks with exit 0. Review 1 measured every document's size equal to plan 1 §8 and plan 2 §8. So `test-writer-2` cost $0.55 and `technical-writer-1` $2.16. [pane-modes-12](pane-modes-12.md) and [pane-modes-15](pane-modes-15.md) saw the same.
- **The probes settled the chord facts in the plan (measured: plan 1 §2).** `tools/nvim-probe.sh --wolf` under `regina on linux` showed that Neovim reads `<C-=>`, `<C-->` and `<C-0>` as their bare keys in every mode, and a scratch GTK program under `cage` showed what `wtype` delivers with Shift held. No later invocation disputed a chord, a row note or D3 and D4.
- **The test-writer probes made the smoke values measured (measured: `test-writer-1`).** Its runs read the cell at 6, 7, 28, 29, 30 and 72 points, so every `fc_grid` value but the outer rows was right before any code existed. `test-writer-2`'s readings matched plan 2 §2 at every step.

## What did not go well

### A documented workaround left a latent bug for this task to find

`coder-1` rejected `fc_grid`'s outer rows: every stepped `&lines` read one row above the expectation (measured: `coder-1`'s FC1 to FC8 readings). Its probe at the top of `PaneInner::resize_global` printed `cmdline=0` at launch and `cmdline=44` after a step, so grid 1 took the command line's height before GTK had allocated it (measured: that probe). Plan 2 fixed it by sizing grid 1 from the pane view's container, D11. The round trip added `architect-2` and `test-writer-2`, $6.42, besides `coder-1`'s $5.09, whose code stood.

This is the bug [followups-3](followups-3.md) recommendation 2 named, "Settle the drawer-dependent `&lines`", which offered a fix or a smoke rule. The rule was taken, so the cause stayed in the code until a task compared a launch `&lines` with one read after a resize (measured: plan 2 §0). A recommendation that offers a test-side workaround for a suspected code bug leaves the bug for a later task, which pays more for it.

### The test writer fitted a test to a reading the plan did not predict

Plan 1 §7 gave the outer grid as `geometry::grid_size_for(1029, 673 - tab_bar, …)`, "as `resize_global` sizes grid 1". `test-writer-1`'s base run read `&lines` a row below that at launch, and it changed `fc_grid` to the launch reading under "Departures from the plan" (measured: its report).

Its definition makes "a run whose outcome differs from what the plan predicts" a `rejected`, and it read a premise that failed on base as something to fit rather than as such an outcome. A `rejected` there would have sent the question to an architect before `coder-1` built on it, though whether the architect would then have read `resize_global`'s two heights is a guess.

### A falsifier that took away one of two paths

`coder-2` rejected C5b: its edit sized a new pane at the launch cell only on its first request, and FC5 stayed green (measured: `coder-2`'s C5b entry, `R1c heights [9, 9]`). `on_render_wake` calls `sync_pane_grids` on every wake, which sends each pane's size again at the tab's cell. Plan 3 replaced it with C5c, which `coder-2` had already measured, and `coder-3` recorded the reds. The round trip cost `architect-3` and `coder-3`, $3.01.

The standing rule "A falsifier takes away everything that holds its behaviour", from [pane-search-5](pane-search-5.md), was in the instructions and did not stop it. Plan 1 §7 gave C5b a reason but no run, and nothing could have run it: plan 1's coder diff held only `font_size_ui.rs`, and §5 gave the rest of the code as 270 lines of prose and snippets (measured: plan 1).

So every smoke falsifier was a prediction until `coder-2`, as [pane-modes-12](pane-modes-12.md) found of its live tests. C33b's "Trips" was a prediction too, and went red at an older row, `Ctrl+Shift+o -> win.go-to-file` (measured: `coder-2`), which plan 3 answered with C33c to C33e.

### The falsifier driver was written again, and filled the reviewer's prompt

Each coder sent its edit script base64-encoded inside every `regina on linux` command (measured: `coder-2` and `coder-3` reports, review 1's notes for the retrospective). `reviewer-1`'s system prompt was 544,441 bytes, and 38 lines of it, `coder-2`'s Linux commands, held 470,931, 87% (measured: line lengths of that prompt). Its first turn wrote 496,196 tokens to the cache, where `coder-3`'s wrote 20,902.

`tools/` still holds no falsifier driver, so this is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1 and [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, come up again, as [pane-modes-9](pane-modes-9.md) and [pane-modes-11](pane-modes-11.md) also found.

`coder-1` also found that `regina on linux` runs from a snapshot of the workspace, so a probe script under `TMPDIR` is not there, and it had to sit in the repository for one command (measured: its report).

### The notes pass

Review 1 had three notes to fix. `coder-4` rewrapped `Want`'s 114-column doc line in `crates/wolf-gnome/src/command_action.rs`, $0.39. `technical-writer-2` named FC7's corner model in the smoke README's pointer rule and corrected a `self.statusbar.height` that `notes/edit-in-place-measurements-clicks.md` named, $0.74. The test writer had no note and no invocation.

The implementation and documentation gates both ran in the pass, once each, and exited 0 on both workers, so no check skipped a gate. The implementation gate ran whole on both workers for one rewrapped doc comment, about nine minutes from `coder-4`'s end to the gate's log (measured: file times). That is [pane-modes-12](pane-modes-12.md) recommendation 4, come up again.

`coder-1` invited note 1 by rewrapping a doc line past 100 columns, which no check fails, as the standing rule from [pane-search-3](pane-search-3.md) says. Note 2 came from `test-writer-1`'s FC7, which departed from the README's rule and asked the writer to name its model, and no plan block carried that (measured: `test-writer-1`'s report). Note 3 named `PaneInner`'s `statusbar` field, which the task removed, and plan 1 holds no `git grep` for the removed fields over `notes/` (measured: plan 1).

`technical-writer-2`'s first documentation gate run failed on `big-readme-grew` (measured: its report). Review 1 allowed the smoke README up to 16,659 bytes, its size at the landed commit, but `tools/lint/markdown_size_check.sh` measures against `HEAD`, where it was 16,523. The writer cut a sentence that restated `preview_dom.rs`'s doc to fit. The instructions' rule, "ends no larger than it began", reads as the task's start, and the gate enforces each commit's.

### Findings in the landed work

These are review 1's notes for the retrospective, each verified against the tree:

- **The `Reserved` class has no row.** `BindingStatus::Reserved` appears in `crates/wolf-gnome/src/actions.rs` only in `menu_never_lists_a_reserved_action`, while `ACTION_TABLE`'s doc still says "Reserved rows are present so the namespace is auditable".
- **A recorded test gap was lost.** To make room, `crates/wolf-gnome/tests/README.md` lost "No smoke activates `win.close-tab`, though the Close Tab smoke runs its `UiAction` from the palette", and neither that README nor `notes/crates-wolf-gnome-tests-decisions.md` holds it now.
- **A dated review is stale.** `notes/recommendations-2026-11-27.md` line 137 says "GNOME has no font-size commands".
- **Two rules disagreed.** Plan 3 told `coder-3` to run no gate, and its definition makes a `passed` follow the gate's exit 0. It ran the gate from the cache in under a minute (measured: `coder-3`'s report).

## Recommendations

1. **Ship one falsifier driver under `tools/`, with a `regina on linux` mode.** This is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, come up again, and both coders asked for it (review 1). It would have saved `coder-2` and `coder-3` writing and encoding one, and most of `reviewer-1`'s 496,196-token first turn.
2. **Keep base64 payloads out of the reviewer's prompt.** This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, come up again, here at 87% of a 544 KB prompt.
3. **Make a failed premise a `rejected` in the test writer's definition, by name.** In `.claude/skills/regina/agents/test-writer.md`, beside "A run whose outcome differs from what the plan predicts", say that a premise or an expected value that reads otherwise on base is such an outcome, and is never a departure. Here it would have sent `fc_grid`'s launch reading to an architect before `coder-1`'s $5.09 run.
4. **Have a plan whose smoke falsifiers rest on code it gives only as prose say so, and run them first.** In `.claude/skills/regina/agents/architect.md`, ask that a falsifier with no run be marked as a prediction, and that the coder's order run each such edit before writing its report's other entries. C5b and C33b were both predictions, and C5b cost $3.01.
5. **Prefer the code fix when a recommendation offers a smoke rule in its place.** A cleanup round that meets such a choice takes the fix. [followups-3](followups-3.md) recommendation 2 offered both, the rule was taken, and this task paid $6.42 for the fix it had deferred.
6. **Give review byte budgets as `HEAD`'s size.** In `.claude/skills/regina/agents/reviewer.md`, and in the instructions' "Sizes" rule, a README over 15,000 bytes may not grow from `HEAD`, which `tools/lint/markdown_size_check.sh` measures. That would have spared `technical-writer-2` one failed gate run and an unplanned cut.
7. **Settle the `Reserved` class and restore the lost gap.** Either retire `BindingStatus::Reserved` with `menu_never_lists_a_reserved_action` and `ACTION_TABLE`'s sentence, or keep it and say for what. Put the `win.close-tab` gap back under "Deliberate test gaps" in `notes/crates-wolf-gnome-tests-decisions.md`.
8. **Make plan and definition agree on the gate.** In `.claude/skills/regina/agents/architect.md`, a plan that changes no file still lets the coder run the gate its `passed` needs, as `coder-3` did at no cost.
9. **Measure a notes pass's skip from the commit the last gate passed.** This is [pane-modes-12](pane-modes-12.md) recommendation 4, come up again, here for one rewrapped doc comment that ran the whole implementation gate on both workers.

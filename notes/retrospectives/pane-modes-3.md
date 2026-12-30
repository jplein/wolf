# The block being edited takes its block's place and size (`a02-slot-geometry`)

Last verified at commit `f6f54770b38b9c8cb1d37157b2c30d3c01958a78`.

This was `a02-slot-geometry`, task 3 of the `pane-modes` request. The slot of an edit-in-place page starts where its first block's text starts as previewed and its rows take that block's font size and line height. `metrics()` answers the columns that fit the slot, and the page sends `wolfgrid` when they change, which GNOME's `PAGE_GRID_JS` and a new macOS `wolfPageGrid` handler (`PageGridHandler.swift`) both take. The DOM checker judges each new rule, and a new fixture, `geometry.markdown`, runs it in both engines.

There were two round trips, both coder disputes that went to the architect, and no review rejection or failed Regina gate (measured: the prompt headers, read in order). Each of Regina's three gate runs, implementation 1 and 2 and documentation 1, exited 0 on both workers on its first run. The twelve invocations cost $80.55 over 261.5 agent minutes (measured: their `result` records):

| Invocation           | Cost   | Turns | Minutes | Why it ran                          |
| -------------------- | ------ | ----- | ------- | ----------------------------------- |
| `architect-1`        | $20.79 | 184   | 42.5    | plan 1                              |
| `test-writer-1`      | $14.56 | 134   | 42.1    | plan 1's tests                      |
| `coder-1`            | $8.25  | 98    | 34.6    | plan 1's code, then `rejected`      |
| `architect-2`        | $7.78  | 92    | 18.9    | first dispute, plan 2               |
| `coder-2`            | $7.22  | 110   | 63.3    | plan 2, falsifiers, then `rejected` |
| `architect-3`        | $2.84  | 39    | 6.4     | second dispute, plan 3              |
| `test-writer-2`      | $0.46  | 13    | 1.3     | plan 3's test change                |
| `coder-3`            | $1.10  | 27    | 15.8    | plan 3's falsifiers                 |
| `technical-writer-1` | $5.66  | 90    | 10.7    | documentation                       |
| `reviewer-1`         | $10.75 | 80    | 11.2    | review 1, approved with minor notes |
| `test-writer-3`      | $0.51  | 15    | 1.1     | notes pass, review 1 notes 1 to 3   |
| `coder-4`            | $0.63  | 19    | 13.5    | notes pass, review 1 notes 4 and 5  |

The notes pass had two owners: `test-writer-3` fixed notes 1 to 3 for $0.51 and `coder-4` notes 4 and 5 for $0.63. The technical writer had no note and did not run. `check-implementation-notes-last` did not skip, since the retrospective's header names `gate-implementation-notes-last` as its sender with `reason: zero`, and `check-implementation-notes` and `check-documentation-notes` were not reached.

## What went well

- **The patch check caught a subtle break on both engines at the first whole run (measured: `coder-1` report).** Plan 1's probe design changed the key's span between a patched and a swapped page, and `testAPatchLeavesThePageAsASwapDoes` (D22) and `a_patch_leaves_the_page_as_a_swap_does_under_cage` (PG1) failed on it with `metrics()` widths apart in the seventh digit. § The patch of `specs/edit-in-place-page.md` states the equality by `isEqualNode`, which made the conflict a measured dispute and not a guess. Keep that check playing every case through one `play`.
- **The standing rule to run the suite whole before the first falsifier paid off (measured: `coder-1` report).** `coder-1` ran the implementation gate's command once after writing the code and found D22 before any disabling edit stood, so no falsifier run was wasted on a design that changed.
- **`tools/plan-diff.sh` and the test writer's snapshot runs carried plan 1's 47,527-byte coder block (measured: `test-writer-1` report).** Gzipped and base64-encoded into `regina on linux`, the block applied cleanly in the Linux snapshot, and FE, CK13, FA and FD were measured against it before the coder ran. No GNOME test of this task failed on the coder's code at any later run.
- **The probes settled every premise, and the technical writer re-ran them on the landed code (measured: plan 1 P1 to P3, plan 2 P5, `technical-writer-1` report).** `tools/webview-probe.sh` with an `install.js` of the drafted script measured each kind of block in each theme, and `tools/nvim-probe.sh --wolf` measured a resize during a `/` line through `init.lua`. The re-runs matched within 0.006 px, and P5 matched byte for byte.
- **The new fixture reached both engines with one list entry (review 1 §3).** `geometry.markdown` needed only its `ACTIVE_RANGE_FIXTURES` line in `crates/wolf-ffi/src/lib.rs`; F1's red names it on macOS and G1's lists it among WebKitGTK's 25 fixtures.
- **The instructions' pointer for `PROTOCOL_VERSION` held (measured: plan 1 P4).** `git grep -n -i presentation -- crates/wolf-core/src/session/` printed nothing, so `PresentedFrame.columns` changed no message and the version stayed.

## What did not go well

- **First round trip: plan 1's probe broke § The patch, a section the task did not open (measured: `coder-1` report, plan 2).** D11 gave the probe a span per font size, so a patched page kept spans a swapped page's new probe lacked. `architect-1` rewrote the very sentence of § The cell that names the patch rule as the reason "no later measurement changes a node" (its transcript), yet ran no test that reads the probe's nodes. It added `architect-2`, $7.78 and 18.9 minutes, and `coder-2` ran the macOS gate and the 33-scenario Linux list again.
- **The plan's test sweeps chose tests by the values they read, not by the script they run (measured: plan 2, "Runs the coder makes").** Plan 1's Linux list held five `preview_dom::` scenarios that read the cell and none of its nine patch scenarios, though all of them install `ACTIVE_RANGE_SCRIPT`; plan 2 says its list "searched for readers of the cell's values and not for readers of the probe's nodes". `git grep -l ACTIVE_RANGE_SCRIPT -- 'crates/*/tests/**'` names `preview_dom.rs` whole, so the test writer's snapshot run would have shown PG1 red before `coder-1` started (a guess).
- **Second round trip: E10 left EF3, EF5 and EF6 green (measured: `coder-2` report, with temporary `NSLog` lines).** Plan 1 corrected the three tests to move to line 6 before reading the grid, where they had read it on the heading first, and so made the grid's first size a race between the ask after the load and the move. Its falsifier prediction, "the pane's grid stays where the page first sized it", was never run. It added `architect-3`, `test-writer-2` and `coder-3`, $4.40 and 23.5 minutes, and plan 3's `awaitHeadingGrid` restored the heading-first wait.
- **That is an unmeasured falsifier prediction again.** [in-place-rest-23](in-place-rest-23.md) recommendation 2, that each falsifier row names the command that measured its prediction, came up again here. The task's standing rules ask that each asserted value be measured, but say nothing of a prediction that an edit turns a test red.
- **`coder-1` wrote two ways to read the cell's line, which C1 found (measured: `coder-2` report).** `check_cell` and `check_rows` read `reading.in_force().line` while every other rule read `Reading::line()`, so C1's edit left AR12 green until `coder-2` made both read `line()`. The falsifier did its job inside the task; nothing in the repository invited it.
- **The test writer stubbed the coder's Swift to build its tests (measured: `test-writer-1` report).** Plan 1 gave the macOS route as prose, so `test-writer-1` wrote a temporary `ZZPlanStubs.swift` with `gridHandlerName` and `gridScriptJS` as `fatalError()` statics, built, and deleted it. This is the stub finding of [pane-search-7](pane-search-7.md) and [pane-search-3](pane-search-3.md) again, on the Swift side.
- **Seven doc comment lines over 100 columns reached the review, from two agents (measured: review 1 notes 1 to 4).** The standing rule asked each agent to print its changed lines over 100 columns, and no gate checks it. The notes pass cost $1.14 in agents, plus `coder-4`'s own gate run and `gate-implementation-notes-last`. This is [pane-search-3](pane-search-3.md) recommendation 6 again, as [pane-search-11](pane-search-11.md) recommendation 4 counted.
- **Note 5, a spec item that left out the no-range case, had no cause in the repository.** § Active range said `metrics()` answers "the grid that fits the active range's slot", while § The cell and the script's doc gave the content column with no range. `coder-4` completed the sentence.
- **The notes pass ran the macOS implementation gate twice on one tree (measured: `coder-4` transcript and the gate logs' times).** `coder-4`'s definition asks it to run the implementation gate before `passed`, and Regina's `gate-implementation-notes-last` then ran the same command on the same tree, about 11 minutes from `coder-4`'s end to the gate's last line. Both macOS logs open with `markdown_only:` and `comments_only:` refusals, the second on `manuscript.css`, because the gate compares against `refs/regina/integration`, as [pane-search-8](pane-search-8.md) recommendation 3 says.
- **`regina on linux` calls took 4,869 seconds in all (measured: tool timestamps in the transcripts).** `test-writer-1` spent 1,119 s in 10 calls, `coder-1` 1,075 s in 9, `coder-2` 2,597 s in 21 and `coder-4` 78 s on one `rustdoc_links.sh`. This is [linux-gate-speed-2](linux-gate-speed-2.md) recommendation 1 again.
- **88% of the reviewer's system prompt was other agents' Linux commands (measured: the prompt file).** Its 40 lines of `regina on linux` commands, most of them base64 payloads of gzipped diffs and falsifier scripts, were 180,931 of 205,982 bytes. That it raised `reviewer-1`'s $10.75 is a guess. This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5 again.
- **`coder-2`'s red script dropped the XCTest assertion line (review 1, notes for the retrospective).** For M10 it quoted only `Executed 1 test, with 1 failure`, and the failing case's message is only in the transcript. Every coder of this task wrote its own apply-run-restore script, `coder-2` one per worker, which is [in-place-rest-3](in-place-rest-3.md) recommendation 5, the shared falsifier driver, again.
- **G8 shows a later leg failing, not CK13's own assertion (review 1 §4).** Under E7 the stray CK13 click on GNOME breaks the legs after it, and the scenario dies on the next leg's evidence panic, exit 16. `coder-2` re-ran it and read `c13: 77 1` against `[73, 1]`.
- **The implementation's commit is titled by the last coder's message (measured: `git log`).** `coder-1` and `coder-2` returned `rejected`, which makes no commit, so `8d9bbf04`, 28 files and 2,281 added lines, holds all of the task's code and tests under `coder-3`'s "Prove E10 falsifies EF3, EF5, EF6 and EF15 after the wait". A reader of the history finds no commit that says what the task built.
- **A recommendation this task could have carried went unexercised.** [pane-modes-2](pane-modes-2.md) recommendation 7 asks to "name the `restyle` step under "Tests" of `specs/edit-in-place-page.md` when a task opens that section". This task opened that section, and `git grep -n restyle specs/edit-in-place-page.md` prints nothing; plan 1 found nothing in the reports that differed from the task file.

## Recommendations

1. **List the tests a page-script change runs by the script they install.** In `.claude/skills/regina/agents/architect.md`, beside the sweep rules, ask a plan that changes `ACTIVE_RANGE_SCRIPT` or another page script for every scenario and XCTest method in the files `git grep -l <script> -- 'crates/*/tests/**' 'crates/wolf-macos/Tests/**'` names, and have the test writer's snapshot run include them. Here PG1 would have been red before `coder-1` started, which may have spared the first dispute's $7.78 and `coder-1`'s 35 minutes (a guess).
2. **Have a plan that rewrites a test's opening re-measure that test's falsifier.** This builds on [in-place-rest-23](in-place-rest-23.md) recommendation 2: in `architect.md`, a falsifier row of a corrected test names a command that showed the red, or says "unmeasured" and names who runs it first. EF3, EF5 and EF6 lost the wait E10 needed when plan 1 corrected them, and the second dispute cost $4.40.
3. **Fail a changed doc comment line over 100 columns.** This is [pane-search-3](pane-search-3.md) recommendation 6, come up again, here seven lines and a notes pass of two owners; a `tools/doc-lint` rule over the lines added since `WOLF_GATES_BASE`, with table rows exempt, would have closed it.
4. **Let the notes-pass coder skip the gate Regina runs next.** In the notes pass section of `.claude/skills/regina/agents/coder.md`, treat the coder as the test writer is treated: a changed file is dirty, so `check-implementation-notes-last` never skips, and `gate-implementation-notes-last` sends a red back to `coder-notes`. That would have saved most of `coder-4`'s 13.5 minutes. With [pane-search-8](pane-search-8.md) recommendation 3, measuring the skip from the last passed gate, it would save the second run too.
5. **Keep base64 payloads out of the reviewer's prompt.** This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, come up again at 180,931 of 205,982 bytes.
6. **Build the shared falsifier driver, and have it keep XCTest's `error:` lines.** This is [in-place-rest-3](in-place-rest-3.md) recommendation 5, come up again; review 1's note on M10's red is what the driver's filter should keep.
7. **Give CK13's GNOME leg a scenario of its own, or run it last in `clicks_on_an_edit_in_place_page_reach_neovim_under_cage`.** In `crates/wolf-gnome/tests/smoke_headless/edit_in_place_click.rs`, so that E7 fails on CK13's own message rather than on the next leg's panic (review 1, notes for the retrospective).
8. **Title a commit for the whole change it holds.** In `coder.md`, ask a coder whose `passed` follows a `rejected` coder to describe in its `message` all the uncommitted work, not only its own invocation's part. `8d9bbf04`'s title names one falsifier run for 28 changed files.
9. **For the person who writes the later task files.** Have task 4 or 5, which open `specs/edit-in-place-page.md` again, carry [pane-modes-2](pane-modes-2.md) recommendation 7's `restyle` step under "Tests" if either opens that section.

### Decisions this task made

The decisions of plans 1 and 2, in full, as `coder-2`'s and `coder-3`'s reports repeat them:

- **D1.** The block whose place and size the slot takes is the element of the range's first tag. For a tight item's text (a start span) or a raw-markup block (a comment), which have none, it is the element that holds its nodes. Its left edge is that element's content left plus a positive computed `text-indent`, and a hanging indent counts for none. A footnote's first paragraph, whose label the range hides, starts at the paragraph's own content left, where the label stood.
- **D2.** With no range active the cell is the body's: the code face's advance at the body's font size, on the body's line height. A paragraph's rows in Traditional and Modern are therefore 16 px where they were a code block's 14 px.
- **D3.** The grid's rows are counted in the body's line height, the same for every range. They cover the viewport for every block of the themes, since none has lines shorter than the body's (plan 1 P1).
- **D4.** The page announces, and both front-ends listen: `present()` sends `wolfgrid` when the columns `metrics()` answers differ from those it last answered. GNOME's `PAGE_GRID_JS` reports at each `wolfgrid`, and macOS gets the same through the `wolfPageGrid` handler, so nothing is asked of the page per frame.
- **D5.** The page compares with the columns it last answered, not the ones it last announced. A person sees the difference only after a pane resize the front-end asked about followed by a move to a block whose columns equal the last announced count.
- **D6.** The grid follows during a `/` or `?` line. The `:` line's window shown whole announces nothing.
- **D7.** A frame wrapped at columns its slot does not fit passes its act on (`carried`).
- **D8.** A point left of the slot at a drawn row's height lands on that row's first cell. One at an undrawn row's height answers `null`.
- **D9.** `activate()`'s cursorless follow takes the slot's first row as one cell of the range tall.
- **D10.** Every count of `view()`, and every scroll command's cell, is in the presented range's cell, so `Ctrl-E` in a heading's slot scrolls by its 48 px lines in Traditional.
- **D11 (plan 2).** The probe keeps its span of a hundred characters and its bold character, and the page sets the size it measures on that span, only when the span holds another size. The page keeps one probe and moves it into the key's span of each body it swaps in or measures, so a patch and a swap leave the same probe.
- **D12.** Manuscript's `pre { font-size: … }` stays, and the comment above it goes.
- **D13.** `PresentedFrame.columns` is `usize`, the window grid's `cols`, last in the frame. `PROTOCOL_VERSION` stays.
- **D14.** The new fixture is `geometry.markdown`, and `cell.markdown` stays as it is.
- **The orchestrator's choices**, as given: the grid follows the block; the right edge is the content column's; the line height is the block's; a range of several blocks takes its first block's place and size; and the window shown whole for a `:` line is drawn in the cell of the range that stands.
- **`coder-1`'s choices within plan 1's prose**, which plan 2 keeps: a head unit with no tag takes no size; `carried` is set only while a slot stands; and a `hit indent` point takes its height from the box the page drew for that row.

What a person must look at on a display, on macOS and on GNOME:

- A heading being edited draws its rows at its size and on its lines, and the grid re-wraps as the cursor moves between it and a paragraph, with one frame at the old width first (task 4 holds it back).
- A paragraph with a first-line indent, a list item, a nested item, a quote and a code block each draw their rows starting where their text does, and a click in a row's indent places the cursor at that row's start.
- A `/` search whose match is in a heading re-wraps the rows at the heading's columns while the line is open, and `Esc` lands back.
- A `:` line over a heading shows the window in the heading's cell.
- `Ctrl-E` and `Ctrl-D` in a heading's slot scroll by its lines.
- A pane resized while one block is active, then a move to another block and back, leaves the grid at each block's count (D5).
- Manuscript draws every block's rows at the editor's cell, indented as the block is.

# Pane search task 7: Normal-mode keys in a preview scroll its page

Last verified at commit `b0527f55a8bf3ed98d5925d5d359e694f9844553`.

This is task 7 of the request, `v02-preview-motions`. There were three plans. Plan 2 answered `coder-1`'s rejection of PN41's PW1, and plan 3 answered the Linux implementation gate's failure at SH7 of `edit_in_place_search`. Review 1 approved with two minor notes, which the notes pass fixed, and every later gate run exited 0 on both workers.

The 13 invocations cost $89.40 over about 277 agent minutes, from 07:36 to 12:47. `architect-1` ($24.76, 54 minutes), `test-writer-1` ($21.73, 60 minutes) and `coder-1` ($16.55, 97 minutes) were 70% of it. Each round trip and what it added, from the `result` records, with gate minutes read from the prompt and log file times:

| Cause                                   | Invocations it added                      | Cost  | Agent minutes | Gate runs it added                                                                          |
| --------------------------------------- | ----------------------------------------- | ----- | ------------- | ------------------------------------------------------------------------------------------- |
| `coder-1`'s rejection of PN41's PW1     | `architect-2`, `test-writer-2`, `coder-2` | $6.58 | 25            | none                                                                                        |
| implementation-1's Linux failure at SH7 | `architect-3`, `test-writer-3`, `coder-3` | $4.27 | 17            | implementation-2 (about 10 min), after implementation-1's Linux run (about 12 min) found it |
| Review 1's two notes                    | `test-writer-4`, `technical-writer-2`     | $0.97 | 2             | implementation-3 (about 9 min), documentation-2                                             |

## What went well

- **The probes measured Neovim's scroll rule before the plan designed on it (measured: plan 1 §3, M1 to M6).** `tools/nvim-probe.sh` gave the near and far thresholds at eight window heights, and its `--wolf` run showed Wolf's own global `<C-e>` in a fresh scratch. `tools/webview-probe.sh` gave a code line feed's box in both engines. PN24, written from M1 to M3, passed on `coder-1`'s first macOS run and is red under PN24a and PN24b.
- **Reusing `InputEvent::PageView` and `ViewAsks` left the session server and the pump's fusion unchanged (measured: plan 1 decision 9, review 1 §2).** No session code changed for the pager's view. Review 1 found no feedback loop, because `ViewAsks` drops a view equal to the last one forwarded.
- **`regina on linux` snapshots kept every Linux falsifier out of the workspace (measured: the `coder-1`, `coder-2` and `coder-3` reports).** Each of the 35 Linux reds of `coder-1`, PN41a, PN41b and SH7a made its edit inside its own command and printed its `git diff`. The local checksums stayed the same, so nothing had to be restored.
- **Bare headings from the coder kept the documentation gate green at its first run (measured: documentation-1 exits 0 on both workers).** Plan 1's diff created `notes/preview-navigation-measurements-scroll.md` with `## Neovim's scroll rule`, and plan 2's added `## A wheel's scroll`. So the spec's links met `md-link` at the implementation gate and `doc-anchor` at the documentation gate before the writer filled them.
- **`exit_bands_do_not_overlap` made the three new smoke bands a static check (measured: `test-writer-1` report, run 9).** It passed with `PG_EXITS`, `PW_EXITS` and `BD_EXITS` and their `SHARED_EXIT_BANDS` pairs before any smoke ran.
- **Task 6's two handoffs landed (measured: review 1 §4).** PJ10 holds an empty code line's place, red under PJ10z, and PN42 runs `:bd` in a preview pane, red under PN42a. These carry [pane-search-6](pane-search-6.md) recommendations 5 and 8.

## What did not go well

### Round trip 1: PN41 asserted one cursor move per wheel

- **The plan's PN41 row was neither measured nor marked unmeasured (measured: plan 1 §7, `coder-1` report).** It said a wheel "leaves exactly one change of the `wolf-pager:` line's `line=`", against the standing rule that each asserted value is measured or marked. Under `cage`, `coder-1` measured the cursor's lines between the markers twice: `[2, 3, 5, 6, 8, 9]`, then every line from 2 to 9.
- **The fact was already in the repository (measured: the note at `bc807a34`, `architect-1` transcript).** `notes/crates-wolf-gnome-src-preview-decisions.md`, "The page's view", said the scroll report "posts at most once per animation frame while the page scrolls". `architect-1`'s transcript holds no search for "animation frame". The note is about an edit-in-place page, and `tools/wolf-pointer-inject/README.md`, which a smoke's wheel goes through, says nothing of how a detent reaches the page.
- **The test writer's base run could not show it (measured: `test-writer-1` report, run 11).** On the base code no preview's page is asked a view, so PN41 failed at PW1 with `[]`. A probe that counted `scroll` events per detent under `cage` would have shown the frames before the test was written (a guess, which `coder-1` also makes).

### Round trip 2: the Linux gate failed at SH7

- **Plan 1's list of smokes for the coder left out `edit_in_place_search::` (measured: plan 1 §8 C5, plan 3 §1).** C5 named modules by their prefix, `preview*` and three `edit_in_place_*`. SH7 reads every `wolf-page-view:` line of its window through `SlLog::read`, and took the preview's new `{first, last}` view, which names no `frame`, as a view of version `None`.
- **`architect-1` saw the reader and its sweep searched no Rust test (measured: `architect-1` transcript, `git grep` at `bc807a34`).** Its grep for `VIEW_LOG_PREFIX|wolf-page-view` printed `edit_in_place_search.rs:198`, "A view is a `wolf-page-view:` line". Its sweep for a preview's page that is asked no view used the quoted pathspec `'crates/*/tests'`, which `git grep` matches against whole paths: at the landed commit it prints nothing, and `'crates/*/tests/**'` prints SH7's premise.
- **The same pathspec emptied two more sweeps (measured: as above).** `architect-1`'s two greps for `PageView` over `'crates/*/tests'` print 0 lines at the landed commit, against 7 over `crates/wolf-core/tests`, `crates/wolf-ffi/tests` and `crates/wolf-gnome/tests`. All three greps were also piped into `head`, which the instructions' sweep rule forbids, so a short answer did not look wrong.
- **SH7's premise linked the section the plan rewrote (measured: SH7's doc at `bc807a34`, plan 1's spec diff).** It cited `specs/edit-in-place.md#the-slice` for "A preview's page is asked no view", and plan 1 rewrote that section's "It asks nothing of a preview's page". [pane-search-6](pane-search-6.md) recommendation 2, sweeping a fact by every word that states it, came up again. A sweep of the links to the changed heading would have found it too: 28 files link `#the-slice`.
- **Both kinds of page share one log prefix (measured: plan 3 §1 and §2).** A preview's view and an edit-in-place view are both `wolf-page-view:` lines, with nothing naming the kind. Plan 3 filtered SH7 alone and left `SlLog` as it was, since `views_between` counts every view. The next smoke that reads edit-in-place views from that log can take a preview's for one.
- **Running it would have cost about half a minute (measured: `test-writer-3` report).** SH7's smoke passed in 31.54 s on the reworked test, against the $4.27 and the gate runs the table gives.

### The notes pass

- **Note 2: PN23's premise took the probe page's geometry for the fixture's (measured: review 1, `test-writer-1` probe 7, `coder-1`'s PN23 output).** `tools/webview-probe.sh --markdown` put the first paragraph's box at 1.03 to 22.95 px, and `PreviewViewFixture`'s page at 21.031 to 42.953. `test-writer-1` had read GNOME's places from 21 in its run 10. `tools/README.md` says the probe loads "core's page of an edit pane", and nothing about how a pane's page differs at its top; what makes the 20 px is a guess, the pane's root style.
- **Note 1: the scroll measurement note claimed that every command was run again (measured: review 1, `technical-writer-2` report).** `technical-writer-1` ran the both-sides loop at height 13 alone. Four other measurement notes under `notes/` say that their commands were run again and printed the same, and that convention may have invited a blanket one (a guess). Nothing else in the repository invited it, and nothing is recommended for it.
- **The pass's cost, by owner (measured: the `result` records).** The test writer cost $0.35 over 38 s, the technical writer $0.62 over 99 s, and the coder had no note and no invocation.
- **No check skipped its gate (measured: the prompt headers and gate logs).** `check-implementation-notes` found `test-writer-4`'s Swift doc comment uncovered, so implementation-3 ran on both workers for about 9 minutes. `comments_only` measured from `refs/regina/integration` and stopped at the task's `crates/wolf-core/BUILD.bazel`. `check-documentation-notes` ran documentation-2, and `check-implementation-notes-last` did not run.
- **[pane-search-6](pane-search-6.md) recommendation 3 came up again.** Measured from the commit implementation-2 passed, the notes pass's tree differed in one Swift doc comment, which `comments_only` might have passed (a guess: the script did not run on that base).

### Review 1's notes for the retrospective

- **No README of `crates/wolf-core/src/markdown/` states a decision for `pager.rs` or `window.__wolfPager` (measured: review 1, `technical-writer-1` report).** That README is 16,234 bytes, over its limit, so plan 2 left it closed. The rationale of decision 5, `zt` aligning the character's box, and of decision 6, the view's nearest unit, is in no decisions file, so a later agent could simplify decision 5. [pane-search-9](pane-search-9.md) recommendation 5, which names this README, came up again.
- **`specs/architecture.md`'s list of out-of-band facets does not name `pagers` (measured: review 1, plan 1 decision 17).** It also omits `markdown_cursors` and `in_place_bodies`, and no task opened the spec. It is for a person.
- **No test reaches three behaviours (measured: review 1 §3, plan 2 §2).** These are where the view puts the cursor when no character's box lies in the viewport, a key typed before the page answers a scroll, and on macOS a scroll that reaches the page over several frames. Plan 2 says the first needs an image or a raw block taller than the viewport, which nothing has measured in either engine.

### Work done twice and the slow steps

- **The test writer wrote the coder's code to compile its tests (measured: `test-writer-1` report).** Its `core_stubs.sh` and `ffi_stub.sh` stubbed plan 1 §4's types, `core_reference.sh` wrote `pager.rs` and `from_page` to §4's text, and a temporary `ZZPagerStubs.swift` stubbed the Swift side. `coder-1` then wrote all of it. [pane-search-3](pane-search-3.md) recommendation 2, itself [drag-and-scroll-6](drag-and-scroll-6.md) recommendation 3, came up again.
- **Only exit codes 1 and 2 were free (measured: `test-writer-1` report).** Each of the three new bands shares codes with another, through a `SHARED_EXIT_BANDS` pair. [raw-cmdline-10](raw-cmdline-10.md) recommendation 3 came up again.
- **The falsifiers ran one after another (measured: `coder-1` report).** `coder-1` ran 97 minutes for 50 reds, and ran the macOS ones apart from the Linux ones, since a Linux command snapshots the tree a macOS falsifier edits. [pane-search-6](pane-search-6.md) recommendation 6 came up again.
- One `regina on linux` command lost its `ssh` connection and was run again (`coder-1` report). That is the environment, and nothing is recommended for it.

## Recommendations

1. **Give the sweeps a pathspec that matches.** In `.claude/skills/regina/agents/architect.md`, beside the sweeps, say that a quoted `'crates/*/tests'` matches no file in `git grep`, and give `'crates/*/tests/**'`. Have a sweep that names its pathspec print each file count, so an empty search shows. `architect-1`'s sweep would have printed SH7's premise, sparing $4.27 and a gate run of about 10 minutes.
2. **List the smokes by what they read, not by their module's name.** In `.claude/skills/regina/agents/architect.md`'s rule for the GNOME smokes before the gate, have the plan list every scenario that reads a log prefix the change starts or stops writing, found by `git grep` of the prefix and its constants (`VIEW_LOG_PREFIX`, `SL_VIEW_PREFIX`). `architect-1`'s own grep named `edit_in_place_search.rs`, and the smoke takes about 32 s.
3. **Name a page's kind in the GNOME view log.** In `crates/wolf-gnome/src/pane_view/preview.rs`, write a preview's view under its own prefix or with a `kind=` field, and have `SlLog::read` in `crates/wolf-gnome/tests/smoke_headless/edit_in_place_view.rs` read only edit-in-place views. SH7's `named` filter could then go, and the next reader of the log could not take a preview's view for an edit-in-place one.
4. **Say where a smoke drives the wheel that a detent scrolls over several frames.** In `tools/wolf-pointer-inject/README.md`, beside the `axis <value> <discrete>` row, add that WebKitGTK animates a detent's scroll under `cage`, so a page's scroll report fires at several frames, and link `notes/preview-navigation-measurements-scroll.md#a-wheels-scroll`. The file is 9,272 bytes. Plan 1's PN41 row would then have had its premise in the file it drove, sparing $6.58 (a guess).
5. **Say how the web-view probe's page differs from a pane's.** Under `--markdown` in `tools/README.md`, or in `notes/tools-decisions.md` with a link, say that the probe's page lacks a pane's top offset, and give the `--root-style` that reproduces a preview pane's page if one does. `tools/README.md` is 14,978 bytes, so the sentence goes to the note unless something is cut. It would have spared review 1's note 2 and `test-writer-4`.
6. **Record the pager's decisions once the markdown README has room.** After the cut of `crates/wolf-core/src/markdown/README.md` that [pane-search-9](pane-search-9.md) recommendation 5 asks for, add a decision for `pager.rs` and `window.__wolfPager`. Put the why of decisions 5 and 6 in a decisions part beside `notes/crates-wolf-core-src-markdown-decisions-active-range.md`, which is 29,973 bytes and due to split.
7. **Measure a viewport that holds no character, then test it.** With `tools/webview-probe.sh`, load a page whose image or raw block is taller than the viewport in both engines, and read what `window.__wolfPager.view()` answers. Then add a case to `crates/wolf-core/tests/preview_pager.rs` or `PreviewPagerTests.swift` for decision 6, which no test reaches.
8. **For a person: `specs/architecture.md`'s facet list.** Either name `pagers`, `markdown_cursors` and `in_place_bodies` in it, or say that it names examples. Decision 17 left it, and no task may open the spec without the person.

### Decisions this task made

These are plan 1's decisions 1 to 17 and plan 2's decision 18, in full, as the task asks. Plan 3 made none.

1. A preview's keys are buffer-local Normal-mode mappings, which each scratch takes when `wolf_ensure_preview_buf` makes it. That includes one made again after `:bdelete` or `:bwipeout`. A key keeps a user's mapping when its global Normal-mode mapping, as the scratch is made, differs from the one it had as `init.lua` finished loading, before `init_user.lua`. M5 measured that a buffer-local mapping beats a global one, so without the check a user's global mapping would lose in a scratch alone.
2. The preview keeps its own running counts: `seq`, `cells`, `halves`, `pages`, `align` and `to`. It does not reuse the edit-in-place window's counts. Those exist only for a window `wolf_set_in_place` lists, and their `<C-d>` moves a cursor by a held view. A preview's half and page steps are counted as steps, and its page turns them into cells as it runs, so no key waits on a view.
3. The page follows the scratch's cursor through `follow`, a count of the window's cursor moves:
   - A report that `CursorMoved` runs counts one when the buffer or cursor differs from what the previous report found.
   - `gg` and `G` are mapped to Neovim's own motion, with its count, and count one even when the cursor did not move, so `1gg` reaches the page's top and `G` its end wherever the cursor stood.
   - The moves Wolf makes count none: the view's drag, `H`, `M`, `L` and a counted `zt`, `zz` or `zb`.
4. Neovim's rule for "just out of view" and "far", measured on the pinned Neovim (M1 to M3) and written in cells of the viewport, `n` of them: a place whose top lies less than `max(floor(n / 2) - 1, 2)` cells above the viewport, or whose bottom lies at most `ceil(n / 2)` cells below it, takes the least scroll. Any other is centred.
5. `zt`, `zz` and `zb` align the cursor's place, the box of the character under it, and not the box of the whole line. The task says "the cursor's block", and a line taller than the viewport would be pushed out of view by a whole-line alignment, which a character never is. For a cursor at a block's start, where the keys, `H`, `M`, `L`, the drag and `gg`/`G` leave it, the two are the same top line. The person can reverse this.
6. The page's view is the first and the last character of rendered text whose box lies wholly within the viewport's height. When no character's box does, both name the nearest unit with rendered text whole, the next below the viewport or else the last above it. That is where the cursor goes when the view holds no block: so `G` at the end of a document that ends in an image sets no cursor.
7. `H`, `M` and `L` pick among the view's lines with Vim's counts and middle rule. They go to the first non-blank, but to the view's first column on its first line when that line starts above the viewport. They add a jump, as Neovim's own do, and do nothing with no view held.
8. `<C-d>`, `<C-u>`, `<C-f>`, `<C-b>`, `<PageDown>` and `<PageUp>` ignore a count, as a window that edits in place's do.
9. The preview's view reuses `InputEvent::PageView`, so the pump's fusion of one window's views and the session server's driver-only rule (`specs/sessions.md`: "The server drops a page's view") hold unchanged. Core reads the view by the window's kind.
10. The pager's page logic is `window.__wolfPager` in `ACTIVE_RANGE_SCRIPT`, sharing its readers of parts and units. The list of `__wolfInPlace`'s functions in `specs/edit-in-place-page.md` therefore stays whole, and "Page rules" gains one paragraph of 547 bytes.
11. `Snapshot.pagers` is a facet that is published at each report, not at a flush: no front-end paints a preview's grid, and a key that changes nothing on screen gets no flush. A windows report drops the entry of a window that shows no preview.
12. Each front-end keeps the pager's records, the string last handed and the view asks, apart from an edit-in-place page's. A preview's page drops the edit-in-place records at every wake. A pager record is dropped at a full load, at the view's teardown and at every wake while the page is an edit-in-place one.
13. A cursor report is read through the newest body's map. A report that reaches core between a render and core's write of that render's text into the scratch is read through the newer text's map. That window is short and needs a source edit concurrent with a cursor move in the preview, so no tick check is built.
14. At a view, `wolf_set_pager_view` moves the cursor of the current window only in Normal mode, and that of a window that is not current in any mode.
15. The two key tests that typed `Down` in a clicked preview and read the cursor's line, macOS `ClickedPreviewTests` and GNOME `preview_click`, type `Right` and read the column instead: `Down` now scrolls the page.
16. GNOME follows no source cursor in a preview, only re-anchoring on a body push. So "a preview that follows its source's editor cursor moves the scratch cursor" is tested on macOS, the front-end that follows one.
17. `specs/architecture.md`, which the task does not open, lists the out-of-band facets and does not name `pagers`. No sentence there becomes false, so it is not edited. The retrospective lists it for a person.
18. A scroll that reaches the page over several frames moves the scratch's cursor at each view a front-end forwards during it, and never waits for the scroll to settle.
    - Under `cage`, WebKitGTK scrolls the page for a wheel over several frames, and the pane's scroll report asks a view at each frame it posts in, so three detents moved the cursor a paragraph or two at a time. Each run left it on the first paragraph wholly in view.
    - The task's "after a wheel scroll, one cursor set and no scroll by Wolf" is tested as plan 2's section 2 says: PN26 for a scroll to one position, PN41 for an animated one, and PN26's `scrollCalls` and PN41's PW2 for no scroll by Wolf.
    - Moving the cursor once per gesture would need a timer in each front-end, and would let a key typed before the timer fired search from a cursor out of view. The person can reverse this.

The orchestrator's choices this task touched: none, as plan 1 says. None of them is about a preview's keys.

### What a person must look at on a display

From plan 1's section 12 and plan 2's section 12. On macOS and on GNOME:

- In a long preview, `j`, `k`, `5j`, `<C-d>`, `<C-f>`, `gg`, `G`, `40G`, `zt`, `zz` and `zb` scroll the page as a pager's do, no cursor or grid shows, and a key held down scrolls smoothly.
- A wheel or trackpad scroll, then `n`, finds the next match from the view, not from above it.
- `:bd` in a preview, then Preview again, and `j` scrolls the page.
- In a clicked preview, `:e `, `<Right>` and `<C-w>h` reach Neovim.

On macOS alone: with an editor and its preview beside it, a far cursor move in the editor makes the preview follow, and `n` in the preview then searches from what it shows.

On GNOME alone: in a long preview, a held wheel or a long trackpad fling scrolls smoothly while the cursor follows the view frame by frame, and `n` after it finds the next match from where the scroll stopped.

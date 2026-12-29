# Pane search task 9: the page reads the text of raw-markup blocks

Last verified at commit `3094e8517bd3454978bae3e1aa9fd1ef0f01e4f9`.

This is task 9 of the request, `v04-raw-block-text`. There were two plans. Plan 2 answered `coder-1`'s rejection of the test writer's fixture `crates/wolf-core/tests/testdata/active-range/raw-text.markdown`, confirmed three of `coder-1`'s departures from plan 1, and added one checker rule. Review 1 approved with four minor notes, which the notes pass fixed. Every gate run exited 0 on both workers at its first try: implementation-1, implementation-2, documentation-1 and documentation-2.

The 10 invocations cost $88.51 over about 264 agent minutes, from 18:24 to 23:13 (measured: their `result` records and the prompt file times). `architect-1` ($24.15, 56 minutes), `coder-1` ($17.11, 65 minutes) and `test-writer-1` ($14.55, 37 minutes) were 63% of it, and `reviewer-1` $9.74. Each round trip and what it added:

| Cause                                        | Invocations it added                      | Cost   | Agent minutes | Gate runs it added                                             |
| -------------------------------------------- | ----------------------------------------- | ------ | ------------- | -------------------------------------------------------------- |
| `coder-1`'s rejection of the fixture and RB6 | `architect-2`, `test-writer-2`, `coder-2` | $14.68 | 66            | none                                                           |
| Review 1's four notes to fix                 | `coder-3`, `technical-writer-2`           | $0.90  | 14            | implementation-2 (about 10 min), documentation-2 (about 2 min) |

Most of `coder-2`'s 45 minutes ran the 50-odd falsifiers that `coder-1` left undone when it rejected, which plan 1 had given `coder-1`. So the rejection's own cost was about `architect-2` and `test-writer-2`, $7.52 and 21 minutes, plus `coder-2`'s checker change and a second macOS gate run (an estimate from `coder-2`'s report, not a measurement).

## What went well

- **The plan's pairs blocks applied whole.** `tools/plan-diff.sh apply` exited 0 for `coder-1` on plan 1, `coder-2` on plan 2 and `technical-writer-1` on plan 1, and each of the eight spec edits ended at the size the plan predicted (measured: the three reports). No agent reworded a spec sentence the architect had already checked with prettier and `markdown_check.sh`.
- **A fixture's premises were run before the coder, in plan 2.** Plan 2 §8 had `test-writer-2` run the new fixture on both workers with the one line the checker could not parse yet dropped, by a `perl` edit inside the `regina on linux` snapshot and a saved copy on macOS. Both runs passed for $0.94 and 4 minutes, so `coder-2` met no premise failure. Plan 1 had no such step, which is the first finding below.
- **`tools/webview-probe.sh` made the reading reproducible in both engines.** Plan 2's M10 and `coder-2`'s M10L ran the same `readall.js` over the same two pages, and WebKitGTK answered WKWebView's lists node for node, flags included, so plan 1's branch for a differing engine did not fire (measured: `coder-2`'s report). The scripts are written out in `notes/raw-markup-text-measurements.md`.
- **A new fixture took one line in wolf-ffi.** `ACTIVE_RANGE_FIXTURES` in `crates/wolf-ffi/src/lib.rs` is a slice, as [pane-search-10](pane-search-10.md) recommendation 2 asked, so `raw-text` joined it with no length to bump (measured: `git diff b7087d28`).
- **The hand-offs of earlier reports were all carried.** KS1 parses every page script in `WolfKeyMapTests`, QM6 answers a view taken under a search line, `rich_snapshot` holds `pagers` and `scratch_writes`, and the walk note `notes/crates/wolf-macos/Tests/WolfMacOSTests/the-preview-walk.md` holds the display checks. These are [pane-search-8](pane-search-8.md) recommendations 2, 4, 5 and 7, and PN43 and PN44 are [pane-search-7](pane-search-7.md) recommendation 7.
- **The standing rule to run the whole gate before the first falsifier held.** `coder-1` ran the implementation gate's command once after writing the code, which is how the fixture's macOS failure surfaced in one run with all three themes named, rather than at Regina's gate.

## What did not go well

### Round trip: the fixture's hits could not hold on macOS, and RB6 could not go red

`coder-1` rejected on two counts, both in plan 1 §8.1's fixture, and on three false plan premises (measured: `coder-1`'s report and the rejection message).

- **`hit below Victor` had no gap below it on macOS.** The fixture's page was taller than `PreviewActiveRangeDomTests`' 600 px viewport, so each theme failed `premise: step 1 (hit below Victor): the point's height 634 lies outside the boxes' gap Some([668.0, 600.0])`. GNOME passed, since its viewport is taller. `crates/wolf-core/tests/README.md` already says the harnesses lay a page out at different sizes and links each one's height, so the fact was written down.
- **No hit in the fixture judged anything.** The fixture had no `present` step, and `hit()` answers `null` with no presentation, as `specs/edit-in-place-page.md`, "What is under a point", says. `architect-1`'s transcript holds that sentence (measured: a search of it), yet plan 1's RB6 row wanted `Victor paragraph.`'s end from such a hit. So RB6's falsifier left its test green on Linux.
- **Why no one caught either before the coder (measured).** The fixture's `raw`, `read` and `open` lines are grammar the coder adds to `Fixture::parse` in `crates/wolf-core/src/markdown/active_range_metrics.rs`. Until then the fixture does not parse, so `test-writer-1` could run neither AR1 nor the DOM tests over it (its report, item 9), and plan 1 §11 asked it for no run of them. The architect's probes ran in `tools/webview-probe.sh`'s page, whose size is not a pane's ([pane-search-7](pane-search-7.md) recommendation 5).
- **Three premises were false.** D4's "once per version" failed because the macOS DOM test runs in the app's own preview, whose front-end hands the page its own `read(q, 1)` before the scenario runs; the test's doc comment says it runs "through the app's own path", but no plan premise named the consequence. D10's one record per pane failed because each wake drops the other kind of page's records, and D2 left `shown` unset on a page with no presentation. `coder-1` worked around all three, and plan 2 §2.2 confirmed each as written.

A base run of the fixture with its new-grammar lines dropped, as plan 2 §8 ordered, would likely have failed the `below` premise at `test-writer-1`, since that premise is judged with no raw-markup code at all; that is a guess, since no such run was made. It would not have shown RB6's problem, which only a parse-time refusal or a falsifier run shows.

### The notes pass

- **Notes 1 to 3: five doc comment lines over 100 columns, again.** `active_range_metrics.rs:1395` reached 155 and `:1731` 117, where each was under 100 at `b7087d28`, and `raw_text.rs:29` and `page_presentation.rs:543` reached 102 (measured: `git show f3b4f110` with `awk`). The task's standing rule had the agent print its changed lines over 100 columns, and `coder-2`'s report says "Every line I added is at most 100 columns". No width check appears in either coder's transcript (measured: a search for `length(...) > 100`, `wc -L` and `{101,}`), so the rule was stated and not run.
- **Note 4: a past-tense sentence in a decisions file.** `technical-writer-1` wrote "a record per body made the scenario's `read` answer `null`" in `notes/crates-wolf-core-src-markdown-decisions-raw-text.md`, describing the design `coder-1` replaced. Nothing in the repository invited it beyond the rule `CLAUDE.md` already states, so nothing is recommended for it.
- **Cost by owner.** The coder's notes, `coder-3`, $0.58 and 13 minutes, most of it its own run of the implementation gate for a doc-comment rewrap, which Regina's implementation-2 then ran again for about 10 minutes. The technical writer's, `technical-writer-2`, $0.32 and 1 minute. The test writer had no note and was not invoked, $0.
- **The checks.** `check-implementation-notes` and `check-documentation-notes` did not skip: `technical-writer-2` was sent by `gate-implementation-notes` and this invocation by `gate-documentation-notes`, each with `reason: zero`.

### Review 1's notes for the retrospective

- **`notes/crates-wolf-core-src-markdown-decisions.md` is 35,193 bytes and grew by 90.** `CLAUDE.md` splits a decisions file over about 30 KB, and the task's Sizes section said so, but plan 1 §10 set its limit as "< 50,000", the Markdown checker's, and `technical-writer-1` followed the plan. [raw-cmdline-13](raw-cmdline-13.md) found it at 35,115 and asked a later task to split it, and [flakes-and-followups-9](flakes-and-followups-9.md) recommendation 4, a `big-decisions` warning, came up again here.
- **Checks of `specs/raw-markup-text.md`, "What core takes", that no test isolates.** RX5's last assertion is refused by the version check, then "not asked", then "held", so it proves none of the three alone. The node-count and empty-node bounds, an answer that is not the spec's JSON, and a click on text that did not line up in a block where other text did are untested. The task's Tests section named three refusals and RX6a to RX6c are those three, so the task's list was met.
- **A live preview's own `read` may land mid-scenario on macOS.** The DOM test's preview front-end hands `read(q′, v′)` again for the body core's answer brings. Whether that call can land while `evaluateInPage` runs the scenario, changing `shown`, is unmeasured; every macOS run passed, so a flake there should be read with it in mind.
- **M6′ keyed 988 of the 1,000 blocks built from the long document.** `notes/raw-markup-text-measurements.md` records that the reason was not measured.
- **A README restates a rule `specs/sessions.md` owns.** `crates/wolf-core/src/session/README.md` gained "A page's `RawText` answer takes `input_role`'s default arm … so it claims nothing and the server's core holds the text", and `specs/sessions.md` says the same at its `RawText` paragraph. Plan 1 §10 asked for that sentence, against the task's standing rule, so the plan invited it.

### Work done twice and the slow steps

- **Every falsifier was hand-run through ad hoc scripts again.** `coder-2` wrote base64-carried Linux batch scripts and a local background script for about fifty falsifiers, and lost a batch when its `AR` shell variable shadowed the archiver variable `cc-rs` reads (measured: its report). This is [pane-search-10](pane-search-10.md) recommendation 3, the shared falsifier driver, come up again.
- **Several falsifier edits were behaviours with no one-line form.** RX3b's "keyed by unit index" and RY9's "appends after the last line" each needed a stand-in `coder-2` designed and checked against the plan's assertion; review 1 §4 found each one breaks what its row names. Plan 2 §7.1 gave its new rows as quoted lines that `grep -c -F` counted once, and those ran with no design work.
- **A whole Linux wolf-core run does not fit one `regina on linux` command.** `coder-1`'s `cargo test -p wolf-core` outran the 600 s bound, so it split the run by binary and left the rest to the macOS gate (measured: its report).
- **Plan 1's D6 cost figure misread its source.** It cited "1 to 10 ms on a 2.2 MB page" from `notes/preview-typing-path.md`, which measured that range for a 31-element body; `technical-writer-1` wrote the note's own figure (measured: its report).

## Recommendations

1. **Refuse a text hit with no present step in force, at parse.** In `Fixture::parse` of `crates/wolf-core/src/markdown/active_range_metrics.rs`, extend the error it gives for "`hit cell` with no present step in force" to `hit <kind> <needle>`. Plan 1's two hits judged nothing for that reason, and RB6 cost the round trip's falsifier half. An approximate `awk` over the fixtures found no text hit outside a presentation, so the refusal breaks none; that the reset steps are only `activate` and `deactivate` is a guess.
2. **Have a plan run a fixture's premises before the coder, with its new-grammar lines dropped.** In `.claude/skills/regina/agents/architect.md`, beside the standing rule for values a test asserts, ask a plan whose fixture uses checker grammar the coder adds to have the test writer run the fixture's DOM tests on the base with those lines removed, as plan 2 §8 did for $0.94. It would likely have caught `hit below Victor` at `test-writer-1` and saved most of `architect-2` and `test-writer-2`'s $7.52 (a guess, since the run was not made).
3. **Say in `PreviewActiveRangeDomTests`' doc which front-end calls reach its page.** In `crates/wolf-macos/Tests/WolfMacOSTests/PreviewActiveRangeDomTests.swift`, add that the app's own front-end hands the page every call it hands a preview, such as `read(q, v)` and `paint(s, v)`, before and while the scenario runs, so a plan that adds such a call accounts for it. D4's false premise came from that coupling, and the review's open race rests on it. Then measure the race of review 1's note, by logging each `read` the front-end hands during a scenario.
4. **Fail a changed doc comment line over 100 columns.** [pane-search-3](pane-search-3.md) recommendation 6, repeated by [pane-search-6](pane-search-6.md) recommendation 4, came up again for review 1's notes 1 to 3. A standing rule that asked agents to check by hand did not run, so only a `tools/doc-lint` rule over the lines added since `WOLF_GATES_BASE` would have spared `coder-3` and implementation-2's 10 minutes.
5. **Split `notes/crates-wolf-core-src-markdown-decisions.md`, and warn on a decisions file past 30,000 bytes.** [raw-cmdline-13](raw-cmdline-13.md) asked for the split at 35,115 and [flakes-and-followups-9](flakes-and-followups-9.md) recommendation 4 for the warning in `tools/lint/markdown_check.sh`. Plan 1 §10 gave the file the checker's 50,000 limit, which a warning at 30,000 would have contradicted at the architect's scratch-tree check.
6. **Add isolating rows for "What core takes".** In `crates/wolf-core/tests/preview_raw_text.rs`, add review 1's rows: an answer naming a stale version while the block is still asked with `read` true; one answer with two blocks of identical bytes and different nodes; an answer with an empty node; one with more nodes than bytes; and one that is not the spec's JSON. In `crates/wolf-core/tests/raw_markup_text.rs`, add a click on text that did not line up in a block where other text did. Each check of D5 then has a test that fails without it.
7. **Cut the session README's restated rule to its link.** In `crates/wolf-core/src/session/README.md`, the driver bullet's `RawText` sentence restates `specs/sessions.md`; link the spec's paragraph instead, as review 1 noted.
8. **Ship one falsifier driver under `tools/` that edits a copy of the tree.** [pane-search-10](pane-search-10.md) recommendation 3 came up again: `coder-2` wrote its own runner for about fifty edits and lost a batch to a shell variable name.

### Decisions this task made

Plan 1 §4's list, with plan 2's D2, D4 and D10 in place and its D18 added.

1. **D1. What the page reads.**
   - A raw-markup block's nodes are those `formOf` bounds for a `raw` tag: the siblings after its opening comment, up to its closing comment, a node that holds another unit's tag, or the end of their parent (`specs/edit-in-place-page.md`, "Hidden units").
   - Of the text nodes under them, a node is shown when it passes all of these: `counts()` passes, so not under `math`, the slot or a table's structure; it has no `script`, `style`, `template` or `noscript` ancestor; it has no `details` ancestor without `open` that it lies outside the first `summary` child of; and a range over it lays out a client rect with a width or a height.
   - M1 and M7 measured the rect test in WKWebView, and M2 found no `script` element there to exclude. The structural tests hold in both engines whatever WebKitGTK lays out.
   - **Line starts.** A line of the page starts at a node when it is the block's first shown node, or when a `br`, or a displayed block-level element, stands between it and the shown node before it (M3). The element must lay out a client rect, and its computed `display` must be other than `inline…`, `contents`, `ruby…` or `none`.
   - "Between" covers the ancestors of the node before that do not hold the node, and the elements that come after the node before and before the node in document order.
   - **Kept white space.** A node keeps its white space when its parent's computed `white-space` is `pre`, `pre-wrap` or `break-spaces`, or its `white-space-collapse` is `preserve` or `break-spaces` (M1: `pre`/`preserve`).
   - **What the page cannot tell.** These count as shown: text clipped by its box, under `visibility: hidden`, out of view by its position, or transparent (M1, M7). These count as not shown: text a form control shows through a box of its own, as a `textarea`'s or an `option`'s (M7). A `pre-line` node's line feeds are not kept, so they read as spaces (M7: `preserve-breaks`).
2. **D2. What the page counts.**
   - The page keeps the latest question `read(q, v)` recorded. `read` takes `v` as the version of the body the page shows (`shown`), as a preview's `paint(s, v)` does, and `present()`, a swap and a patch set `shown` as before.
   - It counts a raw-markup block's rendered text as its reading only while that question names `shown` and does not list the block. Otherwise it counts none, as with no question.
   - It reads a block only for a question that asks it to, or at the first call that needs the text of a block it counts: `paint()`'s repaint, `mark()`, `hit()` and the pager's `present()` and `view()`. It never reads a block that shares a line with its active range, and stores no reading for one (M3: such a block reads empty).
   - A reading is kept in a `WeakMap` keyed by the block's opening comment node. It holds while that comment and every node read are connected, so a node the engine shows or hides after the read shifts no range. A `details` the reader opens is one such node (M3).
   - The preview's patch rule and core's patch keep the nodes of a block they keep, so a reading holds across both. A block whose nodes went is read anew.
   - **Rule 6, read only what is asked.** A question names every block the page reads: those it asks the text of, and, by leaving them out of `asks`, those core holds the text of, which the page reads when a call first reaches them. The page never reads the body's blocks at large.
   - **Limit.** Text a click reveals, as in a `details` opened after the read, is not in the block's rendered text until the block's source changes.
3. **D3. The question.**
   - `markdown::raw_text::question(snap, win) -> Option<String>` answers `{"version":v,"asks":[[first,last,read],…]}`. Its body is a preview window's newest body of its source, or an `in_place` window's frame's body. Each raw-markup block that `body.projection.pending()` lists appears, in unit order, by its unit's lines.
   - `read` is true unless the body is not its source's newest, or, for an `in_place` window, the block shares a line with the frame's `table_first..=table_last`. The function answers `None` for a window with no such body.
   - So core asks a block's text in each body that holds it until it holds an answer, and in no body of the source after that. Every window showing a body carries its one question, and the first answer ends it for all of them.
   - A block of HTML comments and white space alone, as `is_comment_only` reads the text of its `Html` events, is never pending, so never asked (rule 8). Its page reading is empty (M3: `21-22`).
4. **D4. The answer.** The page answers `{"version":v,"blocks":[[first,last,[[text,starts_line,kept],…]],…]}`, with `text` each shown node's `data`, or `null` when it reads no block.
   - On every call it answers each block the question lists with `read` true that shares no line with its active range, while the question names `shown`, from a kept reading where one holds. It keeps no record of what it answered: a front-end hands a question again only when its pair changes (D10), and core refuses a block whose bytes it holds text for (D5).
   - After any question, `read()` repaints and marks as `paint()` does.
5. **D5. What core takes.** The renderer checks each answer against the published snapshot when the input pump reaches it.
   - An answer that does not parse is refused whole. So is one whose `version` is not that of `question(snap, win)`.
   - Then each block is checked on its own. It must be a raw-markup unit of that body, by its first and last line, or it is refused as "a block the body lacks". It must be listed with `read` true, or it is refused as "not asked". Its bytes must hold no text core holds, or it is refused, since the first answer stands.
   - It must have at most one node per byte of the block's source, with no empty node, and node text of at most `RAW_TEXT_GROWTH` (3) times those bytes, or it is refused as "past a bound".
   - A refused block changes nothing, and the answer's other blocks are held.
   - Core holds each source's texts in the renderer, keyed by the block's source bytes. At each publish it keeps only those whose bytes a raw-markup block of the newest body holds. So what it keeps is bounded by the newest body's blocks, each by three times its bytes.
   - Three times bounds a node's UTF-8 against its source, since a `NUL` byte becomes `U+FFFD`'s three bytes, and no character reference writes more than three bytes for each of its own.
6. **D6. An answer makes a new body.**
   - An accepted block with a node marks its source due. The pass renders the source again with every text core holds, and publishes a body at the same tick with a new version. `push_body` points the frames at that tick, and `marks`, to it, as it does for a body rendered again after a colour change.
   - A block answered with no node is held, so that later bodies do not ask, and brings no new body. Its page remembers it answered.
   - The cost is a render, and on the page a patch that changes nothing, once per new block text; `notes/preview-typing-path.md` measured 1 to 10 ms for each update of a 31-element body.
7. **D7. The matches, for each kind of window.**
   - **A preview.** The new body's text is written by `specs/preview-navigation.md`, "The buffer", so only the block's lines change. The tick that write leaves gets its list with no key typed (M4), and `preview_matches` maps it through the new body. Until then it answers none, and the page keeps its string.
   - **An `in_place` window.** Its frame names the new body at once, so `search_paint` maps through the new projection at the frame's tick.
   - `paint(s, v)`, and an `in_place` page's `shown`, paint only a string for the body the page shows. Either way the page counts the block only once it shows the new body, whose question does not list it.
8. **D8. Lining up.**
   - At a raw-markup block with held text, the `Projector` seeks each node's text, byte for byte, in the block's source. It searches from the end of the last node found, or from the block's start. The first place found is the node's source, recorded `exact`.
   - A node not found is a run of the unit's text that maps from no byte (`Projection.unmapped`), so no source range covers it.
   - **Points.** "Before the first rendered text after it, or after the last when none follows" is judged by the text that lined up. A unit whose text has none that lined up puts every point at its start. Such a unit counts as having rendered text for "the next unit in document order that has some".
   - **Clicks.** `to_source` keeps its rules over the lined-up stretches. A click on a lined-up character lands on that byte, where on the base it landed on the block's first line at column 0. A click on text that did not line up lands at the start of the next lined-up text, or the end of the last, or the block's first line's first byte when none lined up.
   - **The miss.** A word that also stands earlier in the block's source lines up with that earlier place.
9. **D9. A preview's lines.**
   - Each node that starts a line ends the line before. A kept node's text stands as it is, and each `\n` in it ends its line at a line feed: `feed` true.
   - In collapsed text, each run of spaces, tabs, line feeds and carriage returns is one space between text on its line, across nodes, and none at a line's ends. A line with no byte is no line.
   - `TextMap.squeezes` records each space that stands for a run of more than one byte. To and from the page, a byte of a line maps at its distance from the line's run, plus, for each squeezed space before it, that run's length less one.
10. **D10. The front-ends.**
    - Each hands `window.__wolfInPlace.read(q, v)`, with `q` the question core answers for the window and `v` the version of the body it last brought into the page. That is GNOME's `loaded.body_version` and macOS's `pageBodyVersions[win]`, as they are for paint.
    - It hands it whenever the pair differs from the one last handed, in the same pass and after that pass's present and paint. For a preview that is after the match string and before the pager's presentation. For an `in_place` page it is after the present, patch or swap script, from the same snapshot read as the frame.
    - It forwards a string answer unread as `InputEvent::RawText { win, answer }`, and reads nothing in either.
    - Each pane keeps two records of the pair last handed, since each wake drops the other kind of page's records. GNOME's `raw_handed` is dropped by `drop_page_records` and by `present_refused_page`, and `pager_raw_handed` by `drop_pager_records`. macOS's `rawQuestions` is cleared by `forgetPageRecords(win:)` and at a refused patch, and `pagerRawQuestions` by `forgetPagerRecords(win:)`; a restart clears both.
11. **D11. The input path.**
    - `InputEvent::RawText` is not typing and not fast input. The input pump hands it to `PreviewRenderer` as it drains it, never to Neovim, so it is checked against the snapshot published when the pump reaches it.
    - Through a session it is a `send_input` op whose role is `DriverRole::Other`, by `input_role`'s default arm, so any client's page may answer and it claims nothing.
12. **D12. The wire.**
    - `Projection` gains `pending: Vec<u32>` and `unmapped`, as `[unit, at, len]` triples, and `TextMap` gains `squeezes`, as `[line, at, len]` triples, each `#[serde(default)]`. `PreviewBody` gains no field.
    - Bodies carry them through `Published::PreviewBody` and `attach`. With the new `InputEvent` variant, `PROTOCOL_VERSION` rises from 36 to 37.
13. **D13. Trust.** The answer is the document's content, so D5 checks it. The page logic reads with the DOM's own nodes and computed styles and parses no markup, and page script stays off.
14. **D14. Two blocks with the same bytes take one text, the first answer's.** Both may be asked in one body, and the second is refused, since the first stands. A page counts its own reading of each, so a second block whose context changes what it shows differs there. The spec states this as a limit.
15. **D15. Task 7's hand-off.**
    - In an image taller than the viewport, the pager's view names the next unit below, whole (M5). PN43 tests it in `PreviewPagerTests.swift`, and it passes on the base.
    - A document can end in a raw block taller than the viewport, with its one word at the top. Scrolled to the end, no character is in view and no unit lies below. The view then names the block itself, whole, once core holds its text, where the base names the unit above. PN44 tests it.
16. **D16. Task 8's hand-offs.**
    - The page scripts are parsed in `WolfKeyMapTests` (KS1). Its target links WolfKeyMap, and through it the FFI's free functions, as `PreviewScrollSeamTests` calls `wolf_ffi_preview_patch_js()`, and it imports JavaScriptCore.
    - `rich_snapshot` takes a `Pager` with `search` and `land` set, a `scratch_writes` entry, and a body with `pending`, `unmapped` and `squeezes` (RX11a to RX11e).
    - A view taken under a search line is answered after `<Esc>` in `PreviewSearchTests.swift` (QM6).
    - The display checks go into a walk note beside the edit-in-place walk, linked from the README's bullet.
    - `EditInPlaceSearchTests.swift` is not opened, so ES4 keeps the falsifier it shares.
17. **D17. The orchestrator's choice this task reverses**: until this task a raw-markup block had no rendered text, "So a match in it gets a marker at the next unit's start … and it is in no preview's searchable text". Its lined-up text is painted, and its lines are searchable in a preview.
18. **D18. A hit before the read step.** The checker judges a `hit at` on a raw-markup block's text before a fixture's `read` step. It wants that block's unit at offset 0, since the page counts none of the block's text until core's question leaves it out. So `raw-text.markdown` judges D2 on both sides of its `read`, with `Victor` presented at each hit.

The orchestrator's choices this task touched: it reverses "Until task 9 lands, the text of a raw-markup block is no unit's rendered text" (D17). It keeps "The marker stands where the hidden text would be" for a match in a tag, a comment or text that did not line up (D8), and "Every visible pane shows the typed pattern's matches over its own text", which reaches a raw block's lines in a preview.

### What a person must look at on a display

On macOS and on GNOME:

- In a preview of a document with `<div>`, `<details>`, `<table>` and `<pre>` blocks: `j` and `k` scroll through the raw blocks as through any block; `yy` on one yanks its text as the page shows it; and `/word` finds and paints a word in one.
- In an edit-in-place page with the cursor elsewhere, `/word` paints a match in a raw block's text, and a match in a tag or an attribute shows a marker. In `<div class="note">note</div>`, the attribute's match paints the word and the text's match gets a marker.
- In a preview, a `details` opened by a click leaves the matches after it in the same block on their words, and its revealed text is not found until the block changes.
- In an edit-in-place page, a click on a raw block's text puts the cursor on that character in the source.
- With an editor pane and its preview beside it, typing in a raw block keeps the preview's text and matches up, with no flicker of the page.

# Send a typed search pattern's matches at each key (`s01-typed-matches`)

Last verified at commit `5afdc4ab186447c58005aac44ed7a38f9b6a2859`.

This was `s01-typed-matches`, task 2 of the eight of the `pane-search` request. While a `/` or `?` line is open with `'incsearch'` and `'hlsearch'` on, `runtime/nvim/init.lua` reads the typed pattern at each `CmdlineChanged` and sends each in-place buffer's matches of it as `wolf_search_matches`, with no protocol change. `f47bf5bc` holds the code, specs and tests, `71163490` the notes, and `94b39fd6` and `5afdc4ab` the notes pass.

There was one round trip: `test-writer-1` rejected plan 1 on two premises, and plan 2 accepted both. Every gate run Regina made passed on both workers, and review 1 approved with two minor notes. The nine invocations cost $44.77 and 137 minutes of agent time, from 11:34 to 14:15 (measured: their `result` records and the evidence files' times).

- `architect-1` $19.25 (161 turns, 48 minutes), `architect-2` $8.40 (88 turns, 23 minutes), `reviewer-1` $5.87 (46 turns), `test-writer-1` $5.30 (57 turns, 18 minutes).
- `coder-1` $2.59 (47 turns, 28 minutes), `technical-writer-1` $1.76, `test-writer-2` $0.88, `technical-writer-2` $0.36 and `coder-2` $0.35.

## What went well

- **Running the plan's coder diff before any coder caught both wrong premises (measured: `test-writer-1` report).** `tools/plan-diff.sh extract plan-1.md coder` gave the test writer the whole change, and the instructions' standing rule had it applied in a `regina on linux` snapshot and the new tests run against it. SM11 and TY6 failed there, so no gate and no review ever failed on either. The fix cost `architect-2` and `test-writer-2`, $9.27 and 29 minutes.
- **Each rejection came with the probe that refuted it (measured: `test-writer-1` report, plan 2 "Disputes decided").** `tools/nvim-probe.sh` turned both premises into one quoted command each, a `--keys '/alpha<CR>'` cursor record and a `matchbufline()` call, so `architect-2` accepted both without re-deriving them. `technical-writer-1` re-ran every block of the new note against the landed runtime and found one clause to correct (its report).
- **`plan-diff.sh` again carried every owner's change with no hand edit,** as [pane-search-1](pane-search-1.md) recorded. Review 1 §1 found the code and specs identical to plan 2's coder diff, and `test-writer-2` applied its block in one command.

## What did not go well

- **SM11: requirement 2 stated a premise that the instructions' own probe limits (measured: `test-writer-1`'s probe, plan 2 M9).** Requirement 2 says incremental search "has moved the current window's cursor to the match it would land on". The probe the same file quotes says "The four keys came in one input, so Neovim searched only for the last", and `specs/architecture.md` says core fuses a run of `Key` events into one `nvim_input`. So with `/alpha<CR>` the cursor stays on the start line at every `CmdlineChanged`, and a list cut at `MATCH_LIMIT` was cut around the wrong line.

  Plan 1's M1 and M7 measured only lines with no key after the last, and M8 saw "`/alpha<CR>` sent nothing at `<CR>`" and read it as the design working (plan 2 "Disputes decided"). D15 changes the design so the close re-sends a full list, and D18 makes SM11 queue its keys through `feedkeys()`, since core's input pump may split a `feed` and let SM11 pass under its falsifier.

- **TY6: a spec sentence stood in for a measurement (measured: `test-writer-1`'s probe, plan 2 M10).** `specs/edit-in-place.md` said "A match of no text is left out", and plan 1 predicted `alpha\|`'s own list from that sentence. `matchbufline()` ends a line's matches at its first match of no text, so the second `alpha` of the line is never found. The architect's definition already marks a value read from a doc as unmeasured, so this was a miss of an existing rule, and D17 makes the spec name the stop, which closes the cause in the repository.
- **The coder diff linked headings of a note only the technical writer creates (measured: `coder-1` report and transcript, review 1's first retrospective note).** `md-link` failed `coder-1`'s first macOS gate run, since `WOLF_GATES_DOCS_PENDING=1` skips only `doc-anchor`. Plan 1 and plan 2 proved their links on a scratch tree holding every draft. The fix cost a warm second gate run of about two minutes, and `technical-writer-1` had to delete the coder's bare file before its `new file` diff would apply.

  This is [in-place-rest-30](in-place-rest-30.md) recommendation 3, come up again. The architect's system prompt for both plans holds no sentence on bare headings (measured: a search of `architect-1`'s and `architect-2`'s system prompts). `test-writer-1` met the same order from the other side: its module doc quotes its own `ty.lua` probe because the plan's `read.lua` would live only in a note written after the implementation gate.

- **Plan 1's falsifier table had a duplicate and a gap (measured: `test-writer-1` report, review 1's third retrospective note).** C3b had C3a's effect, since `matches_everything("")` answers true, so it tripped a different poll than the table said; plan 2 D20 retires it. IS15, whose assertion the change alters, had no ID, so `coder-1` invented X1 for it. Neither cost a round trip.
- **A one-sentence spec fix ran the whole implementation gate on both workers (measured: `implementation-2` logs and file times).** `coder-2` reordered one sentence of `specs/edit-in-place.md`, and Regina's gate ran from 14:04:48 to 14:12:42. Both workers' first line reads `markdown_only: crates/wolf-core/BUILD.bazel changed since …`, against `refs/regina/integration` on macOS and `HEAD^` on Linux, so the base spans the whole task. This is [session-d-4](session-d-4.md) recommendation 1, come up again.
- **The architect was 62% of the cost (measured: the `result` records).** `architect-1` and `architect-2` cost $27.65 of $44.77. Most of `architect-1`'s 161 turns went to porting Neovim's `skip_regexp_ex()` and its kin, fetched by `curl` from Neovim's repository at `v0.12.6`, and checking the port on 289 lines (its transcript, plan 1 D2). It is the pattern [pane-search-1](pane-search-1.md) recorded; the task asked for that port, so nothing in the repository invited it.
- **An earlier recommendation for this request's task files did not reach this one.** [pane-search-1](pane-search-1.md) recommendation 5 asks for "the implementation gate's command on macOS" in the standing rule, and this task's instructions still say "the whole gate on macOS". It cost nothing here: `coder-1` ran only the gate's command, twice for the `md-link` reason above. Its recommendation 2 came up again as D12, a 14-byte cut so that `runtime/nvim/README.md`, at 15,299 bytes, does not grow.

### The notes pass

Review 1 gave one note to the coder and one to the technical writer, and none to the test writer, so `test-writer-notes` did not run: `coder-2`'s turn names `reviewer` as its sender. `coder-2` cost $0.35 (10 turns, 134 seconds) and `technical-writer-2` $0.36 (11 turns, 66 seconds), and both notes are fixed as worded. Neither `check-implementation-notes` nor `check-documentation-notes` skipped its gate, since `technical-writer-2`'s and this invocation's senders are the gates, and `check-implementation-notes-last` did not run.

The coder's note reordered a clause of plan 2's drafted spec sentence, and the technical writer's said "heredoc", as plan 1's step did, where `coder-1` passed the script to `printf`. Nothing in the repository invited either.

### Decisions this task made

Repeated in full from plan 2, which restates plan 1's D1 to D14, amends D5 and adds D15 to D20. The agents' own departures follow the list.

- **D1. No new notification or field.** A typed list travels as `wolf_search_matches` `(buf, tick, flat)`, so `Snapshot.search_matches`, `projection::search_paint` and the pages take it unchanged, and `PROTOCOL_VERSION` stays 31. Task 8 extends the send by adding a preview's buffer to the buffers `send_matches` walks.
- **D2. The reader is a port of the pinned Neovim's reading rules, measured against Neovim.** It ports `skip_regexp_ex()`, `skip_anyof()`, `do_search()`'s offset and `;` chain and `empty_pattern_magic()`, read at `v0.12.6`, and agreed with Neovim on 287 of 289 lines.
- **D3. Neovim's state is not read through a decoration provider**, since at a key typed with others pending a provider still reads the last search's pattern.
- **D4. Read and sent at each `CmdlineChanged` of the held line**, not at `SafeState` in Command-line mode, so the number of sends does not depend on how keys batch.
- **D5, amended. One key for own and typed lists.** `match_key(buf)` answers the typed pattern's key while a line is held with both options on and holds text, and the own key otherwise. A key equal to the last send's sends nothing, so a `<CR>` whose search sets `@/` to the typed pattern sends nothing, unless the list reached `MATCH_LIMIT` (D15).
- **D6. Requirement 4 over Neovim.** With nothing typed the own list stands, though Neovim highlights nothing on a line emptied by deletion. The spec names the difference.
- **D7. A line Neovim takes to match everything sends an empty list**, a port of `empty_pattern_magic()`.
- **D8. An empty pattern is the one before it**, `@/` for `//e`, and in a chain the pattern before it.
- **D9. The text Wolf cannot read as Neovim does** is a `;` chain whose earlier search finds nothing, which the spec names.
- **D10. `own_matches` becomes `matches_of`.**
- **D11. The state belongs to the line's `cmdlevel`**, as the window shown whole does. A `:` line is never held.
- **D12. `runtime/nvim/README.md` may not grow**, so its sentence on `wolf_scroll_to_row`, which restates its spec entry, goes.
- **D13. Existing tests the change makes false**: IS5 counts 3 sends, IS15 counts 4, and SM11 waits past the typed lists.
- **D14. The new tests go in `crates/wolf-core/tests/edit_in_place_typed_search.rs`**, with only TY1 also run through a session server.
- **D15. The close sends a full list again.** A list sent while the line was open that reached `MATCH_LIMIT`, those of no text counted, is sent again by the `SafeState` after the close, found nearest the cursor's line then. Rejected: forgetting every typed list at the close, which races any test that counts sends; the cursor's line in the typed key, which an offset such as `/alp/+1` would make send against requirement 10; and naming a limit instead.
- **D16. Where the cursor stands while a pattern is typed.** Requirement 2's premise holds only at a key with no other pending, and "A typed pattern" says so in a paragraph of its own.
- **D17. TY6 types `/beta\|`**, whose typed list is `[]` and whose own list is `BETA`. The spec's list of differences from Neovim's highlight names `matchbufline()` ending a line's matches at its first match of no text.
- **D18. SM11 types its search through `feedkeys()`**, which queues every key at once, since through core's input pump a split between the `a` and the `<CR>` would let SM11 pass under C13a.
- **D19. `search_paint_cost` waits for `alpha`'s five-byte list**, since the typed `a` list can come first and would be timed in its place.
- **D20. C3b is retired**, since its edit has C3a's effect, and C3d replaces it.

The agents' departures, each accepted: `coder-1` created a bare `notes/edit-in-place-measurements-typed-search.md` with the two headings the spec links, and gave IS15 the falsifier ID X1. Plan 2 kept `test-writer-1`'s six departures: TY2's premise check before its sync, the recorder's own JSON, TY6's request after each way out, TY9's wait on the second window's frame, IS15's premise P22 and the module doc quoting `ty.lua`.

The orchestrator's choices this task touched: a `:` line stays as it is and sends nothing for a typed key (requirement 8), and every visible pane that edits in place shows the typed pattern's matches over its buffer's text, with previews left to task 8.

What a person must look at on a display, on macOS and on GNOME:

- With two panes that edit in place, side by side, on one Markdown file, typing `/alp` slowly in one paints the matches of `a`, then `al`, then `alp` on the other's page at each key. `<Esc>` puts back the highlights the other page showed before the line, and `<CR>` keeps those of `alp`.
- The same with the panes on two files.
- The pane the line is typed in still shows its window whole while the line is open, and draws no rendered unit.
- A preview pane beside them takes no match.
- In a document with more than 5,000 matches of a pattern, `/pattern<CR>` typed or pasted fast lands with the matches around the landing match highlighted on another pane's page.

## Recommendations

1. **For the person who writes this request's task files: state the landing match's premise as conditional in tasks 3 and 4.** `s02-landing-range` frames "the match the search would land on", the premise SM11 broke. Have those task files say the cursor stands on it only at a key with no other pending, link `specs/edit-in-place.md#a-typed-pattern` and `notes/edit-in-place-measurements-typed-search.md#the-cursor-while-keys-are-pending`, and ask each plan to probe a line typed with `<CR>` in the same input. Here that would have spared `architect-2` and `test-writer-2`, $9.27.
2. **Carry the headings a coder link needs in the coder diff.** [in-place-rest-30](in-place-rest-30.md) recommendation 3 came up again, as did review 1's first retrospective note. In `.claude/skills/regina/agents/architect.md`, under the lint considerations, have the plan run `doc_lint --root` over its scratch tree after the coder's step alone, and write a note the technical writer fills as the coder's bare file plus the writer's change to it. It would have spared `coder-1`'s second gate run and `technical-writer-1`'s delete and re-apply.
3. **Give every test whose assertion the plan changes a falsifier ID.** This is review 1's third retrospective note. In `.claude/skills/regina/agents/architect.md`, beside "Each pair of one test and one such edit is a falsifier", say that a changed existing test, as IS15 was, gets its own row. `coder-1` would not have had to invent X1, and the review would not have had to accept it.
4. **Measure a notes pass's Markdown-only change from the commit the last gate passed.** [session-d-4](session-d-4.md) recommendation 1 came up again. Here it would have spared about eight minutes of both workers' build and test steps for one reordered spec sentence.
5. **For the person who writes task 8's file: add a case typed from a window that does not edit in place.** This is review 1's second retrospective note. Requirement 1 says "in any window", but every TY case types from a window that edits in place, so a check in `hold_typed` that the current window is in place would pass every test. A preview's window, which task 8 gives matches, is the natural place to type it from.

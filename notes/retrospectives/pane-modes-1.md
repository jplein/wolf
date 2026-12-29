# Move the projection into `specs/page-projection.md` (`r01-page-spec-room`)

Last verified at commit `c7c9464f2303e612108b6ac4bf710a9f9552c25b`.

This was `r01-page-spec-room`, task 1 of the `pane-modes` request. It moved "## The projection", with "A unit's rendered text", "Mapping" and "Painting", verbatim out of `specs/edit-in-place-page.md` into a new `specs/page-projection.md`. It retargeted every link into a moved heading, in specs, a README, notes, comments, the CSS and five string literals, and made four sentences name the new spec as the projection's owner. No behaviour, code or test changed.

There was no round trip. Both gates passed on both workers on their first run, and review 1 approved with no note, so no notes pass ran and none of `check-implementation-notes`, `check-implementation-notes-last` or `check-documentation-notes` was reached (measured: the prompt headers, where the reviewer hands to the retrospective with `reason: passed`). The five invocations cost $11.56 and 39 minutes of agent time (measured: their `result` records):

| Invocation           | Cost  | Turns | Minutes |
| -------------------- | ----- | ----- | ------- |
| `architect-1`        | $7.69 | 105   | 19.6    |
| `test-writer-1`      | $0.74 | 14    | 1.5     |
| `coder-1`            | $0.85 | 20    | 13.7    |
| `technical-writer-1` | $0.66 | 22    | 1.5     |
| `reviewer-1`         | $1.61 | 31    | 3.1     |

## What went well

- **`tools/plan-diff.sh` carried every edit again, and no agent edited a file by hand.** Plan 1 held one `moves` block and three `pairs` blocks, and each owner's `apply` exited 0 on the first try (measured: the three agents' reports; review 1 §1 D8 searched the transcripts for `Write` and `Edit` calls). The three owners together cost $2.25. This came up in [pane-search-9](pane-search-9.md) too.
- **doc-lint's `--root` run was the retarget list and its proof, as in [pane-search-9](pane-search-9.md).** With the move alone it printed 52 findings, 21 `doc-anchor` and 31 `md-anchor`, which were exactly the links the blocks retarget, and it exited 0 with every block in place (measured: `architect-1` on a scratch copy, then `coder-1` on the tree). `test-writer-1` used the same run on a scratch copy holding the coder's block, which showed before the coder ran that its seven test links would resolve.
- **The task instructions carried pane-search-9's lessons, and every prediction held.** They capped the new file's name at the length of `edit-in-place-page.md` for the README's sake, named the three proof tools, settled ownership by pane-search-9's D6, and asked for the owner sentences pane-search-9 had to leave. `coder-1` reported that "every predicted measurement matched", and review 1 found every size equal to the plan's table. The architect cost $7.69 against pane-search-9's $10.07, and that the instructions' settled choices account for the difference is a guess.
- **Every size limit held.** In bytes, at the landed commit and at `HEAD` (measured: `coder-1`'s and `technical-writer-1`'s `wc -c`, and review 1 §5):

| File                                       | Before | After  |
| ------------------------------------------ | ------ | ------ |
| `specs/edit-in-place-page.md`              | 47,818 | 41,894 |
| `specs/page-projection.md`                 | none   | 6,535  |
| `specs/markdown-stylesheet.md`             | 46,627 | 46,702 |
| `specs/edit-in-place.md`                   | 29,908 | 29,947 |
| `specs/preview-navigation.md`              | 25,005 | 24,984 |
| `specs/page-search.md`                     | 21,315 | 21,306 |
| `specs/preview.md`                         | 17,988 | 17,985 |
| `specs/raw-markup-text.md`                 | 12,250 | 12,235 |
| `crates/wolf-core/src/markdown/README.md`  | 15,983 | 15,980 |
| `README.md`                                | 3,957  | 4,009  |
| `notes/edit-in-place-plan.md`              | 37,963 | 37,954 |
| `notes/preview-navigation-measurements.md` | 30,091 | 30,088 |
| `notes/wolf-core/preview.md`               | 27,663 | 27,660 |

## What did not go well

No step was repeated. What follows cost time without rework.

- **A move of spec headings ran the full build and test on both workers.** Both implementation gate logs say `comments_only` refused `default.css` as "not Rust or Swift". The five retargeted string literals would have refused next, among them `Rule::anchor`'s `Painting` arm, a test's failure message and the JavaScript comments inside the page scripts, where `same-code` exited 1 (measured: plan 1 D7 and the owners' reports). `coder-1`'s own gate run took about 12 minutes and Regina's another 12 (measured: transcript timestamps and file times).
- **The same pattern recurs from task to task.** Lua refused in [pane-search-1](pane-search-1.md), `nvim.rs` in [pane-search-9](pane-search-9.md) and a JavaScript comment inside a Rust string in [pane-search-12](pane-search-12.md). Here it was CSS and anchored spec paths held as data. A spec anchor that code holds as a string, as `Rule::anchor`'s registry does, makes every move of a heading a code change, which also cost the plan two `same-code` runs per file and a JavaScriptCore parse of both page scripts.
- **The architect is still most of the cost of a verbatim move.** `architect-1` spent $7.69 of $11.56 and 105 turns. It wrote the plan 16 minutes in and patched it with `perl -pi` in 23 further tool calls (measured: its transcript). Most of its drafting was mechanical: plan 1 says each retarget "replaces `edit-in-place-page.md#<anchor>` with `page-projection.md#<anchor>`", the same `perl` substitution its `same-code` check applies, and it split about 40 such pairs by owner by hand. [pane-search-9](pane-search-9.md)'s architect did the same for $10.07.
- **The ownership table still has no row for a link that a moved heading breaks.** The instructions settled it by citing pane-search-9's D6, and `architect-1` still read `flow.yaml` and three agent definitions to confirm it (measured: its transcript, tool calls 22 to 26). [pane-search-9](pane-search-9.md) recommendation 1 came up again, its fourth appearance counting the reports it cites.
- **An over-limit README chose the new spec's name again.** `crates/wolf-core/src/markdown/README.md` was 15,983 bytes, so the instructions capped the name at 21 bytes and plan D1 measured the README after the retarget. It cost nothing here because the instructions settled it, but [pane-search-9](pane-search-9.md) recommendation 5 came up again, and the instructions still list four READMEs over 15,000.

## Recommendations

1. **Add a retarget mode to `tools/plan-diff.sh`.** Given a `moves` block, it would write the `pairs` that change `<old>.md#<anchor>` to `<new>.md#<anchor>` for each moved heading across the tree, with the path's directory kept, grouped by owner using the ownership table's path rules. The same substitution is what `same-code`'s second run needs, so the tool could print that too. It would have replaced most of `architect-1`'s drafting and checking of about 40 pairs here and more in pane-search-9; how much of the $7.69 that is, is a guess.
2. **Add the row "A Markdown link that a moved or renamed heading breaks: the coder" to "Who writes which document" in `.claude/skills/regina/README.md`.** This is [pane-search-9](pane-search-9.md) recommendation 1 again. It would let a spec move's instructions and plan drop their ownership argument, and spare the architect's reading of `flow.yaml`.
3. **Let `tools/lint/comments_only.sh` accept a stylesheet under `crates/wolf-core/src/markdown/themes/` that `same-code` finds unchanged.** `same-code` already exits 0 on `default.css` with comments changed (measured: plan 1 step 2's loop). First list in `notes/gates.sh.md#comment-only-changes` what reads those files as text, as [pane-search-1](pane-search-1.md) recommendation 3 asks for Lua. Alone it would not have saved this task's runs, since the string literals refuse too.
4. **Cut the READMEs over 15,000 bytes.** This is [pane-search-9](pane-search-9.md) recommendation 5 again, with `crates/wolf-core/src/markdown/README.md` still over at 15,980. Tasks 3 to 5 of this request add to the page and the projection, so the README is likely to need a link again (a guess from the instructions' list).

### Decisions this task made

What a person must look at on a display: nothing, since no behaviour, view or page changes. The decisions of plan 1, in full:

- **D1. The new spec is `specs/page-projection.md`, H1 "Page projection".** Its name is 18 bytes against `edit-in-place-page.md`'s 21, so every retarget outside the two specs shortens its line by 3 bytes, and `crates/wolf-core/src/markdown/README.md` goes from 15,983 to 15,980 bytes. It names what the spec holds, as "Page search" does for its sibling.
- **D2. The move is the coder's `moves` block.** It takes the lines from `## The projection` up to `## Tests`, less the blank line before `## Tests`, as the whole new file, and the coder's pairs put the H1 and the opening above. Each heading keeps its text and level, so every anchor stands, and `## Tests` stays in the page spec.
- **D3. The page spec's first paragraph says where the projection is.** Its sentence ends "…and the patch that turns a body into a later one; Page projection owns its projection of the source", with "patch" linking `#the-patch` and "Page projection" linking the new spec. The paragraph is 588 characters; the instructions' wording measured 621, past the 600 limit.
- **D4. The new spec opens as its siblings do.** Its first paragraph says it owns one part of the page logic and of what core builds for it, the projection of ranges of the source onto its rendered text and back, and the painting of those ranges; its second links the page spec for the rest. Its one link into the page spec, `[Hidden units](#hidden-units)`, becomes `(edit-in-place-page.md#hidden-units)`.
- **D5. The page spec's links into moved headings name the new spec.** That is `#painting` in Active range, The patch, Page rules and Tests, and `#a-units-rendered-text` in What is under a point. The Tests paragraph reached 611 characters, so it is split before "At every reading it judges each marker…", with no sentence reworded.
- **D6. The sentences that named the page spec as owner name the new spec.** They are the page spec's opening (D3), `specs/edit-in-place.md`'s second paragraph, `specs/markdown-stylesheet.md`'s third paragraph, the root `README.md`'s list of specs and the doc of `Rule::Painting`, which becomes "specs/page-projection.md § Painting:". Sentences that name the page or a section that stayed, in `specs/page-search.md`, `specs/preview.md`, `Rule`'s doc, the module doc and the page spec's Tests and Colours, are excused.
- **D7. Five string literals are retargeted, and no code changes.** They are the two `//` lines inside `ACTIVE_RANGE_SCRIPT`, one inside `SCENARIO_TAIL`, `Rule::anchor`'s `Painting` arm and the failure message in `markdown_projection.rs` that begins "paint_string must write". Each edit is the path alone, within one line, and both page scripts parse before and after.
- **D8. Who retargets what is pane-search-9's D6.** The coder moves the section and retargets the specs, the comments and strings of code, the CSS, `crates/wolf-core/src/markdown/README.md` and three notes. The test writer retargets the five test files, and the technical writer rewords the root `README.md`'s sentence.
- **D9. No note's `Last verified at` line is bumped**, since each of the three notes changes for a link alone.
- **D10. No test is added and no assertion changes, so there is no falsifier.** No page shows anything new and `runtime/nvim/init.lua` is untouched, so no GNOME smoke runs before the gate.

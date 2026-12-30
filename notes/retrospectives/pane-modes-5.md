# Retrospective: the strip beside a code block's rows (`a04-code-block-gutter`)

Last verified at commit `6c39b060a5ed51df8e9fcc7cc86f6d192d146de3`.

Task 5 of the `pane-modes` request: while a code block is edited in place, each of its rows whose end of line carries a background paints that background over the previewed block's left border and padding, as a `span.wolf-strip`. It ran in one round, with no rejection, no failed gate, no discrepancy and no resume. Review 1 approved with one note to fix, a typo, and `test-writer-2` fixed it. The six invocations cost $34.07.

| Invocation                   | Cost   | Turns | Minutes |
| ---------------------------- | ------ | ----- | ------- |
| `architect-1`                | $20.31 | 191   | 52.8    |
| `test-writer-1`              | $4.43  | 64    | 14.4    |
| `coder-1`                    | $2.58  | 49    | 34.9    |
| `technical-writer-1`         | $1.13  | 22    | 2.0     |
| `reviewer-1`                 | $5.33  | 53    | 7.3     |
| `test-writer-2` (notes pass) | $0.29  | 6     | 0.3     |

## What went well

- **The checker's tests ran green before the coder started (measured: `test-writer-1` report).** Plan 1 drafted the checker in its `coder` block, so `test-writer-1` applied that block in its Linux snapshot and ran AR20 to AR22 (`25 passed`) and AG1 with `strip.markdown` in WebKitGTK (`ok`). This is what [pane-modes-4](pane-modes-4.md) recommendation 1 asked for. The plan carried it on its own: `architect-1`'s system prompt holds no such rule.
- **`tools/plan-diff.sh` carried every block, and the review checked them by bytes (review 1 §1).** `coder-1` applied its block and made no edit of its own, the test writer and the technical writer applied theirs with exit 0, and the reviewer compared `tools/plan-diff.sh extract` with the commit and found no difference.
- **Two globs and one list entry wired every new test (review 1 §3).** `strip.markdown` reached AM1, AM3, AM4, AG1 and the Modern and Manuscript smokes through the `tests/testdata/active-range/*.markdown` glob and one `ACTIVE_RANGE_FIXTURES` line in `crates/wolf-ffi/src/lib.rs`. `EditInPlaceStripTests.swift` reached `WolfMacOSTests` through its `srcs` glob, so `crates/wolf-macos/BUILD.bazel` gained only the orlando `data` and `env`.
- **The vendored orlando was cheap to stage in an XCTest (measured: `test-writer-1` report).** `stageOrlando()` follows `stageLighthouse` over `//bazel/orlando:orlando_tree`, and its first base run held all three premises, U1 to U3, under Seatbelt. SB1 adds about 2.8 s.
- **The probes settled the premises before any code (measured: plan 1 P1 to P3).** `tools/webview-probe.sh` read in all three themes that only `pre` has left border or padding. It also found that the trial's transparency pattern took black and `rgb(255, 255, 0)` for transparent, which D4 corrects. A probe through `init.lua` with orlando attached read which rows carry the line background, and SB1 confirmed it on macOS.
- **The macOS notes-pass gate reused the test cache (measured: `target/gates` step logs).** Gate run 2 read `//crates/wolf-macos:WolfMacOSTests (cached) PASSED in 515.5s`, and its step logs span about a minute.

## What did not go well

- **Nothing sent work back.** No round trip happened, so there is no rework to price. What follows are costs inside the one round and the gaps review 1 listed.
- **`architect-1` was 60% of the cost (measured: its `result` record and transcript).** Its 54.7M cache-read tokens over 191 turns average about 287,000 of context per turn, and its tools took about 583 s of its 3,169 s. It touched `crates/wolf-core/src/markdown/active_range_metrics.rs`, now 231,987 bytes, in 32 tool calls, `active_range_metrics/rows.rs` in 17 and `active_range.rs` in 22; `test-writer-1` touched the first in 10 and `coder-1` in 6. That the file's size drove the context is a guess, and [pane-modes-4](pane-modes-4.md) recommendation 4 came up again.
- **The page script was parsed by hand twice again (measured: plan 1 P5, `coder-1` report).** `architect-1` and `coder-1` each rebuilt `ACTIVE_RANGE_SCRIPT` from its `concat!`, wrapped it for `osascript -l JavaScript` and kept a duplicate-`let` control. This is [pane-search-8](pane-search-8.md) recommendation 2, come up again.
- **`regina on linux` took 1,231 s in 14 calls (measured: tool timestamps in the transcripts).** `architect-1` spent 431 s in 6, `test-writer-1` 334 s in 3 and `coder-1` 466 s in 5, against pane-modes-4's 2,713 s. [linux-gate-speed-2](linux-gate-speed-2.md) recommendation 1 came up again.
- **Base64 filled two thirds of the reviewer's prompt (measured: line lengths of `reviewer-1`'s system prompt).** The list of Linux commands quotes `test-writer-1`'s three runs, each carrying the coder block as about 34 KB of base64: 102,426 of 147,766 bytes. [raw-cmdline-4](raw-cmdline-4.md) recommendation 5 came up again, as in [pane-modes-3](pane-modes-3.md).
- **A one-character typo ran both workers' whole implementation gate (measured: gate run 2's logs and file times).**
  - Owner by owner: `test-writer-2` cost $0.29 in 6 turns and 20 s. The coder and the technical writer had no note and were not invoked.
  - `check-implementation-notes-last` did not skip, since the test file was dirty, and `gate-implementation-notes-last` ran gate run 2 on both workers. `check-implementation-notes` and `check-documentation-notes` did not run.
  - macOS took about a minute. The Linux log was written at 10:12, eight minutes after `test-writer-2` ended.
  - The comment-only skip could not apply. macOS measures from the landed commit, where `comments_only.sh` refused `strip.markdown` under `testdata/`, and Linux from `HEAD^`, the request's base, where it refused task 2's deleted `source-code-pro-OFL.txt`.
  - Since gate run 1, the only change was a doc comment in `crates/wolf-core/tests/markdown_active_range.rs`, which no path rule refuses; that `same-code` would have accepted it is a guess. [pane-search-8](pane-search-8.md) recommendation 3 came up again.
- **F8's red came one step later than plan 1 predicted (measured: `coder-1` report).** Plan 1's note on F8 missed that step 3's `change 2` alters row 2's runs, so the row is drawn again at step 4 whatever its key holds. It cost `coder-1` a read of `draw`, and no round trip. AM1 is an XCTest, which the test writer's Linux snapshot cannot run, so this prediction stayed unmeasured.
- **The parent decisions file does not link its new part (review 1, first note; `technical-writer-1` report).** `notes/crates-wolf-core-src-markdown-decisions-active-range.md` links its `-held` part but not `-strip`, against `CLAUDE.md`'s rule that a decisions file's parts are linked from the original. D9 left the parent unchanged at 29,994 bytes so that it would not pass 30,000. So the rule was broken to keep another, and the landed tree holds the breach.
- **The page and the checker hold "paints a background" twice (review 1, second note).** The page's `CLEAR` in `active_range.rs` reads any alpha-0 colour as transparent, while `strips_for` in `active_range_metrics.rs` compares with exactly `rows::TRANSPARENT`, `rgba(0, 0, 0, 0)`. A theme giving a padded block `rgba(44, 46, 51, 0)` would get a false finding. No theme does that today.
- **No fixture can falsify the page's half of the rule (plan 1 "Notes on the rows", review 1 §3).** In every theme the only unit elements with left border or padding paint a background, so dropping `CLEAR` or the `own &&` in `geometryOf` draws the same rows. AR22 breaks only the checker's half.
- **P7's second reading cannot be re-run (review 1, fourth note).** In `notes/edit-in-place-measurements-slot.md`, P7's reading over "a scratch page holding every other block kind" gives neither the page nor its command. It came from plan 1 P1, which never quoted that page, and the technical writer applied the block as drafted.
- **`coder-1`'s report shortened four decisions (review 1, fifth note; checked against plan 1).** It said it repeated "Decisions this task made" in full, but cut the reasons of D5, D6, D9 and D10. Nobody acted on the shortened list, so it cost nothing here.
- **A recommendation meant for this task was not in its instructions.** [pane-modes-4](pane-modes-4.md) recommendation 6 and [pane-modes-3](pane-modes-3.md) recommendation 9 asked task 5, when it opens "Tests" of `specs/edit-in-place-page.md`, to name the `restyle` step of [pane-modes-2](pane-modes-2.md) recommendation 7. The task file opened that section but named no such change, so plan 1's D10 left it out, since a spec changes only as the task says. This is a miss of the task file, for the person who writes the later ones.

## Recommendations

1. **Measure a notes pass's skip from the commit the last gate passed.** This is [pane-search-8](pane-search-8.md) recommendation 3, come up again: here a typo in one doc comment ran eight minutes of the Linux gate whole, because both workers' bases held the whole task and Linux's the whole request. Gating the notes pass from the commit gate run 1 passed would have left only that doc comment for `comments_only.sh` to judge.
2. **Make room in `notes/crates-wolf-core-src-markdown-decisions-active-range.md` and link its parts.** Move one of its sections into a part, so the parent drops well under 30,000 bytes, and give it a line linking `-held` and `-strip`. The next plan that adds rationale then has no D9 to argue, and the one-way link of review 1's first note is closed.
3. **Keep one definition of "paints a background".** Hold the transparency pattern once as a Rust const written into `ACTIVE_RANGE_SCRIPT` and `SCENARIO_TAIL` through `concat!`, as `hold_ms!` carries `HOLD_MS`. Have `blockGeometry` record whether the block paints by that pattern, and `strips_for` read that answer instead of comparing with `rows::TRANSPARENT`. That removes review 1's second note.
4. **Give a fixture a padded block that paints nothing.** A fixture whose page gives one block left padding and no background, for instance through a `restyle` step that takes a rule (a guess that the step can carry one), would make `CLEAR` and the `own &&` in `geometryOf` falsifiable on both engines.
5. **Record P7's scratch page.** Add the page's source and the `tools/webview-probe.sh` command to P7 in `notes/edit-in-place-measurements-slot.md`. In `.claude/skills/regina/agents/architect.md`, ask that a probe over a scratch file quote the file, so a measurement that goes into a note can be re-run.
6. **Repeat recommendations, in the order to do them.**
   - Split `active_range_metrics.rs`: [in-place-rest-30](in-place-rest-30.md) recommendation 7 and [pane-modes-4](pane-modes-4.md) recommendation 4, at 231,987 bytes and 48 tool calls across three agents here.
   - Parse the page scripts in a test: [pane-search-8](pane-search-8.md) recommendation 2.
   - Keep base64 payloads out of the reviewer's prompt: [raw-cmdline-4](raw-cmdline-4.md) recommendation 5.
   - Find out what each `regina on linux` request rebuilds: [linux-gate-speed-2](linux-gate-speed-2.md) recommendation 1.
7. **For the person who writes the later task files.** Have the next task that opens "Tests" of `specs/edit-in-place-page.md` carry the `restyle` step, naming it in the task file's "The specs", since a plan cannot add it on its own. Have the next task that touches the active-range decisions file carry recommendation 2.

### Decisions this task made

The decisions of plan 1, in full. P1 to P3 are recorded as P7 to P9 of `notes/edit-in-place-measurements-slot.md`.

- **D1. The strip belongs to each row.**
  - It is a `span.wolf-strip` inside the row's `div.wolf-row`, after its runs. It takes the row's last run's `bg`, and a row whose last run has none holds no strip. With orlando, that is every row from a fenced block's opening fence to its closing one, an empty line included.
  - The blank line the block's unit ends with gets no strip, and neither does any row of an indented code block, whose `pre` paints a background but whose lines orlando paints none (P3). A person sees the indented block's rows unpainted, as they are today.
- **D2. Where the strip stands.** It is as wide as the block's computed left border and padding, ends at the slot's left edge and is one row tall. So it starts at the block's left edge, since no block that paints a background has a first-line indent in any theme (P1).
- **D3. The window shown whole for a `:` line draws no strip.** Its rows stand at the content column, not at the block's text.
- **D4. Transparency is read by alpha.** A block paints a background when its computed `background-color` does not match `/^transparent$|^rgba\(.*,\s*0\)$|\/\s*0\)$/`. This departs from the trial's `/^transparent$|,\s*0\)$/`, which takes any opaque colour whose last channel is 0 for transparent (P2). The difference shows on a display when a colorscheme gives the code block a background such as black or `#ffff00`: the trial drew no strip there, and this task draws it.
- **D5. Only a block with an element of its own has a strip.** A tight item's text and a raw-markup block take their formatting from the element that holds their nodes, so they have no strip, whatever that element paints. This is the trial's rule, `tag.kind === 'element'`.
- **D6. "What is under a point" stays as it is.** A point in the strip is in the block's indent, which that section's sentence already covers: "A point left of the slot at the height of one of its rows, which is in its block's indent, answers that row's first cell". `hit()` reads no element, so the strip takes no click of its own. "The slot" stays too, since the strip stands outside the slot's box and the slot still paints the body's colour.
- **D7. The names follow the spec's word.** They are `wolf-strip`, `stripSpan` and `geo.strip`, where the trial had `wolf-gutter`, `gutterSpan` and `gutter`. A person sees no difference.
- **D8. `check` judges a row's strip against the latest reading with nothing active that lays the slot's first block out**, as it judges the slot's left edge. Where no such reading exists it judges no strip.
- **D9. The rationale goes in a new part, `notes/crates-wolf-core-src-markdown-decisions-active-range-strip.md`**, linked from the spec and the page script. `notes/crates-wolf-core-src-markdown-decisions-active-range.md` is at 29,994 bytes and stays unchanged, so it does not pass 30,000. `crates/wolf-core/src/markdown/README.md` stays unchanged too, since none of its decisions becomes false.
- **D10. The `restyle` step is not named under "Tests".** The task file's "Tests" item names only what `check` comes to judge, and a spec changes only as the task file says.
- **D11. The live test runs on macOS with the vendored orlando staged beside a copy of `init.lua`**, as `stageLighthouse` stages Lighthouse. `WolfMacOSTests` gains `//bazel/orlando:orlando_tree` as `data`, with `WOLF_TEST_ORLANDO_DIR` in its `env`.
- **The orchestrator's choice, as given:** the right edge is left as it is.

What a person must look at on a display, on macOS and on GNOME:

- **A fenced code block, edited in each theme.** From its opening fence to its closing one, its background reaches the block's left edge as previewed, an empty line inside included. The blank line after it shows no strip, and the right edge stops where it stops today.
- **A Visual selection from a row's first column**, by `v` and `j` and by `V`, leaves the strip in the line's colour.
- **An indented code block** shows no background left of its rows (D1).
- **A code block in a list item and one in a quote.** The strip starts at the block's edge, and the quote's rule stays outside it.
- **A click in the strip** places the cursor at its row's first column.
- **A `:` line over a code block** shows no strip in the window shown whole (D3).
- **A colorscheme whose code-block background is black or has no blue** shows the strip (D4).
- **The GNOME live path with orlando** has no automated test, so the first check above, on GNOME, is where a person sees it (review 1 §7).

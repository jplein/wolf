# Retrospective: a search line's frames placed by Neovim's view (pane-search task 4, `s03b-landing-placement`)

Last verified at commit `76efe3e3da5c4c0765511a71a9f185a862260a48`.

The page places a `/` or `?` line's frames where Neovim's window shows them, holds while the match's row shows, goes back to the line's record on no match and on `<Esc>`, and holds on `<CR>`. A new `wolf_refit` scalar, `search_row`, carries Neovim's cursor row, and `PROTOCOL_VERSION` is 33. The task ran straight through: one plan, no rejection, no failed gate, no discrepancy, and review 1 approved it with one minor note, which `coder-2` fixed.

Cost from each invocation's `result` record: `architect-1` $23.07 (164 turns, 50 min), `test-writer-1` $5.78 (23 min), `coder-1` $7.48 (47 min), `technical-writer-1` $3.37 (7 min), `reviewer-1` $6.73 (10 min) and `coder-2` $1.03 (13 min), $47.46 in all. The architect was nearly half of it, across 38 probe runs and a plan of 92,567 bytes with a 37,291-byte coder diff.

## Decisions this task made

These are plan 1 §3, in full, as the task asks.

- **D1. Rule 6's number is `search_row`, the 24th and last scalar of `wolf_refit`.** `init.lua` reads it in `refit()` by `cursor_row(win)`, as `land_row` is read, while a `/` or `?` line holds the window, the line open and not whole. It is `-1` while the cursor stands where the line opened, `line.cursor`, and on every other frame.
  - Core decodes it as `InPlaceFrame::search_row: Option<u32>`, a negative or out-of-range value giving `None`, and the presentation carries it as `frame.search_row`.
  - The snapshot an attach carries changes shape, so `PROTOCOL_VERSION` goes from 32 to 33. The page has no other way to tell the row, since the range's last unit can be taller than the cursor's line.
- **D2. Rule 12 needs no change to `init.lua`.**
  - At a key typed with others pending, Neovim searches at none, so cursor and view stand as the last key it searched at left them (M1, M2).
  - The window then stands as its last refit left it, and `refit_landing` returns before refitting (M3).
  - Before any key it searched at, the cursor stands where the line opened, and the range is the cursor's own, the opening one.
  - `init.lua` tells such a key by the window standing, not by `state()`. A second check on `state("m")` would decide alone only for a pending key whose window changed otherwise, as by a grid resize between two keys of one input. No test could reach that, so the check is not added.
  - LR10 proves the rule with M2's keys, and its falsifier F20 removes the skip.
- **D3. The page follows the cursor's row past Neovim's placement when the placement leaves it out of view.** M6 and "A match just below the view" show that Neovim's placement can put the match below the viewport. Rule 5's "scrolls to Neovim's placement" then also scrolls by the least whole number of pixels that shows the row, in the same `scrollTo`. A landing does the same after its placement. The rows the window lacks stay outside the viewport, since they lie beyond the window's last row.
- **D4. The spec's limit names both ways a row the window lacks shows.** It shows empty when the user scrolls the page while the line is open, and where the clamp at the document's end holds the page above Neovim's placement (M6). Rule 7's "only when the person scrolls" leaves out the second.
- **D5. The record.** `present()` records `y`, the position it holds before changing anything, at the first presentation whose `search` is set since one whose `search` is unset, or since `activate()` or `deactivate()`.
  - Rule 3 goes back to it exactly.
  - The landing with a `land.row` of `null` goes back to it, as to the whole window's.
  - `activate()`, `deactivate()`, a presentation whose `search` is unset (after its landing reads it) and a whole presentation forget it.
- **D6. Rule 9.** A landing with a row holds its position when the window was not shown whole as it came and the cursor's row is wholly in view at the held position. A landing after a `:` line shown whole keeps its placement by `land.row`, as rule 10 asks, and one with no cursor holds. A search typed and entered in one input lands by the same rule, since no presentation shows it whole.
- **D7. Rule 11 is met by `present()` alone.** It draws the rows, repaints the kept string and scrolls in one task. Core's new match string still reaches the page in the front-end's own script after `present()`, as "Presenting frames" says. Painting moves no box, so no frame shows the range at one place and its rows at another, and no front-end changes.
- **D8. The shared search fixtures go into `crates/wolf-core/tests/common/mod.rs` itself.**
  - `wolf_nvim_test` compiles only `tests/common/mod.rs` beside the test (`crates/wolf-test-support/defs.bzl`), so a second file there would need a macro change.
  - `tools/lint/shared_helpers_check.sh` reads only `mod.rs`, so its column-0 `pub fn`s keep both files from copying them again.
  - The recorder's format stays as it is, since no test reads `search_row` from it. So no `edit_in_place_incsearch.rs` expectation changes.
- **D9. The page tests are one new fixture, `crates/wolf-core/tests/testdata/active-range/search.markdown`, judged by an extended checker.** The checker's grammar takes a signed `anchor`, the option `search [row <r>]` and the premises `stays`, `moves`, `lacks`, `overscan`, `start` and `end`. It models rules 1 to 5, 8 and 9. The fixture runs under AM1, AM3 and AM4 on macOS and AG1, AG3 and AG4 on GNOME, so the page side is proved in both engines.
- **D10. Measurements go into `notes/edit-in-place-measurements-landing.md`, under two new headings the coder writes bare: `## A key typed with others pending` and `## Neovim's placement in a page`.** The reason the page follows Neovim's view goes into `## Following the cursor` of `notes/crates-wolf-core-src-markdown-decisions-active-range.md`, which `crates/wolf-core/src/markdown/README.md` already links. That README's decision on `present()` stays true and does not change.
- **D11. READMEs over or near their limit stay unchanged:** `runtime/nvim/README.md`, `crates/wolf-core/src/markdown/README.md`, `crates/wolf-core/tests/README.md` and `crates/wolf-macos/Tests/WolfMacOSTests/README.md`, each still true. `runtime/nvim/README.md`'s decision "A `/` or `?` line frames the match its search would land on" holds through D2. The decisions file under it changes.
- **D12. The casts.** The seven `anchor as usize` sites read the anchor signed. `edit_in_place_frames.rs:2238`, `(frame.first_line + anchor) as usize`, is excused: there `anchor` is the test's own `u32`, `50 - OVERSCAN_ROWS / 2`.
- **D13. The display tests extend EWM1, EWM2 and EW1 rather than adding scenarios,** so no exit code or `SHARED_EXIT_BANDS` entry changes.

The orchestrator's choices this task touched: `<Esc>` goes back to the record; the page moves for a landing match only when it has to; while the typed text matches nothing the page stands at the record; a `:` line stays as it is.

## What a person must look at on a display

On macOS and on GNOME, on a long document in a pane that edits in place, from plan 1 §10 and review 1 §7:

- `/` and a pattern whose match is far below move the page once, putting the match's blocks raw where Neovim's window shows them, the page rendered around them and the other matches painted. Further keys on the same match leave the page still.
- A match already in view turns its blocks raw where they stand, with no scroll.
- A pattern that stops matching, and `<Esc>`, bring the page back exactly where it stood.
- `<CR>` leaves the page where it stands, and `/word<CR>` typed fast lands with the cursor's row where Neovim's view drew it.
- In a block taller than the window, the rows Neovim's window lacks show empty when the page is scrolled during the line.
- A match just below Neovim's view stands at the viewport's bottom.
- A `:%s` line still shows the window whole, and `v/` extends the raw range to the match.
- `/that<CR>/the<Esc>` typed quickly: whether the page goes back to where it stood before the second line or before the first (review 1's skipped-landing case, below).

## What went well

- **The plan's coder diff carried the whole cross-crate change and applied once.** `coder-1` ran `tools/plan-diff.sh extract plan-1.md coder | git apply` and it applied cleanly, and review 1 found the diff in `init.lua`, `decode.rs`, `presentation.rs`, `protocol.rs`, `active_range.rs` and the five specs "line for line". `test-writer-1` applied the same diff, gzipped, inside `regina on linux` and ran LR8 to LR10 against it before any coder ran (measured: its report). Keep `tools/plan-diff.sh`.
- **The fixture move recommended by [pane-search-3](pane-search-3.md) (recommendation 1) was done first, and cost one test run.** `test-writer-1` moved `zeta_text`, the `ZETA_*` and `OPEN_*` constants and the refit recorder into `crates/wolf-core/tests/common/mod.rs`, and `edit_in_place_incsearch` passed 21 of 21 on the base code after it. Rule 6 then needed no edit of the recorder's format (D8), so neither file was edited twice.
- **One fixture and one checker proved the page logic in both engines.** `search.markdown` fell under the `active_range_fixtures` glob and took one `ACTIVE_RANGE_FIXTURES` entry, and AM1 on WebKit and AG1, AG3 and AG4 on WebKitGTK ran it with no front-end edit (review 1 §3). This is the finding of [in-place-rest-8](in-place-rest-8.md) and [in-place-rest-13](in-place-rest-13.md) again.
- **The task file's unmeasured premise was marked, and the plan's measurement corrected it before any code.** The instructions said their viewport reasoning was "reasoned from the spec" and that "no page has run it". The architect's `tools/webview-probe.sh` run (M6) found 29 grid rows for 25 of viewport, from `OVERSCAN_ROWS`, and rows the window lacks in view at the end clamp, which became D3 and D4. `test-writer-1` read the same in WebKitGTK.
- **The standing rules carried every hand-off.** Review 1 §1 found the casts, the `?` line's order, the fixture move and the three rewordings from [pane-search-9](pane-search-9.md) all done, and none cost a round trip.

## What did not go well

- **The one note to fix came from a statement rustfmt silently declined to format.** In `check_search_premise` in `crates/wolf-core/src/markdown/active_range_metrics.rs`, a `format!` argument `if at.shows_placed { "wholly" } else { "not wholly" }` is 53 characters, over rustfmt's 50-character single-line if-else width. So rustfmt left the statement as written and `--check` passed (measured: `coder-2`'s scratch sample, broken with the inline `if`, fixed with a local). Only review 1 §5 saw it, and the fix cost `coder-2` $1.03 and a second implementation gate of about 12 minutes on both workers.
- **`coder-1` edited Rust by Python string replacement, and it ate the `\` continuations of the new format strings.** Its transcript shows it noticed stray runs of spaces in the falsifier output and repaired two strings by hand, both in `check_search_premise`. The worker notes in `coder-1`'s system prompt warn against exactly this. That repair is not the cause of the note (measured: `coder-2` found rustfmt reproduces the broken form from a correct indentation), but it was rework that no gate catches, since rustfmt and clippy accept the result.
- **`ACTIVE_RANGE_FIXTURES` in `crates/wolf-ffi/src/lib.rs` is a fixed-length array.** Plan 1 §4 named the new entry but not the length, so `coder-1`'s first lint build failed with `E0308` until it raised 21 to 22 (measured: its report). The cost was one build, but every new fixture meets it.
- **A task-file premise about `init.lua` was measured in plain Neovim.** The instructions said a pending key "frames too much today" from a plain-Neovim probe. The architect's `--wolf` probe (M3) showed `init.lua` sends no frame at that key, so rule 12 needed no code (D2). Planning it cost nothing beyond the architect's probes, but a `tools/nvim-probe.sh --wolf` run in the task file would have stated the premise as it is.
- **Falsifier driving was hand-built again, and `regina on linux`'s snapshot made it serial.** `coder-1` wrote `run.py`, `gen.py`, `genl.py` and `lx.sh` for 29 falsifiers, with 43 Bash calls on its scratch directory. Its report says a macOS falsifier edited in place leaks into a Linux snapshot taken alongside it, so the Linux runs waited for the macOS driver. This is [pane-search-3](pane-search-3.md) recommendation 8, itself [drag-and-scroll-6](drag-and-scroll-6.md) recommendation 1, come up again.
- **Review 1 left five notes for the retrospective, each unaddressed in this task by design.**
  - A front-end that skips a landing presentation and next draws a second `/` line's first frame keeps the first line's record, since `present()` restarts it only at a presentation whose `search` is unset. Unmeasured; review 1 §7 gives the probe.
  - The act `init.lua` counts when a held line's range changes has no reader in the page, since a search frame follows no cursor. `specs/edit-in-place.md`, "The refit", still requires it, and `technical-writer-1` raised it.
  - The checker's new parse errors have no test, as `search.markdown` exercises only accepting paths.
  - The page falsifiers F1 to F12 ran under WebKit alone.
  - The two "what is still unproven" notes under `notes/crates/` still say the stale grid cursor on a landing-range row reaches no test, though `search.markdown` step 14 covers it at the page level.
- **The notes pass, owner by owner.** The coder had the one note, at `coder-2`'s $1.03, and the test writer and the technical writer had none, so neither ran. `check-implementation-notes-last` did not skip its gate, since `coder-2` changed a file, and the gate passed on both workers. `check-implementation-notes` and `check-documentation-notes` never ran, so no documentation gate followed `coder-2`'s Rust-only change.
- **A note's quoted run can drift by worker.** `coder-1` read plan M7's `scrollY` sequence 20 px off on its worker's AM1 (`2804` for `2784`), and `technical-writer-1` left the sequence out of the note. Nothing asserts it, so nothing broke.

## Recommendations

1. **Make rustfmt fail on a statement it cannot format.** Add a `rustfmt.toml` with `error_on_line_overflow = true` and `error_on_unformatted = true`, which the nightly rustfmt behind `//tools/lint:rustfmt_files.fix` reads, or a lint step that runs rustfmt with them. Review 1's one note and `coder-2`'s $1.03 and second gate would have been a red at `coder-1`'s own lint run. Whether these options flag this statement is a guess: it rests on rustfmt reporting the string lines it could not fit.
2. **Make `ACTIVE_RANGE_FIXTURES` a slice.** In `crates/wolf-ffi/src/lib.rs`, declare it `&[(&str, &str)]` rather than `[(&str, &str); 22]`, as `active_range_bridge` already compares it with the directory. A new fixture then takes one line, and `coder-1`'s failed lint build would not have happened.
3. **Ship one falsifier driver under `tools/` that edits a copy of the tree.** [pane-search-3](pane-search-3.md) recommendation 8 came up again, with a cost it did not name: an in-place edit on macOS leaks into a concurrent `regina on linux` snapshot. A driver that applies each edit in a scratch copy would let the macOS and Linux reds run at once.
4. **For the person who writes this request's later task files: measure a premise about what `init.lua` sends with `tools/nvim-probe.sh --wolf`.** The rule 12 premise of this task was a plain-Neovim reading of what core receives, and M3 showed it false. Task 5, `s04-hidden-match-marker`, and tasks 6 to 8 all rest on what `init.lua` sends.
5. **For the same person: hand review 1's open notes to a task that opens their files.** Measure the skipped-landing record with the probe of review 1 §7 in a task that opens `specs/edit-in-place-page.md`, and have the person decide whether a raised `land.seq` restarts the record. Have a task that opens `specs/edit-in-place.md` decide whether a held line's act count stays. Have the technical writer of a task that touches those notes reword the two "what is still unproven" sentences to say core's building of that presentation is what stays untested.

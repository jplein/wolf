# Retrospective: unit-window w09, a menu anchored to a cell opens at the page's box of that cell

Last verified at commit `a6ceb5fc0b44f80312fd35405642ffc5f56ff16c`.

The task added `cell(row, col)` to core's page logic. Both front-ends now open a completion popup anchored to a cell of an in-place pane's grid under the box that function answers, and ask the page again after each present and scroll. Riding along, `measure()` counts a failed code face as settled, the active range's checker judges `cell()` and a `fail-face` step, and PR5 compares every cell of a run with the run's highlight.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $18.44 | 151   | 37.7    |
| `test-writer-1`      | $6.81  | 84    | 16.0    |
| `coder-1`            | $6.99  | 89    | 26.3    |
| `architect-2`        | $4.62  | 49    | 14.5    |
| `coder-2`            | $3.81  | 67    | 21.9    |
| `architect-3`        | $0.83  | 17    | 1.4     |
| `coder-3`            | $0.42  | 15    | 1.9     |
| `technical-writer-1` | $5.18  | 86    | 7.1     |
| `reviewer-1`         | $5.27  | 67    | 7.5     |
| `technical-writer-2` | $0.37  | 11    | 1.0     |

The total is $52.73 over about 2 hours 34 minutes (measured: each transcript's `result` record and the prompts' times). Two round trips added `architect-2`, `coder-2`, `architect-3`, `coder-3` and a second implementation gate.

## What went well

- **The GNOME smokes ran on Linux before the gate, and the Linux tests passed the first time.** Plan 1 §9 listed the 13 scenarios under `crates/wolf-gnome/tests/smoke_headless/` that read the menu's place or the page. `coder-1` and `coder-2` ran them through `regina on linux`, and the first Linux gate failed only at `fmt`, with `test` and the package smokes at 0 (measured: the first Linux gate log). This carries [unit-window-4](unit-window-4.md) recommendation 1, which cost that task $5.91.
- **The coder's run list caught a defect that no falsifier named.** Plan 1 §9 had `coder-1` run `EditInPlace[A-Za-z]*Tests`, and plan 1's D7 failed 2 of `EditInPlaceFrameTests`' 11 cases there. The dispute came from the coder, not a gate (measured: `coder-1`'s report). Keep a plan's run list as wide as the suites a change can reach, not only the ones its falsifiers name.
- **Checking the instructions against the code caught two false premises.** The instructions said macOS gives the input method the cursor's place, and that tests already pin a plain pane's popup. Plan 1 §2.3 found that `firstRect(forCharacterRange:actualRange:)` answers a terminal pane alone, and §2.4 found no test of a grid-anchored popup, so CA5 and GM4 were added. The instructions' "each to be checked against the code" is what invited it.
- **`tools/plan-diff.sh` carried every coder diff unchanged.** `coder-1`, `coder-2` and `coder-3` each applied their plan's block with `extract … | git apply` (measured: their reports). `coder-3`'s whole round cost $0.42.
- **The specs had room.** `specs/architecture.md` ends at 47,982 bytes, so no cut was needed, after the cut an earlier task of this request made (review 1 §1).

## What did not go well

**Plan 1's D7 rested on an unmeasured reading of WebKit, a round trip of $8.43 and about 36 minutes.** D7 counted a face reading `error` as settled, but in WebKit a `font-display: swap` face reads `error` until it loads. So a pane's grid took the fallback face's 93 columns against the page's 96 (measured: `coder-1`'s runs, and a probe that set a 50 px cell whenever a face read `error`).

`architect-2` rejected `coder-1`'s replacement, which read failure from each face's `load()` promise, because a 40-face WebKit probe of three runs showed that promise racing `document.fonts.ready`. Plan 2 decided by `document.fonts.status` instead.

- The cost is `architect-2`'s $4.62 and `coder-2`'s $3.81. Some of `coder-2`'s cost was the falsifier reds, which plan 1 needed anyway, so $8.43 is an upper bound. `coder-1`'s investigation inside its $6.99 is not measured apart.
- The bug report came from [unit-window-6](unit-window-6.md), which read `measure()`'s code and said a face in `error` is "not loaded" for good. That was true of a face that failed, and nothing in the repository said that a face still loading also reads `error`. Plan 1 §3 listed as unmeasured only that a broken `data:` face reads `error` after `ready`, not that `error` means failure.
- The repository fix is in: "Measuring the cell" in `notes/crates-wolf-core-src-markdown-decisions.md` now says that `error` alone is no failure, and why. Whether a web-view probe recipe would have let `architect-1` measure it at plan time is a guess.
- `architect-2` wrote its WebKit probe from scratch as a Swift program, and found no way to probe WebKitGTK on Linux, which has no Python `gi` (measured: its transcript and plan 2 §2). That recipe is [edit-in-place-10](edit-in-place-10.md) recommendation 3, [unit-window-6](unit-window-6.md) recommendation 2 and [unit-window-7](unit-window-7.md) recommendation 1, come up a fourth time.

**The Linux gate failed on one unformatted line in a Linux-only file, a round trip of $1.25 and about 9 minutes.** `coder-1` formatted `crates/wolf-gnome/src/pane_view/cmdline.rs` with `//tools/lint:rustfmt_files.fix`, then restructured the page route's lookup with a Python replace and did not format again (measured: its transcript). The macOS gate's `lint-rust` reaches only Bazel targets, and wolf-gnome has none, so only Linux's `fmt` failed (measured: both logs of the first implementation gate).

The fix cost `architect-3` $0.83, `coder-3` $0.42 and a second implementation gate on both workers. Plan 3's probe showed that `rustfmt_files.fix -- --check` on macOS prints the same diff as Linux, and `tools/lint/README.md` already says the two agree over every tracked wolf-gnome file, so a macOS step would have caught it.

**The UI-client probe was hand-written a fourth time.** `architect-1` wrote a msgpack client in Lua that attaches a UI as core does, for P1, P1b and P2, and built the pinned Neovim's path by hand (measured: its transcript, calls 44, 45, 63, 64 and 102). Plan 1 §3 then had to say that "the client is not in the repository", so no test can cite the probe as a command. This is [session-b-15](session-b-15.md) recommendation 1, [unit-window-4](unit-window-4.md) recommendation 4 and [unit-window-6](unit-window-6.md) recommendation 1, come up again.

**The architect was a third of the cost again.** `architect-1` took $18.44 of $52.73, after $16.66 in [unit-window-8](unit-window-8.md). Its survey ran to 117 calls before it copied the checkout into a scratch tree to draft (measured: its transcript). How much of that the two probes above would save is a guess.

**The notes pass fixed one sentence, for $0.37.** Review 1's note to fix was the technical writer's own: the macOS decisions note said a failed ask "counts as no answer" right after saying the popup keeps its last place. The code hides the popup on a failed ask. That the two front-ends' different failure paths invited it is a guess: GNOME's `ask_menu_cell` logs a failed ask and keeps the last box, which is review 1's first note for the retrospective.

- Owner by owner: the test writer and the coder had no note and did not run. `technical-writer-2` fixed the note for $0.37, 11 turns and one minute.
- The reviewer's handoff went straight to `technical-writer-notes`, so neither `check-implementation-notes` nor `check-implementation-notes-last` was on the path. `check-documentation-notes` found the note's edit uncovered and did not skip its gate, which passed on both workers.

**Review 1 listed four notes for the retrospective, and all four stand.**

- On a failed ask, GNOME's `ask_menu_cell` in `crates/wolf-gnome/src/pane_view/preview.rs` keeps the last box, which after a present may be a replaced frame's cell. macOS's `askMenuCell(win:token:)` takes the failure as an answer of none and hides the popup. The plans left it open.
- `cell_box` and `cell_js` in `crates/wolf-gnome/src/preview/page_presentation.rs`, and `cellBox(answer:)` and `cellJS` in `PagePresentationSeam.swift`, have no unit cases. Their refusal of a non-finite or zero-size box is untested.
- No test reads GNOME's grid-anchored popup over a plain grid against the cell drawn. GM4 compares it with `pum_anchor`'s own answer, as `notes/crates/wolf-gnome/tests/what-is-still-unproven-pointer-and-drawing.md` records.
- `notes/crates-wolf-core-src-markdown-decisions.md` ends at 30,031 bytes. `technical-writer-1` trimmed its own additions to stay at "about 30 KB" rather than split it (measured: its report).

## Recommendations

1. **Check wolf-gnome's formatting on macOS.** In `gates.sh`, beside `lint-rust` in the macOS branch, add a step that runs `bazel run //tools/lint:rustfmt_files.fix -- --check` over `git ls-files 'crates/wolf-gnome/*.rs'`, and name it in `notes/gates.sh.md`. `tools/lint/README.md` already records that this rustfmt and Linux's agree over those files, and plan 3's probe reproduced the Linux diff with it. It would have failed `coder-2`'s macOS gate run and saved `architect-3`, `coder-3` and a gate run on both workers, $1.25 and about 9 minutes.
2. **Give `tools/nvim-probe.sh` a UI mode.** This is [session-b-15](session-b-15.md) recommendation 1, [unit-window-4](unit-window-4.md) recommendation 4 and [unit-window-6](unit-window-6.md) recommendation 1, come up a fourth time. A step in `tools/nvim-probe.lua` that attaches with core's options and logs `popupmenu_show`, `grid_cursor_goto` and `grid_line` in order would have answered P1, P1b and P2 with a command a test can cite.
3. **Document the web-view probe for both engines.** This is [unit-window-7](unit-window-7.md) recommendation 1, come up a fourth time. Add a recipe to `notes/build-recipes.md` with the offscreen `WKWebView` program `architect-2` wrote, and a WebKitGTK counterpart that runs a script in a page under `cage` on the Linux worker. P3 was measured on macOS alone, and a plan-time probe might have kept D7 from reaching the coder (a guess).
4. **Split `notes/crates-wolf-core-src-markdown-decisions.md`.** Review 1's fourth note. At 30,031 bytes, the next task that adds to it must split it first, as `CLAUDE.md` says. Give the split to the next task file of this request that opens the file, with the plan naming the sections that move.
5. **Decide what a failed cell ask does on GNOME.** Review 1's first note. Have `ask_menu_cell` pass a failed ask to `on_menu_cell` as an answer of none, as macOS does, so a popup cannot stay on a replaced frame's cell, and say so in the pane_view decisions note's "A cell of the page". Both front-ends would then share one rule, and the macOS sentence that review 1 corrected would read the same for both.
6. **Pin the cell answer's parsing and scripts.** Review 1's second and third notes. Add cases to `crates/wolf-gnome/tests/page_presentation.rs` and `PagePresentationSeamTests.swift` for `cell_box` and `cellBox(answer:)` refusing `null`, a non-finite field and a zero size, and pin the text of `cell_js` and `cellJS` as the seam tests pin the page's other scripts. A GM case that reads a plain grid's popup against the drawn cursor would close the third note.

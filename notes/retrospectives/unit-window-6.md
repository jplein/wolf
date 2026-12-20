# Retrospective: unit-window w06, the page draws a frame

Last verified at commit `938047e909a134ea05d38208664d2ad4dfe0bd10`.

The task added `markdown::presentation::build` in wolf-core, gave `ACTIVE_RANGE_SCRIPT` the page functions `present()` and `metrics()`, and extended `active_range_metrics` to judge the rows, runs, cursor and cell in both web views. It also put `TextChangedP` among the refit's events in `runtime/nvim/init.lua` and cut `specs/architecture.md` to 46,721 bytes. One plan, no rejection: review 1 approved with one wording note, which `coder-2` fixed in the notes pass.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $19.86 | 147   | 42.1    |
| `test-writer-1`      | $6.92  | 85    | 14.9    |
| `coder-1`            | $8.63  | 100   | 32.2    |
| `technical-writer-1` | $3.40  | 73    | 5.3     |
| `reviewer-1`         | $4.96  | 66    | 7.7     |
| `coder-2`            | $0.42  | 12    | 4.5     |

The total is $44.19 over about 130 minutes of wall clock. Every gate Regina ran passed on both workers at its first try: implementation 1 and 2, and documentation 1.

## What went well

- **Findings carried in the task instructions landed.** The architecture spec ends 3,279 bytes under its limit, as [unit-window-5](unit-window-5.md) recommendation 3 asked. `TextChangedP` was measured and fixed with W15, as [unit-window-4](unit-window-4.md) recommendation 6 asked. Plan 1 §6 listed nine GNOME smokes, and `coder-1` ran them on Linux before its handoff; the Linux leg of implementation 1 then passed at once, where unit-window-4's failed on two smokes nobody had run.
- **One checker in core judged both web views.** `active_range_metrics` reads and judges the page for WebKitGTK and `WKWebView` alike, so the task added fixtures and steps, not assertions per front-end. Plan 1 §4 notes that each `AG*` falsifier also turns AM1 red and each `AM*` one AG1. `coder-1` ran 35 falsifiers across both workers inside a 32-minute invocation (measured: its report and `result` record).
- **The fixture glob wired the new fixtures.** `//crates/wolf-core:active_range_fixtures` took `rows.markdown`, `tall.markdown` and `cell.markdown` with no `BUILD.bazel` edit, and fed `markdown_active_range`, `active_range_bridge` and wolf-ffi's `include_str!`s (review 1 §3). The only wiring was one `wolf_nvim_test` stanza.
- **`tools/plan-diff.sh` applied the spec diffs as drafted.** `coder-1` applied plan 1's coder diff with `git apply` at exit 0, and review 1 §1 found its lines identical to the commit's. [unit-window-5](unit-window-5.md) credits the same tool.
- **`notes/known-flakes.md` turned a red gate into a rerun.** `coder-1` matched both failures of its first macOS gate run to entries by signature, and `technical-writer-1` recorded the run in both entries.

## What did not go well

**The UI-client probe was hand-written a third time.** `architect-1` wrote a msgpack client over `vim.mpack.Session` that attaches as core does, for D14's `TextChangedP` reading and its wide-character grid. Of its 130 shell commands, 17 built or ran that client, with about 17 KB of command text, one of them a fix of its own `session:receive` call (measured: transcript). Its share of the $19.86 is a guess.

The reading it produced cannot be rerun: P9 in the module doc of `crates/wolf-core/tests/edit_in_place_frames.rs` describes the client and names no command, because no such command is in the repository.

**The web-view and CoreText probes were hand-written again.** D7, D8, D9 and D15 came from scratch `xcrun swiftc` programs, one loading an offscreen `WKWebView` and one reading `source-code-pro-upright.woff2` through CoreText. They took 12 more of `architect-1`'s commands and about 26 KB of command text (measured: transcript). Review 1's fifth note to the retrospective is the cost to the tree: the module doc of `crates/wolf-core/tests/markdown_active_range.rs` cites the CoreText probe and gives no command, against the instruction that a premise names its probe's command.

**Two known macOS flakes cost `coder-1` a second whole gate run.** Its first run failed `session_server`'s `a_bundled_server_runs_from_a_copy_that_outlives_its_replaced_bundle` and four `file_search_rescan` watcher cases; the rerun passed (measured: `coder-1`'s report). It is the same pair that failed `coder-2`'s first run in [unit-window-4](unit-window-4.md).

**The notes pass fixed one fact kept in two places.** Review 1's note to fix was that the `activate` bullet said a same-range call "changes only the slot's height", in `specs/markdown-stylesheet.md` and again in `ACTIVE_RANGE_SCRIPT`'s doc comment, which restates the spec's function list bullet for bullet. Commit `938047e9` edits both.

The pass cost `coder-2` $0.42, `coder-2`'s own macOS gate run and implementation gate 2 on both workers, about 15 minutes of wall clock; the test writer and technical writer had no note and cost nothing. That the doubled list invited the miss is a guess: plan 1 §3 told the coder to rewrite the doc's function list, and both copies kept the old clause.

`check-implementation-notes-last` did not skip: implementation gate 2 ran and passed. No documentation note was given, so the documentation gate did not run again, and `doc-anchor` never ran on `coder-2`'s spec sentence, which adds no link.

**Plan 1 stated a falsifier's step without measuring it.** It predicted AG1m trips at `rows` step 4, but `rows.markdown` never scrolls on either viewport, and `coder-1` found the red at `tall` steps 5 and 6 instead (review 1's fourth note). The instructions carried unit-window-4's lesson that a prediction is measured first. It cost no round trip.

**Review 1 found three gaps in the landed work, none reachable today.**

- A `present()` of a range the body lacks keeps the old rows while `presented` names the new presentation, and a later `reapply()` re-appends them (review 1 §2, note 1). The task that wires a front-end to `present` meets it.
- No test proves a run breaks at a change of highlight. PR4 judges each run by its first cell, and `test-writer-1`'s headless probe found no treesitter capture on its styled line, so its line may carry one highlight (review 1 §3, note 2).
- `metrics()` answers `null` for good when the code face's load fails, since `measure()` counts a face with status `error` as not loaded (note 3).

## Recommendations

1. **Give `tools/nvim-probe.sh` a UI mode.** This is [session-b-15](session-b-15.md) recommendation 1 and [unit-window-4](unit-window-4.md) recommendation 4, come up a third time. A step in `tools/nvim-probe.lua` that attaches with core's options and logs redraw events and notifications in order would have replaced `architect-1`'s 17 commands, and P9 could then name a command a reader reruns.
2. **Document the web-view probe, and add the coverage probe beside it.** This is [edit-in-place-10](edit-in-place-10.md) recommendation 3, come up again. A section in `notes/build-recipes.md` with the offscreen `WKWebView` program, and a CoreText recipe that asks whether a bundled face has a glyph, would have saved `architect-1` 12 commands and given AR3's premise a command to cite.
3. **Measure the `session_server` bundle-copy flake.** This is [edit-in-place-2](edit-in-place-2.md) recommendation 4, come up again with the same pair of flakes as unit-window-4. Each meeting costs a whole macOS gate run.
4. **Link the spec from `ACTIVE_RANGE_SCRIPT`'s doc instead of restating it.** In `crates/wolf-core/src/markdown/active_range.rs`, keep each function's signature and one clause in the doc, and leave the behaviour to `specs/markdown-stylesheet.md#active-range`, which the doc already links. The notes pass of review 1 edited both copies of one sentence.
5. **Carry review 1's three gaps into w07 and w08.** Have their task files make `present()` drop the rows when `apply()` places no slot, or have the front-ends always present after a swap, with a fixture step holding it. Add a core case comparing every cell of each run with the run's highlight, on a line Neovim colours in more than one highlight with a UI attached, and decide whether a face in `error` counts as loaded.

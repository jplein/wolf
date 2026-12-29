# iA Writer Mono S as every theme's code face (`a01-code-font`)

Last verified at commit `b7163a40e6c364cb62e33cdddcfc1a2cfaed19cc`.

This was `a01-code-font`, task 2 of the `pane-modes` request. It set code in iA Writer Mono S in Traditional and Modern as in Manuscript, removed Source Code Pro's faces, sidecars, licence and registry row, gave the edit-in-place cell probe a character at weight 700 so that `metrics()` keeps answering after a rebuild of the page's styles, and added a `restyle` step to the active-range checker in `cell.markdown` to prove that in both engines.

There was no round trip. Plan 1 was the only plan, Regina's implementation gate and the documentation gate each passed on both workers on their first run, and review 1 approved with one note to fix (measured: the prompt headers, read in order). The six invocations cost $36.22 over about 2 hours 20 minutes (measured: their `result` records):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $23.59 | 221   | 60.0    |
| `test-writer-1`      | $1.55  | 28    | 3.5     |
| `coder-1`            | $4.34  | 73    | 45.5    |
| `technical-writer-1` | $1.50  | 24    | 2.4     |
| `reviewer-1`         | $4.90  | 56    | 7.8     |
| `coder-2`            | $0.34  | 10    | 2.3     |

The notes pass had one owner. `coder-2` fixed review 1's one note for $0.34, and the test writer and the technical writer had no note, so neither ran. `check-implementation-notes-last` did not skip: the retrospective's header names `gate-implementation-notes-last` as its sender, with `reason: zero`. `check-implementation-notes` and `check-documentation-notes` were not reached, since the coder's notes named no next owner.

## What went well

- **`tools/plan-diff.sh` carried every edit, and the downstream agents were cheap**, as in [pane-modes-1](pane-modes-1.md) and [raw-cmdline-4](raw-cmdline-4.md). Plan 1 was 104,314 bytes, nearly all diffs, and each owner's `extract | git apply` and `apply` exited 0 on the first try (measured: the three owners' reports). Review 1 §1 found the test writer's change equal to the plan's block and the coder's equal but for prettier's rewrap. The test writer and the technical writer together cost $3.05.
- **`tools/webview-probe.sh` and `fc-query` settled every premise of the task file before a design rested on it.** Plan 1's P1 to P8 measured the lacking glyph, the code face's ascent and descent, the zero leading, the faces a rebuilt page unloads and each head's size, and `coder-1`'s M1 to M5 read the same values in both engines, but for one predicted size, 1.17 against 1.18 MB (measured: `coder-1`'s report). Review 1 §2 found no defect. Keep the probes and the recipe in `notes/build-recipes.md`.
- **The test writer ran its tests against the coder's diff before the coder ran.** Its `regina on linux` command applied plan 1's gzipped coder block in the Linux snapshot and ran the four changed wolf-core suites, 399 tests, green (measured: `test-writer-1`'s report). So no test of this task failed on the coder's code at any gate.
- **The active-range checker took a new step in one fixture with no wiring.** Every front-end already runs `cell.markdown` in each theme, capped and full width, so the `restyle` step reached `WKWebView` and WebKitGTK through `PreviewActiveRangeDomTests` and `preview_active_range` with no `BUILD.bazel` or test file change, and F20 to F27 went red in both engines (plan 1 D2, review 1 §3).

## What did not go well

- **The plan's CSS was not prettier-clean, which cost `coder-1` a full gate run (measured).** `gates.sh` checks `**/*.css` with prettier since [retro-fixes-5-2](retro-fixes-5-2.md), but `architect-1` ran prettier over its scratch tree's Markdown alone (its transcript, tool call 179) and rustfmt over its Rust. With the longer family name prettier rewraps `body.wolf-markdown code`'s stack, and `coder-1`'s first macOS gate run, about 13 minutes by its transcript, failed on `prettier 1` alone; the rewrap also moved the line F9's edit quotes (review 1, last note for the retrospective).
- **Every `regina on linux` command paid about 72 seconds before it ran (measured).** The task's 28 Linux commands, seven of `architect-1`, one of `test-writer-1` and twenty of `coder-1`, each logged the same 158 `building` lines, ending in `wolf-deps-0.1.0` and `nix-shell-env`, and took 71 to 137 seconds each, 2,589 in all. `architect-1`'s `ls` of the workspace took 72. This is [linux-gate-speed-2](linux-gate-speed-2.md) recommendation 1 again, as [preview-themes-11](preview-themes-11.md) recommendation 6 says.
- **The architect still could not run the web-view probe on Linux (measured).** Its definition forbids a `cargo` build there, and the Linux workspace holds no `target/` (its tool calls 32 and 33). So it read WebKitGTK through a scratch C program under `cage`, on a minimal page rather than core's, which left P5 unmeasured on core's page there, in calls 36 to 56 over about 9 minutes (plan 1, "What this plan measured"). This is [in-place-rest-4](in-place-rest-4.md) recommendation 1 again, as [in-place-rest-13](in-place-rest-13.md) recommendation 4 counts.
- **The architect was 65% of the cost.** `architect-1` read and measured for 39 minutes, drafted every block in a scratch tree for 18 and wrote the plan in the last 5 (measured: its transcript's timestamps). Much of the reading was one fact kept in several places, as the next finding says.
- **Which faces a theme carries, and each licence's phrase, are written out in several places (measured: plan 1's sweep).** The faces are in `text_faces` (`markdown.rs`), `bundled_faces` and `Wants::of` (`dom_metrics.rs`), `theme_text_faces` and `INLINED_FACE_FILES` (`markdown_render.rs`), H9 (`preview_page.rs`) and `crates/wolf-ffi/tests/preview.rs`. The phrases are three tables, `PHRASES` in `licenses.rs` and `about.rs` and `LICENCE_PHRASES` in `markdown_render.rs`, each with the font count typed into its array length.
- **Every one of those copies changed in this task**, across the coder's and the test writer's files (plan 1, "Files to modify"). That a single phrase table would have shortened the plan is a guess.
- **The notes pass ran the whole gate on both workers for one Markdown link (measured).** `coder-2` changed one sentence of `specs/markdown-stylesheet.md`, yet both logs of `implementation-2` open with `markdown_only: crates/wolf-core/src/licenses.rs changed since …`, because the gate compares against the integration branch and the Linux snapshot's parent. About nine minutes passed between `coder-2`'s output and the retrospective's prompt. This is [pane-search-8](pane-search-8.md) recommendation 3 again, as [clamp-and-ghost-1](clamp-and-ghost-1.md) found too.
- **No tool parses a page script, so `coder-1` wrote one (measured: its report).** The standing rule asks a coder that edits a page script to parse it first, and `node` is not in the dev shell, so `coder-1` extracted `SCENARIO_HEAD` and `SCENARIO_TAIL` by script and parsed them under `osascript -l JavaScript` with a stray-`let` control. This is [pane-search-8](pane-search-8.md) recommendation 2 again.
- **Review 1's notes for the retrospective are each still true at `HEAD` (checked).** `notes/crates-wolf-core-src-markdown-decisions.md` is 34,406 bytes, past the size at which `CLAUDE.md` splits a decisions file. The failure message at line 1643 of `crates/wolf-core/tests/markdown_render.rs` says "Inline code leading" "records the A/B: 26 / 74 / 123", which the spec does not, and those figures predate the face.
- **Two more of review 1's notes stand.** "Tests" of `specs/edit-in-place-page.md` does not name the `restyle` step. "Face loading" in the decisions file says every `data:` face read `loaded` after `document.fonts.ready` on WebKitGTK, which plan 1 read otherwise on a minimal page, and nothing re-measured it on core's page.
- **The one note review 1 asked to fix was the missing link from a spec's figure to its command.** The instructions asked for the figure "with the command that measured it in the note that backs the section", and plan 1's spec pair gave the figure with no link to `notes/preview-face-measurements.md#ascent-and-descent`. Nothing in the repository invited it, and `coder-2` fixed it for $0.34.

## Recommendations

1. **Hold drafted CSS to prettier as drafted Rust is held to rustfmt.** In `.claude/skills/regina/agents/architect.md`, beside the rule that Rust a plan quotes is the shape rustfmt gives it, say the same of CSS and `prettier --check`, and run it over the scratch tree's changed `.css` files with its Markdown. It would have saved `coder-1`'s first 13-minute gate run and F9's adapted edit.
2. **Find out why each `regina on linux` request builds the dev shell again.** This is [linux-gate-speed-2](linux-gate-speed-2.md) recommendation 1, come up again: here 28 requests at a floor of about 72 seconds, roughly 34 minutes of agent wall time.
3. **Let the architect run `tools/webview-probe.sh` on Linux.** This is [in-place-rest-4](in-place-rest-4.md) recommendation 1, come up again. It would have replaced `architect-1`'s scratch C program and measured P5 on core's page in WebKitGTK.
4. **Measure a notes pass's skip from the commit the last gate passed.** This is [pane-search-8](pane-search-8.md) recommendation 3, come up again, with one Markdown link that ran both workers' whole gate.
5. **Parse the page scripts in a test.** This is [pane-search-8](pane-search-8.md) recommendation 2, come up again; it would also retire the hand-made `osascript` wrapper.
6. **Keep one table of licence phrases and derive the count from it.** Export `PHRASES` from `crates/wolf-core/src/licenses.rs` behind a test-support item, read it in `markdown_render.rs` and `crates/wolf-gnome/src/about.rs`, and size each array by `FONT_LICENSES.len()`. This extends [nerd-font-1](nerd-font-1.md) recommendation 3, on hand-kept font counts, and would have removed two of this task's three edits of the same row. The faces' tables in the tests are an oracle against `text_faces`, so leave those.
7. **Act on review 1's three remaining notes.** Split `notes/crates-wolf-core-src-markdown-decisions.md` below 30 KB; correct or drop the A/B figures in the failure message at line 1643 of `crates/wolf-core/tests/markdown_render.rs`; and re-measure "Face loading"'s WebKitGTK statement on core's page with `tools/webview-probe.sh`, then name the `restyle` step under "Tests" of `specs/edit-in-place-page.md` when a task opens that section.

### Decisions this task made

The decisions of plan 1, in full, as `coder-1`'s report repeats them:

- **D1. The probe holds a character at weight 700, and "settled" still asks every upright face of the code face.** This keeps the trial's fix. A rebuild of the page's styles unloads each face no text uses (P4), so the probe keeps iA Writer Mono S's bold upright face in use beside its regular one, and both stay loaded; a bold run in the rows then draws in the face at once.
  - Changing "settled" to ask only the probe's own weight would leave the bold face to be purged and a bold run to flash its fallback. A person sees no difference from the trial.
- **D2. Item 3's test is a `restyle` step in `cell.markdown`**, which loads every face, appends to the head a `<style>` holding `p {}`, removes it and reads the page in one task. `check` judges its reading's cell as at every reading, and a new premise that a face read `loaded` before and `unloaded` after, so an engine that rebuilt nothing fails the step rather than passing it. Every front-end already runs `cell.markdown` in each theme, capped and full width, so it needs no wiring. It is the measured trigger (P4); what triggered the trial's `cell nil` in the app is not known.
- **D3. Code in a heading draws in iA Writer Mono S Bold.** Headings are weight 600, and the face has only 400 and 700, so the engine matches 700, where Source Code Pro's variable face drew 600. This follows from the face and the orchestrator's choice that code keeps its size; it is listed because a person sees it.
- **D4. Manuscript's K46 (d) uses Source Serif 4**, a face the tree keeps and Manuscript's head does not inline.
- **D5. The measurements go in a new `notes/preview-face-measurements.md`**, since both decisions files are at or past 30,000 bytes and the commands are long; the decisions files link its sections.
- **D6. The orchestrator's choices** stand as given: Source Code Pro leaves the tree, and code keeps the size `base.css` gives it.

What a person must look at on a display, on macOS and on GNOME:

- A Traditional and a Modern preview set inline code and code blocks in iA Writer Mono S at their old sizes, and code in a heading in its bold (D3).
- An edit-in-place pane in Traditional and Modern draws its rows in iA Writer Mono S.
- On a Traditional page with no bold text, a click on a word places the cursor and the rows stay drawn, also after switching the system between light and dark appearance, which may rebuild the page's styles (unmeasured).
- Each front-end's About or licence view lists no Source Code Pro.

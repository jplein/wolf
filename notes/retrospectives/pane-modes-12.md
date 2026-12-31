# Retrospective: a page at its tab's font scale on macOS (pane-modes task 12)

Last verified at commit `4897ea714e39d1e466f7a0be8c585d7573bbe47e`.

This was `f01-page-font-size-macos`, task 12 of the `pane-modes` request. A Traditional or Modern page, a preview's or an edit-in-place pane's, is drawn at its tab's font scale through `WKWebView.pageZoom`, which core's new `markdown::page_zoom` sets for each theme. The container takes the scale with the metrics, through `applyMetrics(_:fontScale:)`. `coder-1` landed the code and tests in `152cf760`, `technical-writer-1` the documents in `009a87e0`, and the notes pass fixed one test doc comment in `4897ea71`.

There was no round trip. Every gate passed on both workers on its first run, and review 1 approved with one note to fix and four for this report (measured: the six gate logs and the prompt headers).

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $21.95 | 194   | 45.6    |
| `test-writer-1`      | $5.29  | 62    | 12.4    |
| `coder-1`            | $2.41  | 45    | 24.1    |
| `technical-writer-1` | $1.45  | 31    | 2.6     |
| `reviewer-1`         | $6.12  | 53    | 7.4     |
| `test-writer-2`      | $0.34  | 8     | 0.5     |
| Total                | $37.56 | 393   | 92.6    |

The notes pass had one owner. `test-writer-2` fixed review 1's one note for $0.34, and the coder and the technical writer had no note, so neither ran. `check-implementation-notes-last` did not skip: this report's header names `gate-implementation-notes-last` as its sender, with `reason: zero`. `check-implementation-notes` and `check-documentation-notes` were not reached, since `test-writer-2` handed off to no one.

### Decisions this task made

These are plan 1's section 3, as `coder-1`'s report repeats them:

- **D1.** A page is scaled by its web view's zoom, `WKWebView.pageZoom` (WebKitGTK's zoom level for task 14), never by a `zoom` declaration or by rewriting the sheets' px. The sheets keep their literal px, so the grid sweep's decision stands.
- **D2.** Core's rule is `markdown::page_zoom(theme, scale)`. It answers `scale` for Traditional and Modern, and 1 for Manuscript and for a scale that is not finite and positive. It is bridged as `wolf_ffi_page_zoom(theme, scale)`, where a name no theme has reads as Traditional. No front-end lists themes.
- **D3.** The scale reaches the container with the metrics, through `applyMetrics(_:fontScale:)`, whose `fontScale` defaults to 1. `setPointSize` hands it `FontSizeSeam.scale(current:initial:)`, `currentPointSize / defaultPointSize`, which is 1 while either size is not finite and positive. The container keeps it in `fontScale`, so it survives a Neovim restart as the font size does, and no session or saved state carries it.
- **D4.** Lengths that cross: the root style's padding and `max-width` are view points over the zoom; the box `cell()` answers is multiplied by the zoom it was asked at; a press is not converted; scroll, recorded scroll, views and the counts of `metrics()` are page-internal or unitless; `innerWidth` is the view's width over the zoom, and the root fits it.
- **D5.** A picture grows with its text in Traditional and Modern, and keeps its size in Manuscript. This is unmeasured for pictures.
- **D6.** The zoom follows the pane's theme at the wake that brings it. So while the scale is not 1, a theme change between Manuscript and another theme draws the old page at the new zoom until the new page replaces it. No curtain covers the change.
- **D7.** `applyMetrics` asks the completion popup's cell again when the popup is anchored to a page.
- **D8.** Between a font size command and the frame of the resized grid, the block being edited shows its rows at the old columns, drawn at the new zoom, as after a pane resize. The grid is resized by the route it already takes, and `PageShape` is left as it is.
- **D9.** A page's place through a change of scale follows no new rule (unmeasured).
- **D10.** The "Tests" section of `specs/markdown-stylesheet.md` is unchanged, and the DOM tests run at a scale of 1.
- **D11.** `specs/edit-in-place-page.md` stays under 50,000 bytes, at 49,990: the units move into the sentence of "The cell", and ", iA Writer Mono S in every theme" goes.
- **The orchestrator's choices, as given:** a tab's font scale is its size over the size it opened at, 1 until a command changes it and 1 again after Reset, and a configured size or `WOLF_FONT_PT` leaves it at 1. Traditional and Modern are drawn at it in every length, and Manuscript follows the editor's cells once. The block being edited is drawn at the scale of the text around it, and nothing is saved.

### What a person must look at on a display

From `coder-1`'s report, with review 1's two additions last:

- Cmd-=, Cmd-- and Cmd-0 over a Traditional, a Modern and a Manuscript preview. The first two grow and shrink their text, its spacing and a picture, and the column keeps the editor's capped width, centred, with no sideways scrollbar. Manuscript keeps to the editor's grid. A page scrolled far down keeps its place.
- A theme chosen between Manuscript and another at a raised size, and the moment the old page shows at the new zoom (D6).
- An Edit in place pane in Traditional and Modern while a block is being edited: its rows and cursor grow and shrink with the text around them and re-wrap after one frame at the old columns, the cursor staying on its character. In a full-width pane, a sideways scrollbar may flash during that frame. With the completion popup open, it stays under its cell (D7).
- A page with a picture, in all three themes.
- A capped Edit in place pane at Cmd-= while a block is being edited, whose rows also run past the column's right edge for that one frame (review 1).
- A click on a character of the block being edited at a raised size, which must land the cursor on that character (review 1).

## What went well

- **Plan diffs applied whole for every owner (measured: `test-writer-1`, `coder-1` and `technical-writer-1` reports).** `tools/plan-diff.sh extract` applied each block cleanly, and none of the three edited a hunk by hand. So `coder-1` cost $2.41 and `technical-writer-1` $1.45, and the review found no departure from the plan's code. [pane-modes-10](pane-modes-10.md) names the same trade: the drafting is the architect's cost, and it is what keeps the others cheap.
- **A falsifier table that quotes each line exactly scripted 31 reds (measured: `coder-1` report).** Each row's old line is unique in its file, so `coder-1`'s helper checked the match, ran the one test and compared checksums before and after the restore. Every row went red on the assertion it names, and three predicted reds came out as predicted.
- **`PreviewViewFixture` and `EditInPlaceViewFixture` made the live tests cheap (measured: `coder-1`'s gate run).** FS1 to FS4 drive a real core and Neovim and took 7.4 s together, where the plan estimated about 30. FS4's two cores at once rested on the pattern `TerminalDrawerResizeTests` already shows.
- **Core's `editor_cell_properties` was a pattern to copy (measured: plan 1 sections 3 and 5).** `page_zoom`, its bridge through `guarded` and `PreviewTheme::from_name`, and H15 and W6 each follow their counterparts for the editor's cells. So `test-writer-1` ran H15 and W6 against the coder block's Rust hunks in a Linux snapshot before any code landed, and both passed.

## What did not go well

### Plan 1 D8 rested on an unmeasured cell width

This was review 1's one note to fix. P5 guessed the fixture's native cells at 8.4 and 9.6 pt, from "iA Writer Mono S's advance of 0.6 em", and D8 concluded that a capped column "is the same at every scale". `coder-1`'s gate run read 9 and 10 pt, so a capped column is 810 CSS px at 1 and 787.5 at 16/14, and a capped Edit in place pane re-wraps too (measured: `coder-1` report, review 1 §1). The premise reached one test doc comment in `PageFontScaleTests.swift`, which `test-writer-2` rewrote.

- **Cost (measured):** `test-writer-2`, $0.34 and 29 s, plus `gate-implementation-notes-last`, about 7.4 minutes from `test-writer-2`'s log to the gate logs' last line. It also left the capped pane out of the display list, which review 1 added.
- **Cause (measured: `architect-1` transcript):** the architect's only reads of `crates/wolf-macos/Sources/WolfMacOS/CellMetrics.swift` were two `grep` hits, at lines 84 and 99. It never reached `monospaceAdvance`, which returns `ceil(advance.width)`. The documentation says nothing of the rounding: `cellWidth`'s doc is "Cell advance width, in points", and `monospaceAdvance`'s calls the width "exact for a monospace font".
- **Cause (guess):** core's tests fix a fractional cell, `MANUSCRIPT_DEFAULTS` in `crates/wolf-core/tests/markdown_dom_metrics.rs` holds 8.4, which may have made 0.6 em look like the native width too.

### The plan was again most of the cost

`architect-1` spent $21.95 of $37.56, 58%, and wrote a 136,179-byte plan. [pane-modes-10](pane-modes-10.md) and [pane-modes-11](pane-modes-11.md) record the same share, and the drafting kept the other owners cheap. What is new here is what the probes cost.

- **`tools/webview-probe.sh` cannot set a view's zoom (measured: plan 1 §2, `architect-1` transcript).** Only P1, the rejected `zoom` declaration, ran through the tool. P2 and P4 needed scratch Swift programs (`probe.swift`, `probe2.swift`, then `zoom-probe.swift`) to set `pageZoom`, and P3 a scratch C program (`gprobe.c`, then `zoom-probe.c`) built in a Linux snapshot. Review 1's third note for the retrospective asks for a `--zoom` option.
- **The architect still cannot run the tool on Linux.** Plan 1 §2 says its Linux build is a `cargo build`, which the architect's definition forbids. This is [in-place-rest-4](in-place-rest-4.md) recommendation 1, come up again after [pane-modes-2](pane-modes-2.md) recommendation 3 and [drag-and-scroll-6](drag-and-scroll-6.md) recommendation 3.
- **The scratch programs became a note (measured: `notes/page-zoom-measurements.md`).** Both programs are quoted whole in the new 14,894-byte note, so task 14, which carries D1 to WebKitGTK, inherits code to paste and not a command to cite.
- **A task file asked for what the definition forbids (measured: task instructions, "This task" item 9).** It asked the plan to measure WebKitGTK "with `tools/webview-probe.sh` on Linux", which [pane-modes-2](pane-modes-2.md) had already found the architect cannot do. Plan 1 said so and used a scratch program; this is a miss of the task file, for the person who writes them.

### Plan 1's live tests were designed without a run

`architect-1` ran no `bazel test` at all (measured: its transcript), so FS3 was written from reading. `test-writer-1` found two of its steps could not work (measured: `test-writer-1` report). A hand-placed `cellAnchor` is cleared in the same callback that sets it, since `refreshOverlays()` clears it with no popup visible, so FS3 opens a real completion menu. A cursor at `19l` sits on the slot's first row, which a re-wrap never moves, so FS3 moves it to about column 243.

Neither cost a round trip, since the test writer may depart from section 5 with a stated reason. Nothing in the repository invited them beyond the live tests calling what the coder adds, so this recommends nothing.

### The notes pass ran the whole gate for one doc comment

`test-writer-2` changed one paragraph of a doc comment in a test file. Yet both logs of `implementation-2` open with the skip refused for files of the whole task: on macOS, `crates/wolf-core/src/markdown.rs` and `crates/wolf-ffi/generated/wolf-ffi.h` since `refs/regina/integration`; on Linux, `crates/wolf-core/BUILD.bazel` since `HEAD^` (measured). That cost about 7.4 minutes on both workers. This is [pane-search-8](pane-search-8.md) recommendation 3, come up again after [pane-modes-2](pane-modes-2.md) recommendation 4.

### The reviewer's prompt was mostly payloads

`reviewer-1`'s system prompt was 142,432 bytes, and four lines of it, the `regina on linux` commands of `architect-1` and `test-writer-1` with their base64 payloads, held 116,025 of them, 81% (measured: line lengths of that prompt). This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, come up again, as [pane-modes-15](pane-modes-15.md) also found.

### `specs/edit-in-place-page.md` is out of room again

Task 1 of this request moved the projection out of it to make room. Yet task 15's plan had to cut sentences to fit (its D10, in [pane-modes-15](pane-modes-15.md)), and this plan's D11 cut a clause and moved two phrases to end at 49,990 bytes, 10 under the limit (measured: plan 1 §6, `wc -c`). The next task to open "The cell" or "The rows" will cut again. `crates/wolf-macos/Tests/WolfMacOSTests/README.md` is at 14,994 of 15,000, after plan 1 shortened a phrase to fit.

### Review 1's notes for the retrospective

- **D8's premise was false.** It is the first finding above. Its two display checks, a capped pane and its frame at the old columns, are in this report's list and in no note: `the-edit-in-place-walk.md` names the full-width pane alone (measured).
- **A native click under `pageZoom` is unmeasured.** FS3's press is a DOM `MouseEvent` in CSS pixels, so WebKit's mapping of a real click rests on no test or probe. It is in this report's display list, and no walk note names it (measured).
- **`tools/webview-probe.sh` cannot set a view's zoom.** It is in the second finding above, and in the recommendations.
- **D7 has no test.** `what-is-still-unproven.md` lists it. A test that opens the popup, changes the scale, and reads `cellAnchor.held` before any frame would hold it.

### The landed spec states what D5 left unmeasured

"Font size" in `specs/preview.md` says a Traditional or Modern page draws "its pictures" at the scale, while plan 1's D5 says "This is unmeasured for pictures, so a person looks" (measured: `git diff 637b00c8 -- specs/preview.md`). No test reads a picture's size at a scale, as `what-is-still-unproven.md` says. It is most likely true of `pageZoom`, which zooms the whole page, but a spec is authoritative, so the person's check of a picture is what confirms it.

## Recommendations

1. **Say that a native cell is a whole point wide.** In `crates/wolf-macos/Sources/WolfMacOS/CellMetrics.swift`, make the doc of `cellWidth` say it is the glyph's advance rounded up to a whole point, so a cell does not scale in proportion to the font size, and drop "exact" from `monospaceAdvance`'s. Plan 1's P5 and D8 rested on the proportion, which cost `test-writer-2`, a whole notes-pass gate on both workers and a missed display check.
2. **Give `tools/webview-probe.sh` a `--zoom` option.** Set `pageZoom` in `crates/wolf-macos/Sources/WebViewProbe/main.swift` and `webkit_web_view_set_zoom_level` in `crates/wolf-gnome/examples/webview_probe.rs`, and list it in `tools/README.md`. P2 to P4 would then be one command each, and `notes/page-zoom-measurements.md` could cite them in place of its two quoted programs. Task 14 measures the same zoom in WebKitGTK and would use it first.
3. **Let the architect run the probe on Linux.** This is [in-place-rest-4](in-place-rest-4.md) recommendation 1, come up again, with two scratch C programs this time. Until it is done, a task file that asks an architect for `tools/webview-probe.sh` on Linux asks for what its definition forbids.
4. **Measure a notes pass's skip from the commit the last gate passed.** This is [pane-search-8](pane-search-8.md) recommendation 3, come up again, here for one doc comment paragraph that ran both workers' whole gate.
5. **Keep base64 payloads out of the reviewer's prompt.** This is [raw-cmdline-4](raw-cmdline-4.md) recommendation 5, come up again, at 116 KB of a 142 KB prompt.
6. **Split `specs/edit-in-place-page.md` again.** Move "The cell" and the page API it defines, `metrics()` and `cell()`, into a spec of their own, as task 1 moved the projection into `specs/page-projection.md`. Tasks 15 and 12 each spent plan work cutting sentences to fit under 50,000 bytes, and task 14 adds GNOME's half of the same cell.
7. **Write review 1's two display checks into the walk note.** Add a capped pane at Cmd-= while a block is being edited, and a click on a character of that block at a raised size, to `notes/crates/wolf-macos/Tests/WolfMacOSTests/the-edit-in-place-walk.md`. Only this report holds them, and the walk note is where a person reads what to try.
8. **Hold D7 with a test.** In `PageFontScaleTests.swift`, open the completion popup over an Edit in place pane, call `applyMetrics` with a new scale, and read `cellAnchor.held` before any frame comes, as review 1 suggests. `what-is-still-unproven.md` would then lose that clause.

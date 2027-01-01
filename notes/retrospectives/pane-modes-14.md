# Retrospective: a GNOME page at its tab's font scale (pane-modes task 14)

Last verified at commit `b93aede29b783fea35e85dc6a2458746b6d47007`.

This was `f03-page-font-size-gnome`, task 14 of the `pane-modes` request. On GNOME a Traditional or Modern page, a preview's or an edit-in-place pane's, is drawn at its tab's font scale through WebKitGTK's zoom level, at the zoom core's `markdown::page_zoom` answers. The code, tests and documents landed in `29366cee`, and plan 2's one-line doc link in `b93aede2`.

It took nine invocations and $42.69: two plans, one rejection by the technical writer, and a review approved with no minor notes, so no notes pass ran. Every gate run passed on both workers: `implementation-1`, `implementation-2` and `documentation-1`.

### Decisions this task made

These are plan 1 §1 in full, as the instructions ask. Plan 2 made none.

- **D1. Task 12's way is open to WebKitGTK and taken.** A page is scaled by its web view's zoom level, never a `zoom` declaration (P1 to P4, and task 12's note).
- **D2. A GNOME tab's font scale is `font_size_ui::scale(current, launch)`**: the tab's `CellMetrics::size_pt` over the launch cell's, or 1 while either is not finite and positive, as macOS's `FontSizeSeam.scale`.
- **D3. `PaneInner::apply_page_zoom` sets the view's zoom level, when it differs, on every wake before the frame and at a font size change.** A pane with no theme yet takes 1. The root style is built over the zoom level the view stands at, so style and zoom never disagree.
- **D4. The lengths that cross, with their units:**
  - the root style's padding and `max-width`: given in GTK logical pixels (`EDITOR_PADDING_PX`, `MAX_GRID_COLS` × the tab's `cell_w`), written into the page as those over the zoom, so CSS pixels;
  - `CellAnchor`'s box: the page's `cell()` answer in CSS pixels times the zoom level read when the ask is sent, so the view's logical pixels, which `menu_origin` and the popup's margins use;
  - a press, drag or release: the page posts its own `clientX` and `clientY` in CSS pixels and `hit()` takes CSS pixels, so nothing converts (P7);
  - the page's scroll (`SCROLL_REPORT_JS` posts `scrollY / (scrollHeight - innerHeight)`), the recorded scroll and a restored one: unitless fractions of CSS lengths, so nothing converts; the views (`view()`, the pager's) are counts of lines and rows;
  - the page's width: `innerWidth` is the view's width over the zoom and the root, auto-width with a `max-width`, fits it, so no horizontal scrollbar (P5);
  - the scrollbar: WebKitGTK's overlay indicator, which keeps its width at a zoom and takes none from the page (P8);
  - a display's scale factor: GTK's and WebKit's alone, multiplying logical into device pixels; nothing in the pane converts by it (P9).
- **D5. A picture grows with its text in Traditional and Modern** (P10), and keeps its size in Manuscript, which is never zoomed.
- **D6. What a person sees differ from macOS:** under a scale below 1, WebKitGTK draws a text set at 9 CSS px or more at no fewer than 9 pixels while its line height keeps the scale. So at the smallest sizes a GNOME page's lines close up on its text, where macOS keeps shrinking it (P11, P12). For the themes' 16 px body text it binds below a scale of 9/16, and no WebKitGTK setting moves it.
- **D7. The zoom follows the pane's theme at the wake that brings it**, as the cells do. So while the scale is not 1, a theme change between Manuscript and another draws the old page at the new zoom until the new page replaces it, as macOS's D6.
- **D8. Between a step and the frame of the resized grid**, the block being edited shows its rows at the old columns drawn at the new zoom, as on macOS. The grid follows by the routes it has: the page's `resize` (P1), the ask after the changed root style, and `wolfgrid`.
- **D9. A page's place through a change of scale follows no new rule:** the page keeps its scroll offset in CSS pixels (P6). Whether a scroll report follows the zoom is unmeasured.
- **D10. The stylesheet's DOM tests and every smoke but the new ones run at a scale of 1**, where `apply_page_zoom` sets nothing (a new view's zoom level is 1.0) and `root_style` writes the same bytes (`x / 1.0 == x`).
- **D11. No smoke sets a scaled display.** A smoke can (P9), but every smoke's geometry is derived at 1280×720 and scale 1. The probe's reading is the evidence, and a person checks a HiDPI display.
- **The orchestrator's choices, as given:** a tab's scale is its size over the size it opened at, 1 until a command changes it and 1 again after Reset, a configured size or `WOLF_FONT_PT` leaving it at 1. Traditional and Modern are drawn at it in every length, Manuscript follows the editor's cells once, the block being edited is drawn at the scale of the text around it, and nothing is saved.

### What a person must look at on a display

On a GNOME desktop, outside `cage`, as plan 1 §1 and review 1 §7 list it:

- `Ctrl+=`, `Ctrl+-` and `Ctrl+0` over a Traditional, a Modern and a Manuscript preview: the first two grow and shrink text, spacing and pictures, with the column at the editor's capped width, centred, and no sideways scrollbar; Manuscript keeps to the editor's grid.
- The same in an Edit in place pane in Traditional with a block being edited, and with the completion popup open. The rows and cursor grow with the text around them and re-wrap after one frame at the old columns (D8), the cursor stays on its character, the popup stays under its cell, and a click on a character of the block at a raised size lands on it.
- A page with a picture, in all three themes (D5).
- A page scrolled far down, through a step (D9).
- `Ctrl+-` down to 6 points over a Traditional page: text stops shrinking at 9 pixels while its lines keep closing up (D6).
- A theme chosen between Manuscript and another at a raised size (D7).
- The page's overlay scrollbar at a raised size (D4), and all of the above on a HiDPI display (D11).

## What went well

- **Core's rule made this a front-end change (measured: review 1 §1 and §6).** Task 12 left `markdown::page_zoom(theme, scale)` in core, so this task changed no file of wolf-core, wolf-ffi or macOS. The GNOME code is two new functions and a `zoom` argument on `root_style` and `cell_box`.
- **The plan's diff blocks applied as drafted (measured: `coder-1` and `technical-writer-1` reports).** `coder-1` applied its block with `tools/plan-diff.sh extract … | git apply` and made no other edit, and `technical-writer-1` applied its block cleanly, with every byte count as plan 1 §5 gave it. Review 1 §1 compared the landed diff with the blocks hunk by hunk and found them equal.
- **The test writer compiled against the code before it existed (measured: `test-writer-1` report).** Inside one `regina on linux` command it applied the coder's block, gzipped and base64-encoded, then ran clippy and the compositor-free guards. So its three compile errors were its own and were fixed before `coder-1` started.
- **The existing smoke helpers were reusable (measured: `test-writer-1` report).** The new `page_font_scale.rs` took `fc_run`, `FcFiles` and `FC_HELPERS` from `font_size.rs`, `MenuLine` from `edit_in_place_menu.rs` and `CK_HELPERS` from `edit_in_place_click.rs`, each made `pub(crate)` and otherwise unchanged.

## What did not go well

### A comment's anchor into a spec was checked only at the documentation gate

`test-writer-1` wrote `GZ_TRADITIONAL_TEXT`'s doc with a link to `specs/markdown-stylesheet.md#traditional`, a heading the spec does not have. It ran `doc_lint -- --root "$PWD" --skip-doc-anchor`, which its definition names as "the implementation gate's run", and got exit 0 (measured: its report, and `test-writer.md` as its system prompt holds it). `implementation-1` skipped `doc-anchor` too, through `tools/lint/doc_lint_scope.sh` under `WOLF_GATES_DOCS_PENDING=1`, and passed.

`technical-writer-1` found it at its own run of the documentation gate's doc-lint step and returned `rejected`, since a test file is not its to edit. The skip exists for a link to a heading the technical writer has yet to write, but it drops every comment anchor, and this one pointed into a spec, which the coder owns and which was already in place. Plan 1 §8 ran doc-lint over a scratch tree with a placeholder `page_font_scale.rs`, so the plan's run held no doc of the real file (measured: plan 1 §8).

The round trip added `architect-2` ($0.88), `test-writer-2` ($0.28), `coder-2` ($0.34) and `technical-writer-2` ($0.32), $1.82 in all, and a second implementation gate run on both workers, about 14 minutes from the rejection to `documentation-1`. `coder-2` and `technical-writer-2` changed nothing: plan 2 §6 asked each only to pass, since the flow runs every owner after a new plan. Review 1's fourth note for the retrospective makes the same point.

That the wrong anchor came from the spec's headings is a guess: `specs/markdown-stylesheet.md` has `## Modern` and `## Manuscript` but no `## Traditional`, whose rules run from "Faces" to "Colours". An agent guessing the pattern writes `#traditional`.

### `tools/webview-probe.sh` still cannot set a zoom

This is [pane-modes-12](pane-modes-12.md) recommendation 2, come up again in the very task it named. Plan 1 §0 measured WebKitGTK's zoom through a scratch C program, `probe.c`, built in a Linux snapshot and sent as a base64 tarball inside seven `regina on linux` commands, plus a scratch Swift program for P12 (measured: `architect-1` transcript). The new 39,362-byte `notes/page-zoom-measurements-gnome.md` quotes the program, its driver scripts and its steps whole, so the next task that measures a zoom inherits code to paste, as pane-modes-12 found of task 12's note.

`architect-1` cost $21.95 of $42.69, 51%, over 57 minutes. How much of it the probe took is a guess, but its bundle building and Linux runs are most of the plan's measurement commands.

### The probe's bundles filled the reviewer's prompt

`reviewer-1`'s system prompt was 239,857 bytes, and seven lines of it, `architect-1`'s Linux probe commands with their base64 bundles, held 154,735, 65% (measured: line lengths of that prompt). Four more, `test-writer-1`'s commands with the coder block inlined, held about 30,000. Its first turn wrote 220,066 tokens to the cache, and `reviewer-1` cost $7.75 for a 7-minute review.

This is [pane-modes-11](pane-modes-11.md) recommendation 4 come up again, with the architect's probe as the source this time, where pane-modes-11 and [pane-modes-13](pane-modes-13.md) had a falsifier driver. `coder-1`'s report says the same quoting cost it work: each falsifier edit went base64-encoded inside one `sh -c`, since lines holding both `'` and `|` broke inline quoting.

### Smaller findings

- **Plan 1 was 120,924 bytes, and `coder-1` read it in parts (measured: its report, review 1's fifth note).** Only §0 to §8 and its own block bore on the coder. The trend is [pane-modes-11](pane-modes-11.md)'s finding, and this plan was smaller than tasks 10 to 12's.
- **A run the plan ordered linted none of the change (measured: `coder-1` report).** Plan 1 §6 asked for `bazel build --config=lint //...` on macOS, but wolf-gnome has no Bazel target, so only the Linux clippy run checked the changed Rust. It cost a warm build and no round trip.
- **"At once, with no wake" has no test (review 1, first note).** A step's grid resize brings a wake of its own, and that wake's `refresh_previews` zooms the view, so no falsifier removes `apply_font`'s `self.apply_page_zoom(id)`. Task 13's smokes share the gap, and a test would need a way to hold core's wakes.
- **"Every page of the tab" and part of the scale are untested (review 1, second and third notes).** No smoke holds two pages in one tab through a step, and the text floor, a picture, a scaled display, the overlay scrollbar and the scroll through a step rest on the probe alone. `notes/crates/wolf-gnome/tests/what-is-still-unproven-preview.md` records the second, and the display list covers each.

No defect was found in the landed work beyond these gaps.

## Recommendations

1. **Check a comment's anchor before the technical writer when the technical writer cannot be the one to write it.** In `tools/doc-lint`, make `--skip-doc-anchor` skip only an anchor whose target the technical writer writes, a `README.md`, `build.md` or a file under `notes/`, and keep checking one into `specs/` or a source file. `tools/lint/doc_lint_scope.sh` and the test writer's command in `.claude/skills/regina/agents/test-writer.md` then need no change. `test-writer-1`'s own run would have failed on `#traditional`, saving the $1.82, the 14 minutes and the second gate run.
2. **Give `tools/webview-probe.sh` a `--zoom` option.** This is [pane-modes-12](pane-modes-12.md) recommendation 2 come up again: set `pageZoom` in `crates/wolf-macos/Sources/WebViewProbe/main.swift` and `webkit_web_view_set_zoom_level` in `crates/wolf-gnome/examples/webview_probe.rs`, and list it in `tools/README.md`. P1 to P6 and P10 would then be commands to cite, the 213-line C program would leave `notes/page-zoom-measurements-gnome.md`, and the seven bundles would leave the reviewer's prompt.
3. **Cut agent commands short in the reviewer's mechanics, and let `regina on linux` take a file.** This is [pane-modes-11](pane-modes-11.md) recommendation 4, come up again: 65% of `reviewer-1`'s prompt was `architect-1`'s bundles.
4. **Give Traditional a heading of its own in `specs/markdown-stylesheet.md`, as Modern and Manuscript have.** A link to Traditional's body text has to find it under `#baseline-grid`. This is a guess at the cause of the round trip, and recommendation 1 stops the round trip whether or not it is right.
5. **Decide how a smoke can show that a page follows a step with no wake.** Tasks 13 and 14 each leave "at once, with no key and no wake" unpinned (review 1 of each). A wolf-gnome smoke hook that holds core's wakes would let one falsifier remove `apply_font`'s zoom call; it is a design choice for a person before a task can carry it.

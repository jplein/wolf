# Edit in place plan

Last verified at commit `3eab87ca88c181f37fb046328c8a4ccc7f2c9cf7`.

A plan for editing Markdown in place: the document is shown rendered, and the block under the cursor is shown as raw source, which the page draws from a Neovim character grid. It is a planning report. No source file changes with it, and each claim about the code was checked against the commit above.

It records the decisions taken, the design that follows from them, the measurements behind them and what is still open. It names modules and not line numbers, and it names the specs to change but changes none.

## Goal

The view is the rendered page the preview shows. When the cursor is in a block, that block's source replaces its rendered form, in a monospaced grid that Neovim owns. Moving the cursor to another block renders the one it left and turns the one it entered raw.

## Terms

- **Unit**: the smallest piece of the document that turns raw as a whole. [Units](#units) defines it.
- **Active range**: the units shown raw. It is the cursor's unit, or in a selection every unit from the selection's other end to the cursor.
- **Slot**: the vertical space the page reserves for the active range, in place of its rendered elements, and in which it draws the range's raw rows.
- **Unit window**: the pane's own Neovim window, whose view shows the active range.
- **Slice**: the part of an active range taller than the viewport that the unit window shows.
- **Frame**: what Neovim says about one window's active range after a change, published with the grid rows it describes.
- **Anchor**: the row of the active range that a frame's first grid row shows.
- **Retarget**: pinning the unit window to a different active range.
- **Projection**: drawing a source range, such as a search match, on rendered text.

## Decisions

Each is settled. The sections after this one hold the design and the reasons.

1. The page draws the raw source. The active range's rows are DOM elements inside the slot, one per grid row, drawn by the page from what Neovim's grid holds. No native grid is drawn over or under the page of an edit pane that edits in place.
2. The unit window is the pane's own Neovim window, left at the viewport's size. Its top line is pinned to the active range's first line, and the page draws the range's rows and no row below them. No float is opened, and the grid is never resized to the range.
3. The page owns the scroll position. Neovim's view follows it.
4. A retarget by keyboard scrolls nothing. Everything above the upper of the two ranges, the one left and the one entered, keeps its place on screen.
5. Every scroll the page makes is to a whole number of CSS pixels.
6. Scrolling never changes the active range. Only a command or a click that moves the cursor does.
7. A unit is a leaf block. A table is one unit, wherever it sits, and is never split into rows or cells.
8. Core defines where units start and end. Neovim tracks them with extmarks between renders.
9. Neovim owns the slot's height. The page owns its width.
10. In Visual mode every selected unit is raw.
11. Search matches outside the active range are projected onto the rendered text.
12. `incsearch` is off, and Wolf shows the tentative match itself.
13. Underneath, editing in place is a third kind of content pane. To the user it is an edit pane in a mode.
14. One durable setting per machine, flipped by Toggle Edit in Place, decides the mode of an edit pane as it is made.
15. A click on rendered text moves the cursor to the best guess at the source position under it.
16. A click on a rendered link follows it, and Alt-click puts the cursor inside the link.

## What exists

- `runtime/nvim/init.lua` sends `wolf_markdown_cursor` with the source buffer, a 1-based line, a 0-based character column and the window, from `CursorMoved`, `CursorMovedI`, `BufEnter` and `BufWinEnter`. Core folds it into `Snapshot::markdown_cursors`, and the preview scrolls to follow it.
- `wolf_core::markdown` renders the page with pulldown-cmark, whose offset iterator reports each event's source byte range. It places `wl-{L}-{C}` marker spans, one per line and one per `MARKER_COLUMN_STRIDE` columns, described in the module's doc comment.
- Core attaches to Neovim as an `ext_multigrid` UI, so each window has its own grid.
- Neovim highlights Markdown with treesitter. That is a second Markdown parser, separate from pulldown-cmark, and the two can disagree at the edges of a block.
- [Decision 5 of the architecture spec](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-is-synthesized) gives scrolling to Neovim: gestures are forwarded as line steps and the grid is sized to the viewport.
- `init.lua` sets `wrap`, `linebreak` and `smoothscroll`.
- Each front-end swaps a body core pushes into the live page rather than loading the page again, `__wolfUpdate` on macOS, and the macOS preview re-anchors its scroll in the swap's JavaScript task.

## The pane

To the user there are edit panes and preview panes. An edit pane either edits in place or shows the plain character grid, and that is a mode of the pane. Underneath, an edit-in-place pane is a third kind of content pane, because it behaves so differently from the other kinds.

| Kind underneath | To the user    | Shows                                       |
| --------------- | -------------- | ------------------------------------------- |
| Plain edit      | an edit pane   | the Neovim character grid                   |
| Edit in place   | an edit pane   | the rendered page with the active range raw |
| Preview         | a preview pane | the rendered page                           |

[Edit in place](../specs/pane-model.md#edit-in-place) holds the rules of the mode: which mode a pane takes and when, the setting that decides it, and the Toggle Edit in Place command. [Choosing the pane](../specs/cli-and-file-open.md#52-choosing-the-pane) places an opened file by the active pane's kind, and [the application state spec](../specs/application-state.md#pane) saves an edit pane's mode.

## Units

A unit is the innermost leaf block under the cursor. Lists, list items, blockquotes and footnote definitions are containers. They are never units, and Wolf descends through them to the leaf.

The leaves are:

- a paragraph, heading, code block, raw-markup block (pulldown-cmark's `HtmlBlock`) or thematic break;
- a table, which is a leaf because Wolf does not descend into it;
- a list item's own text, without its nested lists;
- an empty list item.

Container markers such as `- ` and `> ` are prefixes of a line, so two leaves seldom share one. A bare carriage return can put two on one line, since pulldown-cmark reads it as a line ending and Neovim does not, and the later leaf then joins the earlier leaf's unit. A unit is therefore a range of whole lines.

The units of this list are lines 1-2, 3, 4 and 5:

```text
- item one
  continued
  - nested a
  - nested b
- item two
```

Every line belongs to exactly one unit. A unit owns the blank lines after it, and the first unit owns any blank lines before it. A cursor on a blank line therefore always has an active range, and `o` followed by typing starts inside the unit above.

A line that belongs to no leaf, such as a link reference definition, is owned as a blank line is: by the unit before it, or by the first unit when none precedes it. A source with no leaf, such as an empty one or one of blank lines only, is one unit that covers every line, and an empty source is one unit on line 1, because a Neovim buffer always has one line.

A list item is the empty list item leaf only when it has no child block at all. An item that holds nothing but a nested container, as the outer item of `- - a` does, is no unit, and its line belongs to the leaf inside.

Lines are counted as Neovim counts a file's: a final newline ends the last line and starts no new one. A caller that joins a buffer's lines with newlines ends the last line with one too, or a buffer whose last line is empty counts one line short.

The unit window shows whole source lines, so an active list item appears with its marker and indentation, at its source column. Its rendered bullet is hidden and its siblings stay rendered. The raw text does not line up with the siblings' rendered indentation.

### The unit table

Core computes a unit table with every render: each unit's first and last source line. It is one function over the pulldown-cmark event stream, `wolf_core::markdown::unit_table`, and nothing in Neovim or a front-end depends on the rule it applies.

Core is the authority because it produces the elements the slot replaces. If the page and the unit window disagreed by a line, that line would be shown twice or not at all.

Points the function has to get right:

- **Tight list items.** pulldown-cmark 0.12.2, the version `Cargo.lock` pins, emits a tight item's text as inline events directly inside the `Item`, with no `Paragraph` around them, and a loose item's inside a `Paragraph`. Each run of that text between the item's child blocks is a leaf, so text that resumes after a nested block is a unit of its own.
- **Partition.** The table covers every line once, in order, with no gaps. A property test over generated Markdown in `crates/wolf-core/tests/markdown_units.rs` asserts it.

### Tagging the page

The page always holds every unit rendered. Making a unit active hides its rendered form and sizes the slot. Core renders nothing for it, because moving the cursor does not change the text.

Wrapping each unit in an element would break child selectors in `markdown/base.css`, so `render_body` tags each unit as [Unit tags](../specs/markdown-stylesheet.md#unit-tags) specifies, from the walk that computes the unit table. Each body core publishes carries the unit table of the text it renders, so the page's tags and the table always match.

### Tracking in Neovim

Core offers `init.lua` the unit table of each body it publishes for a buffer an edit-in-place window shows, but one rendered again at the tick of the table Neovim holds, and `init.lua` holds it as one extmark per unit. What `init.lua` takes, how a mark runs, when the marks go and what the lookup `wolf_units_at` answers are in [`wolf_set_unit_table`](../specs/edit-in-place.md#the-unit-marks). A table travels with the body's tick, which is its text's own `changedtick`, read with the lines it renders ([why](wolf-core/preview.md#the-pushed-body)).

Neovim moves the marks as text is inserted and deleted, so the boundaries stay right between renders. Measured through the lookup on the pinned Neovim, `o` on a unit's last line, `<CR>` inside a paragraph or a table, `dd` inside a unit and `u` after each leave the cursor's unit with its lines as the buffer stands, and its lines in the table unchanged. So `<CR>` inside a table grows that unit's mark at once, and the range the refit reads grows with it.

During fast typing a table whose tick is not the buffer's is dropped, and the marks carry on until one matches ([why](runtime-nvim-decisions.md#unit-tables)). `crates/wolf-core/tests/edit_in_place_marks.rs` holds those measurements as tests.

Meanwhile a page shows the body its window's frame names, the one whose table Neovim last took, with the frame's range active. The newest body waits until a table is taken, and the next frame names that table's body ([why](wolf-core/preview.md#a-frame-names-its-body)). A preview of the buffer shows the newest body throughout.

### Retargeting

The [refit](../specs/edit-in-place.md#the-refit) looks up the cursor's units on `CursorMoved` and `CursorMovedI` and pins the unit window to them before Neovim draws. The lookup is local and synchronous.

With leaf units, retargeting is the hot path. Holding `j` down a list changes the active range on every key repeat: one item renders, the next turns raw, and what lies below the item left moves by the difference between its rendered height and its slot's.

What the user sees when the structure changes:

- Typing a blank line inside a paragraph leaves both halves raw until the next table lands. The range then shrinks to the half with the cursor.
- Joining two paragraphs grows the range over both at once, since both units' marks cover the joined line.
- Opening a line above a unit's first line puts it in the unit above until the next table lands.
- Typing an opening code fence makes everything below it one unit until the fence closes. The slice absorbs that.
- Starting a new list item renders the item above once the table lands.

## The unit window

### Why it is no taller than the viewport

A window as tall as its unit would make scrolling a matter of moving drawn rows, with no round trip to Neovim. [The measurements](#a-tall-window-against-a-capped-one) rule it out: Neovim's treesitter highlighter does work for the rows a window shows, and the cost of an edit grows faster than the window's height.

So the unit window keeps the viewport's size, as [Which window](#which-window) chooses, and a unit that fits is shown whole, which is the usual case.

### Which window

The unit window is the pane's own window at the viewport's size, with its top line pinned to the active range's first line. [Three candidate windows](#three-candidate-windows) measures it against a focused float sized to the range and against the pane's own window with its grid resized to the range.

- The pinned window and the float each send the notification, the new geometry and the changed rows in one flush. A resized grid cannot ride the flush, since only the client can send `nvim_ui_try_resize_grid` and Neovim has sent the flush by the time it acts on the request, so each refit and retarget sends a wrong flush first.
- Commands typed in a float act on the float, and `:split` on another pane, as [the measurement](#commands-typed-in-a-focused-float) shows. The pane model takes the active pane from Neovim's current window, and a float is a window no pane holds. In the pane's own window every command acts on the pane's window.
- The pinned window costs Neovim about what the float costs. It sends the rows below the range, which nobody paints, and what core spends folding them is unmeasured.

A window's `winheight()` follows its grid and `nvim_win_get_height` its layout. Pinned at the viewport's size, `winheight()`, `line('w$')` and the bottom line of `win_viewport` describe the viewport, so anything that needs the range's extent reads the extmarks and `nvim_win_text_height`.

The pin needs these, which the measurement found:

- `scrolloff` is 0 in the unit window, since a nonzero one leaves the top line above the range's first line after a jump.
- `WinScrolled` is among the refit's events, since Neovim's own `<C-e>` scrolls the view and fires no `CursorMoved`.
- A frame's anchor comes from the refit's notification, which carries the top line and `skipcol`, since `win_viewport` carries no `skipcol`.

### Height and width

The cell is the page's: the width of one character of the face the rows are set in, and one unit of the page's [baseline grid](../specs/markdown-stylesheet.md#baseline-grid) high. Each front-end sizes the pane's grid in those cells from the page logic's `metrics()`, as [The cell](../specs/markdown-stylesheet.md#the-cell) specifies: columns from the content column and rows from the viewport plus core's `OVERSCAN_ROWS`, so width flows from the page to Neovim.

Height flows from Neovim to the page. Neovim wraps the text and is the only side that knows how many rows the active range takes. `init.lua` refits after each change that can move the range, on the events [its contract](../specs/edit-in-place.md#the-refit) lists:

1. it reads the active range from its extmarks;
2. it asks `nvim_win_text_height` for the range's rows;
3. it pins the top line to the range's first line when the range fits the window, and otherwise keeps Neovim's own view, never above that line;
4. it notifies core with the range, by its table's tick and lines and as the buffer stands, the row count, the top line, `skipcol` and the anchor.

Core publishes the notification as the window's frame at the flush that carries the rows it describes. The window keeps its height, so the page learns the range's rows from the frame alone. It sets the slot to the row count times the cell height when it presents that frame, and [the window measurement](#three-candidate-windows) shows that the notification, the new top line and the changed rows arrive in one flush.

`nvim_win_text_height` is linear in the range's lines, so each window holds its range's rows between refits and measures only the lines that changed ([Held range rows](runtime/nvim/init.lua.md#held-range-rows)).

### Page rules

[Page rules](../specs/markdown-stylesheet.md#page-rules) holds the rules of decisions 4 and 5 as built, with the reason for whole pixels, and core's page logic applies them. A slot taller than the viewport is scrolled by the least that shows the cursor's row whole, and not at all while that row is in view. A presentation with no cursor, a pane the user is not typing in, scrolls nothing, so an edit in another pane never moves this pane's page.

The user chose a retarget that scrolls nothing over one that keeps the entered range's top edge still, which moves everything above that edge on each `j`.

## Presentation

The page draws the active range's rows itself, as decisions 1 and 2 say, and no native grid is drawn over or under it. A prototype tried four ways of drawing a stand-in grid over the same page, in `WKWebView` on macOS and in WebKitGTK on Linux:

- a native grid laid over the page and moved from the page's scroll events;
- the same native grid with the host driving the page's scroll;
- a canvas in the page;
- DOM rows in the page.

On Linux, a frame was captured straight after each of 60 key presses that retarget:

| Way of drawing                       | Frames that showed the slot just left with nothing drawn in it |
| ------------------------------------ | -------------------------------------------------------------- |
| Native grid, following scroll events | 12 of 60                                                       |
| Native grid, host drives the scroll  | 9 of 60                                                        |
| Canvas in the page                   | 0 of 60                                                        |
| DOM rows in the page                 | 0 of 60                                                        |

A native grid is drawn by one compositor and the page by another, so the grid reaches the new unit a frame before the page stops showing the old slot. The two in-page ways change in the page's own frame.

The user judged both in-page ways by hand on both hosts, holding `j` and `k` through blocks and typing, and both felt good. The canvas showed a thin line of the slot's background at the top or bottom of the edit area on macOS, and the DOM rows showed none on either host. The cause of that line was not measured. The likely one is that a canvas is not snapped to device pixels as a box is, so it sits a fraction of a pixel off a slot whose top is fractional.

The same prototype found the fractional-scroll drift behind decision 5, which [Page rules](../specs/markdown-stylesheet.md#page-rules) states.

What the choice costs:

- The page is a second renderer of grid cells. Each run of cells has to be pinned to its column, because the page's character advance is its own: the prototype's page measured about 7.8 px a character against the Linux host's 8.0 px cell.
- What the native painters do beyond text has a counterpart in the page, as [The rows](../specs/markdown-stylesheet.md#the-rows) specifies: it draws the cursor's shapes and the hollow cursor of an unfocused pane, pins each run so a glyph from a fallback face moves nothing after it, and draws the [cells drawn from code](../specs/architecture.md#cells-drawn-from-code) from the font's glyphs, since it draws runs.
- An active range that fills the viewport redraws a screenful of rows per frame while it scrolls. `present()` of a screenful takes a median of 3 ms in `WKWebView` and 5 ms in WebKitGTK, under half a 60 Hz frame ([Presenting a screenful](#presenting-a-screenful)).

## Scrolling

### The model

The page reserves a slot as tall as the active range's raw source, and draws in it the rows the unit window shows. Those are the whole range when it fits in the viewport, and otherwise the slice that intersects the viewport, of a virtual grid as tall as the slot.

When the active range fits, its rows are elements of the page and scroll with it, and Neovim takes no part. Wheel and trackpad input scrolls the page and never reaches Neovim, the exception [decision 5 of the architecture spec](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-is-synthesized) makes for this pane.

### An active range taller than the viewport

1. The gesture scrolls the page at once.
2. The page's `view()` answers where it is scrolled against the slot, and a front-end forwards that to core. When the rows the page paints do not cover the viewport, core asks Neovim for the slice that puts the viewport in the middle of the window, through `wolf_show_slice`, which moves the cursor, sets `topline` and `skipcol` and refits ([The slice](../specs/edit-in-place.md#the-slice)).
3. Each frame carries its anchor, from the refit's notification. The page draws the frame's rows at that anchor in the slot, and never where it expects the slice to be.

The third step keeps the display consistent. A late frame shows as blank rows at an edge once the overscan runs out, and text is never drawn at the wrong offset. Neovim also moves the view itself, as when it drops `skipcol` to 0 with the cursor on the first cell of a view that starts inside a wrapped line, and the frame's anchor places the rows where the view lands.

The page never paints the window's first row while rows of the range lie above it, nor its last while rows lie below it. Neovim marks a view that starts inside a wrapped line with `<<<` in the first cells of its first row, and a last line that does not fit with `@@@`, so core gives those rows no runs and the slot keeps their height ([The marker rows](crates-wolf-core-src-markdown-decisions-active-range.md#the-marker-rows)).

The rows sit at a pixel position in the page and only their content is quantised to grid rows, so the page scrolls smoothly.

### When Neovim scrolls

Pressing `j` on the slice's last row makes Neovim scroll the unit window. The frame carries the new anchor, so the page draws the rows in the right place. The page then scrolls to bring the cursor into view, which yields a slice request matching what Neovim shows.

This does not loop. The slice request depends only on the page's scroll position, and the page follows the cursor only when its row is outside the viewport and the presentation says the user acted: its frame's `act`, the refit's count of the user's acts, differs from the one the page drew before. A slice's own cursor move, a body rendered again, a change of focus and an edit in another pane count no act ([The refit](../specs/edit-in-place.md#the-refit)).

### Scrolling leaves the active range alone

Scrolling by gesture or scrollbar never changes the active range. The alternative, the cursor following the viewport into the next unit, would flip units between raw and rendered during a scroll. Their heights differ, so the page would jump under the gesture.

Inside an active range taller than the viewport, scrolling does move the cursor within the range. The window is taller than the viewport by the overscan, so `wolf_show_slice` moves the cursor by the least that puts it on a row the viewport shows whole, and the cursor rides the viewport's edge until it reaches the range's first or last line. In a selection it moves no cursor, as [Visual mode](#visual-mode) says.

When the active range is scrolled out of view, the slot keeps its height, so the page does not shift. A key that edits or moves the cursor scrolls the page back to it first.

### Vim's scroll commands

These commands are defined against Neovim's window, whose top line is pinned to the active range and not to the user's viewport, so `H` goes to the first line of a range that fits, wherever the viewport is. Wolf remaps them against the page's viewport, at every unit size, as [Vim's scroll commands](../specs/edit-in-place.md#vims-scroll-commands) specifies.

| Commands                               | Meaning here                                            | Can change the active range |
| -------------------------------------- | ------------------------------------------------------- | --------------------------- |
| `Ctrl-E`, `Ctrl-Y`, `zz`, `zt`, `zb`   | scroll the page                                         | no                          |
| `Ctrl-D`, `Ctrl-U`, `Ctrl-F`, `Ctrl-B` | move the cursor by a viewport-sized step                | yes                         |
| `H`, `M`, `L`                          | move the cursor to the viewport's top, middle or bottom | yes                         |

The page keeps no margin of rows around the cursor when it follows, as `scrolloff` is 0 in the unit window.

## Clicks

A click on the active range's rows goes to Neovim as a click on the grid cell under it.

A click on rendered text moves the cursor there, which makes the unit under it the active range. The page resolves the click to a position in its elements, and Wolf maps that to a position in the source. The mapping is a best guess: rendered text leaves out the markup around it, so a click beside a bold word can land on either side of its `**`.

[The projection](#search-highlight) maps source ranges to rendered text, and a click needs the same mapping read the other way.

A click on a rendered link follows the link as it does in a preview pane, but for a link to a local file, which is never previewed: it takes the fate [Preview trust §4](../specs/preview-trust.md#4-following-a-clicked-link) gives a file core declines to preview. Alt-click, which is Option-click on macOS, puts the cursor inside the link instead.

## Visual mode

In Visual, Visual Line, Visual Block and Select mode the active range runs from the units of the selection's other end to the units of the cursor's line, with every line between, and every unit in it is raw ([The refit](../specs/edit-in-place.md#the-refit)). Leaving the mode by any route collapses it to the cursor's unit in the flush that draws the mode's end, since `ModeChanged` runs the refit, and `gv` grows it again.

Only the current window holds a selection, so a window that is not current keeps its own cursor's range. The selection is Neovim's `Visual` highlight on the grid's cells, which the rows draw as they draw any highlight.

Projection was considered and rejected for selections. A selection is acted on exactly, and on rendered text the user cannot see whether the `**` around a word is inside it. A blockwise selection is defined by columns, which rendered proportional text does not have.

The cost is that `ggVG` turns the whole document raw while the selection lasts. Holding `k` there is a slice that follows the cursor, at the held rows' cost ([A selection of 20,000 lines](#a-selection-of-20000-lines)). A slice in a selection moves no cursor ([The slice](../specs/edit-in-place.md#the-slice)), so a gesture that scrolls away from the cursor shows empty slot rows.

## Search highlight

Inside the active range the matches are Neovim's own highlights in the grid, which the page draws with the rows. Outside it the text is rendered, so Wolf projects the matches.

1. **Neovim says what matches.** `matchbufline()` returns every match with its line and byte offset, under Vim's own regex rules. `init.lua` sends the list when the search pattern or the text changes.
2. **Core maps source ranges to rendered text.** pulldown-cmark reports each text run's source range, and `wolf_core::markdown` already relies on those bytes being identical to the rendered text. Core turns a match into a unit and character offsets in that unit's rendered text. The `wl-` markers are too coarse for this.
3. **The page paints without changing its elements.** The CSS Custom Highlight API styles text ranges with no added elements, so the stylesheet's selectors and the layout are untouched.

Both engines have the API. Run from the repository root, `nix develop --command tools/webview-probe.sh --markdown README.md --js "return 'highlights' in CSS"` prints `true` on the macOS worker, whose `WKWebView` is macOS 27.0.1's, and on the Linux worker, whose WebKitGTK is 2.54.1.

A match with no rendered text, such as one inside a link's address or one covering only `**`, shows nothing on the page. `n` still reaches it, and the unit turns raw when the cursor lands.

### Incremental search

With `incsearch` on, Neovim scrolls the window to the tentative match while the pattern is typed, and fires no `CursorMoved` until Enter. [The measurement](#the-view-during-incremental-search) confirms it. The unit window would show lines from elsewhere in the buffer, with nothing telling `init.lua` to retarget.

So `incsearch` is off, and Wolf shows the tentative match:

- On `CmdlineChanged`, `init.lua` runs `matchbufline()` on the pattern typed so far and sends the matches, with the first after the cursor marked as current.
- The page highlights them through the projection and scrolls to the current one.
- The cursor and the active range stay where they are until Enter. On `<Esc>` the page scrolls back.

Two costs follow. Matches inside the active range's grid are not highlighted while the pattern is typed, which a temporary window-local `matchadd()` can cover. Wolf has to read the pattern out of the command line for `/` and `?`, and a live preview for `:s` is left out.

## Measurements

All of these but [the commands typed in a float](#commands-typed-in-a-focused-float), [Visual mode across two units](#visual-mode-across-two-units) and the two sections after it ran against Neovim 0.12.6, the version `bazel/nvim` pins, started with `--clean --embed --headless` and driven through a msgpack-rpc client attached as an `ext_multigrid` and `ext_linegrid` UI. That is stock Neovim with its bundled parsers and queries, not Wolf's runtime with its vendored nvim-treesitter.

The host of all but [Three candidate windows](#three-candidate-windows), [Visual mode across two units](#visual-mode-across-two-units) and the two sections after it was a shared Linux container, so the absolute times are indicative and the ratios are the finding.

### A grid taller than the editor

With the UI attached at 80 by 24 and a 3,000-line buffer of plain text:

- `nvim_ui_try_resize_grid` accepted 500, 2,000 and 20,000 rows, and Neovim drew into every row.
- `nvim_open_win` with `height = 500` returned a window 500 rows tall.
- One `j` in a 500-row grid redrew 3 rows, 5 with `cursorline`, and 503 with `relativenumber`.

### A tall window against a capped one

The buffer held 200 lines of prose around one block of N rows, with `filetype=markdown`, `nowrap` and treesitter started. `vim.g._ts_force_sync_parsing` was set, so each figure is the total work for one edit and not the latency a user would feel with asynchronous parsing. The figure is the median of three runs of typing one character mid-block and redrawing.

| Block      | Rows  | 50-row window | Window as tall as the block        |
| ---------- | ----- | ------------- | ---------------------------------- |
| Table      | 100   | 52 ms         | 131 ms                             |
| Table      | 500   | 71 ms         | 2,774 ms                           |
| Table      | 2,000 | 146 ms        | not finished after several minutes |
| Fenced Lua | 100   | 27 ms         | 42 ms                              |
| Fenced Lua | 500   | 74 ms         | 318 ms                             |
| Fenced Lua | 2,000 | 218 ms        | 4,221 ms                           |
| List       | 100   | 34 ms         | 45 ms                              |
| List       | 500   | 42 ms         | 363 ms                             |
| List       | 2,000 | 88 ms         | 4,591 ms                           |

Opening and deleting a line cost about the same as typing in every case. `j` stayed under 3 ms everywhere. The first paint of a tall window grew the same way: 2.1 s for the 500-row table and about 4.2 s for the 2,000-row list.

Going from 500 to 2,000 rows multiplied the cost by about 13 for code and lists. The cause was not isolated. Plain text in a 2,000-row window redrew in about 8 ms, which points at treesitter and not at grid drawing.

A separate finding applies to Wolf as it stands: in a 50-row window, an edit inside a 2,000-row block cost between 90 and 220 ms of parsing.

### Refitting a float in the same flush

A float 60 columns wide was sized to a three-line unit with `wrap` and `linebreak` on. The unit was tracked by an extmark whose end has right gravity, and the refit ran from `CursorMoved`, `CursorMovedI`, `TextChanged` and `TextChangedI`.

| Action                            | What arrived, in order                                         |
| --------------------------------- | -------------------------------------------------------------- |
| `o` on the unit's last line       | notification of 6 rows, grid resize to 6, changed lines, flush |
| Typing 70 characters, which wraps | notification of 7 rows, resize to 7, lines, flush              |
| `<CR>` in insert mode             | notification of 8 rows, resize to 8, lines, flush              |
| `dd`, then `u`                    | notification, resize, lines, flush for each                    |

In every case the `win_viewport` top line stayed on the unit's first line. Neovim sent no frame with the old height or a scrolled view.

`nvim_win_text_height` over wrapped lines took 4.6 ms for 2,000 lines and 40 ms for 20,000.

### Three candidate windows

The probe ran on macOS on Apple silicon, against the `nvim-macos-arm64` release `bazel/nvim` pins.

The window was 60 columns wide, the viewport 40 rows and the document 326 lines of Markdown, and the client cut the redraw events into frames at each `flush`. Units were tracked by one extmark each, whose end has right gravity, and the refit ran from `CursorMoved`, `CursorMovedI`, `TextChanged` and `TextChangedI`.

The candidates were A, a focused float sized to the range; B, the pane's own window with its grid resized to the range's rows by the client through `nvim_ui_try_resize_grid`; and C, the pane's own window at 40 rows with its top line pinned.

|                                       | A                                          | B                                | C                        |
| ------------------------------------- | ------------------------------------------ | -------------------------------- | ------------------------ |
| Refit in one flush                    | yes                                        | no, two flushes, the first wrong | yes                      |
| Retarget in one flush                 | yes                                        | no, two flushes, the first wrong | yes                      |
| Wrong flushes over both               | 0                                          | 22                               | 0                        |
| `:q`, `:edit`, `:split`, `:bnext` act | on the float, and `:split` on another pane | on the pane's window             | on the pane's window     |
| Rows sent that nobody paints          | the pane's grid, when it shows the buffer  | none                             | the rows below the range |
| `winheight()` and `line('w$')` report | the range                                  | the range                        | the viewport's 40 rows   |

A flush counts as wrong when a front-end painting it would show the wrong thing: a grid whose height differs from the notified row count, or a top line that is not the range's first line.

- In A and C the notification, the new geometry and the changed rows arrive in one flush. In B the resize cannot ride the flush: `nvim_ui_try_resize_grid` is absent from `vim.api`, so only the client can send it, and Neovim has sent the flush by the time it acts on the request.
- C costs Neovim about what the float costs: 4.3 ms against 3.4 ms for a typed character in a 7-row range, and the same within the spread for `o`, `dd`, `j` and `k`, with synchronous parsing forced. It sends 31 to 35 rows below the range on each retarget or change of line count, which nobody paints. What core spends folding them is unmeasured.
- With the range taller than the window the three candidates gave identical rows. Neovim keeps the cursor in the window, so the view moves with the cursor, and the notification carries the top line and `skipcol`. `win_viewport` carries no `skipcol`, so a frame's anchor needs the notification.
- `scrolloff=3` leaves the top line 3 above a range's first line after a jump.
- `<C-e>` on a unit's second line scrolls the view and fires no `CursorMoved`. With `WinScrolled` among the refit's events the pin is back inside the same flush.
- When a view starts inside a wrapped line, the first 3 cells of its first row are `<<<`, and a last line that does not fit ends in `@@@`.
- With the cursor on the first cell of a view that starts inside a wrapped line, Neovim drops `skipcol` to 0 and the view jumps to the line's start.
- With a window's grid resized to 500 rows, `winheight()` reported 500 and `nvim_win_get_height` the layout's 40.

Not measured here: Wolf's own runtime with its vendored queries and `ext_messages`, folds, a second pane on the same buffer, and any front-end. [Visual mode across two units](#visual-mode-across-two-units) and [A selection of 20,000 lines](#a-selection-of-20000-lines) measure the first with the probe's UI mode, in a selection across several units.

### Visual mode across two units

This ran through `tools/nvim-probe.sh` on macOS. The probe started Neovim with Wolf's runtime as core starts it, and attached a UI with core's options. Its one window, listed through `wolf_set_in_place`, showed a Markdown buffer whose unit table holds lines 1 to 3 and lines 4 to 5, and the cursor went to line 3, the first unit's last line, before `v` and `j`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --hl \
  --only wolf_refit,wolf_markdown_cursor,grid_scroll,grid_line,win_viewport,mode_change,flush \
  --ex 'edit units.md' \
  --ex 'call setline(1, ["First unit,", "two lines.", "", "Second unit,", "its end."])' \
  --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' \
  --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 3}, {4, 5}})")' \
  --keys 3G --eval '"v"' --keys v --eval '"j"' --keys j
```

From the `true` that `wolf_set_unit_table` answered on, it printed:

```text
true
wolf_markdown_cursor [2,3,0,1000]
wolf_refit [1000,2,4,1,3,1,3,3,1,0,0,1,0,0,0,""]
win_viewport [2,1000,0,6,2,0,5,0]
flush
"v"
wolf_refit [1000,2,4,1,3,1,3,3,1,0,0,1,0,0,0,""]
win_viewport [2,1000,0,6,2,0,5,0]
mode_change ["visual",1]
flush
"j"
wolf_markdown_cursor [2,4,0,1000]
wolf_refit [1000,2,4,1,5,1,5,5,1,0,0,2,0,0,0,""]
grid_line 2 2 0 [[" ",44],["",0]]
win_viewport [2,1000,0,6,3,0,5,0]
flush
```

- `v` sends one refit, from `ModeChanged`, in the flush that carries the mode change. Its range is still the first unit, lines 1 to 3, since the cursor stays on line 3, the selection's other end.
- `j` sends one flush that carries the cursor, one refit and the changed row. The refit names lines 1 to 5, both units, with `act` 2, and the view's top line stays on line 1.
- The selected blank line 3 draws one cell in highlight 44, the selection's, and the rows of both units stay in view.

### A selection of 20,000 lines

This times the refit under `ggVG` and then held `k`, through `tools/nvim-probe.sh` with Wolf's runtime, on 5,000 three-line paragraphs, each line wrapping into two rows at 40 columns. Each figure runs from the key, through `vim.on_key`, to a `CursorMoved` autocommand made after the refit's, and the command prints `[count, median, max]` in ms for 60 presses of `k`:

```sh
ks=(); for i in $(seq 60); do ks+=(--keys k); done
nix develop --command tools/nvim-probe.sh --ui 40x40 --wolf --only '' \
  --ex 'edit big.md' \
  --ex 'call setline(1, flatten(map(range(1, 5000), {_, n -> map(range(1, 3), {_, k -> printf("Paragraph %d, line %d, of prose long enough to wrap at forty columns.", n, k)}) + [""]})))' \
  --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' \
  --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, vim.tbl_map(function(n) return { 4 * n - 3, 4 * n } end, vim.fn.range(1, 5000)))")' \
  --keys ggVG \
  --ex 'lua _G.ms = {}; vim.on_key(function() _G.t0 = vim.uv.hrtime() end); vim.api.nvim_create_autocmd("CursorMoved", { callback = function() table.insert(_G.ms, (vim.uv.hrtime() - _G.t0) / 1e6) end })' \
  "${ks[@]}" \
  --eval 'luaeval("(function() table.sort(_G.ms) return { #_G.ms, _G.ms[math.floor(#_G.ms / 2) + 1], _G.ms[#_G.ms] } end)()")'
```

It ran twice on each worker, with the [held rows](runtime/nvim/init.lua.md#held-range-rows) and with them reset on every refit, so that the range was measured whole each time:

| Rows           | macOS                                                  | Linux worker                                           |
| -------------- | ------------------------------------------------------ | ------------------------------------------------------ |
| Held           | `[60,2.417208,3.3165]`, `[60,2.725458,3.557333]`       | `[60,3.746382,5.395873]`, `[60,3.593224,5.022641]`     |
| Measured whole | `[60,16.682959,18.212166]`, `[60,16.153833,17.472916]` | `[60,17.950072,19.456453]`, `[60,18.419284,20.167721]` |

Measured whole, the median refit took 16 to 19 ms, and with the held rows no refit took over 6 ms. Timed alone on macOS, one `wolf_units_at` over 5,000 marks took about 2 ms and one `nvim_win_text_height` over the 20,000 lines about 6 ms, and a selection's refit makes two lookups. Far retargets with the held rows, `G`, `gg`, `10000G` and `3G`, took 1.5 ms each.

### Presenting a screenful

`present()` of a viewport's rows was timed with `tools/webview-probe.sh` from the repository root, on `present-cost.md`, made by `{ printf '# Cost\n\n```text\n'; seq -f 'line %03g of the tall block' 400; printf '```\n'; } > present-cost.md`. The step, `cost.js`, presents a 402-row range, then times 40 calls of `present()`, each moving the slice by 3 rows so every row's runs are new:

```js
const L = window.__wolfInPlace,
  m = L.metrics(),
  t = [],
  c = ["#d4d4d4", "#e06c75", "#98c379", "#61afef"];
const line = (n) => {
  let col = 0;
  return ("line " + String(n).padStart(3, "0") + " of the tall block").split(" ").map((w, i) => {
    const text = (i ? " " : "") + w;
    const run = { col, cells: text.length, text, fg: c[i % 4], bg: null, sp: null, bold: i === 1, italic: false, underline: false, undercurl: false, strikethrough: false };
    col += text.length;
    return run;
  });
};
const p = (anchor) => ({ frame: { version: 1, first: 3, last: 404, rows: 402, anchor, act: 0, scroll: { seq: 0, cells: 0, align: 0, to: null } }, lines: Array.from({ length: m.rows }, (_, k) => line(anchor + k)), cursor: null, focused: true });
L.present(p(0));
for (let i = 1; i <= 40; i++) {
  const q = p(3 * i),
    s = performance.now();
  L.present(q);
  t.push(performance.now() - s);
}
t.sort((a, b) => a - b);
return { rows: m.rows, median: t[20], max: t[39] };
```

`nix develop --command tools/webview-probe.sh --size 1000x1400 --markdown present-cost.md --js-file cost.js`, run three times, answered 63 rows with a median of 3 ms and maxima of 4 to 5 ms in `WKWebView` on macOS, and a median of 5 ms and a maximum of 8 ms in WebKitGTK on the Linux worker. At `--size 1200x2400`, 104 rows, `WKWebView`'s median was 4 ms and its maximum 6 ms. Half a 60 Hz frame is 8.3 ms.

### Search matches

On a 6,000-line buffer `matchbufline()` returned 6,000 matches of a literal word in 5.4 ms, and 12,000 matches of a very-magic alternation in 36 ms.

### The view during incremental search

A three-row float showed lines 100 to 102 of a 2,000-line buffer, and the typed pattern matched only on line 900.

| Setting       | While the pattern is typed                                | After `<Esc>`                | After `<CR>`                       |
| ------------- | --------------------------------------------------------- | ---------------------------- | ---------------------------------- |
| `incsearch`   | the window's top line moves to 899, with no `CursorMoved` | the view returns to line 100 | cursor on 900, `CursorMoved` fires |
| `noincsearch` | no frame is sent                                          | unchanged                    | cursor on 900, `CursorMoved` fires |

### Commands typed in a focused float

This ran against Neovim 0.12.7 with `--clean --headless` and no UI attached. Two windows sat side by side on one file, and a focused float over one of them showed the same file. The results were the same with the float over either window.

| Typed in the float | Result                                                             |
| ------------------ | ------------------------------------------------------------------ |
| `:split`           | splits the last window that is not a float, and never the float    |
| `:edit other.md`   | the float shows `other.md`, and the window under it keeps its file |
| `:q`               | closes the float, and the window under it stays open               |

## Open questions

### Smaller questions

- **Dragging.** Whether a drag across rendered text starts a Visual selection.
- **A retarget by click.** Whether a retarget made by a click keeps the clicked unit's top edge still, since the pointer is on it, where a retarget by keyboard scrolls nothing.
- **The cursor off screen.** Whether the page shows that the cursor is out of view, and in which direction.
- **Raw list items.** Whether the page shifts a raw item's rows so its text lines up with its rendered siblings.
- **Wrapping in tables.** Whether the unit window sets `nowrap` for a table, and scrolls sideways.
- **Cursor in a tall range.** Keeping the cursor still while a tall active range scrolls needs a hidden window for the cursor and another for the slice. It is left out unless the moving cursor proves unwelcome. The same pair of windows would fill the empty slot rows a selection taller than the viewport leaves away from the window's view.
- **Autocmd coverage.** `CursorMoved` does not fire for every cursor move. A frame whose anchor lies outside the active range should not be presented, as a guard.
- **Projection through altered text.** Entities, math and image alt text render as something other than their source bytes, so a match inside one maps to the whole run or to nothing.

## Specs and docs to change

The steps still to build change these spec sections, each as the plan section it links states:

- `specs/edit-in-place.md`, a section of its own: the match list and the `incsearch` setting ([Search highlight](#search-highlight), [Incremental search](#incremental-search)).
- `specs/init-lua-contract.md`, [On-demand helpers](../specs/init-lua-contract.md#on-demand-helpers): a heading for each helper the steps add, linking the new spec's section.
- `specs/markdown-stylesheet.md`, [Active range](../specs/markdown-stylesheet.md#active-range): the highlight styles ([Search highlight](#search-highlight)).

## Order

Steps 1 to 4 are done: step 1 by a prototype and a probe outside this repository, whose findings are [Presentation](#presentation) and [Three candidate windows](#three-candidate-windows), and steps 2 to 4 in the tree. Step 5 is built on both front-ends, where the page draws each frame's rows, the pane's grid is sized in the page's cells, and a menu anchored to a cell of that grid opens at the box the page answers for the cell.

Step 6 is built on both front-ends: core, `init.lua` and the page logic hold the page's view, the slice, the cursor's rule during a scroll, the follow rule and the remapped scroll commands, and both front-ends forward the view. Step 7 is built in `init.lua`: the range over a selection, the `ModeChanged` refit, the held range rows and a slice that moves no cursor in a selection, which both front-ends draw as they draw any range. The steps after it wait on nothing but their order.

1. Prototype the presentation on both hosts, and measure the candidates for [the unit window](#which-window).
2. The unit table in core, with its partition property test.
3. The pane kind, the setting and the Toggle Edit in Place command, showing the rendered page with no unit raw.
4. Unit markers in the page and activation by line range, with each front-end activating the cursor's unit behind a slot of its lines in editor cells.
5. The unit window: extmark tracking, retargeting, the refit, the range's rows drawn in the page, and what is anchored to a cell placed at the page's box of that cell.
6. Page-owned scrolling, the slice and the remapped scroll commands.
7. Visual mode's active range.
8. Projection, then search highlight and the tentative match.
9. Clicks, since a click on rendered text reads the projection's mapping the other way.

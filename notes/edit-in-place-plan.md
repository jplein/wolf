# Edit in place plan

Last verified at commit `8d3e512d993baf3476e9dd46094378220946342e`.

A plan for editing Markdown in place: the document is shown rendered, and the block under the cursor is shown as raw source, which the page draws from a Neovim character grid. It is a planning report. No source file changes with it, and each claim about the code was checked against the commit above.

It records the decisions taken, the design that follows from them and what is still open, and [Edit in place measurements](edit-in-place-measurements.md) holds the measurements behind them, with [Typing in a long document](edit-in-place-measurements-typing.md) those of what typing in a long document costs. It names modules and not line numbers, and changes no spec.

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
12. A `/` or `?` line entered from a window that shows its page shows the window whole, raw, as Neovim draws it with its own incremental search and preview, and a `:` line does from the change at which it previews or moves the view beyond the active range. It stays so until the frame of where the line landed, which keeps the cursor's line where the window shown whole drew it, or returns where the page stood after `<Esc>`. Wolf holds neither `incsearch` nor `inccommand` off.
13. Underneath, editing in place is a third kind of content pane. To the user it is an edit pane in a mode.
14. One durable setting per machine, flipped by Toggle Edit in Place, decides the mode of an edit pane as it is made.
15. A click on rendered text moves the cursor to the best guess at the source position under it.
16. A click on a rendered link follows it, and Alt-click puts the cursor inside the link.

## What exists

- `runtime/nvim/init.lua` sends `wolf_markdown_cursor` as [`wolf_setup_preview`](../specs/init-lua-contract.md#wolf_setup_previewchan) says, and core folds it into `Snapshot::markdown_cursors`, which macOS's preview scrolls to follow.
- `wolf_core::markdown` renders the page with pulldown-cmark, whose offset iterator reports each event's source byte range, and places the `wl-{L}-{C}` markers that [Cursor position](../specs/preview.md#cursor-position) pairs with the cursor's column.
- Core attaches to Neovim as an `ext_multigrid` UI, so each window has its own grid ([UI extensions](../specs/architecture.md#7-ui-extensions-native-command-line--messages--completion-with-ext_multigrid-for-native-panes)).
- Neovim highlights Markdown with treesitter. That is a second Markdown parser, separate from pulldown-cmark, and the two can disagree at the edges of a block.
- [Decision 5 of the architecture spec](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll) gives scrolling to Neovim: gestures are forwarded as line steps and the grid is sized to the viewport.
- `init.lua` sets `wrap`, `linebreak` and `smoothscroll`.
- Each front-end swaps a body core pushes into the live page through the page logic's `swap()`, or patches it there by `patch()` ([The patch](../specs/edit-in-place-page.md#the-patch)), rather than loading the page again ([Active range](../specs/edit-in-place-page.md#active-range)), macOS's preview inside its `__wolfUpdate`, which re-anchors its scroll in the same JavaScript task.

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

During fast typing a table whose tick is not the buffer's is dropped, and the marks carry on until one matches ([why](runtime-nvim-decisions-edit-in-place.md#unit-tables)). `crates/wolf-core/tests/edit_in_place_marks.rs` holds those measurements as tests.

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

A window as tall as its unit would make scrolling a matter of moving drawn rows, with no round trip to Neovim. [The measurements](edit-in-place-measurements.md#a-tall-window-against-a-capped-one) rule it out: Neovim's treesitter highlighter does work for the rows a window shows, and the cost of an edit grows faster than the window's height.

So the unit window keeps the viewport's size, as [Which window](#which-window) chooses, and a unit that fits is shown whole, which is the usual case.

### Which window

The unit window is the pane's own window at the viewport's size, with its top line pinned to the active range's first line. [Three candidate windows](edit-in-place-measurements.md#three-candidate-windows) measures it against a focused float sized to the range and against the pane's own window with its grid resized to the range.

- The pinned window and the float each send the notification, the new geometry and the changed rows in one flush. A resized grid cannot ride the flush, since only the client can send `nvim_ui_try_resize_grid` and Neovim has sent the flush by the time it acts on the request, so each refit and retarget sends a wrong flush first.
- Commands typed in a float act on the float, and `:split` on another pane, as [the measurement](edit-in-place-measurements.md#commands-typed-in-a-focused-float) shows. The pane model takes the active pane from Neovim's current window, and a float is a window no pane holds. In the pane's own window every command acts on the pane's window.
- The pinned window costs Neovim about what the float costs. It sends the rows below the range, which nobody paints, and what core spends folding them is unmeasured.

A window's `winheight()` follows its grid and `nvim_win_get_height` its layout. Pinned at the viewport's size, `winheight()`, `line('w$')` and the bottom line of `win_viewport` describe the viewport, so anything that needs the range's extent reads the extmarks and `nvim_win_text_height`.

The pin needs these, which the measurement found:

- `scrolloff` is 0 in the unit window, since a nonzero one leaves the top line above the range's first line after a jump.
- `WinScrolled` is among the refit's events, since Neovim's own `<C-e>` scrolls the view and fires no `CursorMoved`.
- A frame's anchor comes from the refit's notification, which carries the top line and `skipcol`, since `win_viewport` carries no `skipcol`.

### Height and width

The cell is the page's: the width of one character of the face the rows are set in, and one unit of the page's [baseline grid](../specs/markdown-stylesheet.md#baseline-grid) high. Each front-end sizes the pane's grid in those cells from the page logic's `metrics()`, as [The cell](../specs/edit-in-place-page.md#the-cell) specifies: columns from the content column and rows from the viewport plus core's `OVERSCAN_ROWS`, so width flows from the page to Neovim.

Height flows from Neovim to the page. Neovim wraps the text and is the only side that knows how many rows the active range takes. `init.lua` refits after each change that can move the range, on the events [its contract](../specs/edit-in-place.md#the-refit) lists:

1. it reads the active range from its extmarks;
2. it asks `nvim_win_text_height` for the range's rows;
3. it pins the top line to the range's first line when the range fits the window, and otherwise keeps Neovim's own view, never above that line;
4. it notifies core with the range, by its table's tick and lines and as the buffer stands, the row count, the top line, `skipcol` and the anchor.

Core publishes the notification as the window's frame at the flush that carries the rows it describes. The window keeps its height, so the page learns the range's rows from the frame alone. It sets the slot to the row count times the cell height when it presents that frame, and [the window measurement](edit-in-place-measurements.md#three-candidate-windows) shows that the notification, the new top line and the changed rows arrive in one flush.

`nvim_win_text_height` is linear in the range's lines, so each window holds its range's rows between refits and measures only the lines that changed ([Held range rows](runtime/nvim/init.lua.md#held-range-rows)).

### Page rules

[Page rules](../specs/edit-in-place-page.md#page-rules) holds the rules of decisions 4 and 5 as built, with the reason for whole pixels, and core's page logic applies them. A slot taller than the viewport is scrolled by the least that shows the cursor's row whole, and not at all while that row is in view. A presentation with no cursor, a pane the user is not typing in, scrolls nothing, so an edit in another pane never moves this pane's page.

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

The same prototype found the fractional-scroll drift behind decision 5, which [Page rules](../specs/edit-in-place-page.md#page-rules) states.

What the choice costs:

- The page is a second renderer of grid cells. Each run of cells has to be pinned to its column, because the page's character advance is its own: the prototype's page measured about 7.8 px a character against the Linux host's 8.0 px cell.
- What the native painters do beyond text has a counterpart in the page, as [The rows](../specs/edit-in-place-page.md#the-rows) specifies: it draws the cursor's shapes and the hollow cursor of an unfocused pane, pins each run so a glyph from a fallback face moves nothing after it, and draws the [cells drawn from code](../specs/architecture.md#cells-drawn-from-code) from the font's glyphs, since it draws runs.
- An active range that fills the viewport redraws a screenful of rows per frame while it scrolls. `present()` of a screenful takes a median of 3 ms in `WKWebView` and 5 ms in WebKitGTK, under half a 60 Hz frame ([Presenting a screenful](edit-in-place-measurements.md#presenting-a-screenful)).

## Scrolling

### The model

The page reserves a slot as tall as the active range's raw source, and draws in it the rows the unit window shows. Those are the whole range when it fits in the viewport, and otherwise the slice that intersects the viewport, of a virtual grid as tall as the slot.

When the active range fits, its rows are elements of the page and scroll with it, and Neovim takes no part. Wheel and trackpad input scrolls the page and never reaches Neovim, the exception [decision 5 of the architecture spec](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll) makes for this pane.

### An active range taller than the viewport

1. The gesture scrolls the page at once.
2. The page's `view()` answers where it is scrolled against the slot, and a front-end forwards that to core. When the rows the page paints do not cover the viewport, core asks Neovim for the slice that puts the viewport in the middle of the window, through `wolf_show_slice`, which moves the cursor, sets `topline` and `skipcol` and refits ([The slice](../specs/edit-in-place.md#the-slice)).
3. Each frame carries its anchor, from the refit's notification. The page draws the frame's rows at that anchor in the slot, and never where it expects the slice to be.

The third step keeps the display consistent. A late frame shows as blank rows at an edge once the overscan runs out, and text is never drawn at the wrong offset. Neovim also moves the view itself, as when it drops `skipcol` to 0 with the cursor on the first cell of a view that starts inside a wrapped line, and the frame's anchor places the rows where the view lands.

Neovim marks a view that starts inside a wrapped line with `<<<` in the first cells of its first row, and ends with `@@@` a last row that shows a line the window's end cuts. Core gives a row no runs only where Neovim put a marker, and draws the cursor's row past `<<<`, so the page paints every other row and the slot keeps the marked rows' height ([The marker rows](crates-wolf-core-src-markdown-decisions-active-range.md#the-marker-rows)).

The rows sit at a pixel position in the page and only their content is quantised to grid rows, so the page scrolls smoothly.

### When Neovim scrolls

Pressing `j` on the slice's last row makes Neovim scroll the unit window. The frame carries the new anchor, so the page draws the rows in the right place. The page then scrolls to bring the cursor into view. The viewport's rows then lie in the window, which paints them, so core asks for no slice.

This does not loop. The slice request depends only on the page's scroll position, and the page follows the cursor only when its row is outside the viewport and the presentation says the user acted: its frame's `act`, the refit's count of the user's acts, differs from the one the page drew before. What counts as an act is in [The refit](../specs/edit-in-place.md#the-refit), and what carries the act of the presentation before in [Page rules](../specs/edit-in-place-page.md#page-rules).

### Scrolling leaves the active range alone

Scrolling by gesture or scrollbar never changes the active range. The alternative, the cursor following the viewport into the next unit, would flip units between raw and rendered during a scroll. Their heights differ, so the page would jump under the gesture.

Inside an active range taller than the viewport, scrolling does move the cursor within the range. The window is taller than the viewport by the overscan, so `wolf_show_slice` moves the cursor by the least that puts it on a row the viewport shows whole, and the cursor rides the viewport's edge until it reaches the range's first or last line. In a selection it moves no cursor, as [Visual mode](#visual-mode) says.

When the active range is scrolled out of view, the slot keeps its height, so the page does not shift. A key that edits or moves the cursor scrolls the page back to it first.

### Vim's scroll commands

These commands are defined against Neovim's window, whose top line is pinned to the active range and not to the user's viewport, so `H` goes to the first line of a range that fits, wherever the viewport is. Wolf remaps them against the page's viewport, at every unit size, as [Vim's scroll commands](../specs/edit-in-place.md#vims-scroll-commands) specifies.

## Clicks

The page logic's `hit(x, y)` says what is under a point, a cell of the active range's rows or a position in a unit's rendered text ([What is under a point](../specs/edit-in-place-page.md#what-is-under-a-point)). A front-end forwards that answer unread with the mouse event, as an `InputEvent::PageMouse`, and core decides what the event does for each kind of target ([Clicks](../specs/edit-in-place.md#clicks)).

A click on the active range's rows goes to Neovim as a click on the grid cell under it, so a drag selects and a double click selects a word, as in a plain grid.

A click on rendered text moves the cursor there, which makes the unit under it the active range. [The projection](../specs/edit-in-place-page.md#mapping) maps the unit and offset back to a line and a byte column of the source, and `init.lua`'s `wolf_page_click` maps that line through the unit marks, so a click lands in the text the page showed when the body trails the buffer by an edit. The mapping is a best guess: rendered text leaves out the markup around it, so a click beside a bold word can land on either side of its `**`.

A point beside the content column is taken at the column's nearer edge, since a caret function answers a point in the root's margin as if it lay further right ([measurement](edit-in-place-measurements-clicks.md#a-point-in-the-roots-margin)). A drag that starts on rendered text, and the retarget a click makes, are under [Smaller questions](#smaller-questions).

A click on a rendered link follows the link as it does in a preview pane, but for a link to a local file, which is never previewed: it takes the fate [Preview trust §4](../specs/preview-trust.md#4-following-a-clicked-link) gives a file core declines to preview. Alt-click, which is Option-click on macOS, puts the cursor inside the link instead.

## Visual mode

In Visual, Visual Line, Visual Block and Select mode the active range runs from the units of the selection's other end to the units of the cursor's line, with every line between, and every unit in it is raw ([The refit](../specs/edit-in-place.md#the-refit)). Leaving the mode by any route collapses it to the cursor's unit in the flush that draws the mode's end, since `ModeChanged` runs the refit, and `gv` grows it again.

Only the current window holds a selection, so a window that is not current keeps its own cursor's range. The selection is Neovim's `Visual` highlight on the grid's cells, which the rows draw as they draw any highlight.

Projection was considered and rejected for selections. A selection is acted on exactly, and on rendered text the user cannot see whether the `**` around a word is inside it. A blockwise selection is defined by columns, which rendered proportional text does not have.

The cost is that `ggVG` turns the whole document raw while the selection lasts. Holding `k` there is a slice that follows the cursor, at the held rows' cost ([A selection of 20,000 lines](edit-in-place-measurements.md#a-selection-of-20000-lines)). A slice in a selection moves no cursor ([The slice](../specs/edit-in-place.md#the-slice)), so a gesture that scrolls away from the cursor shows empty slot rows.

## Search highlight

Inside the active range the matches are Neovim's own highlights in the grid, which the page draws with the rows. Outside it the text is rendered, so Wolf projects the matches.

1. **Neovim says what matches.** `matchbufline()` returns every match with its line and byte offset, under Vim's own regex rules. `init.lua` checks each buffer a window that edits in place shows on `SafeState`, and sends its list, at most `MATCH_LIMIT` matches nearest the cursor, when whether Neovim highlights matches changes, or while it does, when the pattern, the case options or the text changes. Core pairs a list only with a body rendered at its tick ([Search matches](../specs/edit-in-place.md#search-matches), [measurement](edit-in-place-measurements-search.md#search-matches)).
2. **Core maps source ranges to rendered text.** Each body carries a projection, built from its render's own events, which turns a match into a unit and UTF-8 byte offsets in that unit's rendered text ([The projection](../specs/edit-in-place-page.md#the-projection)). The `wl-` markers are too coarse for this.
3. **The page paints without changing its elements.** The page logic's `paint()` paints core's ranges with the CSS Custom Highlight API, which adds no element, so the stylesheet's selectors and the layout are untouched ([Painting](../specs/edit-in-place-page.md#painting)).

Both engines have the API. Run from the repository root, `nix develop --command tools/webview-probe.sh --markdown README.md --js "return 'highlights' in CSS"` prints `true` on the macOS worker, whose `WKWebView` is macOS 27.0.1's, and on the Linux worker, whose WebKitGTK is 2.54.1.

A match with no rendered text, such as one inside a link's address or one covering only `**`, shows nothing on the page. `n` still reaches it, and the unit turns raw when the cursor lands.

### Incremental search

With `incsearch` on, Neovim scrolls the window to the match while the pattern is typed, and fires no `CursorMoved` until Enter ([measurement](edit-in-place-measurements-search.md#the-view-during-incremental-search)). The unit window would show lines from elsewhere in the buffer, with nothing telling `init.lua` to retarget.

So a `/` or `?` line entered from a window that shows its page shows the window whole, as [A search command line](../specs/edit-in-place.md#a-search-command-line) specifies: the page draws every row of the window's grid over the viewport, as Neovim draws them, and keeps every unit as it stands under them, so neither turn lays out the document. The first refit after the line ran lands the page on the match's unit with the cursor's line where the window shown whole drew it, or back where the page stood.

A `:` line does the same from the change at which what is typed previews or moves the view on lines outside those of the active range the window shows, as [A colon line](../specs/edit-in-place.md#a-colon-line) specifies, since with `incsearch` `:%s/pat` moves the window's view to the first match, and `inccommand` draws its preview in the window's rows. A line whose preview stays inside the range, as `:s/a/b` on the cursor's line does, draws in the range's rows where they stand, and the slot follows the rows its preview takes ([A preview's rows](../specs/edit-in-place.md#a-previews-rows)).

## Open questions

### A search line

- **The cursor's line as the line opens.** The user was told the cursor's line would keep its place on screen as the page turns to the window shown whole. It does not: the window is shown whole in the view it has, so the cursor's unit goes to the top of the pane as the line opens. A view set in `CmdlineEnter` does not stand, since the first typed key puts back the view the line opened with ([measurement](edit-in-place-measurements-search.md#a-view-set-as-the-line-opens)):

  ```sh
  nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua" --lua "$p/setview.lua" \
    --keys '/' --eval '[line("w0"), line(".")]' --keys 'l' --eval '[line("w0"), line(".")]' \
    --keys '<Esc>' --eval '[line("w0"), line("."), luaeval("table.concat(_G.ev, \" \")")]'
  ```

  It printed `[2,5]`, `[5,6]` and `[5,5,"enter:w0=2 changed:l:w0=5:.6"]`. A later change could hold the line's place by a mapping of `/` and `?` that sets the view before the line opens, or by a pin that keeps the range's first line at the window row where the page shows it.

- **A match in the overscan rows.** A match just below the view lies in the rows the window's grid holds below the page's viewport, so it is out of view while the line is open ([measurement](edit-in-place-measurements-search.md#a-match-just-below-the-view)). Whether that is acceptable is the user's to say.
- **On a display.** The user has yet to confirm, on both front-ends, that the turn to the window shown whole and back does not read as a jump, that typing a pattern feels immediate on a long document, and where the cursor's line stands as the line opens. Both test READMEs list them: [wolf-gnome's](../crates/wolf-gnome/tests/README.md) and [wolf-macos's](../crates/wolf-macos/Tests/WolfMacOSTests/README.md).
- **A colon line on a display.** The user has yet to confirm, on both front-ends, that `:s` on the cursor's line previews where the line stands, that `:%s` turns to the window shown whole and back without reading as a jump, and how the slot reads as it grows or shrinks by a row while a preview wraps a line. Both test READMEs list them too.

### Smaller questions

- **Dragging.** A drag that starts on rendered text is the page's own text selection on both front-ends, starts no Visual selection and moves no cursor ([Clicks](../specs/edit-in-place.md#clicks)). Copy reads it on macOS and not on GNOME ([Present limitations](wolf-gnome/present-limitations.md)). The user has yet to confirm it, and whether it should start a Visual selection is open.
- **A retarget by click.** As built, a retarget made by a click keeps the clicked unit's top edge where it was in the viewport, since the pointer is on it, where a retarget by keyboard scrolls nothing ([Page rules](../specs/edit-in-place-page.md#page-rules)). The user has yet to confirm it.
- **The cursor off screen.** Whether the page shows that the cursor is out of view, and in which direction. Nothing shows it, and the page scrolls back to the cursor at the next key that acts ([Page rules](../specs/edit-in-place-page.md#page-rules)).
- **Raw list items.** Whether the page shifts a raw item's rows so its text lines up with its rendered siblings. The rows start at the source's first column ([The slot](../specs/edit-in-place-page.md#the-slot)), so they do not.
- **Wrapping in tables.** Whether the unit window sets `nowrap` for a table, and scrolls sideways. `init.lua` sets `wrap` for every window, so a table's raw rows wrap at the content column.
- **A click that activates a pane on macOS.** WebKitGTK sends moves at a press's own point after a press that focuses its pane ([measurement](edit-in-place-measurements-clicks.md#a-press-that-focuses-the-pane)), and both front-ends' scripts post no drag at the point they last posted ([Clicks](../specs/edit-in-place.md#clicks)). Whether `WKWebView` sends such moves is unmeasured, since its tests dispatch synthetic events.
- **Cursor in a tall range.** Keeping the cursor still while a tall active range scrolls needs a hidden window for the cursor and another for the slice. It is left out unless the moving cursor proves unwelcome. The same pair of windows would fill the empty slot rows a selection taller than the viewport leaves away from the window's view.

## Specs and docs to change

Nothing: the specs the steps named hold what they built.

## Order

Steps 1 to 9 are done. Step 1 was done by a prototype and a probe outside this repository, whose findings are [Presentation](#presentation) and [Three candidate windows](edit-in-place-measurements.md#three-candidate-windows), and steps 2 to 4 in the tree. Step 5 is built on both front-ends, where the page draws each frame's rows, the pane's grid is sized in the page's cells, and a menu anchored to a cell of that grid opens at the box the page answers for the cell.

Step 6 is built on both front-ends: core, `init.lua` and the page logic hold the page's view, the slice, the cursor's rule during a scroll, the follow rule and the remapped scroll commands, and both front-ends forward the view. Step 7 is built in `init.lua`: the range over a selection, the `ModeChanged` refit, the held range rows and a slice that moves no cursor in a selection, which both front-ends draw as they draw any range.

Step 8 is built: core maps source ranges to a page's rendered text and back, the page logic paints them in `Search`'s colours, and both front-ends hand each edit-in-place page the string of Neovim's matches. Step 9 is built on both front-ends: the page logic's `hit(x, y)`, the `PageMouse` route, what core does for each kind of target, `wolf_page_click` and the retarget a click makes, with each front-end forwarding its page's presses, drags and releases.

1. Prototype the presentation on both hosts, and measure the candidates for [the unit window](#which-window).
2. The unit table in core, with its partition property test.
3. The pane kind, the setting and the Toggle Edit in Place command, showing the rendered page with no unit raw.
4. Unit markers in the page and activation by line range, with each front-end activating the cursor's unit behind a slot of its lines in editor cells.
5. The unit window: extmark tracking, retargeting, the refit, the range's rows drawn in the page, and what is anchored to a cell placed at the page's box of that cell.
6. Page-owned scrolling, the slice and the remapped scroll commands.
7. Visual mode's active range.
8. Projection, then search highlight.
9. Clicks, since a click on rendered text reads the projection's mapping the other way.

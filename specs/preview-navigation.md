# Preview navigation

This spec owns what a preview pane's scratch buffer holds: the rendered text of its page, the writes through which core keeps that text current, and the map from it to the page. It also owns the keys that scroll a preview's page, how the page follows the scratch's cursor, and the view of the page that moves that cursor. A difference between this file and the code is a bug in one of the two.

It links what it does not own. The scratch's place in a preview pane and the bodies core renders are in [Preview](preview.md#previews-and-their-bodies), the text a page range counts in [A unit's rendered text](edit-in-place-page.md#a-units-rendered-text), and the helper that writes the scratch in [`wolf_set_preview_text`](init-lua-helpers.md#wolf_set_preview_textsource_buf-buf-tick-first-last-lines).

## The text

The scratch holds one line for each block of its page that has rendered text: a paragraph, a heading, a list item's own text, a block quote's paragraph, a table cell and a footnote definition's paragraph. A code block, a document's front matter among them, holds one line for each of its lines, an empty one included, so front matter's delimiter lines are lines of the scratch. The lines stand in the order of the units whose text they hold.

A line is what its block adds to its unit's [rendered text](edit-in-place-page.md#a-units-rendered-text), each line feed taken by what writes it. A hard break ends a line, as each line end of a code block does, the line feed after a task list's checkbox is left out, and every other line feed, a soft break's among them, is a space, so a phrase matches across a soft break. `click [this link](https://example.com)` is the line `click this link`, with no seam at the link.

What no unit's rendered text holds is in no line: a link's address, an image's alt text, a list's bullets and numbers, an HTML comment, the hidden `.wolf-src` spans, a footnote definition's label and math. Inline markup adds no text of its own, so `press <kbd>x</kbd> now` is the line `press x now`, and a `<br>` in a paragraph ends no line.

A raw-markup block, such as `<div>foxtrot</div>`, has no line, though its page shows its text, since that text is no unit's rendered text. Nor does a block whose rendered text is empty, such as a thematic break, an empty list item, a table cell with no text or a paragraph that holds only an image. A body with no line of text leaves the scratch one empty line, as Neovim holds an empty buffer.

## The buffer

A source's scratch holds the text of the newest body core rendered for it. Every preview window of that source shows that one scratch, each with its own cursor.

Core writes the scratch through `wolf_set_preview_text` when a render's text differs from the text it last wrote there, and writes only the run of lines from the first that differs to the last. So a keystroke that changes one block rewrites that block's lines alone.

A write lifts `modifiable` for itself and holds `undolevels` at `-1`, so it makes no undo entry, and the scratch, a `nofile` buffer with no swap file, is one Neovim never marks modified. Between writes the scratch stays unlisted and `nomodifiable`. A write moves a window's cursor only as `nvim_buf_set_lines` moves it for the lines that came or went above it.

Core keeps the text it last wrote to each scratch, with the scratch's buffer number and `changedtick` after that write, and the helper writes a run of lines only into that buffer at that tick. So a scratch that another hand changed or reloaded, one that a new Neovim made, or one made again takes the whole text at core's next write there.

A scratch that no preview window shows is not written. A `wolf_windows` report that shows a source in a preview window when the report before showed it in none starts a pass that writes the whole text into its scratch, so the window shows what the scratch held until that pass ends. While no window showed it, Neovim may have emptied the scratch, as `:bunload` does, or [`wolf_ensure_preview_buf`](init-lua-helpers.md#wolf_ensure_preview_bufsource_buf-source_path) made it again after a `:bdelete` or a `:bwipeout`, and core sees neither.

Core writes a scratch whose source's text has not changed only at such a report, after Neovim restarts, and at the source's next body after a write of it that failed. So a scratch that `:edit` reloads in a window that shows it, or one emptied and shown again with no report between, holds one empty line until a render of its source gives another text than core last wrote there.

## The map

Each body carries, in `PreviewBody.text_map`, the map from the text of its source's scratch to its page, from the render that builds its projection. A session server sends its clients the map and not the text, which only the core that writes the scratch holds.

A range of the scratch is a 1-based line and a start and an end byte offset from that line's first byte, the end past the line's end for a range that runs on into later lines, each line end one byte. [`TextMap::to_page`](../crates/wolf-core/src/markdown/preview_text.rs) maps it to a page range for each line whose text it covers, in order, as [Mapping](edit-in-place-page.md#mapping) defines a page range, so [`paint()`](edit-in-place-page.md#painting) paints a range of the scratch with no change to the page logic.

A line's text is one run of its unit's rendered text, from the offset the map holds for the line, and a soft break's space and its line feed are one byte each. So a byte of a line maps to the byte of that run at the same distance from the run's start, and what the scratch leaves out lies between two lines' runs, never inside one.

A line's end maps to the line feed after its run where its unit's rendered text holds one, as after a hard break and after each line of a code block, and to nothing elsewhere, such as at the end of a table cell or of a paragraph. A range of the scratch therefore covers, on the page, exactly the text the scratch shows for it, a soft break's line feed where the scratch shows a space.

The map also answers the line a unit's text starts at, which a unit with no line has none of, and the unit a line belongs to, which the empty line of a body with no text has none of.

## The keys

Each preview scratch maps the keys below in Normal mode, for itself alone, when it is made, so every other window keeps Neovim's keys, and so do Insert, Visual and Operator-pending mode in a preview. A key whose global Normal-mode mapping differs, when a scratch is made, from the one it had once `init.lua` loaded, as one that `init_user.lua` makes does, keeps that mapping in the scratch ([why](../runtime/nvim/README.md#decisions)).

| Keys                                       | Meaning in a preview                                                  |
| ------------------------------------------ | --------------------------------------------------------------------- |
| `j`, `<Down>`, `<C-e>`                     | scroll the page down a cell, or `count` cells                         |
| `k`, `<Up>`, `<C-y>`                       | scroll the page up a cell, or `count` cells                           |
| `<C-d>`, `<C-u>`                           | scroll the page down or up by half the viewport                       |
| `<C-f>`, `<PageDown>`, `<C-b>`, `<PageUp>` | scroll the page down or up by the viewport less two cells             |
| `zt`, `zz`, `zb`                           | scroll the cursor's place to the viewport's top, middle or bottom     |
| `H`, `M`, `L`                              | move the cursor to the first, middle or last block in view            |
| `gg`, `G`                                  | Neovim's own, and the page follows the cursor whether or not it moved |

A cell is the height `metrics()` answers ([The cell](edit-in-place-page.md#the-cell)), and the viewport holds `n = max(1, floor(innerHeight / cell))` cells. `<C-d>` and `<C-u>` scroll by `floor(n / 2)` cells, and `<C-f>`, `<C-b>`, `<PageDown>` and `<PageUp>` by `max(n - 2, 1)`, Vim's steps, and none of them takes a count. `zt`, `zz` and `zb` with a count first move the cursor to line `count`, clamped, keeping its column.

Every other key keeps Neovim's meaning on the scratch, as `gg` and `G` do with or without a count, where a line is a block, so `{count}G`, `{count}gg`, `{`, `}`, the marks, the jumps, `n`, `N` and a search's Enter move the cursor, and the page follows it ([The cursor and the page](#the-cursor-and-the-page)). No front-end draws a cursor in a preview or paints its grid.

### The running counts

`init.lua` keeps running counts of the keys for each window that shows a scratch, and notifies them with the window's cursor as **`wolf_pager`** ([When `wolf_pager` is sent](init-lua-contract.md#when-wolf_pager-is-sent)), which core keeps by window in `Snapshot.pagers`.

`seq` counts the scroll keys typed in the window, `zt`, `zz` and `zb` among them, and `cells`, `halves` and `pages` the cells, the half viewports and the viewports less two that those typed since the last alignment scroll by, down positive. `align` is the `seq` of the last `zt`, `zz` or `zb`, `0` before any, which sets those three to `0`, and `to` is its `"top"`, `"middle"` or `"bottom"`, `""` before any.

They are the preview's own, not those of [The page commands](edit-in-place.md#the-page-commands), which `init.lua` keeps for a window that edits in place alone and whose steps move its cursor by the view Neovim holds. A preview's step is in cells of the viewport, which its page resolves as it runs it, so no key here waits on a view. They run rather than name one key, as those do, since a front-end can skip a presentation and several keys can reach one flush.

`follow` counts the window's cursor moves the page follows: a report that `CursorMoved` runs counts one when the window's buffer or cursor differs from what its previous report found, and `gg` and `G` count one each whether or not the cursor moved. Every report records what it found, so a window's first report counts none, nor does a move that `H`, `M`, `L`, a counted `zt`, `zz` or `zb` or [the view](#the-view) makes.

### `H`, `M` and `L`

They pick among the lines of the view `init.lua` holds for the window ([The view](#the-view)), from its first line to its last: `{count}H` the count-th from the first, one without a count, `{count}L` the count-th from the last, and `M` the middle one, index `floor((k - 1) / 2)` of `k`, each clamped into those lines. The cursor goes to the first non-blank of the line picked, but to the view's first column on the view's first line when that line starts above the viewport. Each adds a jump, as Neovim's own does, and with no view held each does nothing.

## The cursor and the page

The cursor's place is the character under it as the page shows it: the range of one byte at the cursor's column, read through the [map](#the-map) of the newest body of the scratch's source. A cursor on a line no unit holds, as the empty line of a body with no text is, has no place. A report that reaches core between a render of the source and the write of that render's text into the scratch is read through the newer text's map.

Each front-end hands a preview's page that holds a load, with no full load in flight, what core's [`markdown::pager::build`](../crates/wolf-core/src/markdown/pager.rs) answers for its window, as the argument of the page logic's `window.__wolfPager.present(p)`, whenever it differs from the string it last handed that page. It forgets that string at a full load and when the page's kind changes.

The string holds the window's `follow` and running counts, the cursor's place as a unit's first and last line and offsets into its [rendered text](edit-in-place-page.md#a-units-rendered-text), and its edge: `"top"` for a cursor on the scratch's first line, and `"end"` for one on its last line and not its first.

`present(p)` records `p` and does nothing else when it recorded none since the page loaded. Otherwise it runs the scroll keys and then follows the cursor, in one JavaScript task that ends in one `scrollTo` of a whole number of CSS pixels when the page moves and in none when it stays, each step clamped to `[0, max(0, scrollHeight - innerHeight)]`, as [Page rules](edit-in-place-page.md#page-rules) says of every scroll the page makes. It then records `p`, whatever it ran.

The keys run nothing when `seq` equals that of the presentation recorded, and run as if its counts were `0` when `seq` is below it, as a restarted Neovim's counts are. A scroll by `c` cells, `h` halves and `v` viewports less two goes from `y` to `round(y + (c + h × floor(n / 2) + v × max(n - 2, 1)) × cell)`, by the counts less those recorded, or when `align` rose by the counts themselves, after the alignment.

The alignment puts the place's top at the viewport's top, `floor(top)`, its middle at the viewport's middle, `round((top + bottom - innerHeight) / 2)`, or its bottom at the viewport's bottom, `ceil(bottom - innerHeight)`, with `top` and `bottom` the place's box in the document's coordinates, and moves nothing for a cursor with no place.

It follows the cursor when `follow` is above the recorded one, or below it and above `0`, as a restarted Neovim's is, and not after an alignment, which has placed the cursor. A cursor whose edge is `"top"` scrolls the page to `0`, and one whose edge is `"end"` to the document's end, whatever its place.

Any other cursor whose place's box is not wholly inside the viewport scrolls by the least whole pixels that show it, to `floor(top)` or `ceil(bottom - innerHeight)`, when its top lies less than `max(floor(n / 2) - 1, 2)` cells above the viewport or its bottom at most `ceil(n / 2)` cells below it, and otherwise puts its middle at the viewport's middle.

Those cells count from the place's top up to the viewport's top, or from the viewport's bottom down to the place's bottom, rounded up, as Neovim counts the lines between its window and a cursor that left it: it scrolls by the least lines for a cursor that near, and centres one farther off ([measurement](../notes/preview-navigation-measurements-scroll.md#neovims-scroll-rule)). So the place stands wholly in view after a follow, and the view the page answers then holds it.

## The view

A front-end asks a preview's page `window.__wolfPager.view()` after each `present()` it hands that page and whenever the page has scrolled, and forwards the answer unread as `InputEvent::PageView { win, view }`. It keeps at most one ask of the page out and forwards no `null` and none equal to the last it forwarded, as [The slice](edit-in-place.md#the-slice) says of an edit-in-place page's view, and it forgets the view it last forwarded where it forgets the string it last handed.

`view()` answers `{first, last}` as one JSON string, each `[f, l, offset]`: a unit by the first and last line its tags name it by, and an offset into its rendered text. They name the first and the last character, in document order, of rendered text whose box lies wholly within the viewport's height. When no character's box does, they name the first and the last character of the nearest unit that has rendered text, the next below the viewport or, when none follows, the last above it.

It answers `null` for a page with no keyed unit of rendered text. It reads only the parts that hold the viewport and, when those hold no such character, the parts up to that nearest unit, so it costs what the viewport holds and not the document's length.

When the input pump reaches a preview window's view, core maps each position to a line and a byte column of the scratch through the newest body's map: a position in a line's run, its end included, to that line at its distance from the run's start, and any other to the start of the first line after it, or to the end of the last line when none follows. It gives Neovim the two through [`wolf_set_pager_view`](init-lua-helpers.md#wolf_set_pager_viewwin-first_line-first_col-last_line-last_col), and nothing for a view that names a unit the body's table lacks.

The helper holds them as the window's view and moves the cursor, when it lies before the first or past the last, to the first, onto the first block in view, a move that counts no `follow`. So a scroll by the wheel, the trackpad, the scrollbar, a key or a followed source cursor moves the cursor only when its place leaves the view, in a window that is not current too, and a search starts from a cursor in view.

A scroll that reaches the page over several frames, as an animated wheel scroll does, can bring a view at each ask a front-end makes during it, and each view the helper takes can move the cursor, since no front-end waits for the scroll to settle ([measurement](../notes/preview-navigation-measurements-scroll.md#a-wheels-scroll)). A key typed before the page has answered a scroll reads the view from before it, as [When the view lags](edit-in-place.md#when-the-view-lags) says of a window that edits in place.

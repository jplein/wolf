# Edit-in-place page

This spec owns the page logic of an edit pane that edits in place, core's [`ACTIVE_RANGE_SCRIPT`](../crates/wolf-core/src/markdown/active_range.rs), and what core builds for it to draw: the [active range](#active-range) the page shows as raw source, the slot that stands in its place and the rows drawn there, the page's cell, its view, what lies under a point and its scrolling, and the [patch](#the-patch) that turns a body into a later one; [Page projection](page-projection.md) owns its projection of the source. A difference between this file and the code is a bug in one of the two.

It links what it does not own. The unit tags the page finds a unit's nodes by are in [Unit tags](preview.md#unit-tags), and the colours it paints ranges in are in [Colours](markdown-stylesheet.md#colours). What passes between `init.lua`, core and a front-end for such a pane, the frames the page presents included, is in [Edit in place](edit-in-place.md).

## Active range

The page of an edit pane that edits in place shows the active range, the units under the cursor or under a selection ([The refit](edit-in-place.md#the-refit)), as raw source in a slot that stands in their place, and the rest of the document rendered. The page logic is core's [`ACTIVE_RANGE_SCRIPT`](../crates/wolf-core/src/markdown/active_range.rs), one source that each front-end evaluates in the page as it does its own page functions. It defines `window.__wolfInPlace` with these functions:

- `activate(first, last, height)` makes the units that share a line with the 1-based source lines `first` to `last` the active range, behind one slot `height` CSS pixels tall. It releases the range active before, and given the active range again it changes only the slot's height and drops any rows drawn in it.
- `deactivate()` releases the active range.
- `swap(html, version)` replaces the body's children with those of `html` parsed as a document's body, in their order, as the body of version `version`, and answers whether it did. A front-end swaps a pushed body into an edit-in-place page through it when it does not patch the page ([Presenting frames](edit-in-place.md#presenting-frames)), and a preview's page takes one by the preview's patch rule ([Loading a page](preview.md#loading-a-page)).
- `patch(p)` turns the body the page holds into a later one by a [patch](#the-patch) `p` that core answers, and answers whether it did. It refuses, and changes nothing, a patch for any other body.
- `reapply(y)` applies the active range to the body as it stands and holds the scroll position `y`, or `window.scrollY` when `y` is no number. A front-end that swaps or patches a pushed body into an edit-in-place page calls it, or `present()` when it presents a frame on that body, with the `window.scrollY` it read before, in the same JavaScript task, so no frame shows the new body with nothing active. The position is read first because the body without its slot can leave the page too short for it, and the engine then clamps the scroll.
- `present(presentation, y)` makes the range of a [presentation](#the-presentation) active behind a slot of its rows, as `activate` does, draws the rows in the slot, as [The rows](#the-rows) says, and runs the scroll commands its frame counts, in one JavaScript task, or holds the presentation back to draw later, as [Page rules](#page-rules) says.

  Given the active range again, it changes only what differs, and while its frame says the window is shown whole it draws the window whole instead. It holds `y` as `reapply` does, so a front-end that brings a pushed body in before it presents passes the position it read first.

- `metrics()` answers [the cell](#the-cell) and the grid that fits the active range's slot, or while `present()` holds a presentation back the slot of that presentation's range, or the content column with no range active.
- `slot()` answers the slot's box in the document's coordinates, as `{top, left, width, height}`, or `null` when no slot stands.
- `cell(row, col)` answers the box of a cell of the presented grid in the viewport's coordinates, as [The cell](#the-cell) says.
- `view()` answers where the page is scrolled against the presented slot, and what it shows at each row around the viewport, as [The view](#the-view) says.
- `hit(x, y)` answers what the page draws at a point in the viewport's coordinates, a cell of the presented grid or a position in a unit's rendered text, as one string, as [What is under a point](#what-is-under-a-point) says.
- `paint(s)` paints core's ranges of the source on the rendered text, as [Painting](page-projection.md#painting) says.
- `read(q, v)` answers what core's question `q` asks of the raw-markup blocks of the body of version `v`, as [The answer](raw-markup-text.md#the-answer) says.

A caller passes whole units, as the [unit table](preview.md#unit-tags) gives them. A range that shares a line with no unit hides nothing, places no slot and draws nothing.

No function but `swap()` does work in proportion to the document's length, nor `patch()` but for the kept parts whose lines it moves and for its index of the parts, an array and a map it builds anew without reading a node. The body's children after the [key](preview.md#the-key)'s span are [parts](markdown-stylesheet.md#parts) in source order, and each function reads only the parts its range, the viewport or its point reaches.

It finds a range's parts by halves over the first line of each part's first tag, the viewport's by halves over each part's box, and a point's as the part that holds the engine's caret position. It takes for a part only a child of the body that carries the key, and a part's line only from a tag, never from a position marker ([why](../notes/crates-wolf-core-src-markdown-decisions-active-range.md#reading-through-the-parts)).

The page reads the body's children, to learn whether all of them are parts, once after each change to them: `swap()` reads those it swaps in, `patch()` the parts it puts in, and the first function called after a page loads, or after another script, such as the preview's patch rule, changes them, reads those, by the observer of the body's children the page keeps.

Every function reads whole a body whose children are not all parts, as when a document's own end tag of a part leaves blocks among them, so such a body costs its length. `swap()` replaces every child and reads each once, so it costs the body's length, and the rest of it costs what `reapply()` costs.

How each front-end presents a window's frames to its page, and when it deactivates the range, is in [Presenting frames](edit-in-place.md#presenting-frames).

### Hidden units

Every unit outside the range stays rendered, and every node of an active unit lays out no box, but for the nodes of unbalanced markup below. A leaf with an element of its own is not displayed. The nodes after a tight item's start span or a raw-markup block's opening comment move into a holder that is not displayed, and move back when the range is released: those up to its end span or closing comment, a node that is or holds another unit's tag, its `data-wolf-unit` attribute or opening comment, or the end of their parent, whichever comes first. An active table is hidden whole.

Markup that leaves an element open, or closes one it did not open, can move a unit's end span or closing comment off the level of its opening one, as [Unit tags](preview.md#unit-tags) says of the comments, and the nodes of other units then follow the opening one at its level. The holder stops before the first of them, so they stay rendered, and so do the active unit's nodes past it. A `<details>` opened in one raw-markup block and closed in a later one, which share a [part](markdown-stylesheet.md#parts), therefore stays rendered, with every unit it holds, while the first is active.

A list item is never hidden, so its nested lists and its siblings stay rendered. Each list item whose first unit tag in document order belongs to an active unit shows no bullet or number, through `list-style-type: none`. That is the whole rendered form of an empty item, and it hides the outer item's bullet of `- - a` too, whose line belongs to the inner item's unit.

Each footnote definition whose first unit tag in document order belongs to an active unit shows no label, through `display: none` on the label, since the raw rows hold the label's own `[^1]:`. So the label neither moves nor narrows the slot, which starts at the left edge of the paragraph's own content, where the label stood, as `cell(0, 0)`'s box does. While a later unit of the note is active and its first is not, the label stays where [Footnote labels](markdown-stylesheet.md#footnote-labels) places it.

Releasing a range restores every node and style it changed, so after `deactivate()` every unit is displayed and the page is laid out exactly as if nothing had ever been activated.

### The slot

While a range is active one slot stands in its place: a `div` of the class `wolf-slot`, before the first tag of the range's first unit, or inside the empty item when that unit is one. Its height is the caller's, or a presentation's `rows` times [the cell](#the-cell)'s height, and it has no margin above or below, so the blocks around it keep their own.

A slot that `activate()` made stays empty. One that `present()` made holds the presentation's rows, which `reapply()` keeps in the slot it places, and `activate()`, `deactivate()` and a `present()` that places no slot drop. While the window is shown whole, a second slot stands inside it ([Page rules](#page-rules)).

A presented slot is its rows of its first block's line height tall, so it is a whole number of baseline units tall, and every block below it stays on the [baseline grid](markdown-stylesheet.md#baseline-grid), while that line height is a whole number of them, as every block's is in each theme. A block of another line height leaves the blocks below its slot off the grid by the remainder of its rows' height.

Its left edge is where the text of its range's first block starts as previewed: the left edge of that block's own content, or of its first line when that line is indented further, a hanging first line counting as none. The block is the element of the range's first tag, or for a tight item's text or a raw-markup block, which have none, the element that holds its nodes. So a paragraph with a first-line indent, a list item, a nested item, a quoted paragraph and a code block each start where their text does as previewed, whatever containers hold them.

Its right edge is the content column's, the body's content box, whatever insets the block or its containers have on their right. The theme paints it in the body's background colour, so it shows the page's background inside any container.

### The patch

Core's [`markdown::patch::patch`](../crates/wolf-core/src/markdown/patch.rs) answers the patch from an older body of a source to a newer one: the runs of the older body's [parts](markdown-stylesheet.md#parts) that go, with the HTML that takes their place, and the runs of its kept parts whose lines moved. It answers one JSON string, which a front-end writes into its script as an argument unchanged, as it does a presentation. It assumes nothing of how many bodies lie between the two. The object holds:

- `from` and `to`, the versions of the older body and the newer, and `parts`, the count of the older body's parts, so that a page that holds another body can refuse the patch.
- `replace`: each run of the older body's parts that goes, as `{at, count, html}`, the index of its first part, how many parts it holds and the HTML of the newer body's parts that take its place. A `count` of `0` puts `html` before part `at`, or after the last part when `at` is `parts`, and an `html` of `""` takes the run away.
- `moves`: each run of the older body's kept parts whose lines moved, as `{at, count, by}`, the index of its first part, how many parts it holds and how far every line in them moved, never `0`.

Each list is in the older body's order, no part stands in two runs, and a part in neither is kept as it stands.

A part is kept only when its text in the newer body is its text in the older with every line core wrote in it moved by one amount: the line in each position marker's `id` and its `data-line`, the marker being `<span class="wolf-src" id="wl-L-C" data-line="L" data-col="C"></span>` to the character, and both lines of each [unit tag](preview.md#unit-tags) that carries the body's key.

The text decides, never a digest of it, so a part whose start tag gains or loses the class `wolf-first-part` or `wolf-last-part`, as the last part does when a block is added after it, is replaced ([why](../notes/crates-wolf-core-src-markdown-decisions-parts.md#the-patch)).

Applying a patch to the older body's text gives the newer body's byte for byte: the key's span before the first part stays, each run of `replace` gives way to its `html`, the lines of each part of a run of `moves` move by its `by`, and every other part stays.

Core answers none when either body carries no parts table or one whose starts do not fit its body, when the bodies' [keys](preview.md#the-key) differ, as those of two processes do, and when the HTML of `replace` would be more than `SHARE` of the newer body's, since replacing that much of a page costs about what a swap of the whole body does.

The page knows the version of the body it holds: `swap(html, version)` sets it to `version`, or to none when `version` is no number, `patch()` to the patch's `to`, and nothing else sets it, so a page loaded anew knows none. The preview's patch rule leaves it as it stands, and no front-end reads it in a preview's page, since none hands that page a patch. `patch(p)` refuses, and changes nothing, a patch whose `from` is not that version, as a patch applied twice is, or that a body it does not know follows ([why](../notes/crates-wolf-core-src-markdown-decisions-parts.md#the-pages-patch)).

It refuses too, changing nothing, when the page has no body, when `parts` is not the count of the body's parts or a run falls outside them or out of order, and when a child of the body after the key's span is not a [part](markdown-stylesheet.md#parts) that carries the key, or a node a run's `html` parses to is not one, as when a document's markup nests a part.

Otherwise it releases the active range, moves the lines of each part of a run of `moves`, and puts in place of each run of `replace` the nodes its `html` parses to, as [The key](preview.md#the-key) says, before part `at` or after the last part. A marker whose lines it moves is a `span` with no child and the attributes `class`, `id`, `data-line` and `data-col`, in that order, of the form above.

The key's span, with the [cell](#the-cell)'s probe in it, and every part in no run of `replace` stay the same nodes. As `swap()` does, it forgets the body version the page shows and paints the kept string again ([Painting](page-projection.md#painting)), so `patch(p)` and then `present()` or `reapply()` leave the page as `swap()` of the newer body and the same call do, the body equal by `isEqualNode`.

It reads and writes only the parts its runs name and the nodes of the kept parts whose lines move, so a patch that replaces one paragraph costs the page that paragraph, whatever the document's length ([measurement](../notes/crates-wolf-core-src-markdown-decisions-parts.md#the-pages-patch)).

### The presentation

Core's [`markdown::presentation::build`](../crates/wolf-core/src/markdown/presentation.rs) builds what `present()` takes from one snapshot, an edit-in-place window and whether its pane is focused, which the caller gives. It answers one JSON string, which a front-end writes into its script as the argument unchanged, since JSON is a JavaScript expression, and reads no cell itself. A window with no frame or no grid has none. The object holds:

- `frame`: the window's frame ([The frame](edit-in-place.md#the-frame)) as `version`, the version of the body it names, `first` and `last`, the range's first and last line in that body's table, `rows`, the range's rows, and `anchor`, how many of them lie above the window's first row, below `0` while the range starts below it, at window row `-anchor`.

  Its `act` is the frame's count of the user's acts ([The refit](edit-in-place.md#the-refit)), and its `scroll` the frame's running counts of the remapped scroll commands as `{seq, cells, align, to}` ([The page commands](edit-in-place.md#the-page-commands)), `to` `null` before any alignment.

  Its `click` is `{seq, top}`, the frame's count of [clicks](edit-in-place.md#clicks) on the page's rendered text and the top, in the viewport's coordinates, of the unit the last one landed on, as the page answered it.

  Its `whole` is whether the window is shown whole for a `:` line and its `search` whether a `/` or `?` line holds it, as [A search command line](page-search.md#a-search-command-line) says, and its `land` is `{seq, row}`, the frame's count of search lines that ended and the window row the cursor stood on after the last one ran, `null` when it stood where it stood as that line opened.

  Its `search_row` is the window row the cursor stands on in Neovim's own view while a `/` or `?` line holds the window, `null` while the cursor stands where it stood as the line opened and while no such line holds it ([The landing range](page-search.md#the-landing-range)).

  Its `columns` is the count of the window grid's columns, at which Neovim wraps the range's rows, which [Page rules](#page-rules) compares with the columns the slot fits.

- `lines`: row `k` of the window's grid for each `k` from `0` while `anchor + k` is below `rows` and the grid holds row `k`, so no row below the range. A row is a list of runs, each with `col`, the column it starts at, `cells`, the cells it covers, its `text`, its colours `fg`, `bg` and `sp`, and its `bold`, `italic`, `underline`, `undercurl` and `strikethrough`.

  A row has no runs only above the range, where `anchor + k` is below `0`, and where Neovim put a marker ([measurement](../notes/crates-wolf-core-src-markdown-decisions-active-range.md#the-marker-rows)): row `0` while the window's frame has a `skipcol` above `0`, since Neovim then draws `<<<` in its first three cells, and the last row while rows of the range lie below the window and the frame's `cut` is set, since Neovim then ends it with `@@@`.

  The cursor's row is always drawn. Neovim puts the cursor in a row it marks `<<<` only past those three cells, and that row then holds the runs from column `3`. It never puts the cursor in a row it ends with `@@@`, since it scrolls a cut line the cursor moves onto into view.

  A frame whose window is shown whole has every row as the grid holds it, the rows Neovim marks and those below the buffer's last line included, since no refit reports where they lie while its `:` line is open.

- `cursor`: while `Snapshot.cursor` is on the window's grid and on a row of `lines` that lies in the range, its `row` and `col`, its `shape`, `Block`, `Vertical` or `Horizontal`, the `percentage` of the cell a bar takes, the cell's `text`, `bold` and `italic`, and the `fill` and `glyph` colours a front-end's own cursor takes there; `null` otherwise. Neovim moves no grid cursor while a command line is open, so it then stands where it stood as the line opened ([measurement](../notes/edit-in-place-measurements-landing.md#the-grid-cursor-while-a-line-is-open)).
- `focused`, as the caller gives it.

A run is cells of one highlight, and its colours are that highlight's as `HighlightTable::resolve` gives them, each `#rrggbb`, or `null` where the editor's defaults leave a colour unknown. `bg` is `null` for the default background too. A cell whose grapheme is not printable ASCII is a run of its own, which also covers the cell after it when that cell is empty, as a wide character's second is, so the page never counts characters to place a run.

A presentation carries every row of its range that the grid holds, never only the rows that changed, so the rows a page draws never depend on a presentation it missed.

### The rows

The rows are set in the code face at the font size of the range's first block as previewed, with no ligatures and no kerning and with white space kept, and each row is one line of that block's line height tall. The page's own text selection does not select them, and a press on them starts none, since a selection in raw source is Neovim's Visual mode. The pointer over them is the text cursor.

The size and line height are the computed ones of the element [The slot](#the-slot) takes the block's place from, so formatting inside the block counts for nothing. The rows are in iA Writer Mono S, in Traditional and Modern at the size and line height `base.css` gives the block, and in Manuscript at the editor's font size on lines of its cell height, whichever the block ([Manuscript](markdown-stylesheet.md#manuscript)).

The slot holds one `div.wolf-rows`, and it holds a `div.wolf-row` for each row of `lines` in the range, row `k` at `anchor + k` cells below the slot's top, with a `span` for each run. A row of the range that `lines` does not hold, as when the range is taller than the window or starts above it, is left empty, and so is each row above `anchor`.

Each run is pinned to its column, `col` times the cell's width from the slot's left edge, and is `cells` cells wide, so a glyph from a fallback font, or a wide character, moves nothing after it. Its colours are the presentation's, verbatim: a run with no `bg` paints none, so the slot's own background shows, and one with no `fg` takes the body's text colour.

While the range's first block has an element of its own that paints a background as previewed, as a code block does, each row in the slot whose last run has a `bg` also holds a `span.wolf-strip` of that colour left of the slot, from the block's left edge to the rows: as wide as the block's left border and padding, as tall as the row and out of flow, so it moves nothing and is no run. No other row holds one, nor does a row of the window shown whole ([why](../notes/crates-wolf-core-src-markdown-decisions-active-range-strip.md#the-strip)).

A run is bold or italic as the presentation says, underlined for `underline`, underlined with a wave for `undercurl`, which wins over a plain underline, and struck through for `strikethrough`. Its decorations are drawn in its `sp` colour when it is underlined and has one, and in its text colour otherwise.

A `div.wolf-cursor` among the rows draws the cursor at its cell: a block one cell wide, filled with `fill`, with the cell's text in `glyph`; a `Vertical` bar `percentage` of the cell wide at its left edge; or a `Horizontal` bar `percentage` of the cell tall at its bottom. In a pane that is not focused it is a hollow block, a border in `fill` around the cell. A `fill` that is `null` is the body's text colour, and a `glyph` that is `null` its background colour.

### The cell

The cell is the page's own and the active range's: its width is the advance of one character of the code face at the font size of the range's first block, measured in the page and possibly fractional, and its height is that block's line height, as [The rows](#the-rows) sets them. With no range active it is the body's font size and line height. No front-end's native cell size enters it, but the editor's font size and cell height, which Manuscript takes from the page's root; at any [font scale](preview.md#font-size) `metrics()` and `cell()` answer CSS pixels, which the view zooms.

`metrics()`, `cell()`, `view()`, `hit()`, the cursor's box and a presented slot's height each take the cell of the range that stands, so each changes as the range does, but for `metrics()` while `present()` holds a presentation back ([Page rules](#page-rules)).

`metrics()` answers `{width, height, columns, rows}`: the cell's size; the whole cells between the left edge of the slot that stands and the content column's right edge, at least one, or the whole cells of the content column with no slot; and the rows of the body's line height that cover `window.innerHeight`, plus core's `OVERSCAN_ROWS`. So the rows are the same whichever range is active, and since no theme gives a block lines shorter than the body's, they cover the viewport at every range's cell.

While `present()` holds a presentation back, `metrics()` answers the cell and the columns of the slot that presentation's range would take, its left edge where [The slot](#the-slot) places it, read with no slot placed for it, so a front-end sizes the grid for the frame the presentation waits for.

It answers `null` while the code face's load has not settled, since the cell would then measure a fallback face, and asking starts the load. Once that load settles, which the page reads as each of its faces ends its own load and as `document.fonts.ready` settles, the page sends the event `wolfcell` on `window`, and a caller that read `null` asks again then.

The code face is the family a code block's `font-family` names first in the page's theme, and its load has settled once every upright face of that family has.

A code face whose load failed has settled, and the cell is then that of the face the engine draws the rows in. Since an engine may report `error` for a face that still loads, a face reading `error` counts as failed only while `document.fonts.status` reads `loaded`, which an engine may not yet read as `document.fonts.ready` settles, but reads by the time the face's own load has rejected. `present()` measures the cell of the range it makes active as `metrics()` does, and draws a presentation drawn whole in the cell of the range that stands.

The page measures the cell in a probe it keeps in the key's span: a code block's `pre > code` holding a span of a hundred characters and one more character at weight 700, in a holder positioned out of flow, of no size and clipping what it holds, so the probe lays out nothing and adds no node among the body's children. The page sets the font size it measures on the span itself, whenever the span holds another, and the advance at that size is a hundredth of the span's width, so no size a theme gives `pre`, or the holder's font size of 0, enters it.

The page keeps one probe. It places it the first time it measures a body, and moves it into the key's span of each later body it measures or `swap()` swaps in, and the preview's patch rule keeps the key's span, and the probe in it, when the new body declares the same key. So a swap leaves the probe as a [patch](#the-patch) does, and a later measurement changes no node of the document but the span's font size, when it measures another size than the last ([why](../notes/crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell)).

Each measurement reads the cell as the page stands. A body with no key's span keeps no probe: a measurement there adds one and removes it.

The character at weight 700 keeps the code face's bold upright face in use beside its regular one, since an engine that rebuilds the page's styles, as when a sheet leaves the page, unloads each face no text uses. So while the probe stands, `metrics()` goes on answering a cell once the code face's load has settled.

`cell(row, col)` answers where the page draws the cell at row `row` and column `col` of the window's grid, as `{left, top, width, height}`: one cell wide and tall, `col` cells right of the slot's left edge and `anchor + row` cells below its top, as [The rows](#the-rows) places a run. Its coordinates are the viewport's, so a cell scrolled out of the viewport answers a box outside it. It answers `null` when no slot stands or the page drew no row `row`, as for every row after `activate()` and for a row below the last of `lines`.

While the window is shown whole, `cell()` answers the cell `col` cells right of the content column's left edge and `row` cells below the viewport's top.

### The view

`view()` answers where the page is scrolled against the slot of the presentation it drew, and what it shows around the viewport, as one JSON string of `{frame: {version, first, last}, top, height, shows, grown}`. `frame` is that presentation's `version`, `first` and `last`; `top` is the scroll position less the slot's top, both in the document's coordinates, in cells; and `height` is `window.innerHeight` in cells. It answers `null` while no slot that `present()` made stands, and while the window is shown whole.

Each of its counts, `grown`'s and `shows`' included, is in the cell the page drew that presentation with, the presented range's, one row of the window tall, so core's [slice](edit-in-place.md#the-slice) and Neovim's [view](edit-in-place.md#what-neovim-holds-of-the-viewport) take a cell for a row of the window.

`shows` names what the page draws at each of `3n` heights, `n` the viewport's whole cells and at least 1: entry `i` at the height `scrollY + (i - n + 0.5)` cells in the document's coordinates, so the middle `n` are the viewport's rows. An entry is `null` above the document's top or at or below `document.documentElement.scrollHeight`. Otherwise it names, among the slot and the box of each unit outside the range that lays out one, the box whose top is least among those whose bottom lies below the height, which is the box holding the height when one does, or else the box whose top is greatest.

A unit's box is the union of its tags' boxes: a displayed element leaf's element or empty item's `li`, and the non-empty client rects of the nodes between a run's spans or a raw-markup block's comments, as [Hidden units](#hidden-units) bounds them. A unit is named `{line: f}`, `f` its first line in the body's unit table, and the slot `{row: r}`, `r` the range row it draws at the height, its first row above it and its last below it.

`grown` is how many cells taller the slot stands than the range's rendered form, negative when it is shorter, which is how much lower every unit below the slot stands than it would with the range rendered. The page measures it when it places the slot, as the change the slot made to the body's height, since a hidden form lays out no box, and a later change of the slot's height changes it by as much.

It names the range and not its anchor or `act`, so it answers the same string while the scroll position, the viewport, the presented range and the page's layout stand, and a caller can drop a repeat without reading it. A reader ignores a member it does not know, so members can be added. What core does with it is in [The slice](edit-in-place.md#the-slice) and [What Neovim holds of the viewport](edit-in-place.md#what-neovim-holds-of-the-viewport).

### What is under a point

`hit(x, y)` answers what the page draws at the point `x`, `y` in the viewport's coordinates, as one JSON string, or `null` when it has drawn no presentation since the last `activate()` or `deactivate()`, and while the window is shown whole. It first moves `x` into the content column, the body's content box, so a point beside the column is taken at the column's nearer edge ([measurement](../notes/edit-in-place-measurements.md#clicks)).

A point in the slot answers `{frame, cell: {row, col}}`, the row and column of the window's grid whose box [`cell(row, col)`](#the-cell) answers holds it, `col` at most the last cell a run of the row covers when it has runs. A point left of the slot at the height of one of its rows, which is in its block's indent, answers that row's first cell, as a point in that cell's box does. A point in the slot, or beside it, on a row the page drew none for is on nothing, and answers `null`.

Any other point answers `{frame, text: {first, last, offset, top, link}}` for the caret position nearest it, as `document.caretPositionFromPoint` answers it, or `document.caretRangeFromPoint` where that is missing. `first` and `last` name the unit whose rendered form holds the position, `offset` is its offset in that unit's [rendered text](page-projection.md#a-units-rendered-text), `top` is the top of the unit's box, as [The view](#the-view) bounds it, in the viewport's coordinates, and `link` is whether it lies inside an `a` element with an `href`.

A position that no unit's form holds, as between two blocks, is the first of the next unit with rendered text, or the last of the one before when none follows, so a point below the document's end answers its last position. `frame` is the drawn presentation's `version`, `first` and `last`, as `view()` names it, and what core does with the answer is in [Clicks](edit-in-place.md#clicks).

### Page rules

Each function that changes the page holds the scroll position across its change, scrolling back to it when the engine's scroll anchoring or clamping moved it. So the change scrolls nothing: everything above the range it changes, on a retarget above the upper of the range left and the range entered, keeps its place on screen, and a slot whose height changes grows or shrinks downward. Going down, a retarget's new slot therefore stands lower or higher than its rendered form stood, by the difference between the left range's rendered height and its slot's height.

`activate()`, and `present()` given a cursor in a presentation that says the user acted and whose frame's `search` is unset, then scroll only when the slot is not wholly inside the viewport, `window.innerHeight` tall, and by the least whole number of pixels that shows it, with its top and bottom in the document's coordinates: to `ceil(bottom - innerHeight)` when it is below, and to `floor(top)` when it is above. Scrolling never changes the active range, and a slot scrolled out of view keeps its height.

A slot that no whole scroll position shows whole, as one taller than the viewport, is scrolled by the least whole number of pixels that shows the cursor's row whole, and not at all while that row is in view; for `activate()`, which has no cursor, that row is the slot's first, one cell tall. A presentation with no cursor, which is a pane the user is not typing in, scrolls nothing, whatever the slot's size, so an edit in another pane never moves this pane's page.

A presentation says the user acted when its frame's `act` differs from that of the presentation `present()` drew before, or when it drew none since the last `activate()` or `deactivate()`. One that answers a scroll, a click on rendered text, a body rendered again, a change of focus, a late highlight or an edit in another pane carries the `act` of the one before, so it scrolls nothing, as one with no cursor does.

A presentation also says the user acted when the one `present()` drew before said so and was wrapped at other columns than its slot fits: its frame's `columns` above `0`, and not the columns `metrics()` answers for that slot. So the frame the resized grid brings, which counts no act of its own, follows the cursor as the first would have, had its columns fitted.

`present()` holds a presentation back, and draws nothing, when it names another range than the one that stands, by its first and last line, at columns that range's slot would not fit: its frame's `columns` above `0`, and not the columns `metrics()` answers for that slot ([The cell](#the-cell)). It never holds back the first presentation since the last `activate()` or `deactivate()`, one of the range that stands, so typing in a block is drawn as it comes, or one whose frame says the window is shown whole.

A presentation held back changes nothing on the page: the slot that stands, its rows, the cursor, the scroll position and a window shown whole stay as they stand, and `view()` and `hit()` answer for the presentation drawn before. `present()` sends `wolfgrid` by the rule it follows after any presentation, so a front-end learns the columns the held presentation waits for ([The pane's grid](edit-in-place.md#the-panes-grid)). A search line's frame and a landing are held back by the same rule.

A later presentation takes the held one's place, held back in its turn or presented by these rules. Since the page drew neither, the frame the resized grid brings says the user acted, follows a click, lands and runs the scroll commands as the held one would have. Once core's `HOLD_MS` has passed since the page held one back with none drawn since, it draws the latest as it is, so a grid that never takes the columns cannot stall the page, and `activate()` and `deactivate()` drop it.

A presentation that comes with a body a `swap()` or a `patch()` brought in, which left no slot, is held back by the same rule once the page has applied the range that stands to the new body as `reapply()` does, holding `y`. So the page shows the new body with that range's slot and the rows drawn before, and draws the presentation at once when that range places no slot there. The range is named by its lines, so after an edit that moved lines its slot can hide other units than it did until the presentation is drawn.

A presentation whose frame's `click.seq` is above that of the presentation `present()` drew before, or below it and above `0`, as a restarted Neovim's count is, follows a click on rendered text, and `present()` first scrolls so the slot's top stands at the click's `top` in the viewport: to `round(slotTop - top)`, with `slotTop` in the document's coordinates, clamped to `[0, max(0, scrollHeight - innerHeight)]`. So the clicked unit's top edge stays under the pointer, where a retarget by keyboard holds the scroll position. The scroll commands and the cursor-follow rule apply from that position.

A presentation whose frame says the window is shown whole ([A search command line](page-search.md#a-search-command-line)) draws in a second slot, a `div.wolf-slot` fixed over the viewport and covering it, which stands inside the active range's slot, so no node joins the body's children.

It draws every row the presentation holds, row `k` `k` cells below the viewport's top and each at the content column's left edge, and shows no rendered unit at any point of the viewport. The active range, its slot's height and every unit stay as they stand and the page scrolls nothing, so the rendered units keep their layout under the second slot and the turn lays out none of the document ([measurement](../notes/edit-in-place-measurements-search.md#a-search-line-shown-whole)).

Before it first draws the window whole, the page records the scroll position. When no slot of the active range stands, as after a `swap()` or a `patch()`, `present()` first applies the range as `reapply()` does, and with no slot even then it draws nothing. `reapply()` keeps the window shown whole, and `activate()`, `deactivate()` and a presentation whose frame does not say the window is shown whole end it, removing the second slot and forgetting the position.

A presentation whose frame's `search` is set, from a `/` or `?` line that holds the window ([The landing range](page-search.md#the-landing-range)), follows no cursor, since its cursor stands where it stood as the line opened. When `present()` draws the first such presentation since one whose `search` is unset, or since the last `activate()` or `deactivate()`, the page records the scroll position as it stood before that presentation changed anything. `activate()`, `deactivate()` and a presentation whose `search` is unset forget it, the last once its landing has read it.

Neovim's placement of such a frame is the scroll position at which the window's first row stands at the viewport's top, `round(slotTop + anchor × cell)`, with `slotTop` the slot's top in the document's coordinates, clamped to `[0, max(0, scrollHeight - innerHeight)]`.

Unclamped, it puts each row of the range that the window holds as far below the viewport's top as Neovim's window shows it below its first row, and every row that the window lacks outside the viewport. At the document's end the clamp can show the rows above the window's first ([measurement](../notes/edit-in-place-measurements-landing.md#neovims-placement-in-a-page)).

While the frame's `search_row` is `null`, the cursor standing where it stood as the line opened, the page scrolls back to the position it recorded, exactly, so it scrolls nothing when it has not moved since. With a row, it holds its position when the cursor's row, `search_row` rows below the window's first, is wholly inside the viewport and no row of the range that the window lacks is in it: range rows `0` to `anchor - 1`, and those from `anchor` plus the count of `lines` to `rows - 1`.

Otherwise it scrolls to Neovim's placement, and then, when the cursor's row is not wholly inside the viewport there, by the least whole number of pixels that shows it whole. The window's grid holds rows below the viewport ([The cell](#the-cell)), and Neovim puts a match just below its view on its last row ([measurement](../notes/edit-in-place-measurements-search.md#a-match-just-below-the-view)).

These rules take the place of the cursor-follow rule for such a frame and apply from the position that a click's retarget and the scroll commands leave, and the whole runs in the task that draws the frame and ends in one `scrollTo`. Nothing draws a row of the range that the window lacks, so it shows empty when the user scrolls the page while the line is open, which nothing stops, and where the clamp at the document's end holds the page above Neovim's placement.

A presentation whose frame's `land.seq` is above that of the presentation `present()` drew before, or below it and above `0`, follows a search line's landing, and the page draws it as it draws any. When its `search` is set too, the landing's own presentation went undrawn and a later line has opened, so the position the landing and its scroll commands leave becomes that line's record ([measurement](../notes/edit-in-place-measurements-landing.md#a-key-typed-with-others-pending)).

With a `land.row` of `null` it scrolls back to the position the page recorded for the window shown whole or a search line, exactly, or holds its position when it recorded neither as the landing came. With a row, it scrolls so the cursor's row stands `land.row` cells below the viewport's top: to `round(rowTop - row × cell)`, with `rowTop` the row's top in the document's coordinates, clamped to `[0, max(0, scrollHeight - innerHeight)]`.

It holds its position instead when the presentation has no cursor, and when the window was not shown whole as the landing came and the cursor's row is wholly inside the viewport once the presentation is drawn, as after a `/` or `?` line, whether or not it was typed and entered in one input.

The scroll commands apply from the landing's position, and the cursor-follow rule then for the cursor's row alone, as for a slot no whole position shows whole, whether or not the presentation says the user acted.

`present()` runs the scroll commands its frame counts ([The page commands](edit-in-place.md#the-page-commands)) before it follows the cursor. They run nothing when it drew no presentation since the last `activate()` or `deactivate()`, or when the frame's `seq` equals that presentation's. A frame whose `seq` is below it, as a restarted Neovim's counts are, runs them as if that presentation's counts were `0`.

Otherwise, when `align` rose, the page first scrolls the cursor's row, `rowTop` in the document's coordinates, to the top, `floor(rowTop)`, the middle, `round(rowTop + cell / 2 - innerHeight / 2)`, or the bottom, `ceil(rowTop + cell - innerHeight)`, unless the presentation has no cursor, and then by the frame's `cells`; when it did not, the page scrolls by the frame's `cells` less that presentation's.

A scroll by `c` cells is from `y` to `round(y + c × cell)`, and each step is clamped to `[0, max(0, scrollHeight - innerHeight)]`. The cursor-follow rule then applies from that position, but not after an alignment, which has placed the row, and the whole runs in one task and ends in one `scrollTo`. The page keeps no margin of rows around the cursor when it follows, as `scrolloff` is `0` in the window.

Every scroll the page makes is `window.scrollTo` with a whole number of CSS pixels, never `window.scrollBy` and never a fraction. After a fractional scroll, WebKitGTK's compositor paints at an offset that keeps the fraction while `window.scrollY` drops it, which adds up over calls until the next wheel scroll, so a grid placed from `slot()` would sit off the slot.

A position in the document's coordinates is measured from the corner of the root's margin box. Each front-end's root style, [`root_style`](../crates/wolf-gnome/src/preview/preview_width.rs) and [`PreviewWidthSeam.rootStyle`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewWidthSeam.swift), may give `html` padding and auto side margins, so `documentElement`'s box is not the document's origin.

The page logic makes no live `Range` but one it keeps and sets anew at each use, and paints static ranges ([Painting](page-projection.md#painting)), so no call leaves a live range behind it. Every live range in a document makes each change to the body's children dearer, so one that outlived its call would make each later `swap()` cost more ([measurement](../notes/crates-wolf-core-src-markdown-decisions-projection.md#the-pages-ranges)).

A preview's page takes no presentation. The same script defines `window.__wolfPager`, whose `present(p)` runs a preview's keys and follows its scratch's cursor, and whose `view()` answers the first and the last character the viewport shows, as [The cursor and the page](preview-navigation.md#the-cursor-and-the-page) and [The view](preview-navigation.md#the-view) say. Each changes no node and reads only the parts that hold the cursor's place, the viewport or the unit nearest it, and every scroll `present(p)` makes is one `scrollTo` as above.

## Tests

The [active range](#active-range)'s tests run its page logic in each front-end's preview web view, as the [stylesheet's tests](markdown-stylesheet.md#tests) do. For a fixture of `crates/wolf-core/tests/testdata/active-range/`, `scenario_script` in [`active_range_metrics.rs`](../crates/wolf-core/src/markdown/active_range_metrics.rs) composes one script that installs `ACTIVE_RANGE_SCRIPT`, runs the fixture's steps and reads the page after each, and `check` there judges the readings against this spec's rules, each violation naming its section.

It judges the units each step hides, whether each word its fixture watches shows, the slot, its height and the grid below a presented one, the rows, their runs and the cursor against the presentation, which rows a presentation of one changed row touched, the cell and the grid `metrics()` answers at every reading, and the scroll each step leaves, with the scroll a presentation's commands leave. It also judges the box `cell()` answers for the first cell of each run and for a row the page did not draw, and `metrics()` during, at `wolfcell` and after a step that makes the code face's load fail.

At a step that releases a range for another, it judges each unit that range held, but one whose box holds the new slot, against its box in the latest reading with nothing active: its height and edges, and its top while it lies above the new range. It judges the cell after a `restyle` step too, which rebuilds the page's styles once every face has loaded.

It judges the slot's left edge against where its first block's text stood in the latest reading with nothing active, read from the box, the insets and the first-line indent of the block's element, and its right edge against the content column's. It judges the cell against that block's computed font size and line height, its width against the code face's advance at that size as a probe of the reading's own measures it, and the columns `metrics()` answers against the slot.

It judges each row's strip against that reading too: one for each row whose last run has a `bg` while the block's element paints a background there, from its box's left edge, as wide as its left border and padding, as tall as the row and in that `bg`, and none for any other row or for a row of the window shown whole.

It judges a point in a row's indent against the row's first cell, and which presentation follows the cursor after one wrapped at other columns than its slot fits. It judges which presentations `present()` holds back, that the page then shows what it showed while `metrics()` answers the held range's grid and `wolfgrid` goes out for new columns, and after a `lapse` step that the page drew the held one no sooner than `HOLD_MS` after holding it back.

It judges each entry of `view()`'s `shows`, and its `grown` against how far the first unit below the slot moved since the latest reading with no slot.

At every reading it judges the ranges `CSS.highlights` holds against those the latest paint step's string paints by [Painting](page-projection.md#painting), each by its unit, its text against the fixture's and its set's priority, and that each lies on the body's nodes. After a paint step it judges that no node of the body changed but the markers', and that every unit's box and the page's scroll height and width stand where they stood.

At every reading it judges each marker against the latest paint step's points, as [A match with no rendered text](page-search.md#a-match-with-no-rendered-text) places them.

wolf-gnome's [`preview_active_range.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_active_range.rs) and wolf-macos's [`PreviewActiveRangeDomTests.swift`](../crates/wolf-macos/Tests/WolfMacOSTests/PreviewActiveRangeDomTests.swift) run every such fixture in each theme on a capped root, and `cell.markdown` in each theme on a full-width root too. The [stylesheet's DOM tests](markdown-stylesheet.md#tests) measure each of their pages with the page logic installed and nothing active.

Both front-ends' stylesheet tests read `metrics()` across a `present()` and a root style in Traditional, and in Manuscript with the editor's cells on the root too.

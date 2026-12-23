# Markdown preview stylesheet

This spec owns the faces and the vertical arithmetic of the preview stylesheet, [`base.css`](../crates/wolf-core/src/markdown/base.css): the faces, the baseline grid, the paragraph rule and the scene breaks, how borders are compensated, the leading of inline code, and the first- and last-block edge rules. It also owns the colours of the theme, [`themes/default.css`](../crates/wolf-core/src/markdown/themes/default.css), which come from Neovim, and the [unit tags](#unit-tags), [active range](#active-range) and [projection](#the-projection) of a page.

A difference between this file and either stylesheet is a bug in one of the two. The file-level decisions, including why the values are literal px and which residuals are accepted, are in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions.md).

## No markup

Never write an element name in angle brackets anywhere in an embedded stylesheet, comments included. Every byte ships verbatim into the rendered document's style block, ahead of the real body tag, and consumers scan that HTML for the first match of a fixed needle: the integration tests. A comment that mentions a tag corrupts each silently, so name elements in prose ("the code element", "p", "li").

`embedded_stylesheets_carry_no_markup_like_text` in `markdown.rs` enforces this over every embedded sheet and explains the failure modes.

## Faces

The body is set in Source Serif 4, the headings h1 to h6 in Source Sans 3 at weight 600, and code in Source Code Pro, inline and in a code block, whose text is a code element. Each family leads a fallback stack: serif for the body, the system sans-serif stack for headings and the system monospace stack for code. The body also declares `text-wrap: pretty`.

Each family is a variable font that the head inlines as an upright and an italic face, `data:font/woff2` URIs over weights 200 to 900, and Source Serif 4 keeps its optical-size axis. They are one superfamily, chosen for legibility. Each file's source is in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions.md).

## Baseline grid

The unit is 24px (16px body text times 1.5), declared once as the `--wolf-baseline` token on `body.wolf-markdown` and written B below. Every vertical margin and every declared border-box height is 0 or a whole multiple of B, and the grid is vertical only.

| element | font-size | line-height | margin-top | margin-bottom                          |
| ------- | --------- | ----------- | ---------- | -------------------------------------- |
| body, p | 16px      | 24px (1B)   | p: 0       | p: 24px (1B), 0 with `wolf-precedes-p` |
| h1      | 32px      | 48px (2B)   | 24px (1B)  | 24px (1B)                              |
| h2      | 24px      | 48px (2B)   | 24px (1B)  | 24px (1B)                              |
| h3      | 20px      | 24px (1B)   | 24px (1B)  | 24px (1B)                              |
| h4      | 18px      | 24px (1B)   | 24px (1B)  | 24px (1B)                              |
| h5      | 16px      | 24px (1B)   | 24px (1B)  | 24px (1B)                              |
| h6      | 14px      | 24px (1B)   | 24px (1B)  | 24px (1B)                              |

h1 and h2 keep their 2em and 1.5em sizes. The 20/18/16/14 ramp for h3 to h6 bottoms out legibly, with h6 distinguished by weight 600 rather than by size. h2 takes 48px leading because the only other grid-legal value at a 24px font is 24px, a ratio of 1.0, where wrapped lines nearly touch.

Every heading has one line of space above it and one below it. Its 24px top margin collapses with the bottom margin of the block before it, which for a paragraph, a list, a quote, a code block, a table, a rule or a heading is 24px or less, so the heading sits one line below any of them. The first block has no space above it, as [Edge rules](#edge-rules) says.

## Paragraphs

Two regular paragraphs in a row, siblings with no other block between them, follow each other with no space between them: the first has no bottom margin, so the second sits at the body's 24px line height, on the grid. The second also has a first-line indent of 1.5em, unless the first ends a scene. A regular paragraph is any paragraph but a scene marker, and [Scene breaks](#scene-breaks) defines both. Siblings are the blocks of one parent, so the rule holds inside block quotes and list items too.

Two things between blocks are not blocks, here or in [Scene breaks](#scene-breaks): the marks Wolf adds, its position markers, its [unit tags](#unit-tags) and the span that declares [their key](#the-key), and an HTML block that holds nothing but HTML comments and whitespace, such as `<!-- a note -->` on a line of its own. So the blocks either side of such a comment are classed as if it were not there. An HTML block with anything else in it, such as a tag after the comment, is a block, and a comment inside a paragraph is raw HTML in it, which makes it a regular paragraph.

Every other paragraph has no indent: the first in the document, the first after a heading, a list, a quote, a code block or a rule, a scene marker, and the paragraph after one. Each keeps the space above it, but a scene marker after a scene end, which has only the scene end's blank line above it, as [Scene breaks](#scene-breaks) says.

A selector can skip a marker run of fixed length, or ask about every sibling before an element as the edge rules do, but it cannot find the nearest block before a paragraph across a run with no bound, and a top-level block is preceded by a marker for each of its own source lines. The renderer therefore opens a paragraph with the class `wolf-precedes-p` when this rule or [Scene breaks](#scene-breaks) takes its bottom margin, and `wolf-follows-p` when this rule indents it, and `base.css` styles those classes.

## Scene breaks

Fiction breaks between scenes with a line of their own, a scene marker, or with a blank line after a scene's last paragraph, which ends the scene. CSS cannot read a paragraph's text, so the renderer classifies each paragraph in [`paragraph_kind`](../crates/wolf-core/src/markdown.rs), and opens a scene marker with the class `wolf-scene-marker` and a paragraph that ends a scene with `wolf-scene-end`.

A paragraph is a scene marker when it holds nothing but text, with or without emphasis, strong emphasis or strikethrough around it, and that text, trimmed of whitespace, is exactly one of these:

- a dinkus: three asterisks with or without single spaces between them, `***` or `* * *`, or the asterism `⁂` (U+2042);
- `#`;
- one dingbat or fleuron: a character of the Dingbats block (U+2700 to U+27BF), which holds `❦` and `❧`, of the Ornamental Dingbats block (U+1F650 to U+1F67F), or `☙` (U+2619);
- one `*` or one `§` (U+00A7).

Anything else in a paragraph, such as a link, code, math, raw HTML or a line break, makes it a regular one. On a line of its own, the bare Markdown `* * *` and `***` are a thematic break, `#` an empty heading and `*` an empty list item, and they stay what CommonMark makes them. A writer gets those markers with backslash escapes, `\* \* \*`, `\*\*\*`, `\#` and `\*`, which render as paragraphs of that text, and writes `⁂`, `§` and the dingbats as they are.

A scene marker is centred, with no first-line indent, and keeps the paragraph margins: 0 above and 24px below. The renderer never gives it `wolf-precedes-p`, and gives the paragraph before it that class only when that paragraph ends a scene, so after a scene end a marker has only the breaks' blank line above it. After any other regular paragraph it has one line of space above it, and after any other block, another scene marker included, only the space that block leaves. The paragraph after it has no indent, and every space here is a whole line, on the [baseline grid](#baseline-grid).

A paragraph ends a scene when its content ends in two or more line breaks, with nothing but whitespace between them and after the last. A line break is a hard break or a raw `<br>` tag, written `<br>`, `<br/>` or `<br />` in any case, and CommonMark drops a hard break that ends a paragraph, so a scene end's last break is a tag, as in `<br><br>`. The breaks leave the blank line, so a scene end has no bottom margin when the sibling block after it is a paragraph, a scene marker included, and a regular paragraph after it has no indent. No rule styles `wolf-scene-end` itself.

## Border compensation

A border is always folded into padding or an explicit height, never a margin, so the invariant survives margin collapsing: collapsing keeps the larger of two margins, and the larger of two multiples of B is one.

`hr` gets an explicit 24px border-box height that absorbs the rule, drawn as `border-top`. The theme colors it through `border-top-color`, not `background-color`, because a background would fill the 24px box with a solid bar. The total is 24 (margin-top) + 24 (box) + 0 (margin-bottom) = 48px. Margins alone cannot fix a 1px-high `hr`: one before a heading collapses to 24 and re-exposes the 1px.

With `border-collapse: collapse`, adjacent table rows share one border, so an N-row table has N+1 horizontal lines. The row pitch is 12 (padding-top) + 24 (line-height) + 11 (padding-bottom) + 1 (shared border) = 48px; 47 is odd, so the padding cannot split evenly, and the 12/11 asymmetry is imperceptible. The whole table is 47N + (N+1) = 48N + 1, the trailing 1px being its own bottom outer border, and a 23px bottom margin brings the total to 48N + 24, exactly 2N+1 baselines.

No compensation is needed for `blockquote`, which has no border and no vertical padding, for `pre`, which has no border, or for inline code, whose vertical padding paints background but does not grow the line box.

## Inline code leading

Inline code costs the grid through font metrics, not padding. The inherited 24px line-height makes the code box 24px tall, but an inline box distributes its leading as half-leading around its own face's metrics: with line-height L, ascent A and descent D, it extends (L + A − D) / 2 above its baseline and (L − A + D) / 2 below. The line box is the union of the boxes present, L + (max(A − D) − min(A − D)) / 2, which exceeds L whenever the body and monospace faces disagree on A − D.

Every later block shifts with a line that grew, so the error accumulates. With the bundled faces, A − D is 0.701em for Source Serif 4 and 0.711em for Source Code Pro, about 11.2px at the body's 16px against 10.0px at the code's 14px before WebKit rounds them. Without the zero, a line carrying code is taller than one without on Linux WebKitGTK and on macOS WebKit, and the [DOM tests](#tests) report that line and every block below it off the grid.

`line-height: 0` on the code element removes that union term, so a block carrying inline code keeps the body's line height and stays on the grid. The [DOM tests](#tests) assert the resulting grid against a real render. Overriding the code element's `font-family` to `inherit` instead is rejected: it loses the monospace face, and it falls short anyway, because the code element's `0.875em` size still gives its box an A − D different from the body's.

The chip's background survives, because an inline box's content area comes from its font metrics rather than from line-height: a paragraph line's code box sits inside its 24px line box, which the [DOM tests](#tests) check, and a heading's grows with the heading's font size. That glyphs do not overflow their line, even with deliberate descenders and tall ascenders, is a reading of a Linux WebKitGTK capture that no test repeats. Every number here is a Linux WebKitGTK reading, and the [DOM tests](#tests) check the resulting grid on macOS WebKit too.

Do not undo it either way. Giving `pre code`, or the highlight spans inside it, a line-height reintroduces the union term on every line carrying a highlighted token, a per-token error, as `pre_code_declares_no_leading_of_its_own` pins. Deleting the zero because `pre` declares its own 24px deletes it for inline code in paragraphs and list items too, which is what the zero is for.

The declared-value sweep in `markdown_render.rs` cannot see this excess, which exists only in the laid-out box, so the [DOM tests](#tests), which measure that box, are the evidence that the grid holds line by line.

## Edge rules

The first block needs margin-top 0 and the last margin-bottom 0, because the body has no padding. An unreset 24px top margin on the opening block either collapses out through the body's top edge, since nothing blocks parent-child collapsing, and displaces the whole document 24px, or, if a leading anchor's anonymous block box blocks the collapse, sits inside the body between that box and the heading.

The displacement is positional only: no stylesheet sets a background on `html`, so the body's background paints the whole canvas. Which way it resolves is engine-dependent, because it turns on whether the anonymous box is self-collapsing, a function of its inherited 24px strut, and both outcomes defeat the flush-to-edge body.

24 is on the grid, so neither the sweep nor the grid rule's position comparisons in the [DOM tests](#tests) can see this; the edge tests of `markdown_render.rs` can, and so can the DOM tests' edge rule and the grid rule's heading margins, which want 0 above an opening heading. The bare `:first-child` and `:last-child` forms are inert, because marker anchors are flushed before the first block's opening tag and, for a source ending in a newline, after the last block's closing tag by `flush_before(usize::MAX)`. So the rules skip the anchors:

- First: `> *:not(.wolf-src):not(*:not(.wolf-src) ~ *)`, an element that is not an anchor and has no non-anchor sibling before it.
- Last: `> *:not(.wolf-src):not(:has(~ *:not(.wolf-src)))`, an element that is not an anchor and has no non-anchor sibling after it.

The naive `> *:last-child` also ships, ahead of the general rule, as a partial fallback that is cheap, Selectors 3, and right for a source that does not end in a newline. The general rule covers every case; neither is worth removing. Why each lives in its own rule, why the run is unbounded, and why mid-block anchors cannot match are in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions.md#the-edge-selectors).

## Unit tags

The page tags each unit of its source, as `unit_table` in [`markdown.rs`](../crates/wolf-core/src/markdown.rs) computes the table, so that a script finds a unit's rendered nodes from its first and last source line. A tag names its unit as `F-L K`: `F-L` its first and last line, 1-based as the table gives them, and `K` the page's [key](#the-key). Every leaf carries the tag of its unit, so a unit whose leaves share a line is tagged once per leaf.

A leaf with an element of its own carries `data-wolf-unit="F-L K"` on that element, which is the leaf's rendered form: a paragraph's `p`, a heading's `h1` to `h6`, a code block's `pre`, a table's `table`, a thematic break's `hr` and an empty list item's `li`.

A list item's own text in a tight list has no element, so two marker spans, children of the item, bound it: `<span class="wolf-src" data-wolf-unit="F-L K"></span>` before its first node and `<span class="wolf-src" data-wolf-unit-end="F-L K"></span>` after its last. The nodes between them, a task list's checkbox included, are the text's rendered form, and the item's nested lists and other blocks lie outside them. The start span carries the attribute an element carries, so `[data-wolf-unit="F-L K"]` selects every element and start span of a unit.

A raw-markup block holds markup Wolf does not write, so two comments bound it at its own level, `<!--wolf-unit F-L K-->` before its first line and `<!--/wolf-unit F-L K-->` after its last, which a script finds among the body's comment nodes. The one unit of a source with no leaf has the same two comments, together at the start of the body, after the key's span. Markup that leaves an element open, or closes one it did not open, moves the comments with it, so only balanced markup keeps its nodes between them.

A unit span carries the class `wolf-src`, so the marker rule makes it a zero-size inline box, and the [edge rules](#edge-rules) and `MEASURE_SCRIPT` pass over it as they pass over a position marker. It has no `id`, `data-line` or `data-col`, so no lookup of a `wl-` marker returns it. It sits only in an item's inline content, never between two blocks.

The tags move nothing. No unit is wrapped in an element, an attribute or a comment lays out no box, and no selector of `base.css` stops matching an element for them, so every block of a page is laid out where it is without them. The [DOM tests](#tests), whose pages carry the tags, check the stylesheet's rules on both front-ends.

### The key

The key `K` is 16 lowercase hexadecimal digits that core draws at random once per process, so a document's author cannot know it. The body's first node declares it, `<span class="wolf-src" data-wolf-key="K"><wbr /></span>`, ahead of everything else in the body, where no markup a document carries can stand. It has no `id`, `data-line` or `data-col`, and the marker rule makes it a zero-size inline box, which the edge rules and `MEASURE_SCRIPT` pass over as they pass over a position marker.

A front-end swaps a body into a page through the page logic's `swap()`, which keeps the body's nodes in their order, so the span stays first, and parses the body with no `<body>` tag before it. There the `wbr` sets the HTML parser's frameset-ok flag to "not ok", as a full load's `<body>` tag does, so a `<frameset>` that opens a document's markup is ignored rather than taking the body's place ([why](../notes/crates-wolf-core-src-markdown-decisions.md#the-key-in-each-tag)).

A node is a tag only when it carries the key the body's first node declares: an element whose `data-wolf-unit` or `data-wolf-unit-end` reads `F-L K`, or a comment that reads `wolf-unit F-L K` or `/wolf-unit F-L K`. The page logic, and every other script that reads a tag, takes no other node for one, and tells a start span from an element by the element's name, never its class, which a heading's own attributes can set.

No markup a document carries can therefore be a tag, though a raw-markup block or inline HTML may write a `data-wolf-unit`, a `.wolf-src` span or a unit comment of its own: core passes such markup to the page unchanged, and the page lays it out as it lays out the rest of the document's markup.

## Active range

The page of an edit pane that edits in place shows the active range, the units under the cursor or under a selection ([The refit](edit-in-place.md#the-refit)), as raw source in a slot that stands in their place, and the rest of the document rendered. The page logic is core's [`ACTIVE_RANGE_SCRIPT`](../crates/wolf-core/src/markdown/active_range.rs), one source that each front-end evaluates in the page as it does its own page functions. It defines `window.__wolfInPlace` with these functions:

- `activate(first, last, height)` makes the units that share a line with the 1-based source lines `first` to `last` the active range, behind one slot `height` CSS pixels tall. It releases the range active before, and given the active range again it changes only the slot's height and drops any rows drawn in it.
- `deactivate()` releases the active range.
- `swap(html)` replaces the body's children with those of `html` parsed as a document's body, in their order, and answers whether it did. Each front-end swaps a pushed body in through it.
- `reapply(y)` applies the active range to the body as it stands and holds the scroll position `y`, or `window.scrollY` when `y` is no number. A front-end that swaps a pushed body into the page calls it, or `present()` when it presents a frame on that body, with the `window.scrollY` it read before the swap, in the same JavaScript task as the swap, so no frame shows the new body with nothing active. The position is read first because the body without its slot can leave the page too short for it, and the engine then clamps the scroll.
- `present(presentation, y)` makes the range of a [presentation](#the-presentation) active behind a slot of its rows, as `activate` does, and draws the rows in the slot, as [The rows](#the-rows) says, in one JavaScript task. It also runs the scroll commands its frame counts, as [Page rules](#page-rules) says. Given the active range again, it changes only what differs. It holds `y` as `reapply` does, so a front-end that swaps a pushed body in before it presents passes the position it read before the swap.
- `metrics()` answers [the cell](#the-cell) and the grid that fits the page.
- `slot()` answers the slot's box in the document's coordinates, as `{top, left, width, height}`, or `null` when no slot stands.
- `cell(row, col)` answers the box of a cell of the presented grid in the viewport's coordinates, as [The cell](#the-cell) says.
- `view()` answers where the page is scrolled against the presented slot, and what it shows at each row around the viewport, as [The view](#the-view) says.
- `paint(s)` paints core's ranges of the source on the rendered text, as [Painting](#painting) says.

A caller passes whole units, as the [unit table](#unit-tags) gives them. A range that shares a line with no unit hides nothing, places no slot and draws nothing.

How each front-end presents a window's frames to its page, and when it deactivates the range, is in [Presenting frames](edit-in-place.md#presenting-frames).

### Hidden units

Every unit outside the range stays rendered, and every node of an active unit lays out no box, but for the nodes of unbalanced markup below. A leaf with an element of its own is not displayed. The nodes after a tight item's start span or a raw-markup block's opening comment move into a holder that is not displayed, and move back when the range is released: those up to its end span or closing comment, a node that is or holds another unit's tag, its `data-wolf-unit` attribute or opening comment, or the end of their parent, whichever comes first. An active table is hidden whole.

Markup that leaves an element open, or closes one it did not open, can move a unit's end span or closing comment off the level of its opening one, as [Unit tags](#unit-tags) says of the comments, and the nodes of other units then follow the opening one at its level. The holder stops before the first of them, so they stay rendered, and so do the active unit's nodes past it. A `<details>` element opened in one raw-markup block and closed in a later one therefore stays rendered, with every unit it holds, while the first block is active.

A list item is never hidden, so its nested lists and its siblings stay rendered. Each list item whose first unit tag in document order belongs to an active unit shows no bullet or number, through `list-style-type: none`. That is the whole rendered form of an empty item, and it hides the outer item's bullet of `- - a` too, whose line belongs to the inner item's unit.

Releasing a range restores every node and style it changed, so after `deactivate()` every unit is displayed and the page is laid out exactly as if nothing had ever been activated.

### The slot

While a range is active one slot stands in its place: a `div` of the class `wolf-slot`, before the first tag of the range's first unit, or inside the empty item when that unit is one. Its height is the caller's, or a presentation's `rows` times [the cell](#the-cell)'s height, and it has no margin above or below, so the blocks around it keep their own.

A slot that `activate()` made stays empty. One that `present()` made holds the presentation's rows, which `reapply()` keeps in the slot it places, and `activate()`, `deactivate()` and a `present()` that places no slot drop. A presented slot is a whole number of baseline units tall, so every block below it stays on the [baseline grid](#baseline-grid).

Its left edge and width are the content column's, the body's content box, whatever containers hold the unit, through negative side margins. The raw source it holds starts at the source's first column, so the slot is never indented like the unit's siblings. The theme paints it in the body's background colour, so it shows the page's background inside any container.

### The presentation

Core's [`markdown::presentation::build`](../crates/wolf-core/src/markdown/presentation.rs) builds what `present()` takes from one snapshot, an edit-in-place window and whether its pane is focused, which the caller gives. It answers one JSON string, which a front-end writes into its script as the argument unchanged, since JSON is a JavaScript expression, and reads no cell itself. A window with no frame or no grid has none. The object holds:

- `frame`: the window's frame ([The frame](edit-in-place.md#the-frame)) as `version`, the version of the body it names, `first` and `last`, the range's first and last line in that body's table, `rows`, the range's rows, `anchor`, how many of them lie above the window's first row, `act`, the frame's count of the user's acts ([The refit](edit-in-place.md#the-refit)), and `scroll`, its running counts of the remapped scroll commands as `{seq, cells, align, to}` ([The page commands](edit-in-place.md#the-page-commands)), `to` `null` before any alignment.
- `lines`: row `k` of the window's grid for each `k` from `0` while `anchor + k` is below `rows` and the grid holds row `k`, so no row below the range. Row `0` has no runs while `anchor` is above `0`, and the last row none while rows of the range lie below the window, since Neovim marks those rows with `<<<` and `@@@`. A row is a list of runs, each with `col`, the column it starts at, `cells`, the cells it covers, its `text`, its colours `fg`, `bg` and `sp`, and its `bold`, `italic`, `underline`, `undercurl` and `strikethrough`.
- `cursor`: while `Snapshot.cursor` is on the window's grid and on a row of `lines`, its `row` and `col`, its `shape`, `Block`, `Vertical` or `Horizontal`, the `percentage` of the cell a bar takes, the cell's `text`, `bold` and `italic`, and the `fill` and `glyph` colours a front-end's own cursor takes there; `null` otherwise.
- `focused`, as the caller gives it.

A run is cells of one highlight, and its colours are that highlight's as `HighlightTable::resolve` gives them, each `#rrggbb`, or `null` where the editor's defaults leave a colour unknown. `bg` is `null` for the default background too. A cell whose grapheme is not printable ASCII is a run of its own, which also covers the cell after it when that cell is empty, as a wide character's second is, so the page never counts characters to place a run.

A presentation carries every row of its range that the grid holds, never only the rows that changed, so the rows a page draws never depend on a presentation it missed.

### The rows

The rows are set in the face and at the size of a code block's text, as `base.css` sets `pre`, with no ligatures and no kerning and with white space kept, and each row is one unit of the baseline grid, `--wolf-baseline`, tall. The page's own text selection does not select them, since a selection in raw source is Neovim's Visual mode.

The slot holds one `div.wolf-rows`, and it holds a `div.wolf-row` for each row of `lines`, row `k` at `anchor + k` cells below the slot's top, with a `span` for each run. A row of the range that `lines` does not hold, as when the range is taller than the window, is left empty, and so is each row above `anchor`.

Each run is pinned to its column, `col` times the cell's width from the slot's left edge, and is `cells` cells wide, so a glyph from a fallback font, or a wide character, moves nothing after it. Its colours are the presentation's, verbatim: a run with no `bg` paints none, so the slot's own background shows, and one with no `fg` takes the body's text colour.

A run is bold or italic as the presentation says, underlined for `underline`, underlined with a wave for `undercurl`, which wins over a plain underline, and struck through for `strikethrough`. Its decorations are drawn in its `sp` colour when it is underlined and has one, and in its text colour otherwise.

A `div.wolf-cursor` among the rows draws the cursor at its cell: a block one cell wide, filled with `fill`, with the cell's text in `glyph`; a `Vertical` bar `percentage` of the cell wide at its left edge; or a `Horizontal` bar `percentage` of the cell tall at its bottom. In a pane that is not focused it is a hollow block, a border in `fill` around the cell. A `fill` that is `null` is the body's text colour, and a `glyph` that is `null` its background colour.

### The cell

The cell is the page's own: its width is the advance of one character of the rows' face, measured in the page and possibly fractional, and its height is `--wolf-baseline`. No front-end's native cell size enters it.

`metrics()` answers `{width, height, columns, rows}`: the cell's size in CSS pixels, the whole cells that fit the content column, and the rows of cells that cover `window.innerHeight` plus core's `OVERSCAN_ROWS`. It answers `null` while the code face's load has not settled, since the cell would then measure a fallback face, and asking starts the load, so a caller asks again once `document.fonts.ready` settles.

A code face whose load failed has settled, and the cell is then that of the face the engine draws the rows in. Since an engine may report `error` for a face that still loads, a face reading `error` counts as failed only while `document.fonts.status` reads `loaded`. `present()` measures the cell as `metrics()` does.

`cell(row, col)` answers where the page draws the cell at row `row` and column `col` of the window's grid, as `{left, top, width, height}` in CSS pixels: one cell wide and tall, `col` cells right of the slot's left edge and `anchor + row` cells below its top, as [The rows](#the-rows) places a run. Its coordinates are the viewport's, so a cell scrolled out of the viewport answers a box outside it. It answers `null` when no slot stands or the page drew no row `row`, as for every row after `activate()` and for a row below the last of `lines`.

### The view

`view()` answers where the page is scrolled against the slot of the presentation it drew, and what it shows around the viewport, as one JSON string of `{frame: {version, first, last}, top, height, shows, grown}`. `frame` is that presentation's `version`, `first` and `last`; `top` is the scroll position less the slot's top, both in the document's coordinates, in cells of the page; and `height` is `window.innerHeight` in cells. It answers `null` while no slot that `present()` made stands.

`shows` names what the page draws at each of `3n` heights, `n` the viewport's whole cells and at least 1: entry `i` at the height `scrollY + (i - n + 0.5)` cells in the document's coordinates, so the middle `n` are the viewport's rows. An entry is `null` above the document's top or at or below `document.documentElement.scrollHeight`. Otherwise it names, among the slot and the box of each unit outside the range that lays out one, the box whose top is least among those whose bottom lies below the height, which is the box holding the height when one does, or else the box whose top is greatest.

A unit's box is the union of its tags' boxes: a displayed element leaf's element or empty item's `li`, and the non-empty client rects of the nodes between a run's spans or a raw-markup block's comments, as [Hidden units](#hidden-units) bounds them. A unit is named `{line: f}`, `f` its first line in the body's unit table, and the slot `{row: r}`, `r` the range row it draws at the height, its first row above it and its last below it.

`grown` is how many cells taller the slot stands than the range's rendered form, negative when it is shorter, which is how much lower every unit below the slot stands than it would with the range rendered. The page measures it when it places the slot, as the change the slot made to the body's height, since a hidden form lays out no box, and a later change of the slot's height changes it by as much.

It names the range and not its anchor or `act`, so it answers the same string while the scroll position, the viewport, the presented range and the page's layout stand, and a caller can drop a repeat without reading it. A reader ignores a member it does not know, so members can be added. What core does with it is in [The slice](edit-in-place.md#the-slice) and [What Neovim holds of the viewport](edit-in-place.md#what-neovim-holds-of-the-viewport).

### Page rules

Each function that changes the page holds the scroll position across its change, scrolling back to it when the engine's scroll anchoring or clamping moved it. So the change scrolls nothing: everything above the range it changes, on a retarget above the upper of the range left and the range entered, keeps its place on screen, and a slot whose height changes grows or shrinks downward. Going down, a retarget's new slot therefore stands lower or higher than its rendered form stood, by the difference between the left range's rendered height and its slot's height.

`activate()`, and `present()` given a cursor in a presentation that says the user acted, then scroll only when the slot is not wholly inside the viewport, `window.innerHeight` tall, and by the least whole number of pixels that shows it, with its top and bottom in the document's coordinates: to `ceil(bottom - innerHeight)` when it is below, and to `floor(top)` when it is above. Scrolling never changes the active range, and a slot scrolled out of view keeps its height.

A slot that no whole scroll position shows whole, as one taller than the viewport, is scrolled by the least whole number of pixels that shows the cursor's row whole, and not at all while that row is in view; for `activate()`, which has no cursor, that row is the slot's first, one cell tall. A presentation with no cursor, which is a pane the user is not typing in, scrolls nothing, whatever the slot's size, so an edit in another pane never moves this pane's page.

A presentation says the user acted when its frame's `act` differs from that of the presentation `present()` drew before, or when it drew none since the last `activate()` or `deactivate()`. One that answers a scroll, a body rendered again, a change of focus, a late highlight or an edit in another pane carries the `act` of the one before, so it scrolls nothing, as one with no cursor does.

`present()` runs the scroll commands its frame counts ([The page commands](edit-in-place.md#the-page-commands)) before it follows the cursor. They run nothing when it drew no presentation since the last `activate()` or `deactivate()`, or when the frame's `seq` is not above that presentation's.

Otherwise, when `align` rose, the page first scrolls the cursor's row, `rowTop` in the document's coordinates, to the top, `floor(rowTop)`, the middle, `round(rowTop + cell / 2 - innerHeight / 2)`, or the bottom, `ceil(rowTop + cell - innerHeight)`, unless the presentation has no cursor, and then by the frame's `cells`; when it did not, the page scrolls by the frame's `cells` less that presentation's.

A scroll by `c` cells is from `y` to `round(y + c × cell)`, and each step is clamped to `[0, max(0, scrollHeight - innerHeight)]`. The cursor-follow rule then applies from that position, but not after an alignment, which has placed the row, and the whole runs in one task and ends in one `scrollTo`. The page keeps no margin of rows around the cursor when it follows, as `scrolloff` is `0` in the window.

Every scroll the page makes is `window.scrollTo` with a whole number of CSS pixels, never `window.scrollBy` and never a fraction. After a fractional scroll, WebKitGTK's compositor paints at an offset that keeps the fraction while `window.scrollY` drops it, as the presentation prototype measured from captured frames. The difference adds up over calls, 2 px after six retargets, and lasts until the next wheel scroll, so a grid placed from `slot()` would sit that far off the slot.

A position in the document's coordinates is measured from the corner of the root's margin box. Each front-end's root style, [`root_style`](../crates/wolf-gnome/src/preview/preview_width.rs) and [`PreviewWidthSeam.rootStyle`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewWidthSeam.swift), may give `html` padding and auto side margins, so `documentElement`'s box is not the document's origin.

## The projection

The page paints ranges of the source, such as search matches, on the rendered text that shows them, while the active range's rows show Neovim's own highlights. Core maps each range to that text, and the page logic paints it with the CSS Custom Highlight API, which adds no element and changes no style, so no box moves ([why](../notes/crates-wolf-core-src-markdown-decisions.md#the-projection)).

### A unit's rendered text

A unit's rendered text is the text of the text nodes of its tags' rendered forms, in document order: the subtree of a leaf's own element, and the nodes between a run's spans as [Hidden units](#hidden-units) bounds them. A raw-markup block and an empty item have none. A text node under a `math` element or the slot does not count, nor does a child of a `table`, `thead`, `tbody`, `tfoot` or `tr` element, which holds only the line ends pulldown-cmark writes between rows.

Text the stylesheet generates, such as a list's bullets, is in no text node. An offset into the rendered text counts its UTF-8 bytes.

### Mapping

Each body carries its projection, which the render that builds the body and its unit table builds from the same events. Rendered text that is its source's bytes maps byte for byte: text, inline code's content, a code block's text whether Neovim highlighted it or not, and a soft break's line end when it is one line feed. Other rendered text maps as a whole from the bytes that render it, so a range over any of them covers all of it: a character reference such as `&amp;`, a hard break's line end, a footnote reference's number, and inline code whose content is not its source's bytes.

Text that renders from no byte, such as the line end pulldown-cmark writes after a task list's checkbox, sits at a point of the source, and a range covers it only when it runs across that point. Math, an image's alt text and a checkbox render no text, so a range in them maps to nothing, as does one over markup alone, such as `**` or a link's address.

[`markdown::projection`](../crates/wolf-core/src/markdown/projection.rs) maps a list of source ranges against one body. A source range is a 1-based line and a start and an end byte offset from that line's first byte, the end past the line's end for a range that runs on into later lines. It maps to a page range for each unit whose rendered text it covers, in order: the unit's first and last line, as its tags name them, and the offsets of the first byte it covers and past the last.

It maps a unit and an offset back to a 1-based line and a 0-based byte column, as a range's start to the byte of the character after the offset, and as a range's end to the byte past the character before it, text that maps as a whole to its first byte and past its last. A byte maps to the last line that starts at or before it, and its offset from that line's first byte.

### Painting

`paint(s)` takes the JSON string [`projection::paint_string`](../crates/wolf-core/src/markdown/projection.rs) builds, `{"version":v,"sets":[{"name":n,"ranges":[[first,last,start,end],…]},…]}`, and paints each set's page ranges under the highlight name `n`, with the set's index as its priority, so a later set paints over an earlier one. It finds a unit's rendered form by its keyed tags, as `activate()` does.

The page shows body `v` from a `present()` whose frame names `v` until `swap()` swaps another body in. A string for a body the page does not show paints nothing until the page shows that body, and the page keeps the latest string it was given, so a page loaded anew holds none. An empty string, or one with no range, clears every set.

A range in a unit that shares a line with the active range is not painted, since that unit's rendered form is hidden, nor is one whose unit the page lacks or that runs past its unit's text. In the task of each `swap()`, `activate()`, `deactivate()`, `reapply()` and `present()`, the page paints the kept string again on the nodes it shows, so a released unit is painted with no new string and no frame shows a swapped body without its ranges.

Core names its sets `wolf-search`, the search matches, and `wolf-cur-search`, the current one, listed after them. The theme's `::highlight()` rule for each sets `color` and `background-color` alone, which both engines apply in such a rule, from the [colours](#colours) of `Search` and `CurSearch` ([why](../notes/crates-wolf-core-src-markdown-decisions.md#the-projection)).

## Colours

Every colour the theme declares is the live Neovim colorscheme's, so a preview matches the editor beside it. Each takes the first group of its chain below that sets the channel, and every chain ends at a `Normal` channel, so a colorscheme defines the whole page. Core resolves the chains in one place, `Snapshot::preview_colours` in [`render.rs`](../crates/wolf-core/src/render.rs), from the groups [`wolf_theme`](init-lua-contract.md#wolf_setup_theme_trackingchan) reports, the `Normal` colours the grid fills with and the grid's `Search` and `CurSearch`.

| Colour                          | Chain                                                                                   | Custom property        |
| ------------------------------- | --------------------------------------------------------------------------------------- | ---------------------- |
| Body text                       | `Normal` fg                                                                             | `--wolf-normal-fg`     |
| Page background                 | `Normal` bg                                                                             | `--wolf-normal-bg`     |
| Heading level N, 1 to 6         | `@markup.heading.N.markdown` fg, `Normal` fg                                            | `--wolf-hN`            |
| Link                            | `@markup.link.label.markdown_inline` fg, `@markup.link.markdown_inline` fg, `Normal` fg | `--wolf-link`          |
| Inline code text                | `@markup.raw.markdown_inline` fg, `Normal` fg                                           | `--wolf-code-fg`       |
| Inline code background          | `@markup.raw.markdown_inline` bg, then the code block background's chain                | `--wolf-code-bg`       |
| Code block background           | `OrlandoCodeBlock` bg, `@markup.raw.block.markdown` bg, `Normal` bg                     | `--wolf-pre-bg`        |
| Block quote text                | `@markup.quote.markdown` fg, `Normal` fg                                                | `--wolf-quote`         |
| Table cell borders and the rule | `WinSeparator` fg, `Normal` fg                                                          | `--wolf-rule`          |
| Table header background         | `StatusLine` bg, `Normal` bg                                                            | `--wolf-th-bg`         |
| Search match text               | `Search` fg, `Normal` fg                                                                | `--wolf-search-fg`     |
| Search match background         | `Search` bg, `Normal` bg                                                                | `--wolf-search-bg`     |
| Current match text              | `CurSearch` fg, `Normal` fg                                                             | `--wolf-cur-search-fg` |
| Current match background        | `CurSearch` bg, `Normal` bg                                                             | `--wolf-cur-search-bg` |

A group is read as Neovim's highlighter reads a capture: through its links, and a treesitter group by the most specific name the colorscheme defines, so `@markup.quote.markdown` falls back to `@markup.quote`. `OrlandoCodeBlock` is the group the vendored orlando plugin paints a fenced block's background in, so code in the preview matches code in the editor, and orlando links it to `CursorLine` when a colorscheme leaves it unset.

`Search` and `CurSearch` are read as the grid draws them: from the attributes of the highlight `hl_group_set` last named for each, with a `reverse` group's two colours swapped once `Normal`'s fill those it leaves unset. So a `CurSearch` set to nothing paints the current match in `Normal`'s colours, as the grid draws it.

A link in `Normal`'s foreground, because no link group sets one, is always underlined, as `--wolf-link-decoration` says; a link in a group's colour keeps `base.css`'s decoration, underlined only on hover. The page's `color-scheme`, which colours its scrollbars, is Neovim's `background`, carried as `--wolf-color-scheme`.

Each front-end puts the properties, as `preview_colour_properties` in [`markdown.rs`](../crates/wolf-core/src/markdown.rs) writes them, on the page's root element in the root style it sends, never in the head every page shares. It sends the style again by script on a change, so a `:colorscheme` restyles an open page without reloading it. The theme reads each property with its palette's own colour as the fallback: a dark palette and a `prefers-color-scheme: light` one, which a page shows only before Neovim's first report.

## Tests

The stylesheet's tests are the DOM tests. `MEASURE_SCRIPT` in [`dom_metrics.rs`](../crates/wolf-core/src/markdown/dom_metrics.rs) reads a loaded preview page's laid-out blocks, their computed styles, its faces and its elements' colours, and `check` there judges that reading against this spec's rules for a fixture of `crates/wolf-core/tests/testdata/stylesheet/`, each violation naming its section here. Each fixture declares the top-level blocks its page renders, and `check` judges no page whose blocks differ, so an empty body or an extra wrapper fails though it may break no rule.

Each front-end runs every fixture in its own preview web view: wolf-gnome's [`preview_dom.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_dom.rs) in WebKitGTK, and wolf-macos's [`PreviewStylesheetDomTests.swift`](../crates/wolf-macos/Tests/WolfMacOSTests/PreviewStylesheetDomTests.swift) in the app's `WKWebView`, reaching `check` through wolf-ffi. The macOS tests also run the colours fixture with no colour on the root in both the light and the dark colour scheme, so `check` judges both of the theme's palettes. `markdown_render.rs` checks the declared values.

The [active range](#active-range)'s tests run its page logic in the same web views. For a fixture of `crates/wolf-core/tests/testdata/active-range/`, `scenario_script` in [`active_range_metrics.rs`](../crates/wolf-core/src/markdown/active_range_metrics.rs) composes one script that installs `ACTIVE_RANGE_SCRIPT`, runs the fixture's steps and reads the page after each, and `check` there judges the readings against the section's rules, each violation naming its subsection.

It judges the units each step hides, whether each word its fixture watches shows, the slot, its height and the grid below a presented one, the rows, their runs and the cursor against the presentation, which rows a presentation of one changed row touched, the cell and the grid `metrics()` answers at every reading, and the scroll each step leaves, with the scroll a presentation's commands leave. It also judges the box `cell()` answers for the first cell of each run and for a row the page did not draw, and `metrics()` during and after a step that makes the code face's load fail.

It judges each entry of `view()`'s `shows`, and its `grown` against how far the first unit below the slot moved since the latest reading with no slot.

At every reading it judges the ranges `CSS.highlights` holds against those the latest paint step's string paints by [Painting](#painting), each by its unit, its text against the fixture's and its set's priority, and that each lies on the body's nodes. After a paint step it judges that no node of the body changed and that every unit's box stands where it stood.

wolf-gnome's [`preview_active_range.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_active_range.rs) and wolf-macos's [`PreviewActiveRangeDomTests.swift`](../crates/wolf-macos/Tests/WolfMacOSTests/PreviewActiveRangeDomTests.swift) run every such fixture on a capped root, and `cell.markdown` on a full-width root too. The stylesheet's DOM tests measure each of their pages with the page logic installed and nothing active.

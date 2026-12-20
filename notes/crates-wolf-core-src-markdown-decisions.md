# wolf-core/src/markdown decisions

Last verified at commit `673b149116aa9ede8b1ef2fe3ba575f2af837a55`.

The rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md). The [stylesheet spec](../specs/markdown-stylesheet.md) owns the vertical arithmetic, and the module's own decisions are in [wolf-core's `src/` decisions](crates-wolf-core-src-decisions.md).

## The marker rule

The zero leading of `.wolf-src` is needed twice over. The body sets `line-height` as a length, so a marker that inherited it would get a hard 24px line box. A marker also sits between two characters of a paragraph, heading, list item or link, where an inherited strut would grow that line.

The rule is `visibility: hidden` because a hidden element still generates a box and reports a real `getBoundingClientRect()`, which is what the macOS cursor-follow resolver measures. A `display: none` marker reports zeros and silently collapses every anchor to the top of the document.

## The math stylesheet

`math.css` departs from upstream's `styles.css` in these ways, and a re-sync that drops one breaks the math:

- Upstream's `@font-face` rules go, because their relative `url('font/…')` paths cannot resolve inside an inlined document. `markdown.rs` supplies the face as a data URI instead.
- Every `m|…` selector is plain element form, without the `@namespace m` prefix, because the math DOM pulldown-latex emits is un-namespaced as WebKit sees it.
- A `math, math *` family pin comes last, so math resolves to the bundled face rather than a host-installed one.
- `mo.mop-negated`'s slash is `currentColor` where upstream's is black, so it shows on a dark page.

## The font sidecars

Every face is embedded as a base64 `data:` URI rather than linked, so the document depends on no host-installed font and no external request. The base64 is a committed sidecar folded in at compile time, so there is no runtime encoding and no base64 crate in the dependency tree.

A sidecar is one line with no trailing newline because `include_str!` copies it verbatim into a CSS `url('…')` string, where a newline breaks the data URI. The committed raw woff2 is what makes the sidecar reproducible, and what lets its bytes be checked against upstream.

Latin Modern Math is pulldown-latex's `font/latinmodern-math.woff2`, and the text faces' sources are under [The text faces](#the-text-faces).

## The text faces

The person chose Adobe's Source superfamily for the preview's text, for legibility and so that body, headings and code share one design. Each face is its release's TrueType-flavoured variable WOFF2, vendored whole: the head carries about 1.67 MB of their base64, loaded once per page, since typing swaps only the body ([The pushed body](wolf-core/preview.md#the-pushed-body)). Subsetting them is the person's call.

| File                            | Release                                       | Archive and its sha256                                                                                                     | Path in the archive                                                  |
| ------------------------------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `source-serif-4-roman.woff2`    | Source Serif 4 `4.005R`                       | `source-serif-4.005_WOFF2.zip`, `af10e80dcd2296748b04cb9917db9f7ba0ae65101165fd2f0c16b9812d9abd28`                         | `source-serif-4.005_WOFF2/VAR/SourceSerif4Variable-Roman.ttf.woff2`  |
| `source-serif-4-italic.woff2`   | Source Serif 4 `4.005R`                       | the same                                                                                                                   | `source-serif-4.005_WOFF2/VAR/SourceSerif4Variable-Italic.ttf.woff2` |
| `source-sans-3-upright.woff2`   | Source Sans 3 `3.052R`                        | `WOFF2-source-sans-3.052R.zip`, `d7f6724027fe5ca0bab44d6121284f1fa8f66dec5f2864aa969aed347041ac95`                         | `WOFF2/VF/SourceSans3VF-Upright.ttf.woff2`                           |
| `source-sans-3-italic.woff2`    | Source Sans 3 `3.052R`                        | the same                                                                                                                   | `WOFF2/VF/SourceSans3VF-Italic.ttf.woff2`                            |
| `source-code-pro-upright.woff2` | Source Code Pro `2.042R-u/1.062R-i/1.026R-vf` | `WOFF2-source-code-pro-2.042R-u_1.062R-i_1.026Rvf.zip`, `2184c1f2bac48f4f7d952b0147dc0e48069fd1fb4a8c31b869b708efc978d365` | `WOFF2/VF/SourceCodeVF-Upright.ttf.woff2`                            |
| `source-code-pro-italic.woff2`  | Source Code Pro `2.042R-u/1.062R-i/1.026R-vf` | the same                                                                                                                   | `WOFF2/VF/SourceCodeVF-Italic.ttf.woff2`                             |

Each family's licence is the `LICENSE.md` at its release's tag in the same repository, which the family's row in `licenses.rs` records with its sha256.

Source Serif 4 has no asterism and no fleuron: `fc-query` on `source-serif-4-roman.woff2` lists neither `⁂` nor `☙`, nothing of the Ornamental Dingbats block, and of the Dingbats block only `✓` and `❒`. So the bundled face draws a scene marker of `§`, `#`, `*`, `✓` or `❒`, or a dinkus of asterisks, and the host's fallback face draws the rest.

## The paragraph classes

The [paragraph rule](../specs/markdown-stylesheet.md#paragraphs) says why no selector over the markers can apply it. A sibling-selector list such as `p + .wolf-src + p` covers marker runs up to its longest entry, and a hard-wrapped paragraph, as Neovim's `gq` writes one, is preceded by a longer run and escapes the rule.

The [scene breaks](../specs/markdown-stylesheet.md#scene-breaks) need the renderer for a second reason: a scene marker is known by its text, and a scene end by whether text follows its last breaks, and no selector reads text. The person chose to keep standard Markdown, so a bare `* * *` stays a thematic break, a marker is written escaped, and nothing rewrites the source before the parse.

`markdown.rs` therefore decides the classes from a parse of its own, before the markers exist, so no marker inside a paragraph changes its kind. A scene marker is spaced by the paragraph margins rather than by a top margin of its own, which would grow the space after a rule or a table, whose bottom margins are under a line. Where `ParagraphClasser` sits in the render pipeline, and why, is in `render_body`'s doc.

The person chose one blank line between a scene end and a scene marker after it, the breaks' own. The scene end takes `wolf-precedes-p` for it rather than a class and a rule of its own, since that class's rule is the bottom margin alone. The person also chose that an HTML block of comments alone is no block, so a note left in the source, which the page does not show, moves no paragraph.

## The page colours

Every page of a theme shares the head `preview_head` builds once, which is what lets a front-end swap a pushed body into a page it loaded, so a colour in the head would need a head per colorscheme. A page's root style is its pane's own, and each front-end already sends it again when it changes, so the colours ride there and a colorscheme change restyles an open page without reloading it.

Each colour is a custom property the theme reads, never a declaration on the root itself. The body's background paints the whole canvas, the root's padding included, because no stylesheet sets one on the root ([Edge rules](../specs/markdown-stylesheet.md#edge-rules)), so a root background would show only where the body's does not reach. Each palette names its colours `--wolf-theme-*`, and the light block re-declares only those tokens, so one declaration per element holds its fallback for both palettes.

Core resolves the fallback chains, not `init.lua`, because every chain ends at `Normal`, and the `Normal` the grid paints is the one to match. For a `Normal` with no colours, `nvim_get_hl` reads an empty group, while Neovim's default colours report a fallback: black under `background=dark` and white under `light`, measured on the pinned Neovim. So the palette's own colours show only before Neovim's first report.

`OrlandoCodeBlock` leads the code backgrounds' chains, a choice of the person's, so that code in the preview matches the fenced blocks the editor paints. A link in `Normal`'s foreground is underlined so it stays distinct from the text around it. `color-scheme` is declared on `html`, whose inline style carries `--wolf-color-scheme`, and it is inherited, so the body follows the root's value.

## The unit tags

A unit is never wrapped in an element of its own, because `base.css` is full of child selectors, `blockquote > :last-child`, `li > ul` and the [edge rules](../specs/markdown-stylesheet.md#edge-rules) among them, and a wrapper would put itself between a parent and the block it selects. Where a leaf has an element, the tag is an attribute on it, which adds no node, so there is nothing new to lay out or measure.

A raw-markup block takes comments rather than spans. Its markup is the author's, so it has no tag to take an attribute, and spans around it would sit between two blocks at the body's level. An end span after a block quote's last block would also take `blockquote > :last-child` from that block's last element. A comment is no element: no selector sees it, it lays out no box, and it may be any parent's last child.

A table takes the attribute because a span between `<tbody>` and `<tr>` is foster-parented out of the table, so a span fits only inside a cell. pulldown-cmark writes `<table>` with no attribute and keeps the column alignments as writer state, so the renderer writes the table's start tag and each cell's itself.

A unit span carries no `id`. A unit whose leaves share a line has several tags, so an id keyed by the unit would repeat, and an id per tag would name nothing a script can derive from `F-L`. `[data-wolf-unit="F-L"]` finds every element and start span of a unit, and a span with no `id`, `data-line` or `data-col` is never what a lookup of a `wl-` marker returns.

The table and the tags come from one classification of the source's events, `LeafWalk::step`, because if the page and the unit window disagreed by a line, that line would be shown twice or not at all.

Measured in an offscreen `WKWebView` with `base.css` inlined, every pair of pages, one as the renderer wrote it untagged and one with the tags, laid out every element and text node at the same rect: tight lists with nested lists, task and empty items, raw blocks first, last and between blocks in a block quote, a loose item and the body, and the tagged `hr`, `table`, `pre` and headings. An end span as a block quote's last child also moved nothing, because the margin collapses through it, so the case against it is the selector alone.

WebKitGTK was not probed this way: the stylesheet DOM fixtures, which hold tight lists, comment-only HTML blocks, tables and rules, check it at the gate.

## Literal px values

`line-height` is a length because a unitless 1.5 re-multiplies against each descendant's own font size, so inline `code`, `small` and superscripts would each declare a different line box; a length inherits as the computed 24px. The cost is that an element wanting other leading must declare it, as `h1`, `h2` and inline `code` do. A length equalizes only the declared value: inline `code` still needs its zero leading, for the reason [Inline code leading](../specs/markdown-stylesheet.md#inline-code-leading) gives.

Values are literal px, not `calc()` over `--wolf-baseline`, because the grid sweep can check that `48px` is a multiple of 24 but could only string-match a `calc()` expression. The compensated 23, 12 and 11 values are not clean multiples anyway, so wrapping them would hide the compensation. They are not `rem`, because `rem` resolves against a root font size this document never sets, so a minimum-font-size preference or OS text scaling could silently detune the grid.

## The edge selectors

The [edge rules](../specs/markdown-stylesheet.md#edge-rules) look simplifiable and are not. Each lives in its own rule, so an engine lacking the Selectors 4 forms it uses drops that rule alone rather than the whole selector list. Each is unbounded in the length of the anchor run it skips.

Each is a `body.wolf-markdown > *` child selector, so an anchor placed inside a block is a descendant and can never match one. Leading and trailing anchor runs come only from column-zero markers and from markers flushed at a block boundary.

No fix comes from the `.wolf-src` side: `:first-child` is structural, so nothing done to the anchor helps. The licence notices stay out of the body for the same reason ([Notices in the head](wolf-core/preview.md#notices-in-the-head)).

## Checking the stylesheet from the DOM

Screenshot smokes that count pixels of a colour per row test the stylesheet only indirectly: a face or theme change moves their counts with no rule broken, and every reading they quote has to be measured again. A page reports its own layout, through `getBoundingClientRect()`, `getComputedStyle()` and its `FontFaceSet`, so `MEASURE_SCRIPT` reads the boxes, styles and faces the rules constrain, and `check` compares them with what the rules say. `check` is pure and in wolf-core so that the rules are written once, for both front-ends, and its own tests can feed it hand-built metrics.

What a rule needs to know about the source, such as which paragraph is indented, tight or centred, is data in the fixture, since deriving it in the checker would re-implement `markdown.rs`'s [paragraph classes](#the-paragraph-classes). The data sits in a comment-only HTML block, which the renderer treats as no block, so it moves nothing on the page it describes. It also lists the tags of the page's top-level blocks, which `check` compares before any rule, since a page with an empty body, an extra wrapper or a missing block may break no rule.

The script runs through each front-end's call-async API, `call_async_javascript_function` on GNOME and `callAsyncJavaScript` on macOS, because it awaits `document.fonts.ready`, a promise `evaluate_javascript` cannot await. The page's `script-src 'none'` does not block a script the app injects: measured on WebKitGTK 2.54.1, the call returned its JSON under that policy.

Positions are compared to within `TOLERANCE_PX`, below WebKit's 1/64 px layout unit, because a grown line shifts every block below it by a fraction. Measured on WebKitGTK 2.54.1, every block of a conforming page read a whole multiple of 24px from the body's top, and with `line-height: 24px` on inline code a one-line paragraph with code read 25px tall and the blocks below it shifted by half pixels.

## Face loading

A face counts as loaded only when its `FontFaceSet` entry's `status` reads `loaded` and `document.fonts.check()` agrees, because `check()` alone proves nothing. Measured on WebKitGTK 2.54.1, it answered true for a family no rule declares, for the italic of a family with only a normal face, with Source Serif 4's italic `@font-face` removed, and with Source Code Pro's italic given a corrupt payload, whose `status` read `error`.

Which faces a page uses is read from the computed styles of the elements holding text of their own, because on WebKitGTK 2.54.1 every `data:` face read `loaded` once `document.fonts.ready` settled, unused ones included. That a glyph is drawn from a loaded face is inferred from the font stack, not measured.

## One page logic

`ACTIVE_RANGE_SCRIPT` is one source in core, as `MEASURE_SCRIPT` is, so the two front-ends' pages cannot disagree on what an active range hides or where its slot stands, and the [check](#checking-the-active-range) judges the script a pane runs rather than a copy of it. Page script is off in both web views ([Preview trust](../specs/preview-trust.md)), so a front-end evaluates the source in its page as it evaluates its own page functions.

The script defines `window.__wolfInPlace` only when the page has none, and installing it touches no node, so a test can install it before `MEASURE_SCRIPT` and measure a page on which nothing is active.

## Hiding in place

A unit's nodes are hidden where they stand rather than wrapped or removed, for the reason [The unit tags](#the-unit-tags) gives against a wrapper: `base.css`'s child selectors select a block by its parent. A holder takes the place of the nodes it holds, inside the same parent, and like an element with `display: none` it lays out no box. Release moves each node back and restores each element's whole `style` attribute, an absent one included, so a page after `deactivate()` is the page before.

A list item is never hidden, because hiding it would hide its nested lists, which stay rendered, and because CSS's `list-item` counter counts only an item that lays out a box, so a hidden item of an ordered list would renumber the items after it (CSS Lists 3, unmeasured here). Its bullet goes by `list-style-type: none`. Measured in an offscreen `WKWebView`, an empty `li` read 24 px tall, and 0 with `list-style-type: none`, which is why that is an empty item's whole hiding.

The slot goes before the first tag of the range's first unit, never after a run's start span: a `Range` from after a start span to before its end span holds whatever stands between them, a slot too, and that `Range` is how the check reads whether a run is displayed.

A holder stops before the first node that is or holds another unit's tag, because markup that leaves an element open moves a unit's end tag off its start tag's level, and a holder that ran to the end of the parent would take every later block of the document with it.

Measured in an offscreen `WKWebView`, a `<details>` opened in one raw-markup block and closed in a later one put the first block's closing comment inside the `details`, after its `summary` and before the units it holds. An unclosed inline `<span>` in a tight item put that item's end span and its nested list inside the author's `span`, and left the item's sibling untouched. The fixture [`unbalanced.markdown`](../crates/wolf-core/tests/testdata/active-range/unbalanced.markdown) holds both.

## The scroll hold

WebKit anchors scroll, so a change of the page above the viewport moves `scrollY` with no scroll call. Measured in an offscreen `WKWebView`, at `scrollY` 1500, growing a paragraph above the viewport from 24 to 300 px read 1776 in the same task, and hiding the block at the viewport's top behind a 200 px `div` moved 1510 to 1662.

WebKitGTK anchors too: with the hold removed, the scrolling fixture's retarget from a range above the viewport read `scrollY` 4 px off on both front-ends. So each change scrolls back to the position it read before it, or [Page rules](../specs/markdown-stylesheet.md#page-rules) fails on a retarget.

A swap that leaves the page shorter than its scroll position clamps the scroll at the next read, and the clamp outlives the page growing back. Measured in an offscreen 800 by 600 `WKWebView`, a 4000 px page scrolled to 3400 read 2400 after a 1000 px block was removed, and still 2400 once the block was back; with no read in between, it read 3400.

WebKitGTK clamps too: with the position read after the swap, the `swap` fixture read 799 where it wants 1056 under `cage`, as it read 880 where it wants 1137 in WebKit. A body swapped in without its slot can be that short, so `reapply` takes the position its caller read before the swap, and reads `scrollY` only when given no number.

`scrollY` drops a fraction: in the same `WKWebView`, `scrollTo(0, 100.5)` read 100, and so did `documentElement.scrollTop`, `pageYOffset` and `visualViewport.pageTop`. The root's box top read −100 too, and an anchoring adjustment by 20.25 px or by 7.5 px read whole in `scrollY` and in the root's top alike. The hold compares the root element's offset, read from its box, with the position to hold. Why every scroll is a whole-pixel `scrollTo` is the spec's.

A top is read against the root's box, which no front-end gives a vertical margin. A left edge is the client rect's plus `scrollX`, never one read against the root's box, because a capped page's root has auto side margins: [`root_style`](../crates/wolf-gnome/src/preview/preview_width.rs) in wolf-gnome, and `PreviewWidthSeam.rootStyle` on macOS. Measured in an offscreen `WKWebView` 960 px wide, a 760 px root's box sat 100 px right of the document's left edge, so a left edge read against it came out 100 px short.

## The slot colour

A slot with no background shows its container's, such as a block quote's, so the theme paints it in the body's colour. That is a rule of the theme rather than a colour the script reads and sets inline, because the colours ride the root style ([The page colours](#the-page-colours)), and a colour read once would go stale when a colorscheme change restyles the page.

## Every row each time

A presentation carries every row of its range the grid holds, though the grid frame's `row_versions` could say which changed. A delta would need a contract for which presentation it follows, and a page that missed one would draw a stale row until the next change to it. The page already keeps what it drew, so it compares each row with the row it drew and writes only what differs, and a presentation holds no more rows than the window's grid, which `metrics()` sizes to the viewport and its overscan.

## Pinned runs

The page's character advance is its own, not the host's cell: the presentation prototype's page measured about 7.8 px a character against the Linux host's 8.0 px cell ([Presentation](edit-in-place-plan.md#presentation)), so text left to flow drifted off its cells along a row. Each run therefore sits at its column times the page's cell width and is as wide as its cells, so nothing a run draws moves the run after it.

A glyph the code face lacks is drawn from a fallback face, at that face's advance. Core cannot know which glyphs a face covers: a CoreText probe of `source-code-pro-upright.woff2` found no glyph for `ა` (U+10D0), `漢`, `☃`, `ก`, `א`, braille or emoji, and found glyphs for `╭`, `█`, U+E0B0, `→`, Cyrillic and Greek. So every grapheme that is not printable ASCII is a run of its own, pinned to its column, and a wide character's run covers its empty second cell.

## The page's cell

The rows are drawn in the page, in the page's code face, so the cell is the page's: its width is that face's advance as the page measures it, and its height the baseline grid's unit, so a slot of whole rows keeps every block below it on the grid. A front-end's native cell would place runs at the native face's advance, off the page's glyphs, and a native line height would take the blocks below the slot off the grid.

So width flows from the page to Neovim: a front-end sizes the pane's grid from `metrics()`, in the page's cells. The overscan rows are core's `OVERSCAN_ROWS`, which `ACTIVE_RANGE_SCRIPT` writes into its source through `concat!` and a macro, so the script and the check that judges `metrics()` read one value. It is declared inside the script's function, because a second evaluation in one realm would redeclare a top-level `const`.

## Measuring the cell

The code face loads lazily in WebKit. Measured with an offscreen `WKWebView`, a page whose `@font-face` "Source Code Pro" was a `data:` woff2 that nothing used read `unloaded` after `document.fonts.ready`. A `pre > code` probe then measured 8.654 px, a fallback face, and after `await document.fonts.ready` it measured 8.40000732 px, where CoreText gives the face 8.4 px at 14 px.

So `metrics()` answers `null` while a `normal` face of the probe's first family reads `unloaded` or `loading`, or reads `error` while `document.fonts.status` reads `loading`, and measuring starts its load. A face whose load failed has settled, since a `null` for good would leave a pane no grid size, and the engine then draws the rows in a fallback face, which the probe measures.

`error` alone is no failure: WebKit's `FontFace::status()` reads it for `CSSFontFace::Status::TimedOut`, the end of a face's block period, while its load goes on, and `font-display: swap`, which `TEXT_FONT_FACES` gives every text face, makes that period zero. So the code face reads `error` from the moment its load starts until it loads. Such a face keeps `CSSFontFaceSet`'s count of active loads above zero, which only a success or a failure lowers, so the set reads `loading` until it ends.

Measured in an offscreen `WKWebView`, a `swap` face read `error` with the set `loading` while its load was in progress, and a failed one read `error` with the set `loaded` after `document.fonts.ready`. A face's own `load()` promise is no signal: after `document.fonts.ready`, most failed faces' rejection handlers had not yet run. Counting every `error` as settled let a pane's grid take the fallback face's cell, 93 columns where the page answered 96.

The probe is a `pre > code` holding a hundred characters, so the width is a code block's advance to a hundredth, and its computed face and size are the rows', so the script never names a face. It is out of flow and under a `.wolf-src` holder, whose zero size extends nothing and which both [edge rules](#the-edge-selectors) pass over, and it is removed in the same call. Measured in the same view, `documentElement.scrollHeight` read 600 with the probe and without it.

## A cell's box

`cell()` answers in the viewport's coordinates because a front-end places a native widget over its web view, whose origin is the viewport's, so it adds that origin alone. The document's coordinates would need the page's scroll too, which reaches a front-end only by a later report.

The box is where `draw()` pins the cell's run, in the cell it last drew with, whatever glyph is there. A row the page did not draw has nothing to anchor to, so it answers `null`.

## Checking the active range

`active_range_metrics` follows [Checking the stylesheet from the DOM](#checking-the-stylesheet-from-the-dom): a script reads the page after each step, and `check`, pure and in core, judges the readings once for both front-ends. Because `scrollY` drops a fraction, a whole `scrollY` cannot fail in WebKit, so the scenario wraps every scroll API before it installs the logic and records each call, and `check` judges the calls: only that record shows a fractional or `scrollBy` scroll.

The steps run in one script, and every step but `scroll` and `fail-face` runs and is read in one task, so no other task runs between a change and its reading, as none may run between a swap and its `reapply`. Measured in the macOS tests' offscreen window, `requestAnimationFrame` never ran within 2 s and `scrollTo` fired no `scroll` event within 100 ms, so no step awaits a frame and a `scroll` step waits on a timer. A `scroll` event does reach the page under `cage` within that wait, so only the GNOME test can show the effect of a scroll listener.

Each front-end's viewport has its own height, so a step that is meant to place its slot below the viewport may not on another. A step's premise says where its slot lies before the step, and `check` judges it, so a viewport that does not set up the case fails rather than passing the step unjudged.

A present step's reading holds the records of a `MutationObserver` that stood on the slot before the call, so the check sees which rows a presentation of one changed row rewrote. That shows a rewrite even when it leaves the page alike: measured in an offscreen `WKWebView`, a style write of the same value made no record, and a changed one made one `attributes` record.

The reading measures every position against the corner of the root's margin box, from the root's box and its used margins, never with the logic's origin, so the check compares `slot()` with the slot's box in the document rather than in a frame the two share. `getComputedStyle` reads an `auto` margin as its used length: 100 px for the 760 px root in a 960 px `WKWebView` ([The scroll hold](#the-scroll-hold)).

A `present()` whose range the body lacks places no slot, and it drops the rows it drew, because a later `reapply()` would otherwise put the rows of an earlier presentation in the slot it places. Every front-end presents after swapping to the body a frame names, and a fixture's `swap` brings back its own pushed body, so no other step leaves the page lacking a range. The `cut` step removes a unit's elements from the page so a fixture can present a range the page lacks.

Every reading asks `cell()` for the first cell of each run of the latest presentation composed, and for the row below its last, and records the document's origin. The check moves each answer into the document's coordinates and compares it with the run element's box, cut to that cell. A step that leaves no presentation drawn, such as an `activate`, asks the same cells and wants `null`.

The `fail-face` step's face has `font-display: swap`, as the page's own faces do. The step asks `metrics()` again in the task that started the load, where its premise is a face reading `error` with `document.fonts.status` reading `loading`, and the check wants `null` there. After `document.fonts.ready` the premise is a face reading `error`, and the check wants the cell.

## Accepted residuals

A table followed by a block whose `margin-top` exceeds 23px collapses against it and re-exposes that 1px, a constant error that does not accumulate. Images and display MathML have intrinsic heights that no CSS-only rule can snap to the grid, and no JavaScript re-snapping runs in the document. `check` does not excuse the table residual, so no stylesheet fixture puts such a block after a table.

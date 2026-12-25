# Markdown preview stylesheet

This spec owns the preview's themes, `PreviewTheme`'s Traditional, Modern and Manuscript. Traditional is [`base.css`](../crates/wolf-core/src/markdown/base.css), with the faces, the baseline grid, the paragraph rule and the scene breaks, how borders are compensated, the leading of inline code and the first- and last-block edge rules, and the colours of [`themes/default.css`](../crates/wolf-core/src/markdown/themes/default.css), which come from Neovim.

Every section from [Faces](#faces) to [Colours](#colours) states Traditional's rules. [Modern](#modern) and [Manuscript](#manuscript) state only where each differs from it, in [`themes/modern.css`](../crates/wolf-core/src/markdown/themes/modern.css) and [`themes/manuscript.css`](../crates/wolf-core/src/markdown/themes/manuscript.css), which their heads carry after Traditional's sheets.

A difference between this file and any of the stylesheets is a bug in one of the two. The file-level decisions, including why the values are literal px and which residuals are accepted, are in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions.md).

## No markup

Never write an element name in angle brackets anywhere in an embedded stylesheet, comments included. Every byte ships verbatim into the rendered document's style block, ahead of the real body tag, and consumers scan that HTML for the first match of a fixed needle: the integration tests. A comment that mentions a tag corrupts each silently, so name elements in prose ("the code element", "p", "li").

`embedded_stylesheets_carry_no_markup_like_text` in `markdown.rs` enforces this over every embedded sheet and explains the failure modes.

## Faces

The body is set in Source Serif 4, the headings h1 to h6 in Source Sans 3 at weight 600, and code in Source Code Pro, inline and in a code block, whose text is a code element. Each family leads a fallback stack: serif for the body, the system sans-serif stack for headings and the system monospace stack for code. The body also declares `text-wrap: pretty`, and `-webkit-font-smoothing: antialiased`, so that on macOS a face reads at the weight the grid panes paint it, which smooth no font either.

Each family is a variable font that Traditional's head inlines as an upright and an italic face, `data:font/woff2` URIs over weights 200 to 900, and Source Serif 4 keeps its optical-size axis. They are one superfamily, chosen for legibility. Each file's source is in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions.md).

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

Two things between blocks are not blocks, here or in [Scene breaks](#scene-breaks): the position markers, and an HTML block that holds nothing but HTML comments and whitespace, such as `<!-- a note -->` on a line of its own. So the blocks either side of such a comment are classed as if it were not there. An HTML block with anything else in it, such as a tag after the comment, is a block, and a comment inside a paragraph is raw HTML in it, which makes it a regular paragraph.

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

## Colours

Every colour the theme declares is the live Neovim colorscheme's, so a preview matches the editor beside it. Each takes the first group of its chain below that sets the channel, and every chain ends at a `Normal` channel, so a colorscheme defines the whole page. Core resolves the chains in one place, `Snapshot::preview_colours` in [`render.rs`](../crates/wolf-core/src/render.rs), from the groups [`wolf_theme`](init-lua-contract.md#wolf_setup_theme_trackingchan) reports and the `Normal` colours the grid fills with.

| Colour                          | Chain                                                                    | Custom property    |
| ------------------------------- | ------------------------------------------------------------------------ | ------------------ |
| Body text                       | `Normal` fg                                                              | `--wolf-normal-fg` |
| Page background                 | `Normal` bg                                                              | `--wolf-normal-bg` |
| Heading level N, 1 to 6         | `@markup.heading.N.markdown` fg, `Normal` fg                             | `--wolf-hN`        |
| Link text                       | `@markup.link.label.markdown_inline` fg, `Normal` fg                     | `--wolf-link`      |
| Inline code text                | `@markup.raw.markdown_inline` fg, `Normal` fg                            | `--wolf-code-fg`   |
| Inline code background          | `@markup.raw.markdown_inline` bg, then the code block background's chain | `--wolf-code-bg`   |
| Code block background           | `OrlandoCodeBlock` bg, `@markup.raw.block.markdown` bg, `Normal` bg      | `--wolf-pre-bg`    |
| Block quote text                | `@markup.quote.markdown` fg, `Normal` fg                                 | `--wolf-quote`     |
| Table cell borders and the rule | `WinSeparator` fg, `Normal` fg                                           | `--wolf-rule`      |
| Table header background         | `StatusLine` bg, `Normal` bg                                             | `--wolf-th-bg`     |

A group is read as Neovim's highlighter reads a capture: through its links, and a treesitter group by the most specific name the colorscheme defines, so `@markup.quote.markdown` falls back to `@markup.quote`. `OrlandoCodeBlock` is the group the vendored orlando plugin paints a fenced block's background in, so code in the preview matches code in the editor, and orlando links it to `CursorLine` when a colorscheme leaves it unset.

Every link the page renders, inline, reference or autolink, takes the face the editor paints a link's label in, `@markup.link.label.markdown_inline`, read as the other groups are. Its colour is the Link text row's. Its background is the group's bg, carried as `--wolf-link-bg`, and `transparent` when the group sets none. A group that sets `reverse` swaps the two over `Normal`'s, as the grid paints it: the link's text takes the group's bg, else `Normal` bg, and its background the group's fg, else `Normal` fg.

The group's `bold` declares `--wolf-link-font-weight` as `bold`, weight 700, which every theme's faces carry, and its `italic` declares `--wolf-link-font-style` as `italic`. Without `bold` or `italic` its property is not declared, so the link keeps the weight or the style its theme gives it, as in a heading. No other attribute `nvim_get_hl` reports, such as `standout` or `overline`, reaches a link.

A link is always underlined, and hovering it changes nothing about its look, since no theme has a rule for a link under the pointer. `--wolf-link-decoration-style` is `wavy` for the group's `undercurl`, `double`, `dotted` or `dashed` for `underdouble`, `underdotted` or `underdashed`, and `solid` otherwise. `--wolf-link-decoration-line` is `underline`, or `underline line-through` when the group sets `strikethrough`, and `--wolf-link-decoration-color` is the group's `sp`, else the link's text colour. Before Neovim's first report the underline is solid and in the link's palette colour.

The page's `color-scheme`, which colours its scrollbars, is Neovim's `background`, carried as `--wolf-color-scheme`.

Each front-end puts the properties, as `preview_colour_properties` in [`markdown.rs`](../crates/wolf-core/src/markdown.rs) writes them, on the page's root element in the root style it sends, never in the head every page shares. It sends the style again by script on a change, so a `:colorscheme` restyles an open page without reloading it. The theme reads each colour property with its palette's own colour as the fallback: a dark palette and a `prefers-color-scheme: light` one, which a page shows only before Neovim's first report.

## Modern

Modern is Traditional with its body text set as its headings are, in Source Sans 3 and the system sans-serif stack, and with no first-line indent on any paragraph. Every paragraph is followed by one line of space, B, two regular paragraphs included, so `wolf-precedes-p` takes the bottom margin of a scene end alone: a scene end's blank line is its line of space, as [Scene breaks](#scene-breaks) has it. A scene end therefore reads as the end of any paragraph, and a scene marker is what shows a break.

Modern's head inlines Source Sans 3 and Source Code Pro, and not Source Serif 4, which no element of Modern is set in.

## Manuscript

Manuscript sets every element but MathML, which keeps the Latin Modern Math face every theme's head inlines, in iA Writer Mono S, the editor's default face, at the editor's font size, so that its text falls on the editor's character grid, and B is the editor's cell height. Its head inlines the face's four static files, Regular, Italic, Bold and Bold Italic, as `data:font/woff2` URIs at weights 400 and 700, upright and italic, and no other text face. Each file's source is in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions.md#the-text-faces).

Core cannot measure the editor's cells, so Manuscript reads them from custom properties on the page's root element, as every theme reads the [colours](#colours). Each is a px length, and its default applies while the root carries none:

| Custom property             | The editor's   | Default |
| --------------------------- | -------------- | ------- |
| `--wolf-editor-font-size`   | font size      | 14px    |
| `--wolf-editor-cell-height` | cell height, B | 25px    |

The defaults are the macOS editor's own, iA Writer Mono S at 14pt with a line height of 180%. Manuscript declares `--wolf-baseline` as the cell height, and every vertical value it sets is that token or a `calc()` over it.

Headings are body size at weight 700, told apart by weight and by their colours, and keep a line above and below each. Every vertical margin, padding and border-box height but a table's is a whole number of lines: a paragraph, a list, a quote and a code block have B below them, a code block has B of padding above and below its text, and the rule is a box of B with B above it. Paragraphs and scene breaks follow [Paragraphs](#paragraphs) and [Scene breaks](#scene-breaks) with Manuscript's B, and a centred line, such as a scene marker, may fall off the grid's columns but stays on its lines.

Every horizontal inset is whole cells, written in `ch`: the first-line indent is the `--wolf-indent` token, 4ch, a quote is inset by the same token either side, a list 4ch and a code block 2ch. Inline code takes no padding, which would move the text after it off the columns, and code blocks are told apart by their background alone.

A table row is one line: each cell's line height is B less 1px, which leaves the row's shared border its pixel, so a table of N rows is NB + 1 tall, and its bottom margin of B less 1px puts the block after it back on the grid. Images and display math have intrinsic heights, which no rule here can snap to the grid and the page, which runs no script, cannot correct, so they may fall off it; the margins after one are whole lines, so the text after it keeps the grid's pitch from its bottom.

## Tests

The stylesheet's tests are the DOM tests. `MEASURE_SCRIPT` in [`dom_metrics.rs`](../crates/wolf-core/src/markdown/dom_metrics.rs) reads a loaded preview page's laid-out blocks, their computed styles, its faces, the width of a cell of its body face and its elements' colours, and `check` there judges that reading against this spec's rules for a fixture of `crates/wolf-core/tests/testdata/stylesheet/`, in the theme the fixture names, each violation naming its section here.

Each fixture declares the top-level blocks its page renders, and `check` judges no page whose blocks differ, so an empty body or an extra wrapper fails though it may break no rule. A Manuscript page is judged against the editor's cells its root carries, or the defaults when it carries none, and both front-ends run the Manuscript fixture with no cell on the root and again with cells of its own on it.

Each front-end runs every fixture in its own preview web view, in the fixture's theme: wolf-gnome's [`preview_dom.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_dom.rs) in WebKitGTK, and wolf-macos's [`PreviewStylesheetDomTests.swift`](../crates/wolf-macos/Tests/WolfMacOSTests/PreviewStylesheetDomTests.swift) in the app's `WKWebView`, reaching `check` through wolf-ffi. `markdown_render.rs` checks the declared values.

The macOS tests put the fixture's theme's style, as `wolf_ffi_dom_fixture_style` answers it, into the page the app loaded before they measure it. They also run the colours fixture with no colour on the root in both the light and the dark colour scheme, so `check` judges both of the theme's palettes.

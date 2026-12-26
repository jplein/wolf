# Markdown preview stylesheet

This spec owns the preview's themes, `PreviewTheme`'s Traditional, Modern and Manuscript. Traditional is [`base.css`](../crates/wolf-core/src/markdown/base.css), with the faces, the baseline grid, the paragraph rule and the scene breaks, how borders are compensated, the leading of inline code and of superscripts, where a footnote's label stands, the first- and last-block edge rules and what a rule may cost a [swap](#selector-cost), and the colours of [`themes/default.css`](../crates/wolf-core/src/markdown/themes/default.css), which come from Neovim.

It also owns the [unit tags](#unit-tags) and the [parts](#parts) of a page.

The page logic of an edit pane that edits in place, core's `ACTIVE_RANGE_SCRIPT`, which shows the active range as raw source and paints ranges of the source on the rendered text, is specified in [Edit-in-place page](edit-in-place-page.md).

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

Two things between blocks are not blocks, here or in [Scene breaks](#scene-breaks): the marks Wolf adds, its position markers, its [unit tags](#unit-tags), the span that declares [their key](#the-key) and the tags of its [parts](#parts), and an HTML block that holds nothing but HTML comments and whitespace, such as `<!-- a note -->` on a line of its own. So the blocks either side of such a comment are classed as if it were not there, and the top-level blocks are siblings whichever parts hold them.

An HTML block with anything else in it, such as a tag after the comment, is a block, and a comment inside a paragraph is raw HTML in it, which makes it a regular paragraph.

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

## Superscript leading

A superscript or a subscript costs the grid through where `vertical-align` puts its box. Without the rules below, a `sup` computes `vertical-align: super` and keeps the inherited 24px line-height around the baseline that shift raises, so its line box grows, and every later block shifts with it.

From the repository root this printed each paragraph's height and the reference's `vertical-align` and `line-height`, with the rules and then with them deleted from the page, the second paragraph the reference's: `[[24,24,24,24],"4.2px","0px"]` and `[[24,29.390625,24,24],"super","24px"]` in `WKWebView`, and `[[24,24,24,24],"4.2px","0px"]` and `[[24,29.328125,24,24],"super","24px"]` in WebKitGTK.

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
printf 'One line.\n\nA reference.[^1]\n\nAnother line.\n\n[^1]: The note.\n' >"$p/fn.md"
nix develop --command tools/webview-probe.sh --markdown "$p/fn.md" \
  --js "const sup = getComputedStyle(document.querySelector('sup')); return [[...document.querySelectorAll('p')].map((p) => p.getBoundingClientRect().height), sup.verticalAlign, sup.lineHeight]" \
  --js "for (const sheet of document.styleSheets) { for (let i = sheet.cssRules.length - 1; i >= 0; i -= 1) { if (/ su[bp]$/.test(sheet.cssRules[i].selectorText ?? '')) { sheet.deleteRule(i); } } } const sup = getComputedStyle(document.querySelector('sup')); return [[...document.querySelectorAll('p')].map((p) => p.getBoundingClientRect().height), sup.verticalAlign, sup.lineHeight]"
```

`base.css` gives `sup` and `sub` `font-size: 0.75em` and `line-height: 0`, and shifts them by `vertical-align` lengths, `0.35em` up for `sup` and `0.15em` down for `sub`. With no leading the box adds nothing to its line's height at those shifts, so a line holding one is as tall as it is without one: a paragraph's, a list item's, a block quote's, a table cell's and each heading level's, as [Baseline grid](#baseline-grid) gives them. The [DOM tests](#tests) check it on both engines at a block's first line, partway through a wrapped paragraph and with two references on one line.

The shifts are bounded by the line. Outside a heading, a superscript's or subscript's box, the content area its font gives it, stays inside its own line's box, so it reaches into neither the line above nor the one below, which the [DOM tests](#tests) check in a paragraph, a list item, a definition's label and a table cell. In a heading the box can rise past its line's top, as an h3's own text's box overflows both its line's edges, and that a heading's superscript glyphs stay inside the line is a reading of their ink in `WKWebView` and in WebKitGTK that no test repeats.

A script in a table cell, a header cell's or a body cell's, is judged against its cell's line, which lies below the cell's top border and its top padding, one line height tall, as the row pitch of [Border compensation](#border-compensation) lays it out.

A reference's link keeps the link colour, and a point at its centre hits it, which the [DOM tests](#tests) check. A footnote definition's label, the `sup` before the note's blocks, stands where [Footnote labels](#footnote-labels) places it. A render keeps a `sup` or a `sub` an author writes as inline HTML, and the rules style it as they style a footnote's. A formula is MathML, whose scripts are elements such as `msup`, `msub` and `munderover`, so neither rule selects an element of it.

Do not undo it either way. Giving either element leading again, its own or the inherited 24px, grows its line, and a shift past what keeps the box inside its line reaches into the next one, which the [DOM tests](#tests) report. Why these declarations and not others, with what the rejected ones read, is in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions-superscripts.md#superscript-leading).

## Footnote labels

A footnote definition's label, the `sup` a render writes as the definition's first child, stands on the note's first line when the definition's first block is a paragraph, as a footnote's number stands in print: at the definition's left edge, then a gap of `0.31em`, then the paragraph's first word. It is smaller than the text beside it and raised as a reference's number is, its box inside its own line's box, and the paragraph's later lines start at the definition's left edge, under it.

The paragraph's first line takes no indent but the label and its gap, and the note's later blocks stand as [Paragraphs](#paragraphs) places them. So a definition whose first block is a paragraph is a line shorter than one whose label has a line of its own.

`base.css` floats the label, and its `margin-right: 0.31em`, 3.72 px at the label's 12 px, is within 0.05 px of a space's advance in Source Serif 4 at the body's 16 px on both engines. A float leaves its line nothing to lay out, and `vertical-align` does not apply to a float, so a `::before` of every label is a strut of the body's line, `font-size: 16px` and `line-height: 24px`, lowered by `4.2px`, the sup's `0.35em` at 12 px. In a float it makes one body line with the label's baseline where a reference's stands, and in a label that stays inline it is that line's own strut and moves nothing.

The renderer opens the label of a definition whose first block is a paragraph with the class `wolf-beside-p`, and `base.css` floats the label by that class, never by a selector that finds the paragraph ([Selector cost](#selector-cost)), so a long label floats whatever run of position markers it puts before its paragraph. An HTML block of nothing but comments and whitespace is no block here, as in [Paragraphs](#paragraphs).

A definition whose first block is a list, a quote, a code block, a heading, a rule, a table or raw HTML, or that holds no block, each of which a render gives, keeps its label on a line of its own above that block, one B tall.

From the repository root this printed the note's height, how far the top of the label's box lies below its paragraph's top and a reference's below its line's, and the gap from the label's box to the paragraph's text, with the rules and then with them deleted from the page: `[24,0.976,0.976,3.724]` and `[48,-23.024,0.976,-6.464]` in `WKWebView`, and `[24,1.8,1.8,3.734]` and `[48,-22.2,1.8,-6]` in WebKitGTK.

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
printf 'A reference.[^1]\n\n[^1]: The note beside its label.\n' >"$p/fn.md"
cat >"$p/read.js" <<'END'
window.read = () => {
  const note = document.querySelector('.footnote-definition');
  const label = document.createRange();
  label.selectNodeContents(note.firstElementChild);
  const text = document.createRange();
  text.selectNodeContents(note.querySelector('p'));
  const [box, line] = [label.getBoundingClientRect(), text.getClientRects()[0]];
  const top = note.querySelector('p').getBoundingClientRect().top;
  const sup = document.querySelector('p > sup').getBoundingClientRect();
  const reference = document.querySelector('p').getBoundingClientRect().top;
  const r = (v) => Math.round(v * 1000) / 1000;
  return [note.getBoundingClientRect().height, r(box.top - top), r(sup.top - reference), r(line.left - box.right)];
};
return window.read();
END
nix develop --command tools/webview-probe.sh --markdown "$p/fn.md" --js-file "$p/read.js" \
  --js "for (const sheet of document.styleSheets) { for (let i = sheet.cssRules.length - 1; i >= 0; i -= 1) { if (/footnote-definition-label/.test(sheet.cssRules[i].selectorText ?? '')) { sheet.deleteRule(i); } } } return window.read()"
```

Do not undo it either way. A float with no strut is no line tall, so the paragraph's text runs under the label, a strut not lowered sets the label below a reference's place, and a label without the class above a first paragraph, a long label's included, stands on a line of its own, each of which the [DOM tests](#tests) report. Why these declarations and not others, with what the rejected ones read, is in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions-superscripts.md#footnote-labels).

## Edge rules

The first block needs margin-top 0 and the last margin-bottom 0, because the body has no padding. An unreset 24px top margin on the opening block either collapses out through the body's top edge, since nothing blocks parent-child collapsing, and displaces the whole document 24px, or, if a leading anchor's anonymous block box blocks the collapse, sits inside the body between that box and the heading.

The displacement is positional only: no stylesheet sets a background on `html`, so the body's background paints the whole canvas. Which way it resolves is engine-dependent, because it turns on whether the anonymous box is self-collapsing, a function of its inherited 24px strut, and both outcomes defeat the flush-to-edge body.

24 is on the grid, so neither the sweep nor the grid rule's position comparisons in the [DOM tests](#tests) can see this; the edge tests of `markdown_render.rs` can, on a body with its parts taken out, and so can the DOM tests' edge rule and the grid rule's heading margins, which want 0 above an opening heading.

Each rule reaches its block through its [part](#parts), by the class `wolf-first-part` or `wolf-last-part` the renderer writes on it, never by the part's place among the body's children ([Selector cost](#selector-cost)). The bare `:first-child` and `:last-child` forms are inert in a part, because marker anchors are flushed before the first block's opening tag and, for a source ending in a newline, after the last block's closing tag by `flush_before(usize::MAX)`, inside the last part. So the rules skip the anchors:

- First: `> wolf-part.wolf-first-part > *:not(.wolf-src):not(*:not(.wolf-src) ~ *)`, an element of the part classed `wolf-first-part` that is not an anchor and has no non-anchor sibling before it.
- Last: `> wolf-part.wolf-last-part > *:not(.wolf-src):not(:has(~ *:not(.wolf-src)))`, an element of the part classed `wolf-last-part` that is not an anchor and has no non-anchor sibling after it.

The naive `> wolf-part.wolf-last-part > *:last-child` also ships, ahead of the general rule, as a partial fallback that is cheap, Selectors 3, and right for a source that does not end in a newline. The general rule covers every case; neither is worth removing.

Each rule's selector list also holds its form with the part's step left out, such as `> *:not(.wolf-src):not(*:not(.wolf-src) ~ *)`, which reaches a block that stands among the body's children, as the blocks after a document's own end tag of a part do ([Parts](#parts)). Why each lives in its own rule, why the run is unbounded, and why mid-block anchors cannot match are in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions.md#the-edge-selectors).

## Unit tags

The page tags each unit of its source, as `unit_table` in [`markdown.rs`](../crates/wolf-core/src/markdown.rs) computes the table, so that a script finds a unit's rendered nodes from its first and last source line. A tag names its unit as `F-L K`: `F-L` its first and last line, 1-based as the table gives them, and `K` the page's [key](#the-key). Every leaf carries the tag of its unit, so a unit whose leaves share a line is tagged once per leaf.

A leaf with an element of its own carries `data-wolf-unit="F-L K"` on that element, which is the leaf's rendered form: a paragraph's `p`, a heading's `h1` to `h6`, a code block's `pre`, a table's `table`, a thematic break's `hr` and an empty list item's `li`.

A list item's own text in a tight list has no element, so two marker spans, children of the item, bound it: `<span class="wolf-src" data-wolf-unit="F-L K"></span>` before its first node and `<span class="wolf-src" data-wolf-unit-end="F-L K"></span>` after its last. The nodes between them, a task list's checkbox included, are the text's rendered form, and the item's nested lists and other blocks lie outside them. The start span carries the attribute an element carries, so `[data-wolf-unit="F-L K"]` selects every element and start span of a unit.

A raw-markup block holds markup Wolf does not write, so two comments bound it at its own level, `<!--wolf-unit F-L K-->` before its first line and `<!--/wolf-unit F-L K-->` after its last, which a script finds among the body's comment nodes. The one unit of a source with no leaf has the same two comments, together at the start of the body's first part, which follows the key's span. Markup that leaves an element open, or closes one it did not open, moves the comments with it, so only balanced markup keeps its nodes between them.

A unit span carries the class `wolf-src`, so the marker rule makes it a zero-size inline box, and the [edge rules](#edge-rules) and `MEASURE_SCRIPT` pass over it as they pass over a position marker. It has no `id`, `data-line` or `data-col`, so no lookup of a `wl-` marker returns it. It sits only in an item's inline content, never between two blocks.

The tags move nothing. No unit is wrapped in an element, an attribute or a comment lays out no box, and no selector of `base.css` stops matching an element for them, so every block of a page is laid out where it is without them. What wraps a block is its [part](#parts). The [DOM tests](#tests), whose pages carry the tags, check the stylesheet's rules on both front-ends.

### The key

The key `K` is 16 lowercase hexadecimal digits that core draws at random once per process, so a document's author cannot know it. The body's first node declares it, `<span class="wolf-src" data-wolf-key="K"><wbr /></span>`, ahead of everything else in the body, where no markup a document carries can stand. It has no `id`, `data-line` or `data-col`, and the marker rule makes it a zero-size inline box, which the edge rules and `MEASURE_SCRIPT` pass over as they pass over a position marker.

A front-end swaps a body into a page through the page logic's `swap()`, which keeps the body's nodes in their order, so the span stays first, and parses the body with no `<body>` tag before it. There the `wbr` sets the HTML parser's frameset-ok flag to "not ok", as a full load's `<body>` tag does, so a `<frameset>` that opens a document's markup is ignored rather than taking the body's place ([why](../notes/crates-wolf-core-src-markdown-decisions.md#the-key-in-each-tag)).

The page logic's [`patch()`](edit-in-place-page.md#the-patch) keeps the span and parses the HTML of each run of parts it puts in as a document's body after a `<wbr>` of its own, which leaves the parser as the span leaves it, so a `<frameset>`, a `</body>` or an `<html>` tag in a run does what it does in the whole body ([measurement](../notes/crates-wolf-core-src-markdown-decisions-parts.md#the-pages-patch)).

A node is a tag only when it carries the key the body's first node declares: an element whose `data-wolf-unit` or `data-wolf-unit-end` reads `F-L K`, or a comment that reads `wolf-unit F-L K` or `/wolf-unit F-L K`. The page logic, and every other script that reads a tag, takes no other node for one, and tells a start span from an element by the element's name, never its class, which a heading's own attributes can set.

No markup a document carries can therefore be a tag, though a raw-markup block or inline HTML may write a `data-wolf-unit`, a `.wolf-src` span or a unit comment of its own: core passes such markup to the page unchanged, and the page lays it out as it lays out the rest of the document's markup.

## Parts

Every top-level block of a page stands in a part, a `wolf-part` element the renderer writes around it, so that a block that gets shorter, is hidden or is replaced lays out its own part and not every block below it ([why](../notes/crates-wolf-core-src-markdown-decisions-parts.md#a-part-for-each-block)). A part holds everything core writes for its block: the position markers flushed before it, its unit tags, the two comments of a raw-markup block and the block's own nodes. The markers after the last block stand in the last part, and the [key](#the-key)'s span stands before the first.

Where the document's markup lets it ([A document's own markup](#a-documents-own-markup)), a part starts at each top-level block that starts a [unit](#unit-tags), so a block with no leaf of its own, such as an empty quote, stands in the part of the unit that holds its lines. A part's start tag carries the page's key, `<wolf-part data-wolf-part="K">`.

The renderer adds the class `wolf-first-part` to the first part that holds an element and `wolf-last-part` to the last such part, which the [edge rules](#edge-rules) select, and when no part holds one, to the first part and the last. A part holds an element unless each block in it is a raw-markup block whose markup holds no start tag, such as one of comments alone, so the edge rules reach the first and the last block past a part of such blocks ([why](../notes/crates-wolf-core-src-markdown-decisions-parts.md#the-edge-rules-classes)).

A script takes for a part only a `wolf-part` element that is a child of the body and carries the key the body's first node declares, as it takes a tag ([The key](#the-key)). A document can write the element or its classes, and its own element then takes the declarations of the part's rule and nothing else.

A part lays out as nothing: `base.css` gives it `display: block` and nothing more, so it has no margin, border or padding of its own, and the margins of its blocks collapse through it as they would with no part. Nothing of its rule makes it the containing block of a fixed-position descendant or a stacking context, so a slot that stands in a part covers the viewport from inside it ([measurement](../notes/crates-wolf-core-src-markdown-decisions-parts.md#what-a-part-may-declare)).

### A document's own markup

For every document, the tree the engine builds from the body, with each part replaced by its children, equals node for node the tree it builds from the same body with no part. So a part never ends where the document's markup has an element open that the part's end tag would close, and never starts where the parser would rebuild a formatting element around it. Core reads the markup of raw-markup blocks and inline HTML, and ends a part only where it proves none of it open ([why](../notes/crates-wolf-core-src-markdown-decisions-parts.md#core-proves-what-it-cuts)).

These keep a part for each block: a document with no raw markup, a block of nothing but comments, an element with no end tag such as `<br>` or `<img>`, and an element opened and closed inside one leaf or one raw-markup block, such as `<sup>1</sup>`, `<span class="x">…</span>` or a `<div align="center">…</div>` in one block. The blocks from a raw-markup block that opens an element to the raw-markup block that closes it stand in one part, and a part for each block resumes after it, as after a `<details>` opened in one block and closed in a later one.

From markup core cannot prove closed to the end of the body, the blocks stand in one part, and the body ends with that part open, as it does when an element stays open to the end. Being wrong in that direction costs time only, and being wrong in the other changes what a document looks like.

That markup is an end tag that names no element the document's markup holds open, such as a lone `</div>`, or one that names an element holding another still open, unless all it holds open are elements whose end tag the parser implies there, such as a `p` in a `div`, an `li` in a list or a `td` in a table. It is also an element the markup opens inside one the render writes, such as a paragraph, a list item, a quote or a table cell, and leaves open when the render closes that one, such as an inline `<b>` or `<div>` a paragraph never closes.

And it is a tag, comment or declaration left unterminated, an `iframe`, `noembed`, `noframes`, `style`, `textarea`, `title` or `xmp` element whose end tag does not follow in the same markup, and any tag of a `body`, `form`, `frame`, `frameset`, `head`, `html`, `math`, `noscript`, `optgroup`, `option`, `plaintext`, `script`, `select`, `svg` or `template` element, or of the part's own `wolf-part`.

Should a special element core takes for closed stay open in the parser, the parts after it nest inside that element, and the rule above holds there too. A document's own end tag of a part closes the part it stands in early, and the blocks after it then stand among the body's children, where the [edge rules](#edge-rules)' forms for such a block reach them.

## Colours

Every colour the theme declares is the live Neovim colorscheme's, so a preview matches the editor beside it. Each takes the first group of its chain below that sets the channel, and every chain ends at a `Normal` channel, so a colorscheme defines the whole page. Core resolves the chains in one place, `Snapshot::preview_colours` in [`render.rs`](../crates/wolf-core/src/render.rs), from the groups [`wolf_theme`](init-lua-contract.md#wolf_setup_theme_trackingchan) reports, the `Normal` colours the grid fills with and the grid's `Search`.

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
| Search match text               | `Search` fg, `Normal` fg                                                 | `--wolf-search-fg` |
| Search match background         | `Search` bg, `Normal` bg                                                 | `--wolf-search-bg` |

A group is read as Neovim's highlighter reads a capture: through its links, and a treesitter group by the most specific name the colorscheme defines, so `@markup.quote.markdown` falls back to `@markup.quote`. `OrlandoCodeBlock` is the group the vendored orlando plugin paints a fenced block's background in, so code in the preview matches code in the editor, and orlando links it to `CursorLine` when a colorscheme leaves it unset.

`Search` is read as the grid draws it: from the attributes of the highlight `hl_group_set` last named for it, with a `reverse` group's two colours swapped once `Normal`'s fill those it leaves unset. So a `Search` set to nothing paints the matches in `Normal`'s colours, as the grid draws them.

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

## Selector cost

No rule of an embedded sheet makes adding a node among the body's children cost time in proportion to their count, so that a [`swap()`](edit-in-place-page.md#active-range) of a body costs time in proportion to its size. Which rule does so is measured, never read from its selector, so the swap check of [Tests](#tests) measures the sheets together. A rule that finds a part by its place is the exception, since what it costs a change to a part stays under the cost check's bound, so a test of [Tests](#tests) reads it from its selector.

A rule that fails it keys on a class the renderer writes instead, as a footnote's [label](#footnote-labels) does, and as the [edge rules](#edge-rules) reach the parts of the first and the last block. What a selector that finds the label's paragraph costs a swap is in [the decisions of `src/markdown/`](../notes/crates-wolf-core-src-markdown-decisions-superscripts.md#footnote-labels), and what one that finds the first part by its place costs a change to a part is in [the parts' decisions](../notes/crates-wolf-core-src-markdown-decisions-parts.md#the-edge-rules-classes).

## Tests

The stylesheet's tests are the DOM tests, the swap check and the parts' checks.

`MEASURE_SCRIPT` in [`dom_metrics.rs`](../crates/wolf-core/src/markdown/dom_metrics.rs) reads a loaded preview page's laid-out blocks, their computed styles, its faces, the width of a cell of its body face and its elements' colours, and `check` there judges that reading against this spec's rules for a fixture of `crates/wolf-core/tests/testdata/stylesheet/`, in the theme the fixture names, each violation naming its section here.

`MEASURE_SCRIPT` reads each [part](#parts) among the body's children as the blocks it holds. Each fixture declares the top-level blocks its page renders, and `check` judges no page whose blocks differ, so an empty body, or a wrapper that is no part, fails though it may break no rule.

A Manuscript page is judged against the editor's cells its root carries, or the defaults when it carries none, and both front-ends run the Manuscript fixture with no cell on the root and again with cells of its own on it.

Each front-end runs every fixture in its own preview web view, in the fixture's theme: wolf-gnome's [`preview_dom.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_dom.rs) in WebKitGTK, and wolf-macos's [`PreviewStylesheetDomTests.swift`](../crates/wolf-macos/Tests/WolfMacOSTests/PreviewStylesheetDomTests.swift) in the app's `WKWebView`, reaching `check` through wolf-ffi. `markdown_render.rs` checks the declared values.

The macOS tests put the fixture's theme's style, as `wolf_ffi_dom_fixture_style` answers it, into the page the app loaded before they measure it. They also run the colours fixture with no colour on the root in both the light and the dark colour scheme, so `check` judges both of the theme's palettes.

`superscripts.markdown` holds a footnote reference on a paragraph's first line, partway through a wrapped paragraph, twice on one line, in a list item, a block quote, a table's header cell and body cell and each heading level, beside the definitions, an authored `sup` and `sub`, and an authored `sub` in that body cell. Its first link is a reference's, so the colour check of a link, which reads the page's first, judges that one.

`markdown_render.rs` checks each declaration of [Superscript leading](#superscript-leading) and [Footnote labels](#footnote-labels), and that no element of a rendered formula is one those rules select.

`MEASURE_SCRIPT` reads a table cell's superscript or subscript with its table, beside the cell's tag, first word, top, top border, top padding and line height, so that `check` judges it against its cell's line, as [Superscript leading](#superscript-leading) says, and names the cell in a failure.

`MEASURE_SCRIPT` descends into each footnote definition, and reads its label as its text's box, with the advance of a space in the face of the definition's first paragraph. `footnotes.markdown` holds a note of one line, a note that wraps, a note of two paragraphs and the note after it, notes that open with a list, a quote, a code block, a heading, a rule, a table and raw HTML, a note with no block, one whose label is long enough to put a marker before its paragraph, a note in a block quote and one in a list item, and a note that ends the page.

The swap check's `script`, in [`swap_metrics.rs`](../crates/wolf-core/src/markdown/swap_metrics.rs), swaps into a loaded preview page a body of `PARAGRAPHS` paragraphs and then one of four times as many, each over itself, and times each body's least of `RUNS` swaps. `check` there fails the reading when the larger body's time passes `RATIO_BOUND` times the smaller's: a cost in proportion to a body's children puts that ratio near four, and one in proportion to their square near sixteen. wolf-gnome's `preview_dom.rs` and wolf-macos's `PreviewStylesheetDomTests.swift` run it in their web views.

The parts' checks, in [`part_metrics.rs`](../crates/wolf-core/src/markdown/part_metrics.rs), run in the same web views. Its `tree_script` parses the body of each fixture under `crates/wolf-core/tests/testdata/`, in `stylesheet/`, `active-range/` and `parts/`, with its parts and with none, as `swap()` parses a body, and `tree_check` fails a source whose tree with each part replaced by its children is not its tree with no part, or that holds no part among its body's children or one below them.

Its `layout_script` swaps in the long document's body, and `layout_check` fails a page whose height or the box of an element that carries a `data-wolf-unit` differs, to `TOLERANCE_PX`, with each part replaced by its children. Its `cost_script` times on that body a spacer near the top that loses a row's height, a paragraph near the top hidden, and that paragraph's part replaced by a parse of its own HTML, and `cost_check` fails a reading in which one costs more than `FRACTION` of a layout of the whole body, as the spacer and the hidden paragraph do on a body with no part.

`markdown_parts.rs` fails any selector of the embedded sheets whose `wolf-part` step carries a pseudo-class of place, such as `:first-child`, `:nth-child` or `:last-of-type`.

The [active range](edit-in-place-page.md#active-range)'s tests run its page logic in the same web views. For a fixture of `crates/wolf-core/tests/testdata/active-range/`, `scenario_script` in [`active_range_metrics.rs`](../crates/wolf-core/src/markdown/active_range_metrics.rs) composes one script that installs `ACTIVE_RANGE_SCRIPT`, runs the fixture's steps and reads the page after each, and `check` there judges the readings against the rules of [Edit-in-place page](edit-in-place-page.md), each violation naming its section.

It judges the units each step hides, whether each word its fixture watches shows, the slot, its height and the grid below a presented one, the rows, their runs and the cursor against the presentation, which rows a presentation of one changed row touched, the cell and the grid `metrics()` answers at every reading, and the scroll each step leaves, with the scroll a presentation's commands leave. It also judges the box `cell()` answers for the first cell of each run and for a row the page did not draw, and `metrics()` during and after a step that makes the code face's load fail.

It judges each entry of `view()`'s `shows`, and its `grown` against how far the first unit below the slot moved since the latest reading with no slot.

At every reading it judges the ranges `CSS.highlights` holds against those the latest paint step's string paints by [Painting](edit-in-place-page.md#painting), each by its unit, its text against the fixture's and its set's priority, and that each lies on the body's nodes. After a paint step it judges that no node of the body changed and that every unit's box stands where it stood.

wolf-gnome's [`preview_active_range.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_active_range.rs) and wolf-macos's [`PreviewActiveRangeDomTests.swift`](../crates/wolf-macos/Tests/WolfMacOSTests/PreviewActiveRangeDomTests.swift) run every such fixture on a capped root, and `cell.markdown` on a full-width root too. The stylesheet's DOM tests measure each of their pages with the page logic installed and nothing active.

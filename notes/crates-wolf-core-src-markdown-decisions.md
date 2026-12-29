# wolf-core/src/markdown decisions

Last verified at commit `b18d1e1355be174be0eff21fcb8fe4b8b82a0857`.

The rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md). The [stylesheet spec](../specs/markdown-stylesheet.md) owns the vertical arithmetic, and the module's own decisions are in [wolf-core's `src/` decisions](crates-wolf-core-src-decisions.md).

Parts of their own hold the decisions of [the active range's page logic and its check](crates-wolf-core-src-markdown-decisions-active-range.md), of [the projection](crates-wolf-core-src-markdown-decisions-projection.md), of [the text of a raw-markup block](crates-wolf-core-src-markdown-decisions-raw-text.md), of [the superscripts and the footnote labels](crates-wolf-core-src-markdown-decisions-superscripts.md), and of [the parts of a body](crates-wolf-core-src-markdown-decisions-parts.md).

## The marker rule

The zero leading of `.wolf-src` is needed twice over. The body sets `line-height` as a length, so a marker that inherited it would get a hard line box a line tall. A marker also sits between two characters of a paragraph, heading, list item or link, where an inherited strut would grow that line.

The rule is `visibility: hidden` because a hidden element still generates a box and reports a real `getBoundingClientRect()`, which is what the macOS cursor-follow resolver measures. A `display: none` marker reports zeros and silently collapses every anchor to the top of the document.

## The math stylesheet

`math.css` departs from upstream's `styles.css` in these ways, and a re-sync that drops one breaks the math:

- Upstream's `@font-face` rules go, because their relative `url('font/…')` paths cannot resolve inside an inlined document. `markdown.rs` supplies the face as a data URI instead.
- Every `m|…` selector is plain element form, without the `@namespace m` prefix, because the math DOM pulldown-latex emits is un-namespaced as WebKit sees it.
- A `math, math *` family pin comes last, so math resolves to the bundled face rather than a host-installed one.
- `mo.mop-negated`'s slash is `currentColor` where upstream's is black, so it shows on a dark page.

## The font sidecars

Every face is embedded as a base64 `data:` URI rather than linked, so the document depends on no host-installed font and no external request. The base64 is a committed sidecar folded in at compile time, so there is no runtime encoding and no base64 crate in the dependency tree.

A sidecar is one line with no trailing newline because `include_str!` copies it verbatim into a CSS `url('…')` string, where a newline breaks the data URI. The committed raw woff2 is what makes the sidecar reproducible, and what lets its bytes be checked against upstream. Regenerate one with `base64 -i f.woff2 | tr -d '\n' > f.woff2.b64`.

Latin Modern Math is pulldown-latex's `font/latinmodern-math.woff2`, and the text faces' sources are under [The text faces](#the-text-faces).

## The text faces

The person chose Adobe's Source superfamily for the text of Traditional and Modern, for legibility and so that body, headings and code share one design. Each face is its release's TrueType-flavoured variable WOFF2, vendored whole: Traditional's head carries about 1.67 MB of their base64, and Modern's, which sets no Source Serif 4, carries about 0.63 MB of Source Sans 3's and Source Code Pro's. A head is loaded once per page, since typing swaps only the body ([The pushed body](wolf-core/preview.md#the-pushed-body)). Subsetting them is the person's call.

| File                            | Release                                       | Archive and its sha256                                                                                                     | Path in the archive                                                  |
| ------------------------------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `source-serif-4-roman.woff2`    | Source Serif 4 `4.005R`                       | `source-serif-4.005_WOFF2.zip`, `af10e80dcd2296748b04cb9917db9f7ba0ae65101165fd2f0c16b9812d9abd28`                         | `source-serif-4.005_WOFF2/VAR/SourceSerif4Variable-Roman.ttf.woff2`  |
| `source-serif-4-italic.woff2`   | Source Serif 4 `4.005R`                       | the same                                                                                                                   | `source-serif-4.005_WOFF2/VAR/SourceSerif4Variable-Italic.ttf.woff2` |
| `source-sans-3-upright.woff2`   | Source Sans 3 `3.052R`                        | `WOFF2-source-sans-3.052R.zip`, `d7f6724027fe5ca0bab44d6121284f1fa8f66dec5f2864aa969aed347041ac95`                         | `WOFF2/VF/SourceSans3VF-Upright.ttf.woff2`                           |
| `source-sans-3-italic.woff2`    | Source Sans 3 `3.052R`                        | the same                                                                                                                   | `WOFF2/VF/SourceSans3VF-Italic.ttf.woff2`                            |
| `source-code-pro-upright.woff2` | Source Code Pro `2.042R-u/1.062R-i/1.026R-vf` | `WOFF2-source-code-pro-2.042R-u_1.062R-i_1.026Rvf.zip`, `2184c1f2bac48f4f7d952b0147dc0e48069fd1fb4a8c31b869b708efc978d365` | `WOFF2/VF/SourceCodeVF-Upright.ttf.woff2`                            |
| `source-code-pro-italic.woff2`  | Source Code Pro `2.042R-u/1.062R-i/1.026R-vf` | the same                                                                                                                   | `WOFF2/VF/SourceCodeVF-Italic.ttf.woff2`                             |

Each family's licence is the `LICENSE.md` at its release's tag in the same repository, which the family's row in `licenses.rs` records with its sha256.

For Manuscript the person chose iA Writer Mono S, the editor's default face, so that the preview's text falls on the editor's character grid. Its files are the four static webfonts of the archive [`bazel/ia-writer-mono`](../bazel/ia-writer-mono/README.md) pins for the editor, copied unchanged, about 0.21 MB of base64 in Manuscript's head:

| File                                 | Archive and its sha256                                                                                                         | Path in the archive                                      |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------- |
| `ia-writer-mono-s-regular.woff2`     | `iA-Fonts-f32c04c3058a75d7ce28919ce70fe8800817491b.tar.gz`, `826767eaea4ce43ccb7ca71327a5c63ac31206b99df400699e6744df6104e1b5` | `iA Writer Mono/Webfonts/iAWriterMonoS-Regular.woff2`    |
| `ia-writer-mono-s-italic.woff2`      | the same                                                                                                                       | `iA Writer Mono/Webfonts/iAWriterMonoS-Italic.woff2`     |
| `ia-writer-mono-s-bold.woff2`        | the same                                                                                                                       | `iA Writer Mono/Webfonts/iAWriterMonoS-Bold.woff2`       |
| `ia-writer-mono-s-bold-italic.woff2` | the same                                                                                                                       | `iA Writer Mono/Webfonts/iAWriterMonoS-BoldItalic.woff2` |

The webfonts are the editor's faces in another container. Measured in macOS WebKit, each woff2 and its `Static/` TTF, which the editor registers, gave identical canvas advances over 1,696 code points of Latin, general punctuation, arrows, mathematical operators, box drawing and the symbol and dingbat blocks, and all four faces read a `0` advance of 0.6em, so a preview cell is an editor cell. Its licence is the editor face's row of `licenses.rs`, whose text [`FONT_LICENSE_NOTICES`](../crates/wolf-core/src/licenses.rs) already carries in every head, so the preview's use of it adds no notice.

Source Serif 4 has no asterism and no fleuron: `fc-query` on `source-serif-4-roman.woff2` lists neither `⁂` nor `☙`, nothing of the Ornamental Dingbats block, and of the Dingbats block only `✓` and `❒`. So in Traditional the bundled face draws a scene marker of `§`, `#`, `*`, `✓` or `❒`, or a dinkus of asterisks, and the host's fallback face draws the rest.

## The themes

Modern and Manuscript are Traditional with differences, so every theme's CSS opens with `default.css`, after `base.css` and `math.css`, and a theme's own sheet follows and declares only what it changes. Each overrides at the selector of the rule it replaces, which keeps it below the [edge rules](../specs/markdown-stylesheet.md#edge-rules) and `p.wolf-precedes-p` in specificity, so the first and last margins and the tight paragraphs stay as Traditional has them.

Modern's `p.wolf-precedes-p:not(.wolf-scene-end)` outranks the last-block rule, and may: a `wolf-precedes-p` paragraph always has a paragraph after it, so it is never last.

A theme's head inlines only the faces of the families its sheet sets, which puts Traditional's at about 2.22 MB, Modern's at about 1.19 MB and Manuscript's at about 0.77 MB. Each is built on its first use and kept for the process.

The person asked of Modern both that every paragraph be followed by one line of space and that scene breaks stay as Traditional has them. Both hold: a regular paragraph takes B below it, and a scene end keeps Traditional's zero bottom margin, since its breaks' blank line is its line of space. So in Modern a scene end reads as the end of any paragraph, and only a scene marker shows a break.

## The paragraph classes

The [paragraph rule](../specs/markdown-stylesheet.md#paragraphs) says why no selector over the markers can apply it. A sibling-selector list such as `p + .wolf-src + p` covers marker runs up to its longest entry, and a hard-wrapped paragraph, as Neovim's `gq` writes one, is preceded by a longer run and escapes the rule.

The [scene breaks](../specs/markdown-stylesheet.md#scene-breaks) need the renderer for a second reason: a scene marker is known by its text, and a scene end by whether text follows its last breaks, and no selector reads text. The person chose to keep standard Markdown, so a bare `* * *` stays a thematic break, a marker is written escaped, and nothing rewrites the source before the parse.

`markdown.rs` therefore decides the classes from a parse of its own, before the markers exist, so no marker inside a paragraph changes its kind. A scene marker is spaced by the paragraph margins rather than by a top margin of its own, which would grow the space after a rule or a table, whose bottom margins are under a line. Where `ParagraphClasser` sits in the render pipeline, and why, is in `render_body`'s doc.

The person chose one blank line between a scene end and a scene marker after it, the breaks' own. The scene end takes `wolf-precedes-p` for it rather than a class and a rule of its own, since that class's rule is the bottom margin alone. The person also chose that an HTML block of comments alone is no block, so a note left in the source, which the page does not show, moves no paragraph.

## The page colours

Every page of a theme shares the head `preview_head` builds once, which is what lets a front-end swap a pushed body into a page it loaded, so a colour in the head would need a head per colorscheme. A page's root style is its pane's own, and each front-end already sends it again when it changes, so the colours ride there and a colorscheme change restyles an open page without reloading it.

Each colour is a custom property the theme reads, never a declaration on the root itself. The body's background paints the whole canvas, the root's padding included, because no stylesheet sets one on the root ([Edge rules](../specs/markdown-stylesheet.md#edge-rules)), so a root background would show only where the body's does not reach. Each palette names its colours `--wolf-theme-*`, and the light block re-declares only those tokens, so one declaration per element holds its fallback for both palettes.

Core resolves the fallback chains, not `init.lua`, because every chain ends at `Normal`, and the `Normal` the grid paints is the one to match. For a `Normal` with no colours, `nvim_get_hl` reads an empty group, while Neovim's default colours report a fallback: black under `background=dark` and white under `light`, measured on the pinned Neovim. So the palette's own colours show only before Neovim's first report.

`OrlandoCodeBlock` leads the code backgrounds' chains, a choice of the person's, so that code in the preview matches the fenced blocks the editor paints. `color-scheme` is declared on `html`, whose inline style carries `--wolf-color-scheme`, and it is inherited, so the body follows the root's value.

A link's face is the label group's alone, because Neovim's markdown_inline highlights capture a label's text as `@markup.link.label` and nothing else, and put `@markup.link` on the brackets, the parentheses and the destination, as `vim.treesitter.get_captures_at_pos` read on the pinned Neovim. So `@markup.link.markdown_inline` is in neither the link's chain nor the `wolf_theme` report.

A link is always underlined because its colour can be body text's: Lighthouse's label sets an underline and an `sp` and no foreground, so under it a link is in `Normal`'s. It has no hover state, so that it looks as the label beside it in the editor does, which no pointer restyles.

A link's weight and style are declared only when the label sets `bold` or `italic`, and `default.css` gives them no fallback. Without the property the declaration is invalid at computed-value time and the value inherits, measured in macOS WebKit and in WebKitGTK 2.54.1, so a link keeps a heading's weight, which any fallback value would replace.

`reverse` maps as the grid swaps a reverse cell's colours. The grid's `hl_attr_define` decoding drops `standout`, `dim`, `blink`, `conceal`, `overline` and `altfont`, so a link drops them too. `nocombine` governs only how Neovim combines groups, `blend` applies to floats and the popup menu, and the `cterm` attributes are for a terminal UI. `underdouble`, `underdotted` and `underdashed` take their CSS styles, though the grid draws no underline for them.

In Manuscript a bold link takes the Bold or Bold Italic face, whose advance equals Regular's, so it stays on the editor's cells. A synthetic bold, which a missing face brings, widens each glyph in macOS WebKit, where a 13-character link read 109.2 px in the Bold face and 114.26 px in a synthetic one. It keeps Regular's advance in WebKitGTK 2.54.1, so a missing Bold Italic face moves a Manuscript link off the cells in macOS WebKit, and not in WebKitGTK.

## The unit tags

A unit is never wrapped in an element of its own, because `base.css` is full of child selectors, `blockquote > :last-child`, `li > ul` and the [edge rules](../specs/markdown-stylesheet.md#edge-rules) among them, and a wrapper would put itself between a parent and the block it selects. Where a leaf has an element, the tag is an attribute on it, which adds no node, so there is nothing new to lay out or measure.

A raw-markup block takes comments rather than spans. Its markup is the author's, so it has no tag to take an attribute, and spans around it would sit between two blocks at the body's level. An end span after a block quote's last block would also take `blockquote > :last-child` from that block's last element. A comment is no element: no selector sees it, it lays out no box, and it may be any parent's last child.

A table takes the attribute because a span between `<tbody>` and `<tr>` is foster-parented out of the table, so a span fits only inside a cell. pulldown-cmark writes `<table>` with no attribute and keeps the column alignments as writer state, so the renderer writes the table's start tag and each cell's itself.

A unit span carries no `id`. A unit whose leaves share a line has several tags, so an id keyed by the unit would repeat, and an id per tag would name nothing a script can derive from `F-L`. `[data-wolf-unit="F-L K"]` finds every element and start span of a unit, and a span with no `id`, `data-line` or `data-col` is never what a lookup of a `wl-` marker returns.

The table and the tags come from one classification of the source's events, `LeafWalk::step`, because if the page and the unit window disagreed by a line, that line would be shown twice or not at all.

Measured in an offscreen `WKWebView` with `base.css` inlined, every pair of pages, one as the renderer wrote it untagged and one with the tags, laid out every element and text node at the same rect: tight lists with nested lists, task and empty items, raw blocks first, last and between blocks in a block quote, a loose item and the body, and the tagged `hr`, `table`, `pre` and headings. An end span as a block quote's last child also moved nothing, because the margin collapses through it, so the case against it is the selector alone.

WebKitGTK was not probed this way: the stylesheet DOM fixtures, which hold tight lists, comment-only HTML blocks, tables and rules, check it at the gate.

## The key in each tag

A page takes a node for a tag only when it carries the key its body declares, rather than core escaping a tag's names where a document's markup writes them. Escaping would have core read the raw HTML it passes through untouched: pulldown-cmark hands a raw-markup block over line by line, an attribute name may be written in either case, and the escape must leave text, attribute values and raw-text elements such as `style` and `xmp` alone, or a preview would render the document otherwise. An escape that missed a form would fail silently, where a node without the key is never a tag.

The key is drawn at random once per process, because a key computed from the document could be computed by its author too and written into an attribute value through character references. It is part of each tag's own value, `F-L K`, rather than an attribute of its own, because markup that leaves an attribute value open draws the attributes of the markup after it into its own start tag.

Measured in an offscreen `WKWebView` through `DOMParser`, an authored `<div data-wolf-unit="1-2" title="` before a tag with a separate `data-wolf-key="K"` took that attribute onto the `div`. With the key in the unit's own value, the `div` kept its own `data-wolf-unit` and took no key, and a `div` that wrote no `data-wolf-unit` took the next tag's whole, which then names the unit the renderer wrote it for. That residual is accepted.

The declaration is an element, the body's first node, because the page logic's `swap()` and the preview's patch rule's wrappers, through which the front-ends bring a body in, parse its string as a document with `DOMParser`, which puts a comment that opens the string in the document rather than its body: the same probe read such a body as opening with the `p` after the comment. No markup a document carries can come before the body's first node, and as a `.wolf-src` span the declaration lays out nothing, as a position marker lays out nothing.

That parse has no `<body>` tag before the string, so the HTML parser's frameset-ok flag stays "ok" until text other than whitespace, or one of certain start tags, `wbr` among them, sets it to "not ok", and a `<frameset>` start tag met while it is "ok" takes the body's place. Measured in an offscreen `WKWebView`, a body whose first block was `<frameset><frame data-wolf-key="…">`, parsed as `swap()` parses it, became a `frameset` whose first node was the author's `frame`, with the author's key. A full load ignored the `frameset`, since its `<body>` tag sets the flag.

The `wbr` in the declaration sets the flag as that tag does, and in the same view it moved no element of a page with a heading, a paragraph, a list, a quote and a comment-only block. The stylesheet's DOM tests, whose pages carry it, check both engines' layout, and the fixture `authored-frameset.markdown` swaps such a body in on both. From the repository root this prints `["BODY SPAN","FRAMESET FRAME"]` on each worker, the parse of the body as core writes it and of the same body without its `wbr`:

```sh
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/active-range/authored-frameset.markdown --js 'const s = document.body.innerHTML.replace(/(<!--wolf-unit [^>]*-->)/, "$1<frameset><frame data-wolf-key=\"0123456789abcdef\"></frameset>"); const parse = (h) => { const b = new DOMParser().parseFromString(h, "text/html").body; return b.tagName + " " + b.firstChild.nodeName; }; return [parse(s), parse(s.replace("<wbr>", ""))];'
```

A page's CSS can read the key through the attributes it selects and send it away in an image URL, since the [preview's policy](../specs/preview-trust.md#1-the-content-security-policy) leaves images unrestricted, but only a document rewritten while the same process still runs could carry it back, which is accepted. A tag's kind comes from its element's name, never its class, because a heading's attributes can give it any class, `wolf-src` among them.

## Literal px values

`line-height` is a length because a unitless 1.5 re-multiplies against each descendant's own font size, so inline `code`, `small` and superscripts would each declare a different line box; a length inherits as the computed 24px.

The cost is that an element wanting other leading must declare it, as `h1`, `h2`, inline `code` and the superscripts do. A length equalizes only the declared value: inline `code` and the superscripts still need their zero leading ([Inline code leading](../specs/markdown-stylesheet.md#inline-code-leading), [Superscript leading](../specs/markdown-stylesheet.md#superscript-leading)).

Values are literal px, not `calc()` over `--wolf-baseline`, because the grid sweep can check that `48px` is a multiple of 24 but could only string-match a `calc()` expression. The compensated 23, 12 and 11 values are not clean multiples anyway, so wrapping them would hide the compensation. They are not `rem`, because `rem` resolves against a root font size this document never sets, so a minimum-font-size preference or OS text scaling could silently detune the grid.

Manuscript's line is the editor's cell height, a property of the page's root that the head cannot know, so `manuscript.css` writes each vertical value as `var(--wolf-baseline)`, which it declares over the root's cell height, or a `calc()` over it, but for a footnote label's shift, a length in `em` that follows the editor's font size. The declared-value sweep of `markdown_render.rs` cannot check those, and the DOM tests do, on a page with cells on its root and on one without.

## The edge selectors

The [edge rules](../specs/markdown-stylesheet.md#edge-rules) look simplifiable and are not. Each lives in its own rule, so an engine lacking the Selectors 4 forms it uses drops that rule alone rather than the whole selector list. Each is unbounded in the length of the anchor run it skips.

Each is a child selector of a part the renderer classes, or of the body for a block among its children, so an anchor placed inside a block is a descendant and can never match one. Leading and trailing anchor runs come only from column-zero markers and from markers flushed at a block boundary.

No fix comes from the `.wolf-src` side: `:first-child` is structural, so nothing done to the anchor helps. The licence notices stay out of the body for the same reason ([Notices in the head](wolf-core/preview.md#notices-in-the-head)).

## Checking the stylesheet from the DOM

Screenshot smokes that count pixels of a colour per row test the stylesheet only indirectly: a face or theme change moves their counts with no rule broken, and every reading they quote has to be measured again. A page reports its own layout, through `getBoundingClientRect()`, `getComputedStyle()` and its `FontFaceSet`, so `MEASURE_SCRIPT` reads the boxes, styles and faces the rules constrain, and `check` compares them with what the rules say. `check` is pure and in wolf-core so that the rules are written once, for both front-ends, and its own tests can feed it hand-built metrics.

What a rule needs to know about the source, such as which paragraph is indented, tight or centred, is data in the fixture, since deriving it in the checker would re-implement `markdown.rs`'s [paragraph classes](#the-paragraph-classes). The data sits in a comment-only HTML block, which the paragraph classes skip and which stands in a part that holds no element, so it moves nothing on the page it describes. It also lists the tags of the page's top-level blocks, which `check` compares before any rule, since a page with an empty body, a wrapper that is no part or a missing block may break no rule.

A table cell's superscript or subscript reaches `check` with its table, beside its cell's top, top border, top padding and leading, rather than through a walk into the table. A walk would make each row group, row and cell of a table a block the rules judge, and move the index of every block after a table, for a reading only the scripts need. So `check` finds a cell's line from those readings as it finds a paragraph's from its own.

The script runs through each front-end's call-async API, `call_async_javascript_function` on GNOME and `callAsyncJavaScript` on macOS, because it awaits `document.fonts.ready`, a promise `evaluate_javascript` cannot await. The page's `script-src 'none'` does not block a script the app injects: measured on WebKitGTK 2.54.1, the call returned its JSON under that policy.

A fixture names the theme its page renders in, Traditional when it names none, and runs in that theme alone. Manuscript's indent is counted in the body's `cellWidth`, the canvas advance of `0` in the body's computed font, which is the cell `ch` counts. Measured on a conforming Manuscript page, it read 8.39999962 px in macOS WebKit and 8.39996338 px in WebKitGTK, against the editor's 14px at 0.6em.

The macOS DOM tests' pane renders in Traditional while nothing stores another default, and another theme's page differs from Traditional's only in its `<style>` text, since the body, the policy, the notices and the root style are the same for every theme. So the macOS tests replace the loaded page's style text with the fixture's theme's, as `wolf_ffi_dom_fixture_style` answers it, and then measure. Measured in macOS WebKit, a page swapped that way to Manuscript read every block on whole lines, and the iA faces it used read `loaded`; wolf-gnome loads the fixture's theme's `preview_page` itself.

Positions are compared to within `TOLERANCE_PX`, below WebKit's 1/64 px layout unit, because a grown line shifts every block below it by a fraction. Measured on WebKitGTK 2.54.1, every block of a conforming page read a whole multiple of 24px from the body's top, and with `line-height: 24px` on inline code a one-line paragraph with code read 25px tall and the blocks below it shifted by half pixels.

## The swap check

The [swap check](../specs/markdown-stylesheet.md#selector-cost) compares two swap times taken one after the other in one page, never a time against a bound, so a slow or busy machine moves both and leaves their ratio.

A body of `PARAGRAPHS` paragraphs and one of four times as many put the ratio near four when a swap costs in proportion to the body's children, and near sixteen when it costs in proportion to their square, and `RATIO_BOUND` sits between the two, apart from each by the margins the readings in [Footnote labels](crates-wolf-core-src-markdown-decisions-superscripts.md#footnote-labels) show.

Each time is the least of `RUNS` swaps of a body over itself, after one it does not time, with a layout after each, as a front-end swaps a body over the one before it. `performance.now()` answers whole milliseconds in `WKWebView` ([measured](tools-decisions.md#the-web-view-probe)), so each paragraph is one short line whose emphasized words add nodes inside it but no child of the body: the smaller body's swap reads 10 or 11 ms there with no costly rule, with a part for each paragraph or with none.

With a part for each paragraph the larger body's swap read 4.2 to 4.3 times the smaller's in `WKWebView`, against 4.4 to 4.5 flat, and 4.2 to 4.4 in WebKitGTK, against 4.6 to 4.7 flat, by [the parts' probe](crates-wolf-core-src-markdown-decisions-parts-probes.md#the-probe). In the Linux gate's parallel run, five runs of `cargo nextest run --locked --workspace --no-fail-fast --success-output final`, each with its output searched for `a_swap_costs_in_proportion_to_its_body_under_cage readings:`, read 4.50, 4.48, 4.27, 4.10 and 4.32.

With the label's selector rule the larger body took about 2.5 s a swap in `WKWebView` and 4.4 s in WebKitGTK, so `RUNS` swaps of each body keep a check with that rule within `PreviewViewFixture.pageTimeout`, which bounds the macOS test's script, and wolf-gnome's `DOM_DEADLINE`.

## Face loading

A face counts as loaded only when its `FontFaceSet` entry's `status` reads `loaded` and `document.fonts.check()` agrees, because `check()` alone proves nothing. Measured on WebKitGTK 2.54.1, it answered true for a family no rule declares, for the italic of a family with only a normal face, with Source Serif 4's italic `@font-face` removed, and with Source Code Pro's italic given a corrupt payload, whose `status` read `error`.

`MEASURE_SCRIPT` asks `check()` at each face's own style and lowest weight. Measured in both WebKits, a page whose only italic is a bold link left the 400 italic face `unloaded`, and a check at the default weight then answered false for the loaded 700 italic face too.

Which faces a page uses is read from the computed styles of the elements holding text of their own, because on WebKitGTK 2.54.1 every `data:` face read `loaded` once `document.fonts.ready` settled, unused ones included. That a glyph is drawn from a loaded face is inferred from the font stack, not measured.

## Accepted residuals

A table followed by a block whose `margin-top` exceeds the table's bottom margin, B less 1px, collapses against it and re-exposes that 1px, a constant error that does not accumulate.

Images and display MathML have intrinsic heights that no CSS-only rule can snap to the grid, and no JavaScript re-snapping runs in the document. In macOS WebKit `CSS.supports` answered false for `height: calc-size(auto, round(up, size, 24px))`, `line-height-step`, `block-step-size` and a typed `attr()` height, so no stylesheet here can round one. In Manuscript every margin after one is whole lines, so the text after it keeps the grid's pitch from its bottom, though not the grid's lines from the body's top.

A centred line, such as a scene marker, may fall off Manuscript's columns, since its offset is half the line's free width; it stays on the grid's lines. `check` does not excuse the table residual, so no stylesheet fixture puts such a block after a table.

## The projection

The page paints a range of the source with the CSS Custom Highlight API because it adds no element and sets no style. A `mark` around a match would sit between a parent and the block `base.css`'s child selectors select, as a unit wrapper would ([The unit tags](#the-unit-tags)). How core maps a range and how the page paints it are in [a part of their own](crates-wolf-core-src-markdown-decisions-projection.md).

A `::highlight()` rule applies only some properties. The theme sets `color` and `background-color` alone, read through `var()` from the root's custom properties with the palette's tokens behind them; `font-weight` does not apply there. From the repository root this printed `[["rgb(24, 25, 26)","rgb(21, 22, 23)",true],["rgb(10, 11, 12)","rgb(7, 8, 9)",true],3]` on each worker, the palette's colours, then the root's, an unchanged weight and the priority set:

```sh
nix develop --command tools/webview-probe.sh --markdown README.md --js "const s = document.createElement('style'); s.textContent = 'body.wolf-markdown { --wolf-theme-probe-bg: rgb(21, 22, 23); --wolf-theme-probe-fg: rgb(24, 25, 26); } body.wolf-markdown ::highlight(wolf-probe) { color: var(--wolf-probe-fg, var(--wolf-theme-probe-fg)); background-color: var(--wolf-probe-bg, var(--wolf-theme-probe-bg)); font-weight: 900; }'; document.head.appendChild(s); const p = document.querySelector('p'); const r = new Range(); r.selectNodeContents(p); const h = new Highlight(r); h.priority = 3; CSS.highlights.set('wolf-probe', h); const read = () => { const c = getComputedStyle(p, '::highlight(wolf-probe)'); return [c.color, c.backgroundColor, c.fontWeight === getComputedStyle(p).fontWeight]; }; const palette = read(); document.documentElement.style.setProperty('--wolf-probe-bg', 'rgb(7, 8, 9)'); document.documentElement.style.setProperty('--wolf-probe-fg', 'rgb(10, 11, 12)'); return [palette, read(), CSS.highlights.get('wolf-probe').priority];"
```

A `::highlight()` rule computes with no highlight registered, so the stylesheet's DOM tests read the search colours of a page that paints nothing. This printed `[0,"rgb(4, 5, 6)","rgb(7, 8, 9)"]` on each worker:

```sh
nix develop --command tools/webview-probe.sh --markdown README.md --js "const s = document.createElement('style'); s.textContent = 'body.wolf-markdown ::highlight(wolf-probe) { color: rgb(4, 5, 6); background-color: rgb(7, 8, 9); }'; document.head.appendChild(s); const p = document.querySelector('p'); const c = getComputedStyle(p, '::highlight(wolf-probe)'); return [CSS.highlights.size, c.color, c.backgroundColor];"
```

## Counts across a restart

The page logic reads counts that a restarted Neovim starts again: the scroll commands' running counts ([The running counts](runtime-nvim-decisions-scroll-commands.md#the-running-counts)), the count of clicks on rendered text and the count of search lines that ended. Against the counts of the presentation drawn before the restart, the new Neovim's first commands, clicks and landings would run nothing until its counts passed the old ones.

So `present()` runs the scroll commands of a frame whose `seq` is below the drawn one's as if the drawn counts were `0`. It takes a click or landing count that fell below the drawn one as a click or a landing when it is above `0`, since a count of `0` is a Neovim that has had none.

No rule rests on a front-end replacing its pages at a restart. Each front-end that restarts Neovim drops every page it holds, macOS through `resetAfterRestart()` and GNOME through `reset_after_restart`, but macOS keys a page by window handle, which a fresh Neovim reuses. Whether another client of the session keeps its page across its server's restart is unmeasured.

One residual stands: a command or a click is skipped when its count equals the drawn one at the first frame of the restarted Neovim that the page sees.

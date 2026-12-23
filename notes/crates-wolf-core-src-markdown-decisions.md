# wolf-core/src/markdown decisions

Last verified at commit `673b149116aa9ede8b1ef2fe3ba575f2af837a55`.

The rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md). The [stylesheet spec](../specs/markdown-stylesheet.md) owns the vertical arithmetic, and the module's own decisions are in [wolf-core's `src/` decisions](crates-wolf-core-src-decisions.md). Those of the active range's page logic and its check are in [a part of their own](crates-wolf-core-src-markdown-decisions-active-range.md), and those of the projection in [another](crates-wolf-core-src-markdown-decisions-projection.md).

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

A unit span carries no `id`. A unit whose leaves share a line has several tags, so an id keyed by the unit would repeat, and an id per tag would name nothing a script can derive from `F-L`. `[data-wolf-unit="F-L K"]` finds every element and start span of a unit, and a span with no `id`, `data-line` or `data-col` is never what a lookup of a `wl-` marker returns.

The table and the tags come from one classification of the source's events, `LeafWalk::step`, because if the page and the unit window disagreed by a line, that line would be shown twice or not at all.

Measured in an offscreen `WKWebView` with `base.css` inlined, every pair of pages, one as the renderer wrote it untagged and one with the tags, laid out every element and text node at the same rect: tight lists with nested lists, task and empty items, raw blocks first, last and between blocks in a block quote, a loose item and the body, and the tagged `hr`, `table`, `pre` and headings. An end span as a block quote's last child also moved nothing, because the margin collapses through it, so the case against it is the selector alone.

WebKitGTK was not probed this way: the stylesheet DOM fixtures, which hold tight lists, comment-only HTML blocks, tables and rules, check it at the gate.

## The key in each tag

A page takes a node for a tag only when it carries the key its body declares, rather than core escaping a tag's names where a document's markup writes them. Escaping would have core read the raw HTML it passes through untouched: pulldown-cmark hands a raw-markup block over line by line, an attribute name may be written in either case, and the escape must leave text, attribute values and raw-text elements such as `style` and `xmp` alone, or a preview would render the document otherwise. An escape that missed a form would fail silently, where a node without the key is never a tag.

The key is drawn at random once per process, because a key computed from the document could be computed by its author too and written into an attribute value through character references. It is part of each tag's own value, `F-L K`, rather than an attribute of its own, because markup that leaves an attribute value open draws the attributes of the markup after it into its own start tag.

Measured in an offscreen `WKWebView` through `DOMParser`, an authored `<div data-wolf-unit="1-2" title="` before a tag with a separate `data-wolf-key="K"` took that attribute onto the `div`. With the key in the unit's own value, the `div` kept its own `data-wolf-unit` and took no key, and a `div` that wrote no `data-wolf-unit` took the next tag's whole, which then names the unit the renderer wrote it for. That residual is accepted.

The declaration is an element, the body's first node, because the page logic's `swap()`, through which both front-ends swap a body in, parses its string as a document with `DOMParser`, which puts a comment that opens the string in the document rather than its body: the same probe read such a body as opening with the `p` after the comment. No markup a document carries can come before the body's first node, and as a `.wolf-src` span the declaration lays out nothing, as a position marker lays out nothing.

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

## Superscript leading

The [superscript rules](../specs/markdown-stylesheet.md#superscript-leading) need zero leading and a bounded shift together. The zero keeps the line at its height, as it does for inline code, and the shift then moves the box only inside its line, so it is the largest pair measured below that keeps both a paragraph's superscript box and its subscript box inside their lines.

The shift is a `vertical-align` length, never a keyword, whose distance each engine picks, and it is in `em`, so a heading's superscript rises with the heading's size: a shift inside a line is no length on the grid, which [Literal px values](#literal-px-values) governs. `position: relative` with `top` and `bottom`, as normalize.css shifts them, needs the zero leading as well, and a `vertical-align` length does the same without positioning the element. `line-height: 0` alone keeps the engine's font size and shift, which put both boxes past their lines.

Each candidate below ran through this command from the repository root, with its rules in `rules`. It deletes the page's own rules for the two elements and inserts the candidate's, then prints the heights of a paragraph holding a reference and of one holding a subscript, the room above the reference's box in its line and the room below the subscript's, negative where a box reaches past its line.

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
printf 'A reference.[^1]\n\nH<sub>2</sub>O.\n\n[^1]: The note.\n' >"$p/try.md"
cat >"$p/try.js" <<'END'
for (const sheet of document.styleSheets) {
  for (let i = sheet.cssRules.length - 1; i >= 0; i -= 1) {
    if (/ su[bp]$/.test(sheet.cssRules[i].selectorText ?? '')) {
      sheet.deleteRule(i);
    }
  }
}
for (const rule of window.rules) {
  document.styleSheets[0].insertRule(rule, document.styleSheets[0].cssRules.length);
}
const [one, two] = document.querySelectorAll('p');
const box = (el) => el.getBoundingClientRect();
const r = (v) => Math.round(v * 1000) / 1000;
const sup = box(one.querySelector('sup'));
const sub = box(two.querySelector('sub'));
return [[box(one).height, box(two).height], r(sup.top - box(one).top), r(box(two).bottom - sub.bottom)];
END
S='body.wolf-markdown sup'
B='body.wolf-markdown sub'
rules="'$S, $B { line-height: 0; }'"
nix develop --command tools/webview-probe.sh --markdown "$p/try.md" \
  --js "window.rules = [$rules]; return true" --js-file "$p/try.js"
```

In `WKWebView`, each `rules` printed:

- empty, the engine's own rules: `[[29.390625,29.125],2.86,2.85]`
- `'$S, $B { line-height: 0; }'`: `[[24,24],-2.539,-2.275]`
- `'$S, $B { vertical-align: baseline; position: relative; }', '$S { top: -0.5em; }', '$B { bottom: -0.25em; }'`: `[[24.921875,24.921875],-2.862,-0.481]`
- normalize.css's, `'$S, $B { font-size: 75%; line-height: 0; vertical-align: baseline; position: relative; }', '$S { top: -0.5em; }', '$B { bottom: -0.25em; }'`: `[[24,24],-0.824,-0.628]`
- `'$S, $B { font-size: 0.75em; line-height: 0; }'`: `[[24,24],-1.157,-1.828]`
- `'$S, $B { font-size: 0.75em; line-height: 0; }', '$S { vertical-align: 0.3em; }', '$B { vertical-align: -0.1em; }'`: `[[24,24],1.576,1.172]`
- `'$S, $B { font-size: 0.75em; line-height: 0; }', '$S { vertical-align: 0.35em; }', '$B { vertical-align: -0.15em; }'`, the declarations `base.css` holds: `[[24,24],0.976,0.572]`
- `'$S, $B { font-size: 0.75em; line-height: 0; }', '$S { vertical-align: 0.4em; }', '$B { vertical-align: -0.2em; }'`: `[[24,24],0.376,-0.028]`

In WebKitGTK they printed, in the same order, `[[29.328125,29.1875],3,2.987]`, `[[24,24],-2.333,-2.2]`, `[[25,25],-2.656,-0.328]`, `[[24,24],0,-1]`, `[[24,24],-0.333,-2.2]`, `[[24,24],2.4,0.8]`, `[[24,24],1.8,0.2]` and `[[24,24],1.2,-0.4]`.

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

## Accepted residuals

A table followed by a block whose `margin-top` exceeds 23px collapses against it and re-exposes that 1px, a constant error that does not accumulate. Images and display MathML have intrinsic heights that no CSS-only rule can snap to the grid, and no JavaScript re-snapping runs in the document. `check` does not excuse the table residual, so no stylesheet fixture puts such a block after a table.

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

The page logic reads counts that a restarted Neovim starts again: the scroll commands' running counts ([The running counts](runtime-nvim-decisions-scroll-commands.md#the-running-counts)), the count of clicks on rendered text, and the `seq` of the tentative match's sends. Against the counts of the presentation drawn before the restart, the new Neovim's first commands and clicks would run nothing until its counts passed the old ones.

So `present()` runs the scroll commands of a frame whose `seq` is below the drawn one's as if the drawn counts were `0`. It takes a click count that fell below the drawn one as a click when it is above `0`, since a count of `0` is a Neovim that has had no click.

`paint()` runs a command whose `seq` differs from the last it ran, rather than one above it, because a restarted Neovim numbers its sends from `1` again. It also forgets that `seq` at a string with no `scroll` member, where it already drops its position, so a new count that comes back to the forgotten number still runs.

No rule rests on a front-end replacing its pages at a restart. Each front-end that restarts Neovim drops every page it holds, macOS through `resetAfterRestart()` and GNOME through `reset_after_restart`, but macOS keys a page by window handle, which a fresh Neovim reuses. Whether another client of the session keeps its page across its server's restart is unmeasured.

One residual stands: a command or a click is skipped when its count equals the drawn one at the first frame, or the `seq` the first string, of the restarted Neovim that the page sees.

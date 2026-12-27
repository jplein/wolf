# wolf-core/src/markdown decisions: superscripts and footnote labels

Last verified at commit `32cbc5a9ca5c52e6d441b15ba5a08576a3c5de9b`.

A part of [the decisions of `src/markdown/`](crates-wolf-core-src-markdown-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that concern the superscripts and the footnote labels.

## Superscript leading

The [superscript rules](../specs/markdown-stylesheet.md#superscript-leading) need zero leading and a bounded shift together. The zero keeps the line at its height, as it does for inline code, and the shift then moves the box only inside its line, so it is the largest pair measured below that keeps both a paragraph's superscript box and its subscript box inside their lines.

The shift is a `vertical-align` length, never a keyword, whose distance each engine picks, and it is in `em`, so a heading's superscript rises with the heading's size: a shift inside a line is no length on the grid, which [Literal px values](crates-wolf-core-src-markdown-decisions.md#literal-px-values) governs. `position: relative` with `top` and `bottom`, as normalize.css shifts them, needs the zero leading as well, and a `vertical-align` length does the same without positioning the element. `line-height: 0` alone keeps the engine's font size and shift, which put both boxes past their lines.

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

## Footnote labels

The [footnote labels](../specs/markdown-stylesheet.md#footnote-labels) float, because a float one line tall takes the label out of the line it stood on alone and shortens only the paragraph's first line, so the later lines start under it. A float is a block, which `vertical-align` does not reach, so its line needs a height and a baseline of its own. The strut gives it the body's, so the label's baseline follows from a reference's arithmetic, not from a length fitted to one engine's font metrics, as the `line-height: 18px` float below is, 0.2 px from a reference's place in `WKWebView`.

The strut is a `::before` of every label, so the label's markup is pulldown-cmark's but for the class that floats it, and a label that stays inline, above a list, a code block or nothing, keeps a line one B tall with it, which the [DOM tests](../specs/markdown-stylesheet.md#tests) judge. Its values are literal px, as [Literal px values](crates-wolf-core-src-markdown-decisions.md#literal-px-values) has the grid's: the body's `16px` and `24px`, and the sup's `0.35em` at the label's 12 px, `4.2px`; spelled with `calc()` over `em`, as the last candidate below is, they read the same.

The renderer classes the label of a definition that opens with a paragraph, because a selector that finds that paragraph must skip the position markers, since a long label puts one there: a marker at a column inside the label waits for the paragraph and stands before its opening tag, as `MarkerInjector`'s placement in `markdown.rs` has it, which `footnotes.markdown`'s long label exercises.

The selector that skips them, `:has()` with a `:not()` of the label's later siblings that are not markers, makes every change to the body's children cost time in proportion to their count, as the command below reads.

From the repository root this printed the smaller body's children and the larger's, and under each set of rules each body's least swap time in milliseconds and their ratio, `[4001,16002,[["the label rule on its class",10,42,4.2],["and the label rule as a selector",161,2508,15.58],["neither that nor the last-block rule",11,46,4.18],["no rule with :has()",10,43,4.3]]]` in `WKWebView`.

In WebKitGTK it printed `[4001,16002,[["the label rule on its class",23,114,4.96],["and the label rule as a selector",216,4410,20.42],["neither that nor the last-block rule",28,122,4.36],["no rule with :has()",25,110,4.4]]]`.

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
seq 1 4000 | sed 's/.*/Paragraph *&* of *the* **body**, *a* _short_ *line* of *plain* **words**./' | awk '{print; print ""}' >"$p/body.md"
cat >"$p/swap.js" <<'END'
// The least of three swaps of the body's first quarter, and of the whole body, each over itself
// with a layout after each, and their ratio, under each set of rules in turn.
const wolf = window.__wolfInPlace;
const nodes = Array.from(document.body.childNodes);
const html = (list) =>
  list.map((n) => (n.nodeType === 1 ? n.outerHTML : n.nodeType === 3 ? n.data : '')).join('');
const large = html(nodes);
const small = html(nodes.slice(0, 1 + (nodes.length - 1) / 4));
const best = (body) => {
  wolf.swap(body);
  void document.body.offsetHeight;
  let least = Infinity;
  for (let i = 0; i < 3; i += 1) {
    const start = performance.now();
    wolf.swap(body);
    least = Math.min(least, performance.now() - start);
    void document.body.offsetHeight;
  }
  return least;
};
const sheet = document.styleSheets[0];
const drop = (pattern) => {
  for (const each of document.styleSheets) {
    for (let i = each.cssRules.length - 1; i >= 0; i -= 1) {
      if (pattern.test(each.cssRules[i].selectorText ?? '')) {
        each.deleteRule(i);
      }
    }
  }
};
const LABEL = 'body.wolf-markdown .footnote-definition > .footnote-definition-label';
const FLOAT = '{ float: left; margin-right: 0.31em; }';
const readings = [];
for (const [name, change] of [
  ['the label rule on its class', () => {
    drop(/footnote-definition-label(:has\(|\.wolf-beside-p)/);
    sheet.insertRule(`${LABEL}.wolf-beside-p ${FLOAT}`, sheet.cssRules.length);
  }],
  ['and the label rule as a selector', () => {
    sheet.insertRule(`${LABEL}:has(~ p:not(.footnote-definition-label ~ :not(.wolf-src) ~ *)) ${FLOAT}`, sheet.cssRules.length);
  }],
  ['neither that nor the last-block rule', () => drop(/:has\(~/)],
  ['no rule with :has()', () => drop(/:has\(/)],
]) {
  change();
  const [s, l] = [best(small), best(large)];
  readings.push([name, s, l, Math.round((l / s) * 100) / 100]);
}
const count = (body) => new DOMParser().parseFromString(body, 'text/html').body.childNodes.length;
return [count(small), count(large), readings];
END
nix develop --command tools/webview-probe.sh --markdown "$p/body.md" --js-file "$p/swap.js"
```

With the label rule as a selector added to Modern's and to Manuscript's sheets, DG15 and DG16 read swap ratios of 9.16 and 8.89 in WebKitGTK, 1.145 and 1.111 times `RATIO_BOUND`, where those sheets alone read 4.69 and 4.42 ([raw-cmdline-11](retrospectives/raw-cmdline-11.md)). So the swap check catches that rule in those themes on that engine with little room.

The person chose that a definition opening with any other block, or with none, keeps its label on a line of its own. `paragraph_neighbours` passes over an HTML block of comments alone, as it does for the paragraph classes, so a comment before a note's paragraph keeps the label beside it, and a raw `p` is raw HTML, whose label stands on a line of its own.

pulldown-cmark's writer writes a definition's `div` and its label in one start tag, and numbers a footnote where it first sees one, so `FootnoteWriter` writes every definition's start tag and every reference, numbered in the writer's order by `FootnoteNumbers`: writing only the classed definitions would leave the writer numbering the rest without them. `footnotes_render_as_pulldown_cmark_writes_them` compares the two renders.

The gap is `0.31em` of the label: a space's advance in Source Serif 4 at the body's 16 px reads 3.765 px by `measureText`, as the command below prints, which is 0.314em at the label's 12 px, and `0.3em` and `0.32em` stand farther from it.

Each candidate below ran through this command from the repository root, with its rules in `rules`. It deletes the page's own rules for the label and inserts the candidate's, then prints the note's height, the top and bottom of the label's box below its paragraph's top, a reference's below its line's top, the gap from the label's box to the paragraph's text, and a space's advance in the paragraph's face.

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
printf 'A reference.[^1]\n\n[^1]: The note beside its label.\n' >"$p/try.md"
cat >"$p/try.js" <<'END'
for (const sheet of document.styleSheets) {
  for (let i = sheet.cssRules.length - 1; i >= 0; i -= 1) {
    if (/footnote-definition-label/.test(sheet.cssRules[i].selectorText ?? '')) {
      sheet.deleteRule(i);
    }
  }
}
for (const rule of window.rules) {
  document.styleSheets[0].insertRule(rule, document.styleSheets[0].cssRules.length);
}
const note = document.querySelector('.footnote-definition');
const p = note.querySelector('p');
const label = document.createRange();
label.selectNodeContents(note.firstElementChild);
const text = document.createRange();
text.selectNodeContents(p);
const [box, line] = [label.getBoundingClientRect(), text.getClientRects()[0]];
const sup = document.querySelector('p > sup').getBoundingClientRect();
const reference = document.querySelector('p').getBoundingClientRect().top;
const style = getComputedStyle(p);
const canvas = document.createElement('canvas').getContext('2d');
canvas.font = [style.fontStyle, style.fontWeight, style.fontSize, style.fontFamily].join(' ');
const r = (v) => Math.round(v * 1000) / 1000;
const top = p.getBoundingClientRect().top;
return [
  note.getBoundingClientRect().height,
  [r(box.top - top), r(box.bottom - top)],
  [r(sup.top - reference), r(sup.bottom - reference)],
  r(line.left - box.right),
  r(canvas.measureText(' ').width),
];
END
L='body.wolf-markdown .footnote-definition > .footnote-definition-label'
rules="'$L { float: left; margin-right: 0.31em; }', '${L}::before { content: \"\"; font-size: 16px; line-height: 24px; vertical-align: -4.2px; }'"
nix develop --command tools/webview-probe.sh --markdown "$p/try.md" \
  --js "window.rules = [$rules]; return true" --js-file "$p/try.js"
```

In `WKWebView`, each `rules` printed, given as it stands between the double quotes of `rules=`:

- empty, the label as the render leaves it: `[48,[-23.024,-6.572],[0.976,17.428],-6.464,3.765]`
- `'$L { float: left; margin-right: 0.31em; }'`: `[24,[-8.226,8.226],[0.976,17.428],-6.464,3.765]`, a float no line tall, which the text runs under
- `'$L { float: left; line-height: 18px; margin-right: 0.31em; }'`: `[24,[0.774,17.226],[0.976,17.428],3.724,3.765]`
- `'$L { float: left; margin-right: 0.31em; }', '${L}::before { content: \"\"; font-size: 16px; line-height: 24px; }'`: `[24,[5.176,21.628],[0.976,17.428],3.724,3.765]`
- the declarations `base.css` holds, `'$L { float: left; margin-right: 0.31em; }', '${L}::before { content: \"\"; font-size: 16px; line-height: 24px; vertical-align: -4.2px; }'`: `[24,[0.976,17.428],[0.976,17.428],3.724,3.765]`
- those with `margin-right: 0.3em` and with `0.32em`: `[24,[0.976,17.428],[0.976,17.428],3.599,3.765]` and `[24,[0.976,17.428],[0.976,17.428],3.833,3.765]`
- `base.css`'s with the strut's `font-size: calc(1em / 0.75)` and `vertical-align: calc(-0.35em * 0.75)`: `[24,[0.976,17.428],[0.976,17.428],3.724,3.765]`

In WebKitGTK they printed, in the same order, `[48,[-22.2,-6.2],[1.8,17.8],-6,3.728]`, `[24,[-8,8],[1.8,17.8],-6,3.728]`, `[24,[1,17],[1.8,17.8],3.734,3.728]`, `[24,[6,22],[1.8,17.8],3.734,3.728]`, `[24,[1.8,17.8],[1.8,17.8],3.734,3.728]`, `[24,[1.8,17.8],[1.8,17.8],3.609,3.728]`, `[24,[1.8,17.8],[1.8,17.8],3.844,3.728]` and `[24,[1.8,17.8],[1.8,17.8],3.734,3.728]`.

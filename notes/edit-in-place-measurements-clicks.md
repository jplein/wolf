# Clicks on an edit-in-place page

Last verified at commit `69dfe58152a3b07fcc1ffaebe3ef0c3ae9f64ebf`.

It holds the measurements behind [Clicks](edit-in-place-measurements.md#clicks): Neovim's mouse input, what the caret functions answer on each engine, what they answer at a point in the root's margin, and what `hit()` costs. As in that note, a measurement given with a `tools/nvim-probe.sh` or `tools/webview-probe.sh` command ran that command, on the host its section names, from the repository root.

The macOS runs were on the macOS worker. The Linux runs used the same scripts, written into a `mktemp -d /tmp/p.XXXXXX` directory, with `tools/webview-probe.sh` run directly in the Linux worker's dev shell.

## Neovim's mouse input

These ran on macOS.

### The click count

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --ex 'set mouse=a' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 7) vim.api.nvim_input_mouse("left", "release", "", 2, 0, 7) vim.api.nvim_input_mouse("left", "press", "", 2, 0, 7) vim.api.nvim_input_mouse("left", "release", "", 2, 0, 7)' --eval '[mode(1), col("v"), col(".")]' --keys '<Esc>' --ex 'set mousetime=1' --ex 'lua vim.api.nvim_input_mouse("left", "press", "2", 2, 1, 8) vim.api.nvim_input_mouse("left", "release", "", 2, 1, 8)' --eval '[mode(1), line("v"), col("v"), col(".")]'
```

It printed `["v",7,10]` and `["v",2,7,13]`. Two clicks at one cell select `beta` by Neovim's own timing, and one press with the modifier `"2"` selects `epsilon` with `mousetime` at 1 ms. So the modifier makes a double click whatever `mousetime` says.

### Queued mouse events

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --ex 'set mouse=a' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2) vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 4) vim.api.nvim_input_mouse("left", "release", "", 2, 1, 4)' --eval '[mode(1), line("."), col(".")]' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2)' --ex 'lua vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 4)' --ex 'lua vim.api.nvim_input_mouse("left", "release", "", 2, 1, 4)' --eval '[mode(1), line("v"), col("v"), line("."), col(".")]' --keys '<Esc>' --keys 'ggvl' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 1, 2) vim.api.nvim_input_mouse("left", "release", "", 2, 1, 2)' --eval '[mode(1), line("."), col(".")]'
```

It printed `["n",2,5]`, `["v",1,3,2,5]` and `["n",2,3]`. A press and a drag queued before Neovim reads them both take the drag's cell, and select nothing; sent apart, they select from the press's cell. So a test waits for each press to land before its drag.

The last step is a plain click after `ggvl`, and its `["n",2,3]` shows that the click ends Visual mode and places the cursor.

### A right press waits

```sh
nix develop --command tools/nvim-probe.sh --wolf --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --eval '[&mouse, &mousemodel, line("."), col(".")]' --ex 'lua vim.api.nvim_input_mouse("right", "press", "", 2, 1, 4)' --eval '[mode(1), line("."), col(".")]'
```

It printed `["a","popup_setpos",1,1]` and then `nvim-probe: step 3 (--ex): no answer in 10000 ms; is Neovim waiting for a key?`. Under Wolf's runtime, with Neovim's default `mousemodel`, a right press opens a menu that waits on a key.

### Ending a selection from Lua

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --keys 'vl' --eval 'mode(1)' --ex 'lua vim.cmd("normal! \27") vim.api.nvim_win_set_cursor(0, {2, 6})' --eval '[mode(1), line("."), col(".")]' --keys 'gh' --eval 'mode(1)' --ex 'lua vim.cmd("normal! \27")' --eval 'mode(1)'
```

It printed `"v"`, `["n",2,7]`, `"s"` and `"n"`: `vim.cmd("normal! \27")` ends Visual mode and Select mode, and a cursor set after it stays where it was set.

## The caret functions

These ran in the probe's page, 800 px wide, on both engines. Each pair of answers is `caretPositionFromPoint`'s and then `caretRangeFromPoint`'s, each as `[text or node name, offset]`.

### Each kind of point

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
printf 'Alpha **bravo** charlie.\n\n- Uniform item\n\nWhiskey ![x](data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==) xray.\n' >"$p/hit.md"
cat >"$p/hit.js" <<'JS'
const d = (n, o) => n && [n.nodeType === 3 ? n.data : n.nodeName, o];
const at = (x, y) => {
  const c = document.caretPositionFromPoint && document.caretPositionFromPoint(x, y);
  const r = document.caretRangeFromPoint && document.caretRangeFromPoint(x, y);
  return [c && d(c.offsetNode, c.offset), r && d(r.startContainer, r.startOffset)];
};
const box = (s) => {
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n; n = w.nextNode()) {
    const i = n.data.indexOf(s);
    if (i >= 0) {
      const r = document.createRange();
      r.setStart(n, i);
      r.setEnd(n, i + s.length);
      return r.getBoundingClientRect();
    }
  }
};
const b = box('bravo'), u = box('Uniform'), x = box('xray');
const img = document.querySelector('img').getBoundingClientRect();
const body = document.body.getBoundingClientRect(), s = getComputedStyle(document.body);
const L = body.left + parseFloat(s.paddingLeft), R = body.right - parseFloat(s.paddingRight);
const y = b.top + b.height / 2;
return {
  word: at(b.left + b.width / 2, y),
  margin: at(document.documentElement.getBoundingClientRect().left - 20, y),
  left: at(L, y),
  right: at(R - 0.5, y),
  between: at(L + 50, (b.bottom + u.top) / 2),
  marker: at(u.left - 10, u.top + u.height / 2),
  image: at(img.left + img.width / 2, img.top + img.height / 2),
  below: at(L + 50, x.bottom + 100),
};
JS
nix develop --command tools/webview-probe.sh --root-style 'padding:20px;max-width:600px;margin:0 auto' --markdown "$p/hit.md" --js 'return [typeof document.caretPositionFromPoint, typeof document.caretRangeFromPoint]' --js-file "$p/hit.js"
```

In `WKWebView` it printed:

```
["function","function"]
{"word":[["bravo",3],["bravo",2]],"margin":[["bravo",1],["bravo",1]],"left":[["Alpha ",0],["Alpha ",0]],"right":[[" charlie.",9],[" charlie.",9]],"between":[["LI",0],["LI",0]],"marker":[["Uniform item",0],["Uniform item",0]],"image":[["P",1],["P",1]],"below":[[" xray.",6],[" xray.",6]]}
```

In WebKitGTK it printed:

```
["function","function"]
{"word":[["bravo",3],["bravo",2]],"margin":[["bravo",2],["bravo",2]],"left":[["Alpha ",0],["Alpha ",0]],"right":[[" charlie.",9],[" charlie.",9]],"between":[["LI",0],["LI",0]],"marker":[["Uniform item",0],["Uniform item",0]],"image":[[" xray.",0],[" xray.",0]],"below":[[" xray.",6],[" xray.",6]]}
```

Both engines have both functions, which differ by one at a word's centre. Between blocks both answer an element boundary, and at the column's edges a line's start and end. Over an image `WKWebView` answers an element boundary and WebKitGTK the text just after the image, both in the image's paragraph.

The `margin` point lies 20 px left of the root's box, at `bravo`'s height, and lands inside `bravo` on both engines, not at the line's start. [A point in the root's margin](#a-point-in-the-roots-margin) measures why.

### The click fixture's points

This runs over the fixture `click.markdown`, in a page 800 px wide whose root spans 100..700, at the points its `hit` steps name:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
cat >"$p/m7.js" <<'JS'
const d = (n, o) => n && [n.nodeType === 3 ? n.data : n.nodeName, o];
const at = (x, y) => {
  const c = document.caretPositionFromPoint && document.caretPositionFromPoint(x, y);
  const r = document.caretRangeFromPoint && document.caretRangeFromPoint(x, y);
  return [c && d(c.offsetNode, c.offset), r && d(r.startContainer, r.startOffset)];
};
const box = (s) => {
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n; n = w.nextNode()) {
    const i = n.data.indexOf(s);
    if (i >= 0) {
      const r = document.createRange();
      r.setStart(n, i);
      r.setEnd(n, i + s.length);
      return r.getBoundingClientRect();
    }
  }
};
const root = document.documentElement.getBoundingClientRect();
const body = document.body.getBoundingClientRect(), s = getComputedStyle(document.body);
const L = body.left + parseFloat(s.paddingLeft), R = body.right - parseFloat(s.paddingRight);
const mid = (b) => b.top + b.height / 2;
const a = box('Alpha'), k = box('Kilo'), e = box('ends.'), u = box('Uniform');
const out = {
  has: [typeof document.caretPositionFromPoint, typeof document.caretRangeFromPoint],
  word: at(box('bravo').left + box('bravo').width / 2, mid(box('bravo'))),
  margin: at(root.left / 2, mid(k)),
  left: at(L, mid(k)),
  right: at(R - 0.5, mid(e)),
  gap: at((L + R) / 2, (a.bottom + u.top) / 2),
  marker: at(u.left - 10, mid(u)),
};
window.scrollTo(0, document.documentElement.scrollHeight);
await new Promise((resolve) => setTimeout(resolve, 100));
const z = box('page.');
out.below = at((L + R) / 2, (z.bottom + Math.min(innerHeight, document.documentElement.getBoundingClientRect().bottom)) / 2);
return out;
JS
nix develop --command tools/webview-probe.sh --size 800x600 --root-style 'box-sizing:border-box;padding:20px;max-width:600px;margin-left:auto;margin-right:auto' --markdown crates/wolf-core/tests/testdata/active-range/click.markdown --js-file "$p/m7.js"
```

`WKWebView` and WebKitGTK each printed this same line:

```
{"has":["function","function"],"word":[["bravo",3],["bravo",2]],"margin":[["Kilo starts here and ends.",1],["Kilo starts here and ends.",1]],"left":[["Kilo starts here and ends.",0],["Kilo starts here and ends.",0]],"right":[["Kilo starts here and ends.",26],["Kilo starts here and ends.",26]],"gap":[["LI",0],["LI",0]],"marker":[["Uniform item",0],["Uniform item",0]],"below":[["Paragraph Zed closes the page.",30],["Paragraph Zed closes the page.",30]]}
```

So at the fixture's points the engines agree: the gap between two blocks answers an element boundary, the column's edges a line's start and end, and below the document's end its last position. The `margin` point, at half the root's left edge, lands inside `Kilo`'s line.

## A point in the root's margin

This ran on both engines, over the click fixture, in layouts that each centre a root with `padding:20px`:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
cat >"$p/margin.js" <<'JS'
const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
let n = w.nextNode();
while (!n.data.startsWith('Kilo')) n = w.nextNode();
const range = document.createRange();
range.selectNodeContents(n);
const k = range.getClientRects()[0];
const root = document.documentElement.getBoundingClientRect();
const y = k.top + k.height / 2;
const at = (x) => [x, document.caretPositionFromPoint(x, y).offset, document.caretRangeFromPoint(x, y).startOffset];
const xs = [1, root.left / 4, root.left / 2, (3 * root.left) / 4, root.left - 1, root.left];
return { root: [root.left, root.right], text: k.left, at: xs.map(at) };
JS
for s in 1280x681:760 960x600:850 800x600:600; do
  nix develop --command tools/webview-probe.sh --size "${s%:*}" --root-style "box-sizing:border-box;padding:20px;max-width:${s#*:}px;margin-left:auto;margin-right:auto" --markdown crates/wolf-core/tests/testdata/active-range/click.markdown --js-file "$p/margin.js"
done
```

In `WKWebView` it printed:

```
{"root":[260,1020],"text":304,"at":[[1,0,0],[65,3,3],[130,13,13],[195,21,21],[259,26,26],[260,0,0]]}
{"root":[55,905],"text":99,"at":[[1,0,0],[13.75,0,0],[27.5,0,0],[41.25,0,0],[54,1,1],[55,0,0]]}
{"root":[100,700],"text":144,"at":[[1,0,0],[25,0,0],[50,1,1],[75,4,4],[99,8,8],[100,0,0]]}
```

In WebKitGTK it printed:

```
{"root":[260,1020],"text":304,"at":[[1,0,0],[65,3,3],[130,13,13],[195,22,22],[259,26,26],[260,0,0]]}
{"root":[55,905],"text":99,"at":[[1,0,0],[13.75,0,0],[27.5,0,0],[41.25,0,0],[54,1,1],[55,0,0]]}
{"root":[100,700],"text":144,"at":[[1,0,0],[25,0,0],[50,1,1],[75,5,5],[99,8,8],[100,0,0]]}
```

Each `at` entry is `[x, caretPositionFromPoint's offset, caretRangeFromPoint's offset]` in `Kilo starts here and ends.`, at that line's height, and `text` is the line's start. On both engines every point fits one reading: a point in the root's left margin answers the caret nearest it moved right by the margin's width, and a point on the root's own box is not moved. Take x = 130 in the 1280 px page: moved to 390, it lies 86 px into the line, at offset 13.

The shift is the layout's, not one engine's. The line starts 44 px right of the root's left edge in each page, so the shift shows only at a point more than 44 px from the viewport's left edge. This is why `hit()` first takes a point beside the content column at the column's nearer edge ([What is under a point](../specs/edit-in-place-page.md#what-is-under-a-point)).

### The harnesses' pages

The harnesses that run the active-range fixtures in a real web view lay the page out at different sizes, and the 1280 px and 960 px layouts above are theirs:

- wolf-macos's `PreviewActiveRangeDomTests/testEveryActiveRangeFixtureHoldsInThePreview` lays the page out 960 px wide and 600 tall, with its root at 55..905 and its content column from 75, as a reading taken inside the test gave them. Its `hit left Kilo` point, at x = 27.5, answers the line's start with or without `hit()`'s clamp, as the 960 px line does. Without the clamp, a sweep of that margin in the test answered offset 0 at each point it tried but x = 54, which answered 1, so no step there can rest on the shift.
- wolf-gnome's `preview_active_range::active_range_fixtures_hold_in_the_dom_under_cage` lays the page out 681 px tall, with its content column from 280, as the `click readings` line a failing run prints gives them, and its root from 260, where its `hit left Kilo` point is x = 130. Its width, 1280 px, is by arithmetic and was not read: wolf-gnome's `root_style` gives the root a `max-width` of `MAX_GRID_COLS` cells of the test's `CAPPED_CELL_W` and `EDITOR_PADDING_PX` on each side, centred. Without the clamp that point answers offset 13, as the 1280 px line does.

So only the wolf-gnome test tells `hit()`'s clamp from its absence at that step, and no macOS test does.

## What `hit()` costs

These ran on macOS, in `WKWebView`. `hit-cost.md` holds 2,000 paragraphs, and `hit-cost.js` presents the first unit's two rows, then times 40 calls of `hit()` at a point in the slot and 40 at a point on the rendered text 50 px above the viewport's foot, and answers each set's median and maximum in milliseconds with the last call's answer:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
seq -f 'Paragraph p%04g holds a few words of **bold** text and a [link](https://example.com) here.' 2000 | sed G >"$p/hit-cost.md"
cat >"$p/hit-cost.js" <<'JS'
const L = window.__wolfInPlace;
const run = { col: 0, cells: 4, text: 'line', fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false };
L.present({ frame: { version: 1, first: 1, last: 2, rows: 2, anchor: 0, act: 0, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 } }, lines: [[run], []], cursor: null, focused: true });
const s = L.slot();
const time = (x, y) => {
  const t = [];
  for (let i = 0; i < 40; i++) {
    const a = performance.now();
    L.hit(x, y);
    t.push(performance.now() - a);
  }
  t.sort((a, b) => a - b);
  return { median: t[20], max: t[39], answer: JSON.parse(L.hit(x, y)) };
};
return { units: document.querySelectorAll('[data-wolf-unit]').length, cell: time(s.left + 2, s.top + 2), text: time(s.left + 40, innerHeight - 50) };
JS
nix develop --command tools/webview-probe.sh --size 960x600 --markdown crates/wolf-core/tests/testdata/active-range/scrolling.markdown --js-file "$p/hit-cost.js"
nix develop --command tools/webview-probe.sh --size 960x600 --markdown "$p/hit-cost.md" --js-file "$p/hit-cost.js"
```

Each ran three times. Over `scrolling.markdown`, whose page holds 80 units, the slot's point answered a median of 0 ms and at most 1 ms, and the text's point a median of 0 to 1 ms and at most 2 ms. Over the 2,000 paragraphs the slot's point answered as fast, and the text's a median of 42 to 45 ms and at most 50 to 53 ms. `performance.now()` answers whole milliseconds in `WKWebView`. WebKitGTK is unmeasured.

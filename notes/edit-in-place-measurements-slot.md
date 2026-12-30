# The slot's place and the cell of each block

Last verified at commit `8d9bbf04873124048c9bca094da6b84b5524a034`.

The readings behind [The slot](../specs/edit-in-place-page.md#the-slot), [The rows](../specs/edit-in-place-page.md#the-rows) and [The cell](../specs/edit-in-place-page.md#the-cell) as the active range's first block sets them, and behind [The page's cell](crates-wolf-core-src-markdown-decisions-active-range.md#the-pages-cell) and [Measuring the cell](crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell).

Each ran on the macOS worker from the repository root, at the commit above, over a scratch directory holding the files quoted below. P1, P2 and P5 ran through `tools/webview-probe.sh`, whose page logic is `ACTIVE_RANGE_SCRIPT` as that commit holds it, and P3 through `tools/nvim-probe.sh`.

## The slot and the cell of each block

P1 ran once in each theme, each run exiting 0:

```sh
nix develop --command tools/webview-probe.sh --size 960x700 --theme traditional --markdown kinds.md --js-file measure.js
nix develop --command tools/webview-probe.sh --size 960x700 --theme modern --markdown kinds.md --js-file measure.js
nix develop --command tools/webview-probe.sh --size 960x700 --theme manuscript --markdown kinds.md --js-file measure.js
```

`measure.js` activates each unit at 48 px and reads `slot()` and `metrics()`. It compares the slot's left edge with `want`, the block's border-box left plus its computed `borderLeftWidth`, `paddingLeft` and positive `textIndent`, read with nothing active; the block is the tagged element, or a start span's parent. In every theme each slot's left edge read `want` within 0.006 px, and its right edge read the content column's, 960.

The readings, with each block's computed font size and line height in px, the slot's left edge, the cell's width and height, and the columns. The rows read 34 for every unit in Traditional and Modern, and 32 in Manuscript.

| Unit                             | Block           | Traditional              | Modern                   | Manuscript                         |
| -------------------------------- | --------------- | ------------------------ | ------------------------ | ---------------------------------- |
| nothing active                   | body 16/24      | 9.6 × 24, 100            | same                     | 8.4 × 25, 114                      |
| `# Alpha heading`                | h1 32/48        | left 0, 19.2 × 48, 50    | same                     | 14/25, left 0, 114                 |
| the first paragraph              | p 16/24         | left 0, 9.6 × 24, 100    | same                     | left 0, 114                        |
| a paragraph after a paragraph    | p               | indent 24: left 24, 97   | indent 0: left 0, 100    | indent 33.6: left 33.594, 110      |
| `## Delta heading`               | h2 24/48        | left 0, 14.4 × 48, 66    | same                     | left 0, 114                        |
| a tight item, a nested item      | li 16/24        | left 32, 96; left 64, 93 | same                     | left 33.594, 110; left 67.188, 106 |
| a loose item's paragraph         | p in li         | left 32, 96              | same                     | left 33.594, 110                   |
| a quoted paragraph, the next one | p in blockquote | left 24, 97; left 48, 95 | left 24, 97; left 24, 97 | left 33.594, 110; left 67.188, 106 |
| the code block                   | pre 14/24       | left 24, 8.4 × 24, 111   | same                     | left 16.797, 112                   |
| the table, the rule              | table, hr 16/24 | left 0, 100              | same                     | left 0, 114                        |
| an item in a quote               | li              | left 56, 94              | same                     | left 67.188, 106                   |
| `###### Romeo small heading`     | h6 14/24        | left 0, 8.4 × 24, 114    | same                     | left 0, 114                        |

So no block of any theme has lines shorter than the body's: 24 or 48 px in Traditional and Modern, and B, 25 px, for every block in Manuscript, whose cell is 8.4 × 25 for every block. Manuscript's table cells set `calc(B - 1px)`, inside a `table` whose own line height is B, which is the block P1 reads.

## A present, a point in the indent and the announcement

P2 exited 0:

```sh
nix develop --command tools/webview-probe.sh --size 960x700 --markdown kinds.md --js-file present.js
```

`present.js` presents the first paragraph at 100 columns, the h1 at 100 then at 50, the second quoted paragraph at 50 then twice at 95, and the code block at 95, and counts the `wolfgrid` events on `window` after each. They read 1, 2, 2, 3, 3, 3 and 4: one per change of the columns `metrics()` answers, 100, 50, 95 and 111, and none while they stood.

The rows' container read 32px on 48px lines for the h1, 16px on 24px for the paragraphs and 14px on 24px for the code block, and the cursor's box was one cell wide and tall each time. `hit()` at half the slot's left edge and at the middle of column 0 both answered `{"cell":{"row":0,"col":0}}` for every slot, the quoted one at left 48 included, and `cell(0, 0)` stood at the slot's left edge.

## A grid resize while a search line is open

P3 exited 0:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf --only win_pos,grid_resize,wolf_refit,cmdline_show,cmdline_hide --ex 'edit p.md' --ex 'call setline(1, ["Alpha paragraph", "", "# Delta heading that is long enough to wrap at forty columns here", "", "end"])' --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 2}, {3, 4}, {5, 5}})")' --keys '/Delta' --mode --resize 2 20x12 --mode --eval 'getcmdline()' --eval '[line("."), winwidth(0), winsaveview().topline]' --keys '<Esc>' --mode --eval '[line("."), winwidth(0), winsaveview().topline]'
```

After `/Delta` it printed `wolf_refit [1000,2,4,3,4,3,4,3,1,0,-2,1,…,true,2]`: the range 3-4, 3 rows, `act` 1, `search` true and `search_row` 2. After the resize it printed `wolf_refit [1000,2,4,3,4,3,4,5,1,0,-2,1,…,true,2]`, then `grid_resize [2,20,12]`, `"c"`, `"Delta"` and `[3,20,1]`. After `<Esc>` it printed a refit back on 1-2 whose landing count reads 1, then `cmdline_hide`, `"n"` and `[1,20,1]`.

So a resize while the line is open keeps it open, refits the window at the new width with the same `act`, and the landing goes back as it does with no resize. That is `init.lua` and Neovim, not core: core keeps each refit as the frame.

## A patch and a swap after a heading's size was measured

P5 exited 0:

```sh
nix develop --command tools/webview-probe.sh --size 960x700 --markdown doc.md --js-file eq3.js
```

`doc.md` holds `# Alpha heading`, `Bravo paragraph opens the page.` and `Charlie paragraph follows it.`, separated by blank lines. `eq3.js` activates the heading, then brings the same body in again by `patch()` and by `swap()`, each followed by a `reapply()`. In `bare` the heading is released before the call, so the `reapply()` measures nothing; in `ranged` a paragraph is made active after the call, so it measures the paragraph's size. P5 printed:

```json
{
  "bare": {
    "answered": [true, true],
    "key": true,
    "before": [
      [2, "32px"],
      [2, "32px"]
    ],
    "after": [
      [2, "32px"],
      [2, "32px"]
    ],
    "m": [null, null]
  },
  "ranged": {
    "answered": [true, true],
    "key": true,
    "before": [
      [2, "32px"],
      [2, "32px"]
    ],
    "after": [
      [2, "16px"],
      [2, "16px"]
    ],
    "m": [
      { "width": 9.599990844726562, "height": 24, "columns": 100, "rows": 34 },
      { "width": 9.599990844726562, "height": 24, "columns": 100, "rows": 34 }
    ]
  }
}
```

So the probe keeps its two children, the size measured last stands on its first span, and the patched and swapped pages' key spans are equal after a call that measures and after one that measures nothing. With `heldProbe()` making a new probe at each swap, as `if (probe === null || probe.parentNode !== head)` does, a run that installed that script by a step of its own before `eq3.js` read `bare` as `"key":false` with `"after":[[2,"32px"],[2,""]]`.

`eq3.js` compares the key's spans and not the whole bodies, because its `bare` sequence releases the heading before the call, which leaves `style=""` on the kept `h1` and not on a swap's new one. No case of the patch check plays that sequence.

## The scratch files

`kinds.md`:

````markdown
# Alpha heading

Bravo paragraph opens the page.

Charlie paragraph follows it.

## Delta heading

- echo item
  - foxtrot nested
- golf item

1. hotel loose

2. india loose

> juliet quoted
>
> kilo quoted

```text
lima code
```

| mike  | november |
| ----- | -------- |
| oscar | papa     |

---

> - quebec listed

###### Romeo small heading

Sierra paragraph closes.
````

`measure.js`:

```js
const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
const key = document.body.firstChild.getAttribute("data-wolf-key");
const px = (v) => {
  const n = parseFloat(v);
  return Number.isFinite(n) ? n : 0;
};
const blockOf = (el) => (el.tagName === "SPAN" ? el.parentElement : el);
const units = [];
const seen = new Set();
for (const el of document.querySelectorAll("[data-wolf-unit]")) {
  const v = el.getAttribute("data-wolf-unit");
  const m = /^(\d+)-(\d+) (\S+)$/.exec(v);
  if (!m || m[3] !== key || seen.has(m[1] + "-" + m[2])) continue;
  seen.add(m[1] + "-" + m[2]);
  const b = blockOf(el);
  const s = getComputedStyle(b);
  const r = b.getBoundingClientRect();
  const want = r.left + window.scrollX + px(s.borderLeftWidth) + px(s.paddingLeft) + Math.max(0, px(s.textIndent));
  units.push({ unit: m[1] + "-" + m[2], first: +m[1], last: +m[2], tag: el.tagName.toLowerCase(), block: b.tagName.toLowerCase(), size: s.fontSize, line: s.lineHeight, indent: s.textIndent, want });
}
const bs = getComputedStyle(document.body);
const br = document.body.getBoundingClientRect();
const col = { left: br.left + px(bs.paddingLeft), right: br.right - px(bs.paddingRight) };
const out = { innerWidth, innerHeight, col, none: W.metrics(), units: [] };
for (const u of units) {
  W.activate(u.first, u.last, 48);
  const slot = W.slot();
  const m = W.metrics();
  out.units.push({ u: u.unit, tag: u.tag, block: u.block, size: u.size, line: u.line, indent: u.indent, want: +u.want.toFixed(3), left: slot && +slot.left.toFixed(3), right: slot && +(slot.left + slot.width).toFixed(3), cell: m });
  W.deactivate();
}
out.after = W.metrics();
return out;
```

`present.js`:

```js
const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
let events = 0;
window.addEventListener("wolfgrid", () => {
  events += 1;
});
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
let act = 0;
const pres = (first, last, rows, columns, acted) => {
  if (acted) act += 1;
  return {
    frame: { version: 1, first, last, rows, anchor: 0, act, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, land: { seq: 0, row: null }, search: false, search_row: null, columns },
    lines: Array.from({ length: rows }, (_, k) => [run("row " + k)]),
    cursor: { row: 0, col: 1, shape: "Block", percentage: 0, text: "o", bold: false, italic: false, fill: null, glyph: null },
    focused: true,
  };
};
const read = (label) => {
  const rows = document.querySelector(".wolf-rows");
  const cs = rows ? getComputedStyle(rows) : null;
  const slot = document.querySelector(".wolf-slot").getBoundingClientRect();
  const cur = document.querySelector(".wolf-cursor");
  const cr = cur ? cur.getBoundingClientRect() : null;
  const m = W.metrics();
  const y = slot.top + 0.5 * m.height;
  return {
    label,
    events,
    size: cs && cs.fontSize,
    line: cs && cs.lineHeight,
    slot: [slot.left, slot.top, slot.width, slot.height].map((v) => +v.toFixed(2)),
    cursor: cr && [cr.left - slot.left, cr.width, cr.height].map((v) => +v.toFixed(3)),
    m,
    hitIndent: W.hit(slot.left / 2, y),
    hitCol0: W.hit(slot.left + 0.5 * m.width, y),
    cell00: W.cell(0, 0),
  };
};
const out = [];
W.present(pres(3, 4, 1, 100, true), window.scrollY);
out.push(read("para 3-4 at 100"));
W.present(pres(1, 2, 1, 100, true), window.scrollY);
out.push(read("h1 1-2 at 100"));
W.present(pres(1, 2, 2, 50, false), window.scrollY);
out.push(read("h1 1-2 at 50"));
W.present(pres(19, 20, 1, 50, true), window.scrollY);
out.push(read("quoted 19-20 at 50"));
W.present(pres(19, 20, 1, 95, false), window.scrollY);
out.push(read("quoted 19-20 at 95"));
W.present(pres(19, 20, 1, 95, false), window.scrollY);
out.push(read("quoted again"));
W.present(pres(21, 24, 3, 95, true), window.scrollY);
out.push(read("code 21-24 at 95"));
return out;
```

`eq3.js`:

```js
const W = window.__wolfInPlace;
const stale = document.body.firstChild.querySelector("div.wolf-src");
if (stale) stale.remove();
const H = document.body.innerHTML;
const N = document.body.children.length - 1;
W.metrics();
await document.fonts.ready;
const unit = (sel) =>
  document
    .querySelector(sel + "[data-wolf-unit]")
    .getAttribute("data-wolf-unit")
    .split(" ")[0]
    .split("-")
    .map(Number);
const sizeNow = () => {
  const s = document.body.firstChild.querySelector("div.wolf-src code");
  return s ? [s.children.length, s.firstChild.style.fontSize] : null;
};
const run = (mode, ranged) => {
  W.deactivate();
  W.swap(H, 1);
  W.metrics();
  const [a, b] = unit("h1");
  W.activate(a, b, 48);
  if (!ranged) W.deactivate();
  const before = sizeNow();
  const ok = mode === "patch" ? W.patch({ from: 1, to: 2, parts: N, replace: [], moves: [] }) : W.swap(H, 2);
  if (ranged) {
    const [c, d] = unit("p");
    W.deactivate();
    W.activate(c, d, 24);
  }
  W.reapply();
  return { ok, before, after: sizeNow(), body: document.body.cloneNode(true), m: ranged ? W.metrics() : null };
};
const out = {};
for (const ranged of [false, true]) {
  const p = run("patch", ranged);
  const s = run("swap", ranged);
  out[ranged ? "ranged" : "bare"] = { answered: [p.ok, s.ok], key: p.body.firstChild.isEqualNode(s.body.firstChild), before: [p.before, s.before], after: [p.after, s.after], m: [p.m, s.m] };
}
return out;
```

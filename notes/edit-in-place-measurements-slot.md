# The slot's place and the cell of each block

Last verified at commit `8d9bbf04873124048c9bca094da6b84b5524a034`.

The readings behind [The slot](../specs/edit-in-place-page.md#the-slot), [The rows](../specs/edit-in-place-page.md#the-rows) and [The cell](../specs/edit-in-place-page.md#the-cell) as the active range's first block sets them.

The note also backs [Hiding in place](crates-wolf-core-src-markdown-decisions-active-range.md#hiding-in-place), [The page's cell](crates-wolf-core-src-markdown-decisions-active-range.md#the-pages-cell), [Measuring the cell](crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell) and [Holding a presentation back](crates-wolf-core-src-markdown-decisions-active-range-held.md#holding-a-presentation-back).

Each ran on the macOS worker from the repository root, at the commit above, but P6 to P10 at the ones their sections name, and P9 and P10's WebKitGTK readings on the Linux worker, over a scratch directory holding the files quoted below. P1, P2, P5 to P8 and P10 ran through `tools/webview-probe.sh`, whose page logic is `ACTIVE_RANGE_SCRIPT` as the commit it ran at holds it, and P3 and P9 through `tools/nvim-probe.sh`.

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

## A presentation held back

P6 ran at commit `6da5e43abe2b4700faf00f0d5fb5181d22ee5f07` and exited 0, after the two runs that read the other bodies:

```sh
for d in edited shifted; do nix develop --command tools/webview-probe.sh --size 960x700 --markdown "$d.md" --js 'return document.body.innerHTML' >"$d.json"; done
{ printf 'window.__held = { edit: '; cat edited.json; printf ', shift: '; cat shifted.json; printf ' };\nreturn 1;\n'; } >bodies.js
nix develop --command tools/webview-probe.sh --size 960x700 --markdown held.md --js-file bodies.js --js-file held.js
```

`held.md` holds `# Alpha heading`, `Bravo paragraph opens the page.`, the tight item `Charlie item` holding the nested item `Delta nested`, `Echo paragraph follows.`, forty filler paragraphs and `Zulu paragraph closes.`, separated by blank lines. `edited.md` is it with the heading one character shorter, and `shifted.md` with the heading's line removed. `held.js` presents one-row frames whose `columns` is what `metrics()` answers just before each, as a front-end's grid follows the page, and reads the page after each.

- The heading presented at the paragraph's 100 columns left the paragraph's slot, its row and the scroll position as they stood, while `metrics()` answered the heading's 19.2 × 48 cell and 50 columns, `view()` named the paragraph and one `wolfgrid` went out. Presented at 50, the heading was drawn.
- The nested item presented at the heading's 50 columns was held back, and `metrics()` answered its 93. With nothing presented after it, the page drew it at 50 columns, its row 416 px short of the slot's right edge, 154 ms after the hold by a `MutationObserver`, with `document.visibilityState` reading `hidden`. Presented at 1 column, the range that stands, it was drawn at once.
- After a `swap()` of the edited body, the heading presented at the paragraph's columns left the paragraph behind its slot, with its row and the scroll as before, over the new body, whose heading read `Alpha headin`. After a `patch()` that replaced nothing, the nested item at the paragraph's columns did the same.
- After a `swap()` of the shifted body, the nested item presented at the paragraph's columns put the slot of the range `3-4` at the body's top, hiding the paragraph, whose unit is `1-3` there, and `Charlie item` on line 4.
- The paragraph, the range that stands, presented while the nested item was held back, was drawn, and nothing changed in the 1,500 ms after. A search line's frame of the nested item at the paragraph's columns was held back, and drawn once presented at its own.

The `lapse` steps of the active-range fixture `held.markdown`, run at commit `6da5e43abe2b4700faf00f0d5fb5181d22ee5f07` with the checker made to report each one's `lapsed`, read the milliseconds from the present step before it to the poll that saw the page draw what it held back. They read 1152, 860 and 813 ms in Traditional, Modern and Manuscript in a never-shown `WKWebView` on the macOS worker, and 153, 153 and 154 ms in WebKitGTK under `cage` on the Linux worker, against core's `HOLD_MS`.

## A code block's strip and its line background

The readings behind [The strip](crates-wolf-core-src-markdown-decisions-active-range-strip.md#the-strip). P7 to P9 ran at commit `99b21c10fd4ac6ec436c6c9f433f091b244b0b7a`, each exiting 0.

P7 read which unit elements have a left border or padding or paint a background, and printed `[["PRE",24,"0px"]]` in Traditional and Modern and `[["PRE",16.799999,"0px"]]` in Manuscript: the code block alone, with no first-line indent. A scratch page of headings 2 to 6, a task list, a definition, `details`, a tilde fence, an indented block, a footnote and display math read the same: its `pre` elements alone, the tilde fence's and the indented block's among them.

```sh
for t in traditional modern manuscript; do nix develop --command tools/webview-probe.sh --theme "$t" --markdown crates/wolf-core/tests/testdata/active-range/kinds.markdown --js "return Array.from(document.querySelectorAll('[data-wolf-unit]'), (e) => [e.tagName, getComputedStyle(e)]).filter(([, s]) => s.backgroundColor !== 'rgba(0, 0, 0, 0)' || parseFloat(s.borderLeftWidth) + parseFloat(s.paddingLeft) > 0).map(([t, s]) => [t, parseFloat(s.borderLeftWidth) + parseFloat(s.paddingLeft), s.textIndent])"; done
```

P8 read the computed `background-color` of a `div` given each colour, and whether the page's pattern and `/^transparent$|,\s*0\)$/` take it for one that paints nothing. It printed `[["rgba(0, 0, 0, 0)",true,true],["rgb(255, 255, 0)",false,true],["rgb(0, 0, 0)",false,true],["rgba(255, 0, 0, 0)",true,true],["rgba(255, 0, 0, 0.5)",false,false],["color(srgb 1 0 0 / 0)",true,false],["oklch(0.5 0.1 200 / 0)",true,false],["rgba(44, 46, 51, 0)",true,true]]`. A scratch program that loaded the same colours in a `WebKitWebView` under the smokes' `cage` on the Linux worker read each the same.

```sh
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/active-range/cell.markdown --js "return ['transparent', 'rgb(255, 255, 0)', '#000', 'rgba(255, 0, 0, 0)', 'rgba(255, 0, 0, 0.5)', 'color(srgb 1 0 0 / 0)', 'oklch(0.5 0.1 200 / 0)', '#2c2e3300'].map((v) => { const d = document.body.appendChild(document.createElement('div')); d.style.backgroundColor = v; const bg = getComputedStyle(d).backgroundColor; d.remove(); return [bg, /^transparent\$|^rgba\(.*,\s*0\)\$|\/\s*0\)\$/.test(bg), /^transparent\$|,\s*0\)\$/.test(bg)]; })"
```

P9 ran in the Linux dev shell, whose `WOLF_TEST_ORLANDO_DIR` is the vendored orlando at the commit `bazel/orlando/extensions.bzl` pins, attached through `init.lua` as the bundle attaches it. In the window's rows 2 to 7, the fences and the lines between them, an empty one included, every cell to the last column drew in hl 20, `{"background":2895411}`, and in rows 1 and 8, the blank lines around the block, and row 11, the indented block, in hl 0. The `--eval` printed `["#2c2e33","#4f5258"]`, `OrlandoCodeBlock`'s and `Visual`'s backgrounds.

After `V` on row 3, its text from column 1 drew in `Visual`, the cursor's cell keeping its colour, and after `v` `j` from its first column, its text from column 0; under both its cells past the text stayed in hl 20.

````sh
d="$WOLF_TEST_ORLANDO_DIR"; [ -d "$d/orlando/plugin" ] && d="$d/orlando"; p=$(mktemp -d /tmp/p.XXXXXX)
printf '%s\n' "vim.opt.runtimepath:prepend(\"$d\")" "vim.cmd.runtime(\"plugin/orlando.lua\")" > "$p/orl.lua"
printf '%s\n' 'Para.' '' '```rust' 'fn main() {' '' '    x();' '}' '```' '' 'After.' '' '    indented' '' 'End.' > "$p/doc.md"
tools/nvim-probe.sh --wolf --ui 30x16 --hl --only grid_line,hl_attr_define --lua "$p/orl.lua" --ex "edit $p/doc.md" --keys 4G0V --keys "<Esc>4G0vj" --eval "[synIDattr(synIDtrans(hlID(\"OrlandoCodeBlock\")), \"bg#\"), synIDattr(synIDtrans(hlID(\"Visual\")), \"bg#\")]"
````

## An empty item after its slot

The readings behind [Hiding in place](crates-wolf-core-src-markdown-decisions-active-range.md#hiding-in-place), P10, in `WKWebView` 22626.1.17.11.7 on macOS 27.3.1 (26C91) and in WebKitGTK 2.54.1 on the Linux worker, where each command ran as `./tools/webview-probe.sh` through `regina on linux`.

The `WKWebView` readings ran on the page logic of commit `529c6bb30cf604bd0c6a93c1293502ef615d8bc2`, whose `release()` builds no empty item anew, and the WebKitGTK ones on that of commit `6576f149c9788cc2970672337edf2ff88949f728`, whose `release()` does. `empty-li.md` and `lists.md` are under [The scratch files](#the-scratch-files), with every script here.

`li-edit.js` activates the empty item, moves the range to the item above it, deactivates, waits 200 ms and swaps the body in again, reading each `li`'s height after each:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/empty-li.md" --js-file "$p/li-edit.js"
nix develop --command tools/webview-probe.sh --theme manuscript --markdown "$p/empty-li.md" --js-file "$p/li-edit.js"
```

`WKWebView` printed `{"before":[48,24,24,24,24,24,24],"active":[48,24,24,51.75,24,24,24],"movedAway":[48,24,51.75,0,24,24,24],"released":[48,24,24,0,24,24,24],"later":[48,24,24,0,24,24,24],"swapOk":true,"afterSwap":[48,24,24,24,24,24,24]}`, and in Manuscript the same with 25 for 24 and 50 for 48. WebKitGTK printed `{"before":[48,24,24,24,24,24,24],"active":[48,24,24,51.75,24,24,24],"movedAway":[48,24,51.75,24,24,24,24],"released":[48,24,24,24,24,24,24],"later":[48,24,24,24,24,24,24],"swapOk":true,"afterSwap":[48,24,24,24,24,24,24]}`, and in Manuscript the same with 25 and 50.

`li-raw2.js` acts with no page logic on a clone of the first list's empty item, `<li data-wolf-unit="4-4 …"></li>`, one variant to a clone, and reads its height during, after, and after another layout:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/lists.md" --js-file "$p/li-raw2.js"
```

In `WKWebView` each variant read 24 before:

| Variant                                                                                         | Reading                               |
| ----------------------------------------------------------------------------------------------- | ------------------------------------- |
| R1, `list-style-type: none !important`, a layout, the style restored                            | `during` 0, `after` 24                |
| R3, the slot alone: a `div` 51.75 px tall appended, a layout, removed                           | `during` 51.75, `after` 0, `forced` 0 |
| R4, as the page does: the slot appended, `none`, a layout, the slot removed, the style restored | `after` 0                             |
| R10, R4 with no layout while the slot stood                                                     | `after` 24                            |
| R5, R4 then `display: none !important`, `getComputedStyle(li).display` read, the style restored | `after` 24                            |
| R5b, R4 then `display: none !important`, a layout, the style restored                           | `after` 24                            |
| R5c, R4 then `display: none !important` and the style restored with nothing read between        | `after` 0                             |
| R6, R4 then `list-style-type: square`, a layout, restored                                       | 0 throughout                          |
| R7, R4 then `list-style-position: inside`, a layout, restored                                   | `mid` 24, `after` 0                   |
| R8, R4 with `list-style-type: ""`                                                               | `after` 0                             |
| R9, R4 with `display: block` in place of `list-style-type: none`                                | `after` 24                            |
| R11 and R12, R4 then an empty text node, or a zero-width space, appended and removed            | `after` 0                             |

So what loses the item's line is a block laid out inside the empty item and then removed, and one style resolution with the item undisplayed builds the line again. In WebKitGTK every variant read 24 `before`, `after` and `forced`.

`li-logic.js` activates each item of `lines-a.js`' lines alone through the page logic and deactivates it, and `li-logic2.js` then activates each line from the one before, reading every `li`'s height and the top of the paragraph after the lists. A first step `li-marker-sheet.js` gives each marker a 60 px font, so each item's first line takes the marker's height:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/lists.md" --js-file "$p/lines-a.js" --js-file "$p/li-logic.js" --js-file "$p/li-logic2.js"
nix develop --command tools/webview-probe.sh --markdown "$p/lists.md" --js-file "$p/li-marker-sheet.js" --js-file "$p/lines-a.js" --js-file "$p/li-logic.js" --js-file "$p/li-logic2.js"
```

The lines are an item with text and a nested list, the nested item, an item with text, the empty item, the outer and inner items of `- - lima inner`, the loose items of an ordered list and its tight ones. In `WKWebView` every item read its height back after its release but the empty one, which read 0, and the paragraph's top moved from 336 to 312. With the marker sheet each item's first line read 39.41 px where it read 24, and after its release every item but the empty one read 39.41 again, so a released item with text lays its marker out again; whether it paints is a person's check.

A draft of the rebuild `release()` carries, installed by a first step `delete window.__wolfInPlace;` and a step holding the drafted script, which this note does not hold, then had `li-edit.js` read `"released"` and `"later"` as `[48,24,24,24,24,24,24]` in `WKWebView`, and in Manuscript with 25 for 24 and 50 for 48, and `li-logic.js` read every height back with and without the marker sheet, the paragraph at 336, and at 471 with the sheet.

## The scratch files

`held.js`:

```js
const W = window.__wolfInPlace;
W.metrics();
await document.fonts.ready;
let events = 0;
window.addEventListener("wolfgrid", () => {
  events += 1;
});
const run = (text, cells) => ({ col: 0, cells, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
let act = 0;
// A one-row presentation of lines `u` wrapped at `columns`, its row as long as they are.
const pres = (u, columns, o = {}) => {
  if (o.acted !== false) act += 1;
  return {
    frame: { version: o.version || 1, first: u[0], last: u[1], rows: 1, anchor: 0, act, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, land: { seq: 0, row: null }, search: !!o.search, search_row: o.search ? 0 : null, columns },
    lines: [[run("x".repeat(columns), columns)]],
    cursor: { row: 0, col: 0, shape: "Block", percentage: 0, text: "x", bold: false, italic: false, fill: null, glyph: null },
    focused: true,
  };
};
// The columns a front-end's grid has once it follows the page.
const cols = () => W.metrics().columns;
const shows = (word) => {
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n; n = w.nextNode()) {
    if (n.data.includes(word) && !n.parentElement.closest(".wolf-slot")) {
      const r = document.createRange();
      r.selectNodeContents(n);
      return r.getClientRects().length > 0;
    }
  }
  return null;
};
const read = (label) => {
  const slot = document.querySelector(".wolf-slot");
  const sr = slot ? slot.getBoundingClientRect() : null;
  const spans = Array.from(document.querySelectorAll(".wolf-slot .wolf-row > span"));
  const m = W.metrics();
  const v = W.view();
  return {
    label,
    events,
    y: window.scrollY,
    slot: sr && [sr.left, sr.top, sr.width, sr.height].map((x) => +x.toFixed(2)),
    reach: sr && spans.length ? +(Math.max(...spans.map((s) => s.getBoundingClientRect().right)) - sr.right).toFixed(2) : null,
    cell: m && [+m.width.toFixed(3), m.height, m.columns],
    view: v && JSON.parse(v).frame,
    shown: ["Alpha", "Bravo", "Charlie", "Delta"].filter((w) => shows(w) === false),
  };
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const out = [];
W.present(pres([3, 4], cols()), window.scrollY);
out.push(read("1 paragraph 3-4"));
W.present(pres([1, 2], cols()), window.scrollY);
out.push(read("2 heading 1-2 at the paragraph's columns"));
W.present(pres([1, 2], cols(), { acted: false }), window.scrollY);
out.push(read("3 heading 1-2 at its own"));
W.present(pres([6, 7], cols()), window.scrollY);
out.push(read("4 nested item 6-7 at the heading's columns"));
const t0 = performance.now();
let drawn = null;
const watch = new MutationObserver(() => {
  if (drawn === null) drawn = Math.round(performance.now() - t0);
});
watch.observe(document.body, { subtree: true, childList: true, attributes: true });
while (drawn === null && performance.now() - t0 < 5000) await sleep(5);
watch.disconnect();
out.push({ ...read("5 nothing presented after 4"), drawnAfterMs: drawn, visibility: document.visibilityState });
W.present(pres([6, 7], 1, { acted: false }), window.scrollY);
out.push(read("6 nested item 6-7 at 1 column"));
W.present(pres([3, 4], cols()), window.scrollY);
W.present(pres([3, 4], cols(), { acted: false }), window.scrollY);
out.push(read("7 paragraph 3-4 drawn"));
let y = window.scrollY;
W.swap(window.__held.edit, 2);
W.present(pres([1, 2], cols(), { version: 2 }), y);
out.push({ ...read("8 swap of the edited body, heading 1-2 at the paragraph's columns"), heading: document.querySelector("h1").textContent });
W.present(pres([1, 2], cols(), { version: 2, acted: false }), window.scrollY);
W.present(pres([3, 4], cols(), { version: 2 }), window.scrollY);
W.present(pres([3, 4], cols(), { version: 2, acted: false }), window.scrollY);
out.push(read("9 paragraph 3-4 of version 2 drawn"));
y = window.scrollY;
W.swap(window.__held.shift, 3);
W.present(pres([5, 6], cols(), { version: 3 }), y);
out.push(read("10 swap of the shifted body, nested item 5-6 at the paragraph's columns"));
W.present(pres([5, 6], cols(), { version: 3, acted: false }), window.scrollY);
W.present(pres([2, 3], cols(), { version: 3 }), window.scrollY);
W.present(pres([2, 3], cols(), { version: 3, acted: false }), window.scrollY);
out.push(read("11 paragraph 2-3 of version 3 drawn"));
y = window.scrollY;
const patched = W.patch({ from: 3, to: 4, parts: document.body.children.length - 1, replace: [], moves: [] });
W.present(pres([5, 6], cols(), { version: 4 }), y);
out.push({ ...read("12 patch, nested item 5-6 at the paragraph's columns"), patched });
W.present(pres([2, 3], cols(), { version: 4, acted: false }), window.scrollY);
out.push(read("13 paragraph 2-3, the range that stands"));
await sleep(1500);
out.push(read("14 1500 ms later"));
W.present(pres([5, 6], cols(), { version: 4, search: true }), window.scrollY);
out.push(read("15 a search line's frame of 5-6 at the paragraph's columns"));
W.present(pres([5, 6], cols(), { version: 4, search: true, acted: false }), window.scrollY);
out.push(read("16 that frame at its own columns"));
return out;
```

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

`empty-li.md`:

```markdown
- india item
  - juliet nested
- kilo item
-
- - lima inner

1. mike loose

Para after.
```

`lists.md`:

```markdown
- india item
  - juliet nested
- kilo item
-
- - lima inner

1. mike loose

2. november loose

3. oscar tight
4. papa tight

Para after.
```

`li-edit.js`:

```js
const L = window.__wolfInPlace;
const read = () => Array.from(document.querySelectorAll("li")).map((li) => Math.round(li.getBoundingClientRect().height * 100) / 100);
const out = { before: read() };
L.activate(4, 4, 51.75);
out.active = read();
L.activate(3, 3, 51.75);
out.movedAway = read();
L.deactivate();
out.released = read();
void document.body.offsetHeight;
await new Promise((r) => setTimeout(r, 200));
out.later = read();
const html = document.body.innerHTML;
const ok = L.swap(html);
out.swapOk = ok;
out.afterSwap = read();
return out;
```

`li-raw2.js`:

```js
// Raw DOM variants, each on its own clone of the first list's empty item (child index 2).
const first = document.querySelector("ul");
const r2 = (v) => Math.round(v * 100) / 100;
const variants = {};
const force = () => void document.body.offsetHeight;
const restore = (el, style) => (style === null ? el.removeAttribute("style") : el.setAttribute("style", style));
const run = (name, f) => {
  const ul = first.cloneNode(true);
  document.body.appendChild(ul);
  const li = Array.from(ul.children).filter((n) => n.tagName === "LI")[2];
  const h = () => r2(li.getBoundingClientRect().height);
  const out = { html: li.outerHTML.slice(0, 160), before: h() };
  f(li, ul, out, h);
  out.after = h();
  force();
  out.forced = h();
  variants[name] = out;
};
const slotIn = (li) => {
  const d = document.createElement("div");
  d.style.height = "51.75px";
  li.appendChild(d);
  return d;
};
const none = (li) => li.style.setProperty("list-style-type", "none", "important");
run("R0 control", () => {});
run("R1 none, layout, restore", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  none(li);
  force();
  out.during = h();
  restore(li, s);
});
run("R2 none, no layout, restore", (li) => {
  const s = li.getAttribute("style");
  none(li);
  restore(li, s);
});
run("R3 slot only", (li, ul, out, h) => {
  const d = slotIn(li);
  force();
  out.during = h();
  d.remove();
});
run("R4 as the page", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  out.during = h();
  d.remove();
  restore(li, s);
});
run("R4b as the page, style restored before the slot goes", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  restore(li, s);
  d.remove();
});
run("R4c as the page, restore, layout, then slot goes", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  restore(li, s);
  force();
  out.mid = h();
  d.remove();
});
run("R5 R4 then display none, style read, restore", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  d.remove();
  restore(li, s);
  force();
  out.broken = h();
  li.style.setProperty("display", "none", "important");
  void getComputedStyle(li).display;
  restore(li, s);
});
run("R5b R4 then display none, layout, restore", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  d.remove();
  restore(li, s);
  force();
  li.style.setProperty("display", "none", "important");
  force();
  restore(li, s);
});
run("R5c R4 then display none, restore, no read between", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  d.remove();
  restore(li, s);
  force();
  li.style.setProperty("display", "none", "important");
  restore(li, s);
});
run("R6 R4 then list-style-type square, layout, restore", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  d.remove();
  restore(li, s);
  force();
  li.style.setProperty("list-style-type", "square", "important");
  force();
  out.mid = h();
  restore(li, s);
});
run("R7 R4 then list-style-position inside, layout, restore", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  d.remove();
  restore(li, s);
  force();
  li.style.setProperty("list-style-position", "inside", "important");
  force();
  out.mid = h();
  restore(li, s);
});
run('R8 as the page with list-style-type ""', (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  li.style.setProperty("list-style-type", '""', "important");
  force();
  out.during = h();
  d.remove();
  restore(li, s);
});
run("R9 as the page with display block in place of list-style-type none", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  li.style.setProperty("display", "block", "important");
  force();
  out.during = h();
  d.remove();
  restore(li, s);
});
run("R10 slot then none, no layout, restore, slot goes", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  d.remove();
  restore(li, s);
});
run("R11 R4 then an empty text node appended and removed", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  d.remove();
  restore(li, s);
  force();
  const t = document.createTextNode("");
  li.appendChild(t);
  force();
  out.mid = h();
  t.remove();
});
run("R12 R4 then a zero-width space appended, layout, removed", (li, ul, out, h) => {
  const s = li.getAttribute("style");
  const d = slotIn(li);
  none(li);
  force();
  d.remove();
  restore(li, s);
  force();
  const t = document.createTextNode("​");
  li.appendChild(t);
  force();
  out.mid = h();
  t.remove();
});
for (let i = 0; i < Object.keys(variants).length; i += 1) document.body.lastElementChild.remove();
return variants;
```

`lines-a.js`:

```js
window.__lines = [1, 2, 3, 4, 5, 7, 9, 11, 12];
return window.__lines;
```

`li-logic.js`:

```js
// Each item activated alone and released by deactivate(), then by activate() of the next line.
const L = window.__wolfInPlace;
const r2 = (v) => Math.round(v * 100) / 100;
const lis = () => Array.from(document.querySelectorAll("li"));
const read = () => lis().map((li) => r2(li.getBoundingClientRect().height));
const para = () => {
  const ps = Array.from(document.querySelectorAll("p"));
  const p = ps[ps.length - 1];
  return r2(p.getBoundingClientRect().top + window.scrollY);
};
const lst = () => lis().map((li) => getComputedStyle(li).listStyleType);
const lines = window.__lines;
const out = { before: read(), para: para(), lst: lst(), byDeactivate: {}, byActivate: {} };
for (const n of lines) {
  L.activate(n, n, 51.75);
  const active = read();
  L.deactivate();
  out.byDeactivate[n] = { active, released: read(), para: para(), lst: lst() };
}
return out;
```

`li-logic2.js`:

```js
const L = window.__wolfInPlace;
const r2 = (v) => Math.round(v * 100) / 100;
const read = () => Array.from(document.querySelectorAll("li"), (li) => r2(li.getBoundingClientRect().height));
const out = {};
const lines = window.__lines;
for (let i = 0; i < lines.length - 1; i += 1) {
  L.activate(lines[i], lines[i], 51.75);
  L.activate(lines[i + 1], lines[i + 1], 51.75);
  out[lines[i] + "->" + lines[i + 1]] = read();
}
L.deactivate();
out.end = read();
return out;
```

`li-marker-sheet.js`:

```js
// A sheet before any activation, so that each item's marker sets its first line's height.
const sheet = document.createElement("style");
sheet.textContent = "li::marker { font-size: 60px; }";
document.head.appendChild(sheet);
void document.body.offsetHeight;
await new Promise((r) => setTimeout(r, 100));
return Array.from(document.querySelectorAll("li"), (li) => Math.round(li.getBoundingClientRect().height * 100) / 100);
```

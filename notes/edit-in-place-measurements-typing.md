# Typing in a long document

Last verified at commit `6fa12c883b64f8af6ffc1261ce765e8dde2333ab`.

It holds what typing in a long document costs an edit pane that edits in place: the commands that time the page, Neovim and core on the long document, what each read on the macOS and Linux workers, and the orchestrator's readings of the page before any fix. A user reported that changes can take several seconds to display after typing in a novel of 1.2 MB in about 21,700 lines, and a later task designs from these readings.

Each reading names its document. The long document is what `generate` in [`long_document.rs`](../crates/wolf-core/src/markdown/long_document.rs) writes, by default `DEFAULT_LINES` lines: a title, then `##` chapters of paragraphs hard-wrapped at `WRAP` columns, most of them short, each chapter with one list, one block quote and one footnote. The orchestrator's file had the user's file's shape and is in no tree, and [The turn to a window shown whole](edit-in-place-measurements-whole-page.md) generates a book of its own with an `awk` line.

## The commands

From the repository root, for the long document of `DEFAULT_LINES` lines, or with `--lines N` or `-- N` for another count:

```sh
nix develop --command tools/page-cost.sh
nix develop --command bazel run -c opt //crates/wolf-core:typing_cost                   # macOS
nix develop --command cargo run --release --locked -p wolf-core --example typing_cost   # Linux
```

`tools/page-cost.sh` loads the document through `tools/webview-probe.sh --markdown` in the view of its `size` under its `root_style`, a capped page's, those of the orchestrator's readings below, and runs [`page-cost.js`](../tools/page-cost.js) in the page, after `PREVIEW_PATCH_JS` cut from `markdown.rs` as `previewPatch`. Its first step defines the groups of costs and answers the page's shape, and each later step runs one group. A group runs once untimed and then `RUNS` times, and a line gives a cost's best and median in milliseconds.

A cost is its calls and the layout after them, which a read of `document.documentElement.scrollHeight` forces, but for the `swap` and `frame` groups, whose layouts have lines of their own. A cost under a few milliseconds is a loop of `LOOP` calls divided, since the page's clock reads whole milliseconds in `WKWebView` and in WebKitGTK. Each cost stands at the first paragraph from the middle on whose neighbours are paragraphs a blank line away, and a cost near the top at the sixth paragraph. The groups, in the order the command runs them:

- `swap`: with nothing active, `swap()` of the page's own body, then the layout after it.
- `frame`: what a front-end's script does when a frame names a new body, `swap()` and then `present()` with the scroll position read before, then the layout after them.
- `patch`: the paragraph near the top edited by a [patch](../specs/edit-in-place-page.md#the-patch) of its part, and that split in two with the lines of every later part moved, each over a fresh swap that names the body's version, then `present()` with the scroll position read before.
- `previewRule`: the paragraph near the top edited and brought in by the preview's patch rule, over a fresh swap and its layout, its new body parsed in the time; the body goes back after it.
- `neighbours`: `present()` of the paragraph after the active one, and of the one before it.
- `slot`: `present()` of the active range with one row fewer, then with the row back, near the top and in the middle.
- `replace`: a paragraph outside the range, the sixth or the second after the active one, replaced by a parse of its own HTML, then by a copy holding the first half of its text.
- `turns`: as `turns.js` presents them, the turn to the window shown whole, a typed redraw in it after a scroll of 500 px, the turn back, and a landing with row 10 on the paragraph 50 below.
- `layout`: the body 8 px narrower and back, a layout of the whole body each time.
- `typed`: `present()` of a typed character, the range unchanged and `act` raised, then `view()`.
- `swapAgain`: with nothing active, the `swap` group's `swap()` after the `typed` group, which a range its calls left would make dearer ([Live ranges from `view()`](#live-ranges-from-view)).

`typing_cost` starts a core on the pinned Neovim at `COLS` by `ROWS` cells with the edit-in-place setting on, opens a temp copy of the document, and puts the cursor in insert mode at `COLUMN` of the first line of the first unit from the middle on that has two lines or more and a first line longer than `COLUMN + 10` characters. Its doc comment lists what it times, and each line gives the samples' count, their least, their median and their 90th percentile.

## The readings

On 2026-12-24. The macOS worker is an Apple M4 Pro under macOS 27.0.1, with WebKit 22625.1.29.11.28, and the Linux worker the `AMD RYZEN AI MAX+ 395 w/ Radeon 8060S` its `/proc/cpuinfo` names under Linux 7.3.8, with WebKitGTK 2.54.1 under `cage`'s headless backend. Neovim is v0.12.6 on both.

### The page

`tools/page-cost.sh` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 27451 child nodes, 24367 elements, 3137248 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
swap() of the whole body                              48.0      51.0
the layout after the swap                            324.0     325.0
a new body: swap() and present()                     381.0     387.0
a new body: the layout after them                      0.0       1.0
present() of the unit after the active one           166.0     167.0
present() of the unit before it                      303.0     303.0
the slot loses a row, near the top                   277.0     280.0
the slot gains a row, near the top                     5.0       6.0
the slot loses a row, in the middle                  145.0     146.0
the slot gains a row, in the middle                    5.0       5.0
a paragraph replaced by a copy, near the top           8.0       9.0
a paragraph replaced by half, near the top           285.0     296.0
a paragraph replaced by a copy, in the middle         20.0      20.0
a paragraph replaced by half, in the middle          156.0     157.0
the turn to the window shown whole                     2.8       2.9
a typed redraw shown whole                             1.5       1.6
the turn back                                          1.1       1.1
a landing with a row                                 162.0     163.0
a layout of the whole body                           313.5     314.0
present() of a typed character                         3.9       5.6
view() after it                                        3.5       3.7
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 27451 child nodes, 24367 elements, 3137248 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
swap() of the whole body                             105.0     111.0
the layout after the swap                            706.0     710.0
a new body: swap() and present()                     839.0     844.0
a new body: the layout after them                      0.0       1.0
present() of the unit after the active one           367.0     372.0
present() of the unit before it                      662.0     665.0
the slot loses a row, near the top                   577.0     580.0
the slot gains a row, near the top                    15.0      16.0
the slot loses a row, in the middle                  299.0     299.0
the slot gains a row, in the middle                   14.0      14.0
a paragraph replaced by a copy, near the top          18.0      20.0
a paragraph replaced by half, near the top           603.0     603.0
a paragraph replaced by a copy, in the middle         46.0      46.0
a paragraph replaced by half, in the middle          342.0     343.0
the turn to the window shown whole                     8.3       8.3
a typed redraw shown whole                             3.9       3.9
the turn back                                          3.9       4.1
a landing with a row                                 362.0     369.0
a layout of the whole body                           683.5     684.5
present() of a typed character                        10.3      14.1
view() after it                                        6.2       6.4
```

### Neovim and core

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.459ms median=14.193ms p90=16.607ms
a backspace that joins two lines to its presentation: n=100 least=10.581ms median=14.316ms p90=33.298ms
a move to the next unit to its presentation: n=100 least=11.729ms median=17.799ms p90=22.787ms
render_body_with_projection of the text: n=20 least=13.439ms median=13.819ms p90=14.019ms, a body of 3137250 bytes
an edit after a pause to its body's publication: n=20 least=81.150ms median=92.680ms p90=95.115ms
that publication to the frame that names the body: n=20 least=3.163ms median=4.610ms p90=5.593ms
presentation::build with a search highlighted: n=200 least=0.011ms median=0.011ms p90=0.013ms, a string of 5949 bytes over a body of 3137250
search_paint with a search highlighted: n=200 least=0.295ms median=0.302ms p90=0.326ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.722ms median=14.681ms p90=19.483ms
a backspace that joins two lines to its presentation: n=100 least=10.600ms median=14.520ms p90=19.793ms
a move to the next unit to its presentation: n=100 least=12.021ms median=13.987ms p90=15.727ms
render_body_with_projection of the text: n=20 least=15.412ms median=15.521ms p90=15.558ms, a body of 3137250 bytes
an edit after a pause to its body's publication: n=20 least=68.797ms median=77.641ms p90=83.707ms
that publication to the frame that names the body: n=20 least=5.046ms median=6.513ms p90=9.811ms
presentation::build with a search highlighted: n=200 least=0.012ms median=0.012ms p90=0.013ms, a string of 5949 bytes over a body of 3137250
search_paint with a search highlighted: n=200 least=0.322ms median=0.327ms p90=0.331ms, 5000 matches, a string of 107483 bytes
```

### With the parts

The readings above are of a body with no part, and these of one whose [parts](../specs/markdown-stylesheet.md#parts) wrap each top-level block, on the same workers. A `present()` of a typed character paid more there for the cell's probe, which the page logic of that time appended to the body at each call, as [A node that joins the body's children](crates-wolf-core-src-markdown-decisions-parts.md#a-node-that-joins-the-bodys-children) reads.

`tools/page-cost.sh` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
swap() of the whole body                              36.0      37.0
the layout after the swap                            330.0     330.0
a new body: swap() and present()                     380.0     381.0
a new body: the layout after them                      0.0       0.0
present() of the unit after the active one            12.0      14.0
present() of the unit before it                       13.0      14.0
the slot loses a row, near the top                     9.0       9.0
the slot gains a row, near the top                     9.0       9.0
the slot loses a row, in the middle                    8.0       9.0
the slot gains a row, in the middle                    9.0       9.0
a paragraph replaced by a copy, near the top           1.0       2.0
a paragraph replaced by half, near the top             3.0       3.0
a paragraph replaced by a copy, in the middle          1.0       2.0
a paragraph replaced by half, in the middle            2.0       2.0
the turn to the window shown whole                     0.8       0.8
a typed redraw shown whole                             0.1       0.3
the turn back                                          0.4       0.5
a landing with a row                                   5.0       5.0
a layout of the whole body                           286.0     287.0
present() of a typed character                         8.9       9.8
view() after it                                        3.5       3.8
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
swap() of the whole body                              93.0     101.0
the layout after the swap                            743.0     743.0
a new body: swap() and present()                     865.0     876.0
a new body: the layout after them                      0.0       0.0
present() of the unit after the active one            34.0      39.0
present() of the unit before it                       36.0      38.0
the slot loses a row, near the top                    23.0      24.0
the slot gains a row, near the top                    23.0      24.0
the slot loses a row, in the middle                   24.0      30.0
the slot gains a row, in the middle                   23.0      29.0
a paragraph replaced by a copy, near the top           3.0       4.0
a paragraph replaced by half, near the top            11.0      11.0
a paragraph replaced by a copy, in the middle          3.0       4.0
a paragraph replaced by half, in the middle            6.0       6.0
the turn to the window shown whole                     2.2       2.3
a typed redraw shown whole                             0.5       0.6
the turn back                                          1.3       1.4
a landing with a row                                  12.0      12.0
a layout of the whole body                           622.0     622.5
present() of a typed character                        23.0      24.1
view() after it                                        6.4       7.7
```

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.733ms median=14.292ms p90=17.010ms
a backspace that joins two lines to its presentation: n=100 least=10.602ms median=14.233ms p90=18.845ms
a move to the next unit to its presentation: n=100 least=10.537ms median=16.886ms p90=20.395ms
render_body_with_projection of the text: n=20 least=14.615ms median=15.168ms p90=15.234ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=85.057ms median=92.939ms p90=96.342ms
that publication to the frame that names the body: n=20 least=3.288ms median=4.421ms p90=5.399ms
presentation::build with a search highlighted: n=200 least=0.011ms median=0.012ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.286ms median=0.302ms p90=0.322ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=11.061ms median=15.096ms p90=21.717ms
a backspace that joins two lines to its presentation: n=100 least=11.478ms median=15.601ms p90=22.111ms
a move to the next unit to its presentation: n=100 least=11.048ms median=12.477ms p90=14.322ms
render_body_with_projection of the text: n=20 least=18.474ms median=18.655ms p90=18.857ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=77.910ms median=83.174ms p90=87.359ms
that publication to the frame that names the body: n=20 least=5.939ms median=8.278ms p90=10.033ms
presentation::build with a search highlighted: n=200 least=0.012ms median=0.012ms p90=0.012ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.328ms median=0.334ms p90=0.336ms, 5000 matches, a string of 107483 bytes
```

### Reading through the parts

These are of the page logic that reads through the body's parts ([why](crates-wolf-core-src-markdown-decisions-active-range.md#reading-through-the-parts)), on 2026-12-25 on the same workers, with the line the `swapAgain` group prints last.

`tools/page-cost.sh` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
swap() of the whole body                              38.0      39.0
the layout after the swap                            336.0     337.0
a new body: swap() and present()                     376.0     377.0
a new body: the layout after them                      0.0       0.0
present() of the unit after the active one             2.0       2.0
present() of the unit before it                        2.0       3.0
the slot loses a row, near the top                     0.0       1.0
the slot gains a row, near the top                     0.0       1.0
the slot loses a row, in the middle                    0.0       0.0
the slot gains a row, in the middle                    0.0       1.0
a paragraph replaced by a copy, near the top           1.0       2.0
a paragraph replaced by half, near the top             3.0       3.0
a paragraph replaced by a copy, in the middle          1.0       2.0
a paragraph replaced by half, in the middle            2.0       2.0
the turn to the window shown whole                     0.9       0.9
a typed redraw shown whole                             0.1       0.2
the turn back                                          0.5       0.5
a landing with a row                                   2.0       3.0
a layout of the whole body                           290.0     291.0
present() of a typed character                         0.1       0.2
view() after it                                        0.1       0.1
swap() after the typed group                          37.0      39.0
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
swap() of the whole body                              89.0      91.0
the layout after the swap                            722.0     730.0
a new body: swap() and present()                     819.0     830.0
a new body: the layout after them                      0.0       0.0
present() of the unit after the active one             6.0       7.0
present() of the unit before it                        8.0       8.0
the slot loses a row, near the top                     2.0       3.0
the slot gains a row, near the top                     2.0       2.0
the slot loses a row, in the middle                    1.0       2.0
the slot gains a row, in the middle                    1.0       2.0
a paragraph replaced by a copy, near the top           3.0       3.0
a paragraph replaced by half, near the top             9.0      10.0
a paragraph replaced by a copy, in the middle          3.0       3.0
a paragraph replaced by half, in the middle            5.0       6.0
the turn to the window shown whole                     2.2       2.3
a typed redraw shown whole                             0.6       0.6
the turn back                                          1.2       1.4
a landing with a row                                   7.0       8.0
a layout of the whole body                           613.5     615.0
present() of a typed character                         0.5       0.5
view() after it                                        0.1       0.1
swap() after the typed group                          92.0      95.0
```

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.496ms median=14.005ms p90=16.178ms
a backspace that joins two lines to its presentation: n=100 least=10.569ms median=14.370ms p90=18.293ms
a move to the next unit to its presentation: n=100 least=11.035ms median=16.207ms p90=20.956ms
render_body_with_projection of the text: n=20 least=15.128ms median=15.494ms p90=15.584ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=67.593ms median=92.678ms p90=96.276ms
that publication to the frame that names the body: n=20 least=3.301ms median=4.548ms p90=4.941ms
presentation::build with a search highlighted: n=200 least=0.011ms median=0.012ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.304ms median=0.329ms p90=0.343ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.641ms median=14.756ms p90=18.407ms
a backspace that joins two lines to its presentation: n=100 least=11.026ms median=15.160ms p90=20.910ms
a move to the next unit to its presentation: n=100 least=11.219ms median=12.609ms p90=14.494ms
render_body_with_projection of the text: n=20 least=18.130ms median=18.588ms p90=23.293ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=71.046ms median=77.065ms p90=83.079ms
that publication to the frame that names the body: n=20 least=4.631ms median=7.909ms p90=9.378ms
presentation::build with a search highlighted: n=200 least=0.012ms median=0.012ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.326ms median=0.331ms p90=0.337ms, 5000 matches, a string of 107483 bytes
```

### What the frame group holds

`a new body: swap() and present()` holds the new body's layout, since a `present()` straight after a `swap()` takes that layout. With the page logic that reads through the parts, such a `present()` took 334 to 345 ms on macOS and 729 to 735 ms on Linux, and 1 to 2 ms and 5 to 7 ms after a read of `scrollHeight`, which itself took 331 to 338 ms and 721 to 727 ms. With the logic of commit `938f7c10` the first read 340 to 349 ms and 750 to 763 ms, and the second 14 to 17 ms and 33 to 36 ms.

Over the long document as [Live ranges from `view()`](#live-ranges-from-view) writes it, with `$style` as it gives it and `install.js` as [The scripts](edit-in-place-measurements-whole-page.md#the-scripts) gives it, cut from either tree:

```sh
nix develop --command tools/webview-probe.sh --size 900x800 --root-style "$style" --markdown "$p/doc.md" --js 'window.__html = document.body.innerHTML; return 1' --js-file "$p/install.js" --js-file "$p/frame.js"
```

`frame.js`, whose lists give the four rounds in order: on Linux it answered `{"swap":[88,98,92,91],"layoutRead":[727,721,726,723],"presentAfterLayout":[5,5,7,5],"presentNoLayout":[735,734,729,729],"swapAndPresent":[826,818,821,820]}`, and `{"swap":[88,87,91,87],"layoutRead":[721,727,729,728],"presentAfterLayout":[33,36,36,34],"presentNoLayout":[750,757,763,753],"swapAndPresent":[837,836,833,846]}` with the logic of `938f7c10`:

```js
// Times the frame group's present() after a swap(), with and without a layout read between them.
const W = window.__wolfInPlace;
const html = window.__html;
const layout = () => document.documentElement.scrollHeight;
const clock = (f) => {
  const s = performance.now();
  f();
  return performance.now() - s;
};
const units = Array.from(document.querySelectorAll("p[data-wolf-unit]"), (el) => {
  const [first, last] = el.getAttribute("data-wolf-unit").split(" ")[0].split("-").map(Number);
  return { first, last };
});
const mid = units[Math.floor(units.length / 2)];
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
let act = 0;
const pres = (u) => ({
  frame: { version: 1, first: u.first, last: u.last, rows: 8, anchor: 0, act, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, land: { seq: 0, row: null } },
  lines: Array.from({ length: 8 }, (_, k) => [run("row " + k)]),
  cursor: { row: 0, col: 0, shape: "Block", percentage: 100, text: "r", bold: false, italic: false, fill: null, glyph: null },
  focused: true,
});
W.present(pres(mid), window.scrollY);
window.scrollTo(0, Math.round(W.slot().top - 200));
layout();
const out = { swap: [], layoutRead: [], presentAfterLayout: [], presentNoLayout: [], swapAndPresent: [] };
for (let r = 0; r < 4; r += 1) {
  const y = window.scrollY;
  out.swap.push(clock(() => W.swap(html)));
  out.layoutRead.push(clock(layout));
  out.presentAfterLayout.push(clock(() => W.present(pres(mid), y)));
  layout();
  const y2 = window.scrollY;
  out.swapAndPresent.push(
    clock(() => {
      W.swap(html);
      W.present(pres(mid), y2);
    }),
  );
  layout();
  const y3 = window.scrollY;
  W.swap(html);
  out.presentNoLayout.push(clock(() => W.present(pres(mid), y3)));
  layout();
}
return out;
```

### The patch

These are of the renderer that records each body's parts table, on 2026-12-25 on the same workers, where the line `patch from the body before a typed character` times [`patch`](../crates/wolf-core/src/markdown/patch.rs) from the body before a typed character to the body that holds it.

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.989ms median=13.949ms p90=16.200ms
a backspace that joins two lines to its presentation: n=100 least=10.694ms median=14.099ms p90=18.204ms
a move to the next unit to its presentation: n=100 least=11.447ms median=17.987ms p90=21.109ms
render_body_with_projection of the text: n=20 least=14.743ms median=14.943ms p90=15.151ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=70.545ms median=93.250ms p90=95.101ms
that publication to the frame that names the body: n=20 least=2.894ms median=4.687ms p90=4.973ms
patch from the body before a typed character: n=200 least=0.098ms median=0.101ms p90=0.109ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.011ms median=0.011ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.285ms median=0.295ms p90=0.318ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=11.571ms median=14.325ms p90=19.996ms
a backspace that joins two lines to its presentation: n=100 least=10.879ms median=14.548ms p90=22.642ms
a move to the next unit to its presentation: n=100 least=11.245ms median=13.798ms p90=15.586ms
render_body_with_projection of the text: n=20 least=18.668ms median=18.743ms p90=18.949ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=81.561ms median=84.253ms p90=86.638ms
that publication to the frame that names the body: n=20 least=4.909ms median=6.379ms p90=8.684ms
patch from the body before a typed character: n=200 least=0.709ms median=0.714ms p90=0.722ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.012ms median=0.013ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.330ms median=0.336ms p90=0.340ms, 5000 matches, a string of 107483 bytes
```

### With the patch

These are of the page logic that takes core's patch, on 2026-12-25 on the same workers, where the lines `a new body by a patch` and `a split by a patch` time the `patch` group against `a new body: swap() and present()`.

`tools/page-cost.sh` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
swap() of the whole body                              37.0      38.0
the layout after the swap                            332.0     332.0
a new body: swap() and present()                     370.0     371.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()          11.0      11.0
a split by a patch: patch() and present()             28.0      30.0
present() of the unit after the active one             2.0       3.0
present() of the unit before it                        2.0       3.0
the slot loses a row, near the top                     0.0       1.0
the slot gains a row, near the top                     0.0       1.0
the slot loses a row, in the middle                    0.0       1.0
the slot gains a row, in the middle                    0.0       0.0
a paragraph replaced by a copy, near the top           1.0       2.0
a paragraph replaced by half, near the top             3.0       4.0
a paragraph replaced by a copy, in the middle          1.0       2.0
a paragraph replaced by half, in the middle            2.0       3.0
the turn to the window shown whole                     0.8       0.9
a typed redraw shown whole                             0.2       0.2
the turn back                                          0.4       0.6
a landing with a row                                   2.0       3.0
a layout of the whole body                           287.5     288.0
present() of a typed character                         0.1       0.2
view() after it                                        0.0       0.1
swap() after the typed group                          37.0      38.0
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
swap() of the whole body                              98.0     101.0
the layout after the swap                            744.0     751.0
a new body: swap() and present()                     855.0     862.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()          32.0      32.0
a split by a patch: patch() and present()             78.0      79.0
present() of the unit after the active one             6.0       7.0
present() of the unit before it                        8.0       8.0
the slot loses a row, near the top                     2.0       2.0
the slot gains a row, near the top                     2.0       3.0
the slot loses a row, in the middle                    1.0       2.0
the slot gains a row, in the middle                    2.0       2.0
a paragraph replaced by a copy, near the top           4.0       4.0
a paragraph replaced by half, near the top            11.0      11.0
a paragraph replaced by a copy, in the middle          3.0       4.0
a paragraph replaced by half, in the middle            6.0       6.0
the turn to the window shown whole                     2.3       2.3
a typed redraw shown whole                             0.5       0.6
the turn back                                          1.3       1.3
a landing with a row                                   7.0       8.0
a layout of the whole body                           618.0     624.5
present() of a typed character                         0.5       0.5
view() after it                                        0.1       0.1
swap() after the typed group                          96.0     101.0
```

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.722ms median=14.325ms p90=29.476ms
a backspace that joins two lines to its presentation: n=100 least=10.994ms median=15.020ms p90=21.782ms
a move to the next unit to its presentation: n=100 least=10.822ms median=13.234ms p90=14.475ms
render_body_with_projection of the text: n=20 least=16.259ms median=16.752ms p90=16.952ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=59.411ms median=92.281ms p90=96.195ms
that publication to the frame that names the body: n=20 least=3.336ms median=4.428ms p90=5.380ms
patch from the body before a typed character: n=200 least=0.106ms median=0.120ms p90=0.121ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.011ms median=0.013ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.307ms median=0.328ms p90=0.340ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.532ms median=14.300ms p90=17.909ms
a backspace that joins two lines to its presentation: n=100 least=10.708ms median=14.717ms p90=21.439ms
a move to the next unit to its presentation: n=100 least=11.420ms median=13.986ms p90=15.914ms
render_body_with_projection of the text: n=20 least=18.366ms median=18.467ms p90=18.567ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=71.567ms median=75.726ms p90=80.286ms
that publication to the frame that names the body: n=20 least=5.012ms median=7.811ms p90=10.060ms
patch from the body before a typed character: n=200 least=0.681ms median=0.789ms p90=0.794ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.012ms median=0.012ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.322ms median=0.327ms p90=0.332ms, 5000 matches, a string of 107483 bytes
```

### The preview's patch rule

On 2026-12-25 on the same workers, `a new body by the preview patch rule` times the `previewRule` group. Its time holds the parse of the whole new body, as a preview's update makes it.

`tools/page-cost.sh` on macOS, of its lines:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
a new body by a patch: patch() and present()           9.0      10.0
a new body by the preview patch rule                  21.0      22.0
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
a new body by a patch: patch() and present()          27.0      28.0
a new body by the preview patch rule                  58.0      60.0
```

## Live ranges from `view()`

Under the page logic before it read through the body's parts, a `swap()` of the body after `page-cost.js`'s `typed` group, whose `view()` calls the group's runs repeat, cost many times what it cost before it. Each `view()` made a live `Range` for each unit outside the range that a run or a raw-markup block tags, in `formOf` of `ACTIVE_RANGE_SCRIPT`, and holding such ranges alone makes a `swap()` cost in proportion to their count. A swap after the references were dropped cost about as much, so the ranges outlived the step that dropped them.

The page logic keeps one live range and paints static ones ([Page rules](../specs/edit-in-place-page.md#page-rules)).

Over a scratch directory `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")`, the first command times one `swap()` before the `typed` group and two after it, and the loop one before and one after the references to `n` held ranges are dropped:

```sh
nix develop --command bazel run //crates/wolf-core:long_document > "$p/doc.md"                   # macOS
nix develop --command cargo run --locked --quiet -p wolf-core --example long_document > "$p/doc.md" # Linux
style='box-sizing:border-box;padding-top:16px;padding-right:16px;padding-bottom:16px;padding-left:16px;max-width:720px;margin-left:auto;margin-right:auto'
cat > "$p/swap-once.js" <<'EOF'
// Times one swap() of the page's own body.
const html = document.body.innerHTML;
const start = performance.now();
window.__wolfInPlace.swap(html);
return Math.round(performance.now() - start);
EOF
cat > "$p/hold.js" <<'EOF'
// Holds window.__n live Ranges, each over one list item's contents, round the items in turn.
const items = [...document.querySelectorAll('li')];
window.__held = Array.from({ length: window.__n }, (_, i) => {
  const r = document.createRange();
  r.selectNodeContents(items[i % items.length]);
  return r;
});
return [window.__held.length, items.length];
EOF
nix develop --command tools/webview-probe.sh --size 900x800 --root-style "$style" --markdown "$p/doc.md" --js-file tools/page-cost.js --js-file "$p/swap-once.js" --js "return window.__wolfPageCost('typed')" --js-file "$p/swap-once.js" --js-file "$p/swap-once.js"
for n in 0 5000 50000; do
  nix develop --command tools/webview-probe.sh --size 900x800 --root-style "$style" --markdown "$p/doc.md" --js "window.__n = $n; return 1" --js-file "$p/hold.js" --js-file "$p/swap-once.js" --js "window.__held = null; return 1" --js-file "$p/swap-once.js"
done
```

Under that logic, on macOS the swaps took 48 ms before the `typed` group and 23,908 and 24,296 ms after it. With 0, 5,000 and 50,000 ranges held over the long document's 417 list items they took 57, 1,788 and 28,673 ms, and 56, 1,777 and 28,618 ms after the references were dropped. On Linux they took 117 ms, then 16,185 and 21,279 ms, and 164, 4,521 and 55,830 ms, then 157, 4,630 and 48,193 ms.

With the page logic that reads through the parts, on 2026-12-25, the first command read 40 ms before the `typed` group and 38 and 38 ms after it on macOS, and 91, then 88 and 89 ms on Linux. Ranges held on purpose still cost a swap: with 0, 5,000 and 50,000 held, the swaps took 46, 222 and 2,965 ms on macOS, and 45, 221 and 2,876 ms after the references were dropped. On Linux they took 92, 507 and 4,837 ms, then 88, 508 and 89 ms, so there 50,000 dropped ranges stopped costing a swap and 5,000 did not.

## Before any fix

The orchestrator's readings, on an Apple M4 Pro on 2026-12-24, before the task that gave a note's label the class `wolf-beside-p`: the page in `WKWebView` through `tools/webview-probe.sh`, and Neovim through `tools/nvim-probe.sh --wolf --ui 81x38`. Its file's body held 27,190 child nodes, 24,410 elements and 3.1 MB of HTML, and the page was 367,832 px tall at a content width of 688 px. They are the record of the page before any fix.

| What the page does                                           | Time      |
| ------------------------------------------------------------ | --------- |
| `swap()` of the whole body                                   | 5,600 ms  |
| the layout that follows a `swap()`                           | 410 ms    |
| `swap()` with the label's rule deleted from the page         | 46 ms     |
| `present()` of a typed character, the range unchanged        | 3 to 6 ms |
| `view()` after it                                            | 4 to 9 ms |
| `present()` of the unit after the active one                 | 180 ms    |
| a slot that loses one row, in the middle of the document     | 165 ms    |
| the same slot near the document's top                        | 350 ms    |
| a slot that gains one row                                    | 2 ms      |
| one paragraph replaced by a copy of itself, the rule deleted | 1 to 9 ms |

Neovim was not the cost. A typed character took 0.3 to 0.5 ms in a window that shows the plain grid, and 3 to 4 ms in one that shows its page with a search highlighted. `wolf_set_unit_table` took 2.7 ms for 2,668 units, and reading every line of the buffer 0.65 ms.

Those came from `tools/nvim-probe.sh --wolf --ui 81x38 --only ''`, with an `--ex` step that opened the file, a `--lua` step that set `vim.on_key` to record `vim.uv.hrtime()` at each typed key and a `SafeState` autocommand to record the time since, and one `--keys` step for each key. The page's ran as `--js-file` steps of `tools/webview-probe.sh --size 900x800 --root-style 'box-sizing:border-box;padding-top:16px;padding-right:16px;padding-bottom:16px;padding-left:16px;max-width:720px;margin-left:auto;margin-right:auto' --markdown FILE`, each with these helpers:

```js
const W = window.__wolfInPlace;
const time = (f) => {
  const a = performance.now();
  const r = f();
  return [performance.now() - a, r];
};
const layout = () => document.documentElement.scrollHeight + document.body.lastElementChild.getBoundingClientRect().top;
const html = document.body.innerHTML;
const paras = [...document.querySelectorAll("p[data-wolf-unit]")];
const at = (k) => {
  const m = /^(\d+)-(\d+) /.exec(paras[k].getAttribute("data-wolf-unit"));
  return { first: Number(m[1]), last: Number(m[2]), el: paras[k] };
};
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const pres = (g, act, typed) => {
  const n = g.last - g.first + 1;
  return {
    frame: { version: 1, first: g.first, last: g.last, rows: n, anchor: 0, act, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, land: { seq: 0, row: null } },
    lines: Array.from({ length: n }, (_, k) => [run((k === 0 ? typed : "") + "row " + k + " of the raw source")]),
    cursor: { row: 0, col: typed.length, shape: "Block", percentage: 100, text: "r", bold: false, italic: false, fill: null, glyph: null },
    focused: true,
  };
};
const dropRule = (needle) => {
  for (const sheet of document.styleSheets) {
    for (let i = sheet.cssRules.length - 1; i >= 0; i -= 1) {
      if ((sheet.cssRules[i].selectorText ?? "").includes(needle)) {
        sheet.deleteRule(i);
      }
    }
  }
  layout();
};
```

The readings were taken with frames that held no `whole` and no `land`, which the page logic of the time read none of; `pres` builds both, as a frame of `present()` carries them. What each reading came from:

```js
// swap() of the whole body, then the layout: 5,600 ms and 410 ms; 46 ms after dropRule('.footnote-definition-label:has(').
layout();
const [swap] = time(() => W.swap(html));
const [after] = time(layout);
// A typed character and the view: 3 to 6 ms and 4 to 9 ms.
const A = at(Math.floor(paras.length / 2));
W.present(pres(A, 1, ""), window.scrollY);
layout();
const [typed] = time(() => W.present(pres(A, 2, "x"), window.scrollY));
const [view] = time(() => W.view());
// The unit after the active one: 180 ms.
const [next] = time(() => W.present(pres(at(Math.floor(paras.length / 2) + 1), 3, ""), window.scrollY));
// A block that loses and gains a row: 350 ms and 2 ms at paras[5], 165 ms and 2 ms at paras[1250].
const slot = document.createElement("div");
slot.style.height = "240px";
paras[5].parentNode.insertBefore(slot, paras[5]);
layout();
const [shrink] = time(() => {
  slot.style.height = "216px";
  layout();
});
const [grow] = time(() => {
  slot.style.height = "240px";
  layout();
});
// One hidden paragraph: 170 ms at paras[1250], 350 ms at paras[5], and 2 ms near the end; shown again, 2 ms.
const [hide] = time(() => {
  paras[1250].style.display = "none";
  layout();
});
```

## The causes

The orchestrator found three causes of the freeze, each read in the page. The page freezes for each swap of a body, at each pause in typing, and the typed characters wait behind it.

1. **One rule made a change to the body's children cost their count.** With `base.css`'s rule for a note's label, whose selector had `.footnote-definition-label:has(`, adding a node among the body's children cost time in proportion to the children before it. Deleting that rule from the loaded page took `swap()` from 5,600 ms to 46 ms.

   With it deleted, the last-block edge rule, whose selector has `:has(~ *:not(.wolf-src))`, and `math.css`'s rules with `:has(>` cost nothing that could be measured. The class `wolf-beside-p` replaced the rule ([Selector cost](../specs/markdown-stylesheet.md#selector-cost)).

2. **A block that gets shorter lays out every block below it.** A slot that lost a row, a unit that was hidden and a unit that was left each cost a layout of every paragraph below them, and a block that got taller cost 2 ms. `text-wrap: pretty` on the body makes a paragraph's layout about six times dearer: a layout of the whole body took 389 ms with it and 61 ms with `text-wrap: wrap`.
3. **The page logic did work in proportion to the document at each call.** `measure()` added a probe node to the body and removed it at each `present()` but a turn to or from the window shown whole once a cell was drawn, which took the drawn cell, and `view()`, `apply()`, `hit()` and `paint()` each walked every node of the body. The page logic reads through the body's parts instead ([Reading through the parts](crates-wolf-core-src-markdown-decisions-active-range.md#reading-through-the-parts)).

### What changed the second cause

Each with the label's rule deleted first, at `paras[5]`, as the time of a slot that shrinks by 24 px, by 240 px and by 1,200 px:

| The page                                                                                                | 24 px          | 240 px | 1,200 px | Page height |
| ------------------------------------------------------------------------------------------------------- | -------------- | ------ | -------- | ----------- |
| as it is                                                                                                | 364 ms         | 372 ms | 372 ms   | 367,832 px  |
| `body.wolf-markdown, body.wolf-markdown * { text-wrap: wrap !important; }`                              | 22 ms          |        |          | 366,944 px  |
| `body.wolf-markdown > .wolf-src { display: none !important; }`                                          | 1 ms           | 264 ms | 362 ms   | 367,832 px  |
| the body's child nodes moved into `div`s of 64 nodes each, all but the first node                       | 0 ms           | 1 ms   | 2 ms     | 367,880 px  |
| `body.wolf-markdown > :not(.wolf-src) { display: flow-root; }`, and the same with `contain: layout`     | 348 ms, 353 ms |        |          | 367,832 px  |
| `body.wolf-markdown > :not(.wolf-src) { content-visibility: auto; contain-intrinsic-size: auto 96px; }` | 4 ms           | 12 ms  | 13 ms    | 263,864 px  |
| `body.wolf-markdown { display: flex; flex-direction: column; }`                                         | 10 ms          |        |          | 371,168 px  |

The wrappers again, with the label's rule deleted, each wrapper starting at the run of position markers before a block and holding 16, 32 or 64 blocks, and the first block's top margin and the last block's bottom margin set to 0 by hand, since the edge rules no longer match them:

- The page stayed 367,832 px tall, and each of its 2,664 top-level blocks kept its top and its height to 1/64 px, at each size.
- A layout of the whole body took 422 to 425 ms.
- Replacing one wrapper by a parse of its own HTML, of that HTML with one paragraph cut to half its text, and of it with one paragraph removed, each followed by a layout: 2 to 5 ms at 16 and at 32 blocks, 7 to 11 ms at 64, near the document's top and in its middle.
- Adding 1 to the line of every position marker and unit tag after the wrapper, then a layout: 6 to 7 ms from the middle of the document, 10 to 13 ms from near its top.

A sample of the web content process during a loop of hiding and showing `paras[40]` put the time in `RenderBlockFlow::layoutBlockChild` of the body's children, under it `RenderBlockFlow::layoutInlineContent`, and most of that in `Layout::InlineContentConstrainer::computeParagraphLevelConstraints(TextWrapStyle)`.

The orchestrator's reading of why, from WebKit's source as it remembers it, is unmeasured. `layoutBlockChild` marks a child for layout when the greatest old top of the children before it lies below the child's new top, a check meant for floats, and a run of position markers between two blocks is a line box of no height, so the block after it trips the check whenever it moves up at all.

With the markers out of the layout only a block that moves up by more than the height of the block before it trips it, and a wrapper's children do not move against their wrapper, so the blocks in every wrapper after the first are not laid out.

The renderer writes such wrappers as parts of one block each ([the parts' decisions](crates-wolf-core-src-markdown-decisions-parts.md#a-part-for-each-block)).

## The turns

[Both turns](edit-in-place-measurements-whole-page.md#both-turns) has the turns to and from a window shown whole, on that note's `awk` book and on `click.markdown`. The `turns` group above presents them as its `turns.js` does, on the long document.

## For a person

For the user's other Mac and their own file, from the repository root, each command with the file's absolute path in place of the long document, since `bazel run` starts `typing_cost` in its runfiles:

```sh
nix develop --command tools/page-cost.sh /path/to/book.md
nix develop --command bazel run -c opt //crates/wolf-core:typing_cost -- /path/to/book.md
```

`typing_cost` types in a temp copy of the file and writes nothing else.

On a display, with a long document of their own, a person checks that a typed edit shows at once, as the [GNOME](../crates/wolf-gnome/tests/README.md#deliberate-test-gaps) and [macOS](../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-only-a-person-checks) test READMEs list.

## Unmeasured

- The user's own file, and their other Mac.
- The orchestrator's readings on WebKitGTK, and the scripts behind its Neovim readings, which are in no tree.
- A front-end's own scripts around the page logic, such as the follow of `__wolfUpdate` on macOS, which no group runs.

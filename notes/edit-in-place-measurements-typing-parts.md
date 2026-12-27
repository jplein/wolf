# Typing in a long document: the parts

Last verified at commit `6fa12c883b64f8af6ffc1261ce765e8dde2333ab`.

A part of [Typing in a long document](edit-in-place-measurements-typing.md), whose commands take these readings: of a body in parts, and of the page logic that reads through them.

## With the parts

[The first readings](edit-in-place-measurements-typing.md#the-readings) are of a body with no part, and these of one whose [parts](../specs/markdown-stylesheet.md#parts) wrap each top-level block, on the same workers. A `present()` of a typed character paid more there for the cell's probe, which the page logic of that time appended to the body at each call, as [A node that joins the body's children](crates-wolf-core-src-markdown-decisions-parts.md#a-node-that-joins-the-bodys-children) reads.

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

## Reading through the parts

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

## What the frame group holds

`a new body: swap() and present()` holds the new body's layout, since a `present()` straight after a `swap()` takes that layout. With the page logic that reads through the parts, such a `present()` took 334 to 345 ms on macOS and 729 to 735 ms on Linux, and 1 to 2 ms and 5 to 7 ms after a read of `scrollHeight`, which itself took 331 to 338 ms and 721 to 727 ms. With the logic of commit `938f7c10` the first read 340 to 349 ms and 750 to 763 ms, and the second 14 to 17 ms and 33 to 36 ms.

Over the long document as [Live ranges from `view()`](edit-in-place-measurements-typing-causes.md#live-ranges-from-view) writes it, with `$style` as it gives it and `install.js` as [The scripts](edit-in-place-measurements-whole-page.md#the-scripts) gives it, cut from either tree:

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

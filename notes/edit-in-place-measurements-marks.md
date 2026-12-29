# A match's marker on an edit-in-place page

Last verified at commit `71dd9a40c916a698e223a875428bbb07112d0f0c`.

It holds what the markers of [a match with no rendered text](../specs/page-search.md#a-match-with-no-rendered-text) cost a page, the readings behind [the band the page draws them in](crates-wolf-core-src-markdown-decisions-projection.md#a-match-with-no-rendered-text).

What 5,000 points cost over the `long_document` example's output (21,700 lines, 1,199,126 bytes), each value a run's, two runs a column, on 2026-12-28 on the workers [Typing in a long document](edit-in-place-measurements-typing.md#the-readings) names, against this page logic. `marks-unbanded.js` places every marker by a prototype of its own, and `marks-cost.js` paints them through the page logic's band. Each clock reads whole milliseconds in `WKWebView`.

| Over 5,000 points, in ms                                  | `WKWebView` | WebKitGTK |
| --------------------------------------------------------- | ----------- | --------- |
| No band: reading every caret (`rectMs`)                   | 53, 53      | 65, 63    |
| No band: writing every marker (`writeMs`)                 | 17, 18      | 47, 44    |
| No band: placing them again after a slot row (`regrowMs`) | 59, 60      | 90, 84    |
| The band: a paint with its layout (`paintMs`)             | 2, 1        | 3, 3      |
| The band: a typed presentation (`typedMs`)                | 1, 1        | 2, 2      |
| The band: a typed presentation, nothing painted           | 0, 0        | 0, 0      |
| The band: a slot row (`growMs`)                           | 1, 1        | 3, 3      |
| The band: a scroll of 5,000 px and its event (`scrollMs`) | 1, 1        | 3, 3      |

The band drew 12 markers at the paint and 13 after the scroll in both engines. A typed character's patch with its present costs 11 ms in `WKWebView` ([With the patch](edit-in-place-measurements-typing-patch.md#with-the-patch)). `marks-unbanded.js`'s `scrolls`, the `scroll` events in the 300 ms after a `scrollTo`, read 0 in `WKWebView`'s never-shown view in a regina worker and 1 in WebKitGTK's, which is why the checker's scroll steps dispatch their own. Outside a worker `WKWebView` fires its own too, as `EditInPlaceScrollTests` measures.

The patch cost check judges the same paint against the typed patch in each engine's tests, on 2026-12-28. `PreviewStylesheetDomTests`' `testAPatchCostsAFractionOfASwap` on the macOS worker read `"replaced":{"patch":6,"swap":345}` and `"hidden":2,"marks":10`. wolf-gnome's `a_patch_costs_a_fraction_of_a_swap_under_cage` on the Linux worker read `` `hidden` 4 ms against the typed patch's 15 ms, 15 of 5000 points marked ``.

Each script ran from the repository root as this command, `marks-cost.js` in place of `marks-unbanded.js` for the band, with `$p/long.md` from `nix develop --command bazel run //crates/wolf-core:long_document` on macOS, less Bazel's own lines, or `cargo run --locked --quiet -p wolf-core --example long_document` on Linux:

```sh
root_style='box-sizing:border-box;padding-top:16px;padding-right:16px;padding-bottom:16px;padding-left:16px;max-width:720px;margin-left:auto;margin-right:auto'
nix develop --command tools/webview-probe.sh --size 900x800 --root-style "$root_style" --markdown "$p/long.md" --js-file "$p/marks-unbanded.js"
```

`marks-unbanded.js`:

```js
const W = window.__wolfInPlace;
const layout = () => document.documentElement.scrollHeight;
const clock = (f) => {
  const s = performance.now();
  f();
  return performance.now() - s;
};
const units = Array.from(document.querySelectorAll("[data-wolf-unit]"), (el) => {
  const [first, last] = el.getAttribute("data-wolf-unit").split(" ")[0].split("-").map(Number);
  return { first, last, el };
}).filter((u) => u.el.tagName === "P");
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const pres = (u, rows, act) => ({
  frame: { version: 1, first: u.first, last: u.last, rows, anchor: 0, act, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, search: false, land: { seq: 0, row: null }, search_row: null },
  lines: Array.from({ length: rows }, (_, k) => [run("row " + k)]),
  cursor: { row: 0, col: 0, shape: "Block", percentage: 100, text: "r", bold: false, italic: false, fill: null, glyph: null },
  focused: true,
});
W.metrics();
await document.fonts.ready;
const mid = units[Math.floor(units.length / 2)];
W.present(pres(mid, 6, 1), window.scrollY);
window.scrollTo(0, Math.round(W.slot().top - 200));
layout();
const textsOf = (el) => {
  const out = [];
  const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n; n = w.nextNode()) out.push(n);
  return out;
};
const points = [];
for (let k = 0; points.length < 5000 && k < 40; k += 1) {
  for (const u of units) {
    if (points.length >= 5000) break;
    if (u === mid) continue;
    const t = textsOf(u.el)
      .map((n) => n.data)
      .join("");
    let at = -1;
    for (let j = 0; j <= k; j += 1) {
      at = t.indexOf(" ", at + 1);
      if (at < 0) break;
    }
    if (at > 0) points.push([u.first, u.last, at]);
  }
}
const layer = document.createElement("div");
layer.className = "wolf-src";
layer.setAttribute("style", "position: absolute; top: 0; left: 0; width: 100%; height: 0; overflow-x: clip; overflow-y: visible; visibility: visible; pointer-events: none");
document.body.firstChild.appendChild(layer);
const unitMap = new Map(units.map((u) => [u.first + "-" + u.last, u]));
const kept = document.createRange();
let texts = null;
const findMs = clock(() => {
  texts = new Map();
  for (const [f, l] of points) {
    const k = f + "-" + l;
    if (!texts.has(k)) texts.set(k, textsOf(unitMap.get(k).el));
  }
});
let positions = null;
const locateMs = clock(() => {
  positions = points.map(([f, l, o]) => {
    let at = 0;
    for (const n of texts.get(f + "-" + l)) {
      const len = n.data.length;
      if (o <= at + len) return { node: n, index: o - at };
      at += len;
    }
    return null;
  });
});
let rects = null;
const rectMs = clock(() => {
  layout();
  const origin = layer.getBoundingClientRect();
  rects = positions.map((pos) => {
    kept.setStart(pos.node, pos.index);
    kept.setEnd(pos.node, pos.index);
    const r = kept.getClientRects()[0];
    return [r.left - origin.left, r.top - origin.top, r.height];
  });
});
let ems = null;
const emMs = clock(() => {
  ems = positions.map((pos) => parseFloat(getComputedStyle(pos.node.parentElement).fontSize));
});
const els = [];
const writeMs = clock(() => {
  const frag = document.createDocumentFragment();
  rects.forEach(([x, y, h], i) => {
    const d = document.createElement("div");
    d.style.cssText = "position:absolute;left:" + x + "px;top:" + y + "px;width:" + ems[i] + "px;height:" + h + "px;background-color:rgb(255,0,0)";
    els.push(d);
    frag.appendChild(d);
  });
  layer.appendChild(frag);
  layout();
});
const regrowMs = clock(() => {
  W.present(pres(mid, 7, 1), window.scrollY);
  layout();
  const origin = layer.getBoundingClientRect();
  const rs = positions.map((pos) => {
    kept.setStart(pos.node, pos.index);
    kept.setEnd(pos.node, pos.index);
    const r = kept.getClientRects()[0];
    return [r.left - origin.left, r.top - origin.top];
  });
  rs.forEach(([x, y], i) => {
    els[i].style.left = x + "px";
    els[i].style.top = y + "px";
  });
  layout();
});
const presentOnlyMs = clock(() => {
  W.present(pres(mid, 6, 1), window.scrollY);
  layout();
});
let scrolls = 0;
window.addEventListener(
  "scroll",
  () => {
    scrolls += 1;
  },
  { passive: true },
);
window.scrollTo(0, window.scrollY + 300);
await new Promise((done) => setTimeout(done, 300));
return { points: points.length, units: texts.size, findMs, locateMs, rectMs, emMs, writeMs, regrowMs, presentOnlyMs, scrolls };
```

`marks-cost.js`:

```js
const W = window.__wolfInPlace;
const layout = () => document.documentElement.scrollHeight;
const clock = (f) => {
  const s = performance.now();
  f();
  return performance.now() - s;
};
const best = (f, n) => {
  f();
  let least = Infinity;
  for (let i = 0; i < n; i += 1) least = Math.min(least, f());
  return least;
};
const units = Array.from(document.querySelectorAll("p[data-wolf-unit]"), (el) => {
  const [first, last] = el.getAttribute("data-wolf-unit").split(" ")[0].split("-").map(Number);
  return { first, last, el };
});
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
let act = 0;
const pres = (u, rows, typed) => ({
  frame: { version: 1, first: u.first, last: u.last, rows, anchor: 0, act, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, search: false, land: { seq: 0, row: null }, search_row: null },
  lines: Array.from({ length: rows }, (_, k) => [run((k === 0 ? typed : "") + "row " + k)]),
  cursor: { row: 0, col: typed.length, shape: "Block", percentage: 100, text: "r", bold: false, italic: false, fill: null, glyph: null },
  focused: true,
});
W.metrics();
await document.fonts.ready;
const mid = units[Math.floor(units.length / 2)];
act += 1;
W.present(pres(mid, 6, ""), window.scrollY);
window.scrollTo(0, Math.round(W.slot().top - 200));
layout();
const points = Array.from({ length: 5000 }, (_, i) => {
  const u = units[(i * 7) % units.length];
  return [u.first, u.last, (i % 3) * 4, u.first, u.last];
});
const str = JSON.stringify({ version: 1, sets: [{ name: "wolf-search", ranges: [], points }] });
const paintMs = best(() => {
  W.paint("");
  layout();
  return clock(() => {
    W.paint(str);
    layout();
  });
}, 5);
const marks = document.querySelectorAll(".wolf-mark").length;
let typed = 0;
const typedMs = best(
  () =>
    clock(() => {
      act += 1;
      typed = (typed % 20) + 1;
      W.present(pres(mid, 6, "x".repeat(typed)), window.scrollY);
      layout();
    }),
  5,
);
let rows = 6;
const growMs = best(
  () =>
    clock(() => {
      act += 1;
      rows = rows === 6 ? 7 : 6;
      W.present(pres(mid, rows, ""), window.scrollY);
      layout();
    }),
  5,
);
W.paint("");
const typedBareMs = best(
  () =>
    clock(() => {
      act += 1;
      typed = (typed % 20) + 1;
      W.present(pres(mid, 6, "x".repeat(typed)), window.scrollY);
      layout();
    }),
  5,
);
W.paint(str);
const y0 = window.scrollY;
window.scrollTo(0, y0 + 5000);
const beforeEvent = Array.from(document.querySelectorAll(".wolf-mark"), (m) => parseFloat(m.style.top));
const scrollMs = clock(() => {
  window.dispatchEvent(new Event("scroll"));
  layout();
});
const afterEvent = Array.from(document.querySelectorAll(".wolf-mark"), (m) => parseFloat(m.style.top));
const band = (tops) => (tops.length ? [Math.min(...tops), Math.max(...tops)] : null);
return { units: units.length, strBytes: str.length, paintMs, marks, typedMs, growMs, typedBareMs, scrollMs, y: [y0, window.scrollY], innerHeight: window.innerHeight, before: [beforeEvent.length, band(beforeEvent)], after: [afterEvent.length, band(afterEvent)] };
```

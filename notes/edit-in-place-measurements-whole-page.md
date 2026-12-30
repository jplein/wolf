# The turn to a window shown whole

Last verified at commit `bf9298dad8214b634fd02e5dc1d6d68be884f2cd`.

It holds the page's side of [A search line shown whole](edit-in-place-measurements-search.md#a-search-line-shown-whole): where the second slot of [Page rules](../specs/edit-in-place-page.md#page-rules) can stand, and what both turns cost and change. Each ran through `tools/webview-probe.sh` from the repository root, over a scratch directory `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")` holding the files under [The scripts](#the-scripts), on macOS in `WKWebView` and on Linux in WebKitGTK.

`book.md` is 21,300 lines of 3,120 paragraph units, 1.33 MB. The short fixture is `crates/wolf-core/tests/testdata/active-range/click.markdown`.

## Where the second slot can stand

`turn.js` activates a range mid-document, then for each place appends a fixed overlay of 30 rows, forces layout and removes it, five times each:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/book.md" --js-file "$p/turn.js"
```

In ms in and out:

| Place                   | macOS, book         | macOS, fixture | Linux, book         | Linux, fixture  |
| ----------------------- | ------------------- | -------------- | ------------------- | --------------- |
| inside the range's slot | 2–4 in, 0–1 out     | 0–1            | 4–8 in, 1–2 out     | 1 in, 0–1 out   |
| last child of the body  | 34–38 in, 34–37 out | 0–1            | 75–80 in, 74–76 out | 1–2 in, 0–1 out |
| child of `<html>`       | 0–1                 | 0–1            | 0–2 in, 0–1 out     | 0–1             |

On the fixture the body's last child moved the last block by 24 px on both engines, 844 to 868 px on Linux, by the edge rule `body.wolf-markdown > *:not(.wolf-src):not(:has(~ *:not(.wolf-src)))`. Every place covered the probed point.

## Both turns

`turns.js` presents a 7-row range mid-document, turns whole with 29 rows, presents a typed redraw, scrolls 500 px under it and lands back. It then turns whole again and lands on a unit 50 paragraphs below with `hold 10`, and presents that frame again after a 300 px scroll. On macOS it ran after `install.js`, which installs a tree's page logic in place of the page's, and on Linux alone, as `turns.js` alone measures the page logic of the tree under test:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/book.md" --js-file "$p/install.js" --js-file "$p/turns.js"
```

In ms over two runs, book then fixture:

| Turn                      | macOS           | Linux                     |
| ------------------------- | --------------- | ------------------------- |
| to whole                  | 4, then 1       | 12 and 11, then 2 and 2   |
| a typed redraw            | 1–2, then 1     | 6 and 6, then 2 and 1     |
| back                      | 2–3, then 0–1   | 5 and 5, then 0 and 1     |
| the hold, which retargets | 211–213, then 1 | 383 and 381, then 2 and 3 |

In every run 48 of 48 viewport points lay in the second slot, every unit's box was unchanged, `view()` and `hit()` answered `null`, and no record touched the body's children at either turn. `cell(2, 3)` answered `{left: 25.96, top: 48, …}` on macOS and `{left: 25.286, top: 48, width: 8.429, height: 24}` on Linux.

Back landed on the recorded `scrollY` exactly: `[185272,185272]` on the macOS book, `[185248,185248]` on the Linux book and `[448,448]` on the Linux fixture. The hold put the cursor's row 240 px below the viewport's top on the book, and on the fixture it was clamped to the end, `[408,240]` on Linux. The repeated frame scrolled nothing: `-60` on the Linux book and `408` on its fixture.

With `measure()` called at each turn instead of the drawn cell, its probe added two records on the body's children at each turn, and the macOS book's turn to whole took 8 ms.

## The scripts

`install.js` is `delete window.__wolfInPlace;`, then a tree's `ACTIVE_RANGE_SCRIPT` with `OVERSCAN_ROWS` written in as `4`, and `HOLD_MS` as `150` in a tree that has it, then `return 1;`. The script comes from the tree by `perl -0ne 'if (/ACTIVE_RANGE_SCRIPT: &str = concat!\(\s*r##"(.*?)"##,\s*overscan_rows!\(\),\s*r##"(.*?)"##(?:,\s*hold_ms!\(\),\s*r##"(.*?)"##)?\s*\);/s) { print $1, "4", $2, defined $3 ? ("150", $3) : () }' crates/wolf-core/src/markdown/active_range.rs`.

```sh
awk 'BEGIN { for (k = 1; k <= 3000; k++) { if (k % 100 == 1) printf "## Chapter %d\n\n", (k + 99) / 100; for (l = 1; l <= 6; l++) printf "Paragraph %d line %d holds words enough to wrap the measure of the page%s\n", k, l, (l == 6 && k % 25 == 0) ? "[^" k "]." : "."; printf "\n"; if (k % 25 == 0) printf "[^%d]: The note of paragraph %d.\n\n", k, k } }' > "$p/book.md"
cat > "$p/turn.js" <<'EOF'
// Sets up a range mid-document, then times the turn to a fixed overlay of 30 rows and back, for
// each place the overlay can go, and reports what each changed of the document.
const P = window.__wolfInPlace;
const tags = Array.from(document.querySelectorAll('p[data-wolf-unit]'));
const mid = tags[Math.floor(tags.length / 2)];
const [first, last] = mid.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number);
P.activate(first, last, 7 * 24);
window.scrollTo(0, Math.round(P.slot().top - 100));
const tail = document.body.lastElementChild;
const probe = () => [Math.round(window.scrollY), document.documentElement.scrollHeight, getComputedStyle(tail).marginBottom, Math.round(tail.getBoundingClientRect().top), Math.round(mid.previousElementSibling.getBoundingClientRect().top)];
const overlay = () => {
  const o = document.createElement('div');
  o.className = 'wolf-slot';
  for (const [k, v] of [['position', 'fixed'], ['top', '0'], ['left', '0'], ['width', '100%'], ['height', '100%'], ['margin', '0'], ['padding', '0'], ['z-index', '2147483647'], ['overflow', 'hidden']]) o.style.setProperty(k, v);
  const rows = document.createElement('div');
  rows.style.setProperty('position', 'absolute');
  for (let r = 0; r < 30; r++) {
    const row = document.createElement('div');
    row.style.cssText = 'position:absolute;left:0;top:' + r * 24 + 'px;height:24px';
    const s = document.createElement('span');
    s.textContent = 'row ' + r + ' ' + 'x'.repeat(80);
    row.appendChild(s);
    rows.appendChild(row);
  }
  o.appendChild(rows);
  return o;
};
const places = {
  slot: (o) => P.slot() && document.querySelector('.wolf-slot').appendChild(o),
  body: (o) => document.body.appendChild(o),
  html: (o) => document.documentElement.appendChild(o),
};
const out = { units: tags.length, before: probe() };
for (const [name, put] of Object.entries(places)) {
  const times = [];
  let during = null;
  for (let run = 0; run < 5; run++) {
    const o = overlay();
    const t0 = performance.now();
    put(o);
    o.getBoundingClientRect();
    document.documentElement.scrollHeight;
    getComputedStyle(tail).marginBottom;
    const t1 = performance.now();
    during = probe();
    const hit = document.elementFromPoint(400, 300);
    const covered = o.contains(hit);
    const t2 = performance.now();
    o.remove();
    document.documentElement.scrollHeight;
    getComputedStyle(tail).marginBottom;
    const t3 = performance.now();
    times.push([t1 - t0, t3 - t2, covered]);
  }
  out[name] = { times, during, after: probe() };
}
return out;
EOF
cat > "$p/turns.js" <<'EOF'
// Presents a range mid-document, turns the page whole and back, then whole and onto a unit 50
// paragraphs below, timing each turn and reading what each changed.
const P = window.__wolfInPlace;
const tags = Array.from(document.querySelectorAll('p[data-wolf-unit]'));
const unit = (k) => tags[k].getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number);
const k = Math.floor(tags.length / 2);
const far = Math.min(k + 50, tags.length - 2);
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const cursor = { row: 0, col: 0, shape: 'Block', percentage: 25, text: 'P', bold: false,
  italic: false, fill: null, glyph: null };
const pres = ([first, last], rows, word, extra) => ({
  frame: { version: 1, first, last, rows, anchor: 0, act: 0,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 },
    whole: false, land: { seq: 0, row: null }, ...extra },
  lines: Array.from({ length: rows }, (_, i) => [run(word + ' row ' + i + ' ' + 'x'.repeat(60))]),
  cursor, focused: true });
const timed = (f) => { const t0 = performance.now(); f(); document.documentElement.scrollHeight;
  return performance.now() - t0; };
const watch = () => { const o = new MutationObserver(() => {}); o.observe(document.body,
  { subtree: true, childList: true, attributes: true, characterData: true }); return o; };
const inSlot = (n) => { const e = n.nodeType === 1 ? n : n.parentElement;
  return e !== null && e.closest('.wolf-slot') !== null; };
const summary = (recs) => ({ records: recs.length,
  bodyChildren: recs.filter((r) => r.type === 'childList' && r.target === document.body).length,
  outsideSlots: recs.filter((r) => !inSlot(r.target)).length });
const covered = () => { let n = 0, hit = 0;
  for (let x = 5; x < window.innerWidth; x += 100) for (let y = 5; y < window.innerHeight; y += 100) {
    n++; const e = document.elementFromPoint(x, y);
    const s = e && e.closest('.wolf-slot'); if (s && getComputedStyle(s).position === 'fixed') hit++; }
  return hit + '/' + n; };
const boxes = () => tags.slice(k - 3, k + 4).map((t) => Math.round(t.getBoundingClientRect().top + window.scrollY));
const out = { units: tags.length };
P.present(pres(unit(k), 7, 'range'));
window.scrollTo(0, Math.round(P.slot().top - 200));
const y0 = window.scrollY;
const layout = boxes();
let o = watch();
out.toWhole = timed(() => P.present(pres(unit(k), 29, 'whole', { whole: true })));
out.toWholeRecords = summary(o.takeRecords()); o.disconnect();
out.covered = covered();
out.wholeRows = Array.from(document.querySelectorAll(".wolf-row")).filter((r) => { const s = r.closest(".wolf-slot"); return s && getComputedStyle(s).position === "fixed"; }).length;
out.wholeKeepsLayout = JSON.stringify(boxes()) === JSON.stringify(layout);
out.wholeView = P.view();
out.wholeHit = P.hit(200, 200);
out.wholeCell = P.cell(2, 3);
window.scrollTo(0, y0 + 500);
out.typed = timed(() => P.present(pres(unit(k), 29, "typed", { whole: true })));
o = watch();
out.back = timed(() => P.present(pres(unit(k), 7, 'range', { land: { seq: 1, row: null } })));
out.backRecords = summary(o.takeRecords()); o.disconnect();
out.backScroll = [y0, window.scrollY];
out.backCovered = covered();
P.present(pres(unit(k), 29, 'whole', { whole: true, land: { seq: 1, row: null } }));
out.hold = timed(() => P.present(pres(unit(far), 7, 'range', { land: { seq: 2, row: 10 } })));
out.holdRow = [P.slot().top - window.scrollY, 10 * parseFloat(getComputedStyle(document.body).getPropertyValue("--wolf-baseline"))];
window.scrollTo(0, window.scrollY + 300);
P.present(pres(unit(far), 7, 'range', { land: { seq: 2, row: 10 } }));
out.holdTwice = P.slot().top - window.scrollY;
return out;
EOF
```

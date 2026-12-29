# Raw-markup text measurements

Last verified at commit `f3b4f110f89554ffd2801298faa0a997b7014066`.

It holds what [Raw-markup text](../specs/raw-markup-text.md) rests on. Each command runs from the repository root, on the macOS worker through `nix develop --command`, and on the Linux worker in the dev shell. `$p` is a scratch directory made with `mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX"`, or `mktemp -d /tmp/p.XXXXXX` on Linux, holding the files of [The probe files](#the-probe-files).

The commands of M1 to M7 ran against commit `b7087d28`, whose page logic has no `read()`, so M3 and M7 read through `lib.js`, a candidate read. M6′, M8, M9, M10 and M10L ran against the page logic of commit `f3b4f110`, whose `read()` is the spec's. No command was run again for this note.

## What a page lays out

**M1, WKWebView.** `tools/webview-probe.sh --markdown "$p/raw.md" --js-file "$p/read.js"` read every text node between each raw-markup block's comments, with its range's client rects, each ancestor's computed `display` and its parent's `white-space`.

- Shown, with a rect: `foxtrot`, `alpha` and `bravo` in a `p` each, `charlie` and `delta` around a `br`, the `pre`'s `"echo   golf\n  hotel"`, `"india\njuliet"`, `"a & b"`, `november`, a closed `details`' summary `oscar`, `tango` under `visibility:hidden`, and `uniform` under `height:0;overflow:hidden`.
- No rect: `.lima{}` in a `style`, `mike` under `display:none`, the closed `details`' body `papa`, and every node of white space alone between blocks, such as each `"\n"` before a closing comment and `"\n  "` between two `p`.
- With a rect: the `" "` between `<b>victor</b>` and `<i>whiskey</i>`. Not in the tree: `<template>`'s `sierra`.
- `checkVisibility()` answered `true` for `papa`, so it does not tell a closed `details`. The `pre`'s parent read `white-space: pre` and `white-space-collapse: preserve`, and every other parent `normal` and `collapse`.
- A `<div>` left open before a Markdown paragraph holds that paragraph's tag, so its block's nodes stop before it and it has none. The `</div>` block has only a `"\n"` with no rect.

**M2, `script` in WKWebView.** `tools/webview-probe.sh --markdown "$p/raw.md" --js-file "$p/script.js"` printed `{"html":"<div><style>.lima{}</style><span style=\"display:none\">mike</span>november</div>",…,"script":null,"scripts":0}`, so a full load with page script off holds no `script` element. After `__wolfInPlace.swap()` of a body holding `<script>var kilo = 1;</script>`, `s2.js` printed `{"ok":true,"scripts":0,…}`, so a swapped body holds none either.

**M3, the candidate read in WKWebView.** `tools/webview-probe.sh --markdown "$p/raw.md" --js-file "$p/s1.js" --js-file "$p/s2.js" --js-file "$p/s3.js"` printed these, as `[text, starts a line, kept]`:

- `3-4: [foxtrot,t,f]`; `5-6: [alpha,t,f],[bravo,t,f]`; `7-8: [charlie,t,f],[delta,t,f]`; `9-11: ["echo   golf\n  hotel",t,t]`; `12-14: ["india\njuliet",t,f]`; `15-16: ["a & b",t,f]`; `17-18: [november,t,f]`; `19-20: [oscar,t,f]`.
- `21-22`, a comment alone, `23-24`, the open `<div>`, `27-28`, the `</div>`, and `31-34`, the `template`, gave `[]`. Then `39-40: [victor,t,f],[" ",f,f],[whiskey,f,f]` and `41-44: [xray,t,f],[yankee,t,f]`.

**M7, what the page cannot tell, in WKWebView.** `tools/webview-probe.sh --markdown "$p/more.md" --js-file "$p/s4.js"` read each block of `more.md`:

- No rect: a `textarea`'s `alpha`, an `option`'s `bravo` and `charlie`, and `noscript`'s `delta`.
- Read: SVG `<text>`'s `foxtrot`, `display:contents`' `india`, and `position:absolute;left:-9999px`'s `juliet`, which stands out of view. Not counted, by `counts()`: `math`'s `golf`.
- `"lima "` and `" mike"` are two nodes on one line, the second starting none. `"quebec"` and `"romeo"` around an empty `span` are one line. `white-space:pre-line` reads `white-space-collapse: preserve-breaks`.

**M10, the page logic's `read()` in WKWebView.** `tools/webview-probe.sh --markdown "$p/raw.md" --js-file "$p/readall.js"`, and the same over `more.md`, printed M3's lists in full for `raw.md`:

```text
3-4: [["foxtrot",true,false]] | 5-6: [["alpha",true,false],["bravo",true,false]] | 7-8: [["charlie",true,false],["delta",true,false]] | 9-11: [["echo   golf\n  hotel",true,true]] | 12-14: [["india\njuliet",true,false]] | 15-16: [["a & b",true,false]] | 17-18: [["november",true,false]] | 19-20: [["oscar",true,false]] | 21-22: [] | 23-24: [] | 27-28: [] | 29-30: [["note",true,false]] | 31-34: [] | 35-36: [["tango",true,false]] | 37-38: [["uniform",true,false]] | 39-40: [["victor",true,false],[" ",false,false],["whiskey",false,false]] | 41-44: [["xray",true,false],["yankee",true,false]]
```

and for `more.md`:

```text
3-4: [] | 13-14: [["india",true,false]] | 15-16: [["juliet",true,false]] | 17-18: [["lima ",true,false],[" mike",false,false]] | 19-20: [["quebec",true,false],["romeo",false,false]] | 21-22: [["sierra\ntango",true,false]]
```

The page holds no raw-markup tag for `more.md`'s `<select>`, `<noscript>`, `<svg>` and `<math>` lines, which are inline markup in paragraphs, so `readall.js` asks about none of them. The `textarea`'s block answers no node.

**M10L, the same in WebKitGTK.** On the Linux worker, `tools/webview-probe.sh --markdown $p/raw.md --js-file $p/readall.js` and the same over `more.md` both exited 0 and printed M10's lists exactly, node for node and flag for flag. So both engines read every block of both files alike.

No probe ran M1, M2, M3 or M7 in WebKitGTK. Beside M10L, wolf-gnome's [active range's DOM tests](../crates/wolf-gnome/tests/smoke_headless/README.md#the-active-ranges-dom-tests) judge the page's `read()` over the fixture `raw-text.markdown` in WebKitGTK, and a run with the shown-text test reduced to `counts()` answered `.november{}`, `oscar`, `papa` and a `"\n"` for its `papa` block, and no `var mike = 1;`, so WebKitGTK's DOM held no `script` text there either.

## A block in the active range

M3's `s3.js` read `3-4` again after `__wolfInPlace.activate(3, 4, 40)`, and it read `[]`: an active block's nodes stand in the holder [Hidden units](../specs/edit-in-place-page.md#hidden-units) makes, and lay out no rect there. So the page reads no block that shares a line with its active range.

`s3.js` also read `19-20` before and after it set `details.open = true`: `[[oscar,t,f]]` before and `[[oscar,t,f],[papa,t,f]]` after. So a reading taken again after a click that opens a `details` holds a node more, which would move every range after it in the block.

## The list after a write

`tools/nvim-probe.sh --wolf --ui 80x24 --only wolf_search_matches,wolf_windows --lua "$p/open.lua" --lua "$p/w1.lua" --keys '/foxtrot<CR>' --eval 'b:changedtick' --lua "$p/w2.lua" --eval 'b:changedtick' --eval 'v:hlsearch' --lua "$p/w2.lua" --eval '1'` ran a preview's scratch, buffer `3`, under `/foxtrot`, then wrote it through `wolf_set_preview_text` as core does, with no key typed after.

It printed `[3,3]`, the write's answer, then `wolf_search_matches [3,3,[3,0,7,2,6,7]]`. The second write printed `[3,4]` and then `wolf_search_matches [3,4,[4,0,7,2,6,7,3,6,7]]`. So `init.lua` sends the scratch's list at the `changedtick` a write core makes leaves, at the `SafeState` after the write's request. Each probe step also ends in a flush request of its own, so `preview_raw_text.rs`'s `a_search_typed_before_the_answer_paints_the_previews_block_once_it_arrives` holds the same through core.

## The read's cost

**M6, a first figure.** `t1.js` timed the read of all 1,000 `<div>` blocks of `many.md`, each 1 to 12 lines of words, through `lib.js`. `tools/webview-probe.sh --markdown "$p/many.md" --js-file "$p/t1.js" --js-file "$p/t1.js"` printed `{"blocks":1000,"nodes":1000,"find":1,"read":3,"reread":3}` twice, in whole milliseconds.

**M6′, the page logic's `read()` over the long document.** The document is the first 1,000 paragraphs of `long_document`'s 8,000, each wrapped in a `<div>`, 455,846 bytes on 10,000 lines. On macOS:

```sh
bazel run --symlink_prefix=/ //crates/wolf-core:long_document -- 8000 | awk 'BEGIN { RS = ""; ORS = "\n\n" } NR <= 1000 { print "<div>\n" $0 "\n</div>" }' > "$p/raw1000.md"
tools/webview-probe.sh --markdown "$p/raw1000.md" --js-file "$p/t2.js" --js-file "$p/t2.js"
```

On Linux the document came from `cargo run --locked --quiet -p wolf-core --example long_document -- 8000` through the same `awk`. `t2.js` builds a question that asks every block whose opening comment the page holds, as `readall.js` does, and times one `read(q, 1)`.

| Engine    | First read | Second read |
| --------- | ---------- | ----------- |
| WKWebView | 10 ms      | 1 ms        |
| WebKitGTK | 16 ms      | 3 ms        |

The second read answers from the readings the first kept. In WKWebView it printed `{"blocks":988,"answered":988,"nodes":988,"ms":10,…}`, and its answer is 481,001 bytes. Why the page keys 988 of the 1,000 `<div>` blocks was not measured.

## A view with no character in view

**M5, on commit `b7087d28`.** `tools/webview-probe.sh --size 800x600 --markdown "$p/tall.md" --js-file "$p/v1.js"` printed `{"img":[96,3096,true,3000],"imgView":[1096,"{\"first\":[7,8,0],\"last\":[7,8,14]}"],"rawView":[4150,"{\"first\":[11,12,0],\"last\":[11,12,14]}"],"many":[6198.390625,7206.390625,600],"manyView":[6398,"{\"first\":[15,15,0],\"last\":[15,15,13]}"]}`.

- In the middle of a 3000 px image, `window.__wolfPager.view()` names the next unit below, whole.
- In the middle of a 3000 px `<div>` whose one word stands at its top, it names the next unit below.
- In a raw block of 42 `br` lines taller than the viewport, it skips the block, whose text no unit holds while the page counts none of it.

The probe's page is not a pane's, so these place nothing in a pane's page. `PreviewPagerTests.testAViewBelowARawBlockTallerThanTheViewportNamesTheBlock` measures the raw block's case in a pane's page: a document that ends in `<div style="height:3000px">charlie</div>`, scrolled to its end once core holds the block's text, has its view name the block's unit whole. Against commit `b7087d28` the same test failed, its view naming the unit above, `3-4`.

## A hit before the question

**M8, a hit on a raw block's text, before and after the question.** `tools/webview-probe.sh --markdown "$p/raw-text.md" --js-file "$p/a.js" --js-file "$p/b.js"`, with `raw-text.md` a copy of wolf-core's `tests/testdata/active-range/raw-text.markdown`, printed:

```text
{"inner":600,"scrollH":624,"victor":["P",31,32,"Victor paragraph."],"slot":{"top":576,"left":0,"width":800,"height":24},"rawCount":13,"foxBefore":[121.031982421875,"{\"frame\":{\"version\":1,\"first\":31,\"last\":32},\"text\":{\"first\":5,\"last\":6,\"offset\":0,\"top\":120,\"link\":false}}"]}
{"answered":13,"foxAfter":[121.031982421875,"{\"frame\":{\"version\":1,\"first\":31,\"last\":32},\"text\":{\"first\":5,\"last\":6,\"offset\":3,\"top\":120,\"link\":false}}"],"slot":{"top":576,"left":0,"width":800,"height":24}}
```

So with `Victor paragraph.` presented, `hit()` at the centre of `foxtrot` answers the block's unit, `5-6`, at offset 0 while the page counts none of the block's text, and at offset 3, inside `foxtrot`, once a question leaves every block out. Its `top` is the block's box, 120.

**M9, below the document.** `tools/webview-probe.sh --markdown "$p/raw-text.md" --js-file "$p/a.js" --js-file "$p/c.js"` printed `{"scrollY":24,"between":[600,600],"y":600,"caret":null,"hit":null}`. At the page's last scroll position the lowest unit's bottom meets the viewport's, so the probe's page leaves no gap below its units, and a hit below them in a pane's page has no premise to rest on.

## The probe files

`raw.md` is these blocks, each followed by a blank line:

```text
# Raw

<div>foxtrot</div>

<div><p>alpha</p><p>bravo</p></div>

<div>charlie<br>delta</div>

<pre>echo   golf
  hotel</pre>

<div>india
juliet</div>

<div>a &amp; b</div>

<div><script>var kilo = 1;</script><style>.lima{}</style><span style="display:none">mike</span>november</div>

<details><summary>oscar</summary>papa</details>

<!-- quebec -->

<div>

romeo

</div>

<div class="note">note</div>

<template>
sierra
</template>

<div style="visibility:hidden">tango</div>

<div style="height:0;overflow:hidden">uniform</div>

<div><b>victor</b> <i>whiskey</i></div>

<div>
  <p>xray</p>
  <p>yankee</p>
</div>
```

`more.md` is laid out the same way:

```text
# More

<textarea>alpha</textarea>

<select><option>bravo</option><option>charlie</option></select>

<noscript>delta</noscript>

<svg width="100" height="20"><text x="0" y="15">foxtrot</text></svg>

<math><mi>golf</mi></math>

<div style="display:contents">india</div>

<div style="position:absolute;left:-9999px">juliet</div>

<div><span>lima </span><span> mike</span></div>

<div>quebec<span></span>romeo</div>

<div style="white-space:pre-line">sierra
tango</div>
```

`tall.md` is a heading, `alpha paragraph`, a 100×3000 SVG `data:` image, `bravo paragraph`, `<div style="height:3000px">charlie</div>`, `delta paragraph`, a `<div>` of 42 `br`-separated words, and `last paragraph`. `many.md` is 1,000 `<div>` blocks of 1 to 12 lines of 12 random words.

`lib.js` is the candidate read of M3, M6 and M7: the shown-text test without its structural tests. Beside it, `readBlock(c, unit)` answers the text nodes after comment `c`, up to its closing comment or a node that holds another unit's tag, that `counts()` passes and `box()` shows, each as `[data, first || breaks(prev, t), kept(t)]`.

```js
const key = document.body.firstChild.getAttribute("data-wolf-key");
const TABLE_STRUCTURE = new Set(["TABLE", "THEAD", "TBODY", "TFOOT", "TR"]);
const counts = (n) => {
  const e = n.parentElement;
  return e !== null && !TABLE_STRUCTURE.has(e.tagName) && e.closest("math, .wolf-slot") === null;
};
const box = (n) => {
  const r = document.createRange();
  r.selectNodeContents(n);
  return Array.from(r.getClientRects()).some((q) => q.width > 0 || q.height > 0);
};
const blockish = (e) => {
  if (e.tagName === "BR") return true;
  const d = getComputedStyle(e).display;
  return !(d.startsWith("inline") || d === "contents" || d.startsWith("ruby") || d === "none");
};
const breaks = (prev, t) => {
  for (let e = prev.parentElement; e && !e.contains(t); e = e.parentElement) if (e.getClientRects().length > 0 && blockish(e)) return true;
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT);
  w.currentNode = prev;
  for (let e = w.nextNode(); e && e.compareDocumentPosition(t) & Node.DOCUMENT_POSITION_FOLLOWING; e = w.nextNode()) {
    if (e.getClientRects().length > 0 && blockish(e)) return true;
  }
  return false;
};
const kept = (t) => {
  const s = getComputedStyle(t.parentElement);
  return ["pre", "pre-wrap", "break-spaces"].includes(s.whiteSpace) || ["preserve", "break-spaces"].includes(s.whiteSpaceCollapse);
};
```

These step scripts are described rather than kept:

- `read.js` lists, for every keyed opening comment, each text node up to its closing comment: its data, its range's rect count, its ancestors' `display`, its parent's `white-space` and `white-space-collapse`, and whether a closed `details` holds it.
- `script.js` answers the `november` block's `outerHTML`, its children and `document.scripts.length`. `s2.js` swaps `document.body.innerHTML` with `<script>var kilo = 1;</script>` put before `<style>`, then reads `17-18`.
- `s1.js` maps `readBlock` over every keyed opening comment, and `s4.js` answers, for each block of `more.md`, each text node with `box()`, `counts()` and its parent's white-space values, beside `readBlock`'s answer.
- `s3.js` reads `3-4` under `activate(3, 4, 40)`, and reads `19-20` before and after `details.open = true`. `t1.js` times finding the blocks and two passes of `readBlock` over every block.
- `v1.js` asks `window.__wolfPager.view()` at three scrolls: the image's top plus 1000, the tall `<div>`'s top plus 1000, and the `br` block's top plus 200.
- `open.lua` runs `edit` of the document and `wolf_open_preview()`. `w1.lua` makes a whole write of `{ 'alpha', 'foxtrot' }`, and `w2.lua` a guarded write of `{ 'bravo foxtrot' }` at lines 1 to 1.

`readall.js`, M10's step, asks every keyed block and prints each block's answer:

```js
const asks = [];
const w = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT);
for (let n = w.nextNode(); n; n = w.nextNode()) {
  const m = /^wolf-unit (\d+)-(\d+) /.exec(n.data);
  if (m) asks.push([+m[1], +m[2], true]);
}
const answer = window.__wolfInPlace.read(JSON.stringify({ version: 1, asks }), 1);
return answer === null
  ? null
  : JSON.parse(answer)
      .blocks.map((b) => b[0] + "-" + b[1] + ": " + JSON.stringify(b[2]))
      .join(" | ");
```

`a.js`, the first step of M8 and M9, presents `Victor paragraph.`'s unit, then hits the centre of `foxtrot`'s box:

```js
const L = window.__wolfInPlace;
const units = [];
const w = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT | NodeFilter.SHOW_ELEMENT);
for (let n = w.nextNode(); n; n = w.nextNode()) {
  if (n.nodeType === Node.COMMENT_NODE) {
    const m = /^wolf-unit (\d+)-(\d+)/.exec(n.data);
    if (m) units.push(["raw", +m[1], +m[2]]);
  } else if (n.hasAttribute("data-wolf-unit")) {
    const m = /^(\d+)-(\d+)/.exec(n.getAttribute("data-wolf-unit"));
    if (m) units.push([n.tagName, +m[1], +m[2], n.textContent.slice(0, 20)]);
  }
}
const victor = units.find((u) => u[3] && u[3].startsWith("Victor"));
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const pres = (act) => ({
  frame: { version: 1, first: victor[1], last: victor[2], rows: 1, anchor: 0, act, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, land: { seq: 0, row: null }, search: false, search_row: null },
  lines: [[run("Victor paragraph.")]],
  cursor: null,
  focused: true,
});
window.__pres = pres;
window.__units = units;
const needleBox = (needle) => {
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const at = node.data.indexOf(needle);
    if (at < 0 || (node.parentElement && node.parentElement.closest(".wolf-slot"))) continue;
    const r = document.createRange();
    r.setStart(node, at);
    r.setEnd(node, at + needle.length);
    const rects = Array.from(r.getClientRects()).filter((q) => q.width > 0 || q.height > 0);
    return rects.length > 0 ? rects[0] : null;
  }
  return null;
};
window.__hitAt = (needle) => {
  const b = needleBox(needle);
  return b ? [b.top, L.hit(b.left + b.width / 2, b.top + b.height / 2)] : null;
};
L.present(pres(1));
const fox = window.__hitAt("foxtrot");
const raws = units.filter((u) => u[0] === "raw");
return { inner: window.innerHeight, scrollH: document.documentElement.scrollHeight, victor, slot: L.slot(), rawCount: raws.length, foxBefore: fox };
```

`b.js`, M8's second step, hands `read(q, 1)` with `q` asking every keyed block, then `read` of `{"version":1,"asks":[]}`, then presents again and hits the same place:

```js
const L = window.__wolfInPlace;
const raws = window.__units.filter((u) => u[0] === "raw");
const q = JSON.stringify({ version: 1, asks: raws.map((u) => [u[1], u[2], true]) });
const ans = L.read(q, 1);
L.read(JSON.stringify({ version: 1, asks: [] }), 1);
L.present(window.__pres(2));
return { answered: ans === null ? null : JSON.parse(ans).blocks.length, foxAfter: window.__hitAt("foxtrot"), slot: L.slot() };
```

`c.js`, M9's second step, presents `Victor paragraph.`, scrolls to the end, and asks `hit()` halfway between the lowest unit's bottom and the viewport's, at the body's centre:

```js
const L = window.__wolfInPlace;
L.present(window.__pres(1));
window.scrollTo(0, document.documentElement.scrollHeight);
await new Promise((r) => setTimeout(r, 100));
const root = document.documentElement.getBoundingClientRect();
let low = -Infinity;
const w = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT | NodeFilter.SHOW_ELEMENT);
for (let n = w.nextNode(); n; n = w.nextNode()) {
  if (n.nodeType === Node.COMMENT_NODE && /^wolf-unit /.test(n.data)) {
    const r = document.createRange();
    r.setStartAfter(n);
    let e = n.nextSibling;
    while (e && !(e.nodeType === Node.COMMENT_NODE && /^\/wolf-unit /.test(e.data))) e = e.nextSibling;
    if (e) {
      r.setEndBefore(e);
      for (const q of r.getClientRects()) if (q.width > 0 || q.height > 0) low = Math.max(low, q.bottom);
    }
  } else if (n.nodeType === Node.ELEMENT_NODE && n.hasAttribute("data-wolf-unit") && n.getClientRects().length > 0) {
    low = Math.max(low, n.getBoundingClientRect().bottom);
  }
}
const high = Math.min(window.innerHeight, root.bottom);
const y = (low + high) / 2;
const body = document.body.getBoundingClientRect();
const x = (body.left + body.right) / 2;
const caret = document.caretRangeFromPoint(x, y);
return { scrollY: window.scrollY, between: [low, high], y, caret: caret && [caret.startContainer.nodeName, (caret.startContainer.data || "").slice(0, 12), caret.startOffset], hit: L.hit(x, y) };
```

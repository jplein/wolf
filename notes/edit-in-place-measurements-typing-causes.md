# Typing in a long document: the causes

Last verified at commit `6fa12c883b64f8af6ffc1261ce765e8dde2333ab`.

A part of [Typing in a long document](edit-in-place-measurements-typing.md): the live ranges of `view()`, the orchestrator's readings before any fix and the causes they found, and what is left to a person or unmeasured.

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

[Both turns](edit-in-place-measurements-whole-page.md#both-turns) has the turns to and from a window shown whole, on that note's `awk` book and on `click.markdown`. The `turns` group of [The commands](edit-in-place-measurements-typing.md#the-commands) presents them as its `turns.js` does, on the long document.

## For a person

For the user's other Mac and their own file, from the repository root, each command with the file's absolute path in place of the long document, since `bazel run` starts `typing_cost` in its runfiles:

```sh
nix develop --command tools/page-cost.sh /path/to/book.md
nix develop --command bazel run -c opt //crates/wolf-core:typing_cost -- /path/to/book.md
```

`typing_cost` types in a temp copy of the file and writes nothing else.

On a display, with a long document of their own, a person checks that a typed edit shows at once, as the [GNOME test README](../crates/wolf-gnome/tests/README.md#deliberate-test-gaps) and [the macOS walk of the edit-in-place page](crates/wolf-macos/Tests/WolfMacOSTests/the-edit-in-place-walk.md) list.

## Unmeasured

- The user's own file, and their other Mac.
- The orchestrator's readings on WebKitGTK, and the scripts behind its Neovim readings, which are in no tree.
- A front-end's own scripts around the page logic, such as the follow of `__wolfUpdate` on macOS, which no group runs.

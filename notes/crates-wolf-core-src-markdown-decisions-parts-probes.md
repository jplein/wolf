# wolf-core/src/markdown decisions: the parts' probes

Last verified at commit `0cdcf2df6d451bf88164cf32d2401b50e2946f0d`.

A part of [the parts' decisions](crates-wolf-core-src-markdown-decisions-parts.md), for the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md): the whole scripts whose readings it quotes.

## The edge probe

From the repository root, `nix develop --command bash edges.sh`, with `edges.sh` this script, whose page opens and ends with a comment. It reads where the heading and the last paragraph stand with the classes on the first and the last part, then on the parts that hold those two, then with a slot before the first or the last comment's unit, and with every part replaced by its children, with the slot and without:

```sh
d=$(mktemp -d "${TMPDIR:-/tmp}/e.XXXXXX")
printf '%s\n\n' '<!-- before -->' '# Alfa' 'Bravo.' 'Charlie.' '<!-- after -->' >"$d/e.md"
cat >"$d/e.js" <<'JS'
const key = document.body.firstChild.getAttribute('data-wolf-key');
const parts = () => [...document.body.children].filter(
  (el) => el.localName === 'wolf-part' && el.getAttribute('data-wolf-part') === key);
const [h, p] = [document.querySelector('h1'), [...document.querySelectorAll('p')].pop()];
const y = (el, edge) => el && el.getBoundingClientRect()[edge] + scrollY;
const read = () => {
  const s = document.querySelector('.wolf-slot');
  return { h1: y(h, 'top'), p: y(p, 'bottom'), slot: [y(s, 'top'), y(s, 'bottom')] };
};
const classed = (first, last) => {
  for (const part of parts()) part.classList.remove('wolf-first-part', 'wolf-last-part');
  first.classList.add('wolf-first-part');
  last.classList.add('wolf-last-part');
  return read();
};
const all = parts();
const out = { ends: classed(all[0], all.at(-1)), held: classed(h.parentNode, p.parentNode) };
const units = [];
const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT);
while (walker.nextNode()) if (walker.currentNode.data.startsWith('wolf-unit ')) units.push(walker.currentNode);
const slot = document.createElement('div');
slot.className = 'wolf-slot';
slot.style.height = '48px';
(window.__at === 'first' ? units[0] : units.at(-1)).before(slot);
out.slot = read();
for (const part of parts()) part.replaceWith(...part.childNodes);
out.flatSlot = read();
slot.remove();
out.flat = read();
return out;
JS
for at in first last; do
  tools/webview-probe.sh --markdown "$d/e.md" --js "window.__at = '$at'; return 1" --js-file "$d/e.js"
done
rm -r "$d"
```

## The share probe

From the repository root, `nix develop --command bash share.sh`, with `share.sh` this script. Over the long document it prints, in milliseconds and best of `RUNS`, a swap of the whole body with its layout as `whole`, a run of parts that holds each share of the body's HTML, centred on its middle, replaced by a parse of that HTML with its layout, under `shares`, and the lines of every part from the sixth on, and from the middle on, moved by one with the layout after, as `shiftTop` and `shiftMiddle`:

```sh
d=$(mktemp -d "${TMPDIR:-/tmp}/s.XXXXXX")
if [ "$(uname)" = Darwin ]; then
  bazel run //crates/wolf-core:long_document > "$d/doc.md" 2> /dev/null
else
  cargo run --locked --quiet -p wolf-core --example long_document > "$d/doc.md"
fi
cat > "$d/share.js" <<'JS'
const W = window.__wolfInPlace;
const RUNS = 3;
const SHARES = [0.01, 0.05, 0.1, 0.25, 0.5, 0.75, 1];
const layout = () => document.documentElement.scrollHeight;
const clock = (f) => {
  const s = performance.now();
  f();
  return performance.now() - s;
};
const best = (f) => {
  let b = Infinity;
  for (let r = 0; r < RUNS; r += 1) {
    b = Math.min(b, f());
  }
  return Math.round(b * 10) / 10;
};
const key = document.querySelector("[data-wolf-key]").getAttribute("data-wolf-key");
const parts = () => [...document.body.children].filter((e) => e.localName === "wolf-part" && e.getAttribute("data-wolf-part") === key);
const html = document.body.innerHTML;
layout();
const out = { parts: parts().length, chars: html.length, whole: best(() => clock(() => { W.swap(html); layout(); })), shares: {} };
for (const share of SHARES) {
  out.shares[share] = best(() => {
    const ps = parts();
    const sizes = ps.map((e) => e.outerHTML.length);
    const all = sizes.reduce((a, b) => a + b, 0);
    let a = 0;
    let before = 0;
    while (a < ps.length - 1 && before + sizes[a] <= (all * (1 - share)) / 2) {
      before += sizes[a];
      a += 1;
    }
    let b = a;
    let held = 0;
    while (b < ps.length && held < all * share) {
      held += sizes[b];
      b += 1;
    }
    const run = ps.slice(a, b);
    const text = run.map((e) => e.outerHTML).join("");
    return clock(() => {
      const parsed = new DOMParser().parseFromString(text, "text/html").body;
      const frag = document.createDocumentFragment();
      while (parsed.firstChild) {
        frag.appendChild(parsed.firstChild);
      }
      run[0].before(frag);
      for (const e of run) {
        e.remove();
      }
      layout();
    });
  });
}
const shift = (from, d) => {
  const ps = parts();
  return clock(() => {
    for (let i = from; i < ps.length; i += 1) {
      for (const m of ps[i].querySelectorAll("span.wolf-src[data-line]")) {
        const line = Number(m.getAttribute("data-line")) + d;
        m.id = `wl-${line}-${m.getAttribute("data-col")}`;
        m.setAttribute("data-line", String(line));
      }
      for (const name of ["data-wolf-unit", "data-wolf-unit-end"]) {
        for (const el of ps[i].querySelectorAll(`[${name}]`)) {
          const [lines, k] = el.getAttribute(name).split(" ");
          const [f, l] = lines.split("-").map(Number);
          el.setAttribute(name, `${f + d}-${l + d} ${k}`);
        }
      }
    }
    layout();
  });
};
out.shiftTop = best(() => shift(5, 1) + shift(5, -1)) / 2;
out.shiftMiddle = best(() => shift(Math.floor(parts().length / 2), 1) + shift(Math.floor(parts().length / 2), -1)) / 2;
return out;
JS
style='box-sizing:border-box;padding-top:16px;padding-right:16px;padding-bottom:16px;padding-left:16px;max-width:720px;margin-left:auto;margin-right:auto'
tools/webview-probe.sh --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js-file "$d/share.js"
rm -rf "$d"
```

## The run parse probe

From the repository root on the macOS worker, `nix develop --command tools/webview-probe.sh --size 800x600 --markdown "$p/kinds.md" --js-file "$p/parse.js"`, with `p=$(mktemp -d "${TMPDIR:-/tmp}/parse.XXXXXX")`, `kinds.md` any Markdown file, since the script builds its own runs, and `parse.js` this script. For each tag it answers whether the run after a `wbr` (`wbr`), the run alone (`noPrefix`) and a fragment parsed in the body's context (`fragment`) parse equal to the whole body's parts after the key's span:

```js
// Compares, for a run of parts holding each tag, the whole body's parse after the key's span with
// the run parsed after a wbr, after nothing, and by a fragment parse in the body's context.
const key = "abcdef0123456789";
const span = '<span class="wolf-src" data-wolf-key="' + key + '"><wbr /></span>';
const part = (inner) => '<wolf-part data-wolf-part="' + key + '">' + inner;
const lead = part('<span class="wolf-src" id="wl-1-0" data-line="1" data-col="0"></span><p data-wolf-unit="1-1 ' + key + '">Before.</p>') + "</wolf-part>";
const open = (tag) =>
  part(
    '<span class="wolf-src" id="wl-3-0" data-line="3" data-col="0"></span><!--wolf-unit 3-3 ' +
      key +
      "-->" +
      tag +
      "\n<!--/wolf-unit 3-3 " +
      key +
      '--><span class="wolf-src" id="wl-5-0" data-line="5" data-col="0"></span><p data-wolf-unit="5-5 ' +
      key +
      '">After.</p><span class="wolf-src" id="wl-6-0" data-line="6" data-col="0"></span>',
  );
const kids = (body, skip) => {
  const d = document.createElement("div");
  Array.from(body.childNodes)
    .slice(skip)
    .forEach((n) => d.appendChild(document.importNode(n, true)));
  return d;
};
const parse = (html) => new DOMParser().parseFromString(html, "text/html");
const out = {};
for (const tag of ["<frameset>", "</body>", '<html lang="x">']) {
  const whole = parse(span + lead + open(tag));
  const want = kids(whole.body, 2);
  const wbr = kids(parse("<wbr>" + open(tag)).body, 1);
  const none = parse(open(tag));
  const bare = kids(none.body, 0);
  const range = document.createRange();
  range.selectNodeContents(document.body);
  const frag = range.createContextualFragment(open(tag));
  const fragment = document.createElement("div");
  fragment.appendChild(frag);
  out[tag] = {
    wantChildren: want.childNodes.length,
    wantHtml: want.innerHTML.slice(0, 400),
    wbr: wbr.isEqualNode(want),
    noPrefix: bare.isEqualNode(want),
    noPrefixBody: none.body.localName,
    fragment: fragment.isEqualNode(want),
    htmlLang: whole.documentElement.getAttribute("lang"),
    pageLang: document.documentElement.getAttribute("lang"),
  };
}
return out;
```

In `WKWebView` on 2026-12-25 it answered `<frameset>`: `wbr` `true`, `noPrefix` `false` with `noPrefixBody` `frameset`, `fragment` `true`; `</body>`: `true`, `true` and `false`, the whole parse lacking the `<!--/wolf-unit …-->` after `</body>`; and `<html lang="x">`: `true`, `true` and `true`, with `htmlLang` `x` and `pageLang` `null`. WebKitGTK has no reading of the probe; there `a_patched_run_parses_as_the_whole_body_does_under_cage` passes with the `wbr`, and fails for `<frameset>` with a `span` in its place and for `</body>` with the fragment.

## The probe

From the repository root, `nix develop --command bash probe.sh`, with `probe.sh` this script, which builds the long document as the platform's gate builds the example:

```sh
#!/usr/bin/env bash
# The parts probe: every reading the parts' design rests on, in the platform's web view. Run from
# the repository root in the dev shell; it writes only under a scratch directory it removes.
set -euo pipefail
d="$(mktemp -d "${TMPDIR:-/tmp}/parts-probe.XXXXXX")"
trap 'rm -rf "$d"' EXIT
case "$(uname -s)" in
  Darwin) bazel run --symlink_prefix=/ --lockfile_mode=error //crates/wolf-core:long_document >"$d/doc.md" 2>"$d/build.log" ;;
  Linux) cargo run --locked --quiet -p wolf-core --example long_document >"$d/doc.md" 2>"$d/build.log" ;;
esac
for n in $(seq 1 4000); do printf 'Paragraph *%d* of *the* **body**, *a* _short_ *line* of *plain* **words**.\n\n' "$n"; done >"$d/swap4000.md"
style='box-sizing:border-box;padding-top:16px;padding-right:16px;padding-bottom:16px;padding-left:16px;max-width:720px;margin-left:auto;margin-right:auto'
page=crates/wolf-core/tests/testdata/stylesheet/paragraphs.markdown
probe() { tools/webview-probe.sh "$@"; }
cat >"$d/parts.js" <<'END_OF_SCRIPT'
// Wraps each top-level block of the loaded body, with the markers flushed before it, in a part,
// classes the first and the last, and gives the sheet the parts' rules. window.__keepFlat keeps
// the body-level edge rules beside the parts' forms.
const body = document.body;
const key = body.firstChild.getAttribute('data-wolf-key');
const isMarker = (n) => n.nodeType === Node.ELEMENT_NODE && n.classList.contains('wolf-src');
const groups = [];
let current = [];
let held = false;
for (const n of Array.from(body.childNodes).slice(1)) {
  const element = n.nodeType === Node.ELEMENT_NODE || n.nodeType === Node.COMMENT_NODE;
  if (element && held) {
    groups.push(current);
    current = [];
    held = false;
  }
  current.push(n);
  if (n.nodeType === Node.ELEMENT_NODE && !isMarker(n)) {
    held = true;
  }
}
if (!held && groups.length > 0) {
  groups[groups.length - 1].push(...current);
} else {
  groups.push(current);
}
const frag = document.createDocumentFragment();
groups.forEach((g, i) => {
  const part = document.createElement('wolf-part');
  if (i === 0) part.classList.add('wolf-first-part');
  if (i === groups.length - 1) part.classList.add('wolf-last-part');
  part.setAttribute('data-wolf-part', key);
  part.append(...g);
  frag.appendChild(part);
});
body.appendChild(frag);
if (!window.__keepFlat) {
  for (const sheet of document.styleSheets) {
    for (let i = sheet.cssRules.length - 1; i >= 0; i -= 1) {
      if ((sheet.cssRules[i].selectorText ?? '').startsWith('body.wolf-markdown > *')) {
        sheet.deleteRule(i);
      }
    }
  }
}
const style = document.createElement('style');
style.textContent = window.__partRules ?? [
  'body.wolf-markdown wolf-part { display: block; }',
  'body.wolf-markdown > wolf-part.wolf-first-part > *:not(.wolf-src):not(*:not(.wolf-src) ~ *) { margin-top: 0; }',
  'body.wolf-markdown > wolf-part.wolf-last-part > *:last-child { margin-bottom: 0; }',
  'body.wolf-markdown > wolf-part.wolf-last-part > *:not(.wolf-src):not(:has(~ *:not(.wolf-src))) { margin-bottom: 0; }',
].join('\n');
document.head.appendChild(style);
void document.documentElement.scrollHeight;
return [groups.length, body.childNodes.length, body.children.length];
END_OF_SCRIPT
cat >"$d/boxes.js" <<'END_OF_SCRIPT'
// The page's height and the box of every element that carries a data-wolf-unit, kept in
// window.__boxes[window.__boxes.length]; with two kept, answers how many boxes differ.
const r = (v) => Math.round(v * 64) / 64;
const root = document.documentElement.getBoundingClientRect().top;
const boxes = Array.from(document.querySelectorAll('[data-wolf-unit]'), (el) => {
  const b = el.getBoundingClientRect();
  return [r(b.top - root), r(b.height), r(b.left), r(b.width)].join(',');
});
window.__boxes = window.__boxes ?? [];
window.__boxes.push({ height: document.documentElement.scrollHeight, boxes });
if (window.__boxes.length < 2) {
  return [window.__boxes[0].height, boxes.length];
}
const [a, b] = window.__boxes;
let differ = 0;
let firstDiff = null;
for (let i = 0; i < Math.max(a.boxes.length, b.boxes.length); i += 1) {
  if (a.boxes[i] !== b.boxes[i]) {
    differ += 1;
    if (firstDiff === null) firstDiff = [i, a.boxes[i], b.boxes[i]];
  }
}
return { heights: [a.height, b.height], count: [a.boxes.length, b.boxes.length], differ, firstDiff };
END_OF_SCRIPT
cat >"$d/cost.js" <<'END_OF_SCRIPT'
// The draft cost check: near the top, a spacer that loses a row, a hidden paragraph and the
// body's child holding it replaced by a parse of its own HTML, each against a layout of the
// whole body, as the best of RUNS runs, a run looped LOOP times when it reads under BELOW ms.
const RUNS = 5;
const LOOP = 20;
const BELOW = 20;
const layout = () => document.documentElement.scrollHeight;
const clock = (f) => {
  const start = performance.now();
  f();
  return performance.now() - start;
};
const best = (once) => {
  once();
  const n = clock(once) < BELOW ? LOOP : 1;
  let least = Infinity;
  for (let r = 0; r < RUNS; r += 1) {
    least = Math.min(least, clock(() => {
      for (let i = 0; i < n; i += 1) once();
    }) / n);
  }
  return [Math.round(least * 100) / 100, n];
};
const width = document.body.getBoundingClientRect().width;
const whole = best(() => {
  document.body.style.setProperty('width', width - 8 + 'px');
  layout();
  document.body.style.removeProperty('width');
  layout();
});
const near = () => document.querySelectorAll('p[data-wolf-unit]')[5];
const spacer = document.createElement('div');
spacer.style.height = '240px';
near().before(spacer);
layout();
const shrink = best(() => {
  spacer.style.height = '216px';
  layout();
  spacer.style.height = '240px';
  layout();
});
spacer.remove();
layout();
const hide = best(() => {
  near().style.display = 'none';
  layout();
  near().style.removeProperty('display');
  layout();
});
const holder = () => {
  let el = near();
  while (el.parentNode !== document.body) el = el.parentNode;
  return el;
};
const replace = best(() => {
  const t = document.createElement('template');
  const el = holder();
  t.innerHTML = el.outerHTML;
  el.replaceWith(t.content.firstElementChild);
  layout();
});
const f = (c) => Math.round((c[0] / (whole[0] / 2)) * 1000) / 1000;
return { tag: holder().localName, whole, shrink, hide, replace,
  fractions: [f(shrink), f(hide), f(replace)] };
END_OF_SCRIPT
cat >"$d/positional.js" <<'END_OF_SCRIPT'
// The parts' rules with the first block reached by its part's place, as window.__partRules.
window.__partRules = [
  'body.wolf-markdown wolf-part { display: block; }',
  'body.wolf-markdown > wolf-part:' + window.__form + ' > *:not(.wolf-src):not(*:not(.wolf-src) ~ *) { margin-top: 0; }',
  'body.wolf-markdown > wolf-part.wolf-last-part > *:last-child { margin-bottom: 0; }',
  'body.wolf-markdown > wolf-part.wolf-last-part > *:not(.wolf-src):not(:has(~ *:not(.wolf-src))) { margin-bottom: 0; }',
].join('\n');
return window.__form;
END_OF_SCRIPT
cat >"$d/append.js" <<'END_OF_SCRIPT'
// A node joining the body's children as its last child: a fixed box as the second slot was, and
// the cell's probe as measure() made it, each appended, laid out and removed, as the best of
// RUNS runs of LOOP, with how far each moved the last tagged element and the page's height.
const RUNS = 5;
const LOOP = 20;
const layout = () => document.documentElement.scrollHeight;
const tagged = document.querySelectorAll('[data-wolf-unit]');
const last = tagged[tagged.length - 1];
const read = () => [layout(), last.getBoundingClientRect().bottom + window.scrollY];
const fixedBox = () => {
  const el = document.createElement('div');
  el.className = 'wolf-slot';
  el.setAttribute('style', 'position: fixed; top: 0; left: 0; width: 100%; height: 100%; margin: 0; padding: 0; border: 0; overflow: hidden; z-index: 2147483647');
  return el;
};
const probe = () => {
  const el = document.createElement('div');
  el.className = 'wolf-src';
  el.setAttribute('style', 'position: absolute; top: 0; left: 0');
  const pre = document.createElement('pre');
  const code = document.createElement('code');
  const span = document.createElement('span');
  span.textContent = '0'.repeat(100);
  code.appendChild(span);
  pre.appendChild(code);
  el.appendChild(pre);
  return el;
};
const time = (make) => {
  const before = read();
  const el = make();
  document.body.appendChild(el);
  const during = read();
  el.remove();
  layout();
  let least = Infinity;
  for (let r = 0; r < RUNS; r += 1) {
    const start = performance.now();
    for (let i = 0; i < LOOP; i += 1) {
      const e = make();
      document.body.appendChild(e);
      layout();
      e.getBoundingClientRect();
      e.remove();
      layout();
    }
    least = Math.min(least, (performance.now() - start) / LOOP);
  }
  return { ms: Math.round(least * 100) / 100, moved: [during[0] - before[0], during[1] - before[1]] };
};
return { fixed: time(fixedBox), probe: time(probe) };
END_OF_SCRIPT
cat >"$d/swapbodies.js" <<'END_OF_SCRIPT'
// The swap check's two bodies as the page holds them, the first 1000 paragraphs and all 4000,
// each with its key span first, kept as window.__bodies[label].
const body = document.body;
const key = body.firstChild.outerHTML;
const kids = Array.from(body.childNodes).slice(1);
const ser = (n) => n.nodeType === Node.ELEMENT_NODE ? n.outerHTML : n.nodeType === Node.COMMENT_NODE ? '<!--' + n.data + '-->' : n.data.replace(/&/g, '&amp;').replace(/</g, '&lt;');
// Up to and with the 1000th element that is no marker, and the text after it.
let seen = 0;
let cut = kids.length;
for (let i = 0; i < kids.length; i += 1) {
  const n = kids[i];
  const wraps = n.nodeType === Node.ELEMENT_NODE && (n.localName === 'wolf-part' ? n.querySelector('p') : !n.classList.contains('wolf-src'));
  if (wraps) {
    seen += 1;
    if (seen === 1000) {
      cut = i + 1;
      while (cut < kids.length && kids[cut].nodeType === Node.TEXT_NODE) cut += 1;
      break;
    }
  }
}
window.__bodies = window.__bodies ?? {};
window.__bodies[window.__label] = [key + kids.slice(0, cut).map(ser).join(''), key + kids.map(ser).join('')];
return [window.__label, cut, kids.length, window.__bodies[window.__label].map((b) => b.length)];
END_OF_SCRIPT
cat >"$d/swaptime.js" <<'END_OF_SCRIPT'
// Times each kept pair as swap_metrics' SWAP_SCRIPT does: each body once untimed, then RUNS
// times over itself with a layout after each, and answers each pair's least times and ratio.
const runs = 3;
const wolf = window.__wolfInPlace;
const times = (body) => {
  wolf.swap(body);
  void document.body.offsetHeight;
  const took = [];
  for (let i = 0; i < runs; i += 1) {
    const start = performance.now();
    wolf.swap(body);
    took.push(performance.now() - start);
    void document.body.offsetHeight;
  }
  return Math.min(...took);
};
const out = {};
for (const [label, [small, large]] of Object.entries(window.__bodies)) {
  const s = times(small);
  const l = times(large);
  out[label] = [s, l, Math.round((l / s) * 100) / 100];
}
return out;
END_OF_SCRIPT
cat >"$d/tree-strict.js" <<'END_OF_SCRIPT'
// Each case's body as the renderer writes it, parsed as swap() parses a body, with
// every keyed part replaced by its children, against the same body with no part: whether the
// trees are equal by isEqualNode, and how many keyed parts stand as the body's children and how
// many below them. Unit comments and markers are left out but where a case needs them.
const K = '0123456789abcdef';
const key = '<span class="wolf-src" data-wolf-key="' + K + '"><wbr /></span>';
const open = (c) => '<wolf-part' + (c ? ' class="' + c + '"' : '') + ' data-wolf-part="' + K + '">';
const C = (u) => '<!--wolf-unit ' + u + ' ' + K + '-->';
const E = (u) => '<!--/wolf-unit ' + u + ' ' + K + '-->';
// A case is its parts, each a list of blocks, and whether the last part takes its end tag.
const cases = {
  'no raw markup': [[['<p>a</p>\n'], ['<p>b</p>\n'], ['<p>c</p>\n']], true],
  'a comment-only block': [[['<p>a</p>\n'], [C('3-4') + '<!-- a note -->\n' + E('3-4')], ['<p>c</p>\n']], true],
  'a div in one block': [[[C('1-2') + '<div align="center">x</div>\n' + E('1-2')], ['<p>b</p>\n']], true],
  'a centred div over blocks': [[[C('1-2') + '<div align="center">\n' + E('1-2'), '<p>a</p>\n', C('5-6') + '</div>\n' + E('5-6')], ['<p>b</p>\n']], true],
  'details over three blocks': [[[C('1-2') + '<details>\n' + E('1-2'), '<p>a</p>\n', '<p>b</p>\n', C('7-8') + '</details>\n' + E('7-8')], ['<p>c</p>\n']], true],
  'a div nothing closes': [[['<p>a</p>\n'], [C('3-4') + '<div>\n' + E('3-4'), '<p>b</p>\n', '<p>c</p>\n']], false],
  'a div nothing closes, end tag kept': [[['<p>a</p>\n'], [C('3-4') + '<div>\n' + E('3-4'), '<p>b</p>\n', '<p>c</p>\n']], true],
  'a lone end tag of a div': [[['<p>a</p>\n'], [C('3-4') + '</div>\n' + E('3-4'), '<p>b</p>\n']], false],
  'a span nothing closes': [[['<p>a</p>\n'], [C('3-4') + '<span>\n' + E('3-4'), '<p>b</p>\n', '<p>c</p>\n']], false],
  'a span nothing closes, as a part each': [[['<p>a</p>\n'], [C('3-4') + '<span>\n' + E('3-4')], ['<p>b</p>\n'], ['<p>c</p>\n']], true],
  'an inline b nothing closes': [[['<p>a</p>\n'], ['<p>b <b>c</p>\n', '<p>d</p>\n']], false],
  'an inline b nothing closes, as a part each': [[['<p>a</p>\n'], ['<p>b <b>c</p>\n'], ['<p>d</p>\n']], true],
  'an inline div': [[['<p>a</p>\n'], ['<p>t <div>x</p>\n', '<p>d</p>\n']], false],
  'an inline div, as a part each': [[['<p>a</p>\n'], ['<p>t <div>x</p>\n'], ['<p>d</p>\n']], true],
  'a raw table with a cell open': [[['<p>a</p>\n'], [C('3-4') + '<table><tr><td>a\n' + E('3-4'), '<p>b</p>\n']], false],
  'the part start tag': [[['<p>a</p>\n'], [C('3-4') + '<wolf-part>\n' + E('3-4'), '<p>b</p>\n']], false],
  'the part end tag': [[['<p>a</p>\n'], [C('3-4') + '</wolf-part>\n' + E('3-4'), '<p>b</p>\n', '<p>c</p>\n']], false],
  'a style nothing closes': [[['<p>a</p>\n'], [C('3-9') + '<style>\nb\n\nc\n' + E('3-9')]], false],
  'a style nothing closes, end tag kept': [[['<p>a</p>\n'], [C('3-9') + '<style>\nb\n\nc\n' + E('3-9')]], true],
};
const parse = (html) => new DOMParser().parseFromString(html, 'text/html').body;
const out = {};
for (const [name, [parts, closed]] of Object.entries(cases)) {
  const flat = key + parts.flat().join('');
  let parted = key;
  parts.forEach((blocks, i) => {
    const classes = [i === 0 ? 'wolf-first-part' : '', i === parts.length - 1 ? 'wolf-last-part' : ''].filter(Boolean).join(' ');
    parted += (i > 0 ? '</wolf-part>' : '') + open(classes) + blocks.join('');
  });
  if (closed) parted += '</wolf-part>';
  const a = parse(parted);
  const keyed = (n) => n.nodeType === Node.ELEMENT_NODE && n.localName === 'wolf-part' && n.getAttribute('data-wolf-part') === K;
  const top = Array.from(a.childNodes).filter(keyed).length;
  const all = Array.from(a.querySelectorAll('wolf-part')).filter(keyed);
  for (const part of all.reverse()) part.replaceWith(...part.childNodes);

  const b = parse(flat);

  out[name] = [a.isEqualNode(b), top, all.length - top];
}
return out;
END_OF_SCRIPT
cat >"$d/elements.js" <<'END_OF_SCRIPT'
// The innerHTML of each line parsed as a body by DOMParser after a leading <span><wbr></span>,
// which is then dropped: how the parser nests a document's markup in a custom-element wrapper
// and in a div wrapper.
const lines = [
  '<div>a<p>b</p>',
  '<wolf-part><div>a</wolf-part><wolf-part><p>b</p></wolf-part>',
  '<div class="part"><div>a</div><div class="part"><p>b</p></div>',
  '<span>a<p>b</p>',
  '<wolf-part><span>a</wolf-part><wolf-part><p>b</p></wolf-part>',
  '<wolf-part><p>x</p></div><p>y</p></wolf-part>',
  '<div class="part"><p>x</p></div><p>y</p></div>',
  '<p><b>a</p><p>c</p>',
  '<wolf-part><p><b>a</p></wolf-part><wolf-part><p>c</p></wolf-part>',
  '<wolf-part><p>t <div>x</p></wolf-part><wolf-part><p>b</p></wolf-part>',
  '<wolf-part><table><tr><td>a</wolf-part><wolf-part><p>b</p></wolf-part>',
];
return lines.map((line) => {
  const body = new DOMParser().parseFromString('<span><wbr></span>' + line, 'text/html').body;
  body.firstChild.remove();
  return body.innerHTML;
});
END_OF_SCRIPT
cat >"$d/stacking.js" <<'END_OF_SCRIPT'
// For each style on every wrapper: sixty wrappers of one paragraph each, a slot in the eleventh
// and in it a fixed box covering the viewport, the slot scrolled 100 px above the viewport's
// top. Answers the fixed box's box, what elementFromPoint finds at the fifteenth paragraph's
// middle, and the page's height.
const styles = ['', 'display: flow-root', 'contain: style', 'overflow-x: clip', 'contain: layout',
  'contain: paint', 'contain: content', 'transform: translateZ(0)', 'will-change: transform',
  'content-visibility: auto', 'isolation: isolate', 'position: relative; z-index: 0'];
const out = {};
for (const style of styles) {
  document.body.replaceChildren();
  const parts = [];
  for (let i = 0; i < 60; i += 1) {
    const part = document.createElement('wolf-part');
    part.setAttribute('style', 'display: block;' + style);
    const p = document.createElement('p');
    p.textContent = 'Paragraph ' + i + ' of the page, a line or two of plain words to lay out.';
    part.appendChild(p);
    document.body.appendChild(part);
    parts.push(part);
  }
  const slot = document.createElement('div');
  slot.className = 'wolf-slot';
  slot.style.height = '120px';
  parts[10].insertBefore(slot, parts[10].firstChild);
  const box = document.createElement('div');
  box.setAttribute('style', 'position: fixed; top: 0; left: 0; width: 100%; height: 100%; z-index: 2147483647');
  slot.appendChild(box);
  const top = slot.getBoundingClientRect().top + window.scrollY;
  window.scrollTo(0, Math.round(top + 100));
  const b = box.getBoundingClientRect();
  const later = parts[14].firstChild.getBoundingClientRect();
  const at = document.elementFromPoint(innerWidth / 2, (later.top + later.bottom) / 2);
  const what = at === box ? "the fixed box" : at === document.documentElement ? "the root" : at === parts[14].firstChild ? "a later paragraph" : at ? at.localName : "null";
  out[style || 'none'] = [Math.round(b.width) + ' by ' + Math.round(b.height), what, document.documentElement.scrollHeight];
}
return out;
END_OF_SCRIPT
echo '== tree: each case as [equal, parts among the body children, parts below them]'
probe --markdown "$page" --js-file "$d/tree-strict.js"
echo '== elements: each line of the nesting table parsed'
probe --markdown "$page" --js-file "$d/elements.js"
echo '== stacking: per style, the fixed box, what a later paragraph hit finds, the page height'
probe --size 900x800 --markdown "$page" --js-file "$d/stacking.js"
echo '== layout: flat height and tagged boxes, parts, then the comparison'
probe --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js-file "$d/boxes.js" --js-file "$d/parts.js" --js-file "$d/boxes.js"
echo '== cost, flat'
probe --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js-file "$d/cost.js"
echo '== cost, parts'
probe --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js-file "$d/parts.js" --js-file "$d/cost.js"
echo '== cost, parts with the body-level edge rules kept'
probe --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js 'window.__keepFlat = true; return 1' --js-file "$d/parts.js" --js-file "$d/cost.js"
for form in first-of-type 'nth-child(2)'; do
  echo "== cost, parts with the first part found by :$form"
  probe --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js "window.__form = '$form'; return 1" --js-file "$d/positional.js" --js-file "$d/parts.js" --js-file "$d/cost.js"
done
echo '== append, flat'
probe --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js-file "$d/append.js"
echo '== append, parts'
probe --size 900x800 --root-style "$style" --markdown "$d/doc.md" --js-file "$d/parts.js" --js-file "$d/append.js"
for run in 1 2 3; do
  echo "== swap check bodies, run $run: [small ms, large ms, ratio]"
  probe --markdown "$d/swap4000.md" --js 'window.__label = "flat"; return 1' --js-file "$d/swapbodies.js" --js-file "$d/parts.js" --js 'window.__label = "parts"; return 1' --js-file "$d/swapbodies.js" --js-file "$d/swaptime.js"
done
```

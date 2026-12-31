# Preview face measurements

Last verified at commit `6576f149c9788cc2970672337edf2ff88949f728`.

Readings of the preview's faces that [the decisions of `src/markdown/`](crates-wolf-core-src-markdown-decisions.md) and [of its page logic](crates-wolf-core-src-markdown-decisions-active-range.md) rest on, each with the command that took it from the repository root, in `WKWebView` on the macOS worker and in WebKitGTK 2.54.1 on the Linux worker through `regina on linux`.

## Ascent and descent

[Inline code leading](../specs/markdown-stylesheet.md#inline-code-leading) gives A − D, a face's ascent less its descent, from the font box the canvas measures at 1000px. Both engines printed `{"Source Serif 4":[1036,335],"iA Writer Mono S":[1025,275]}`, so A − D is 0.701em for Source Serif 4 and 0.750em for iA Writer Mono S:

```sh
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/active-range/cell.markdown --js "const out = {}; for (const f of ['Source Serif 4', 'iA Writer Mono S']) { await document.fonts.load('1000px \"' + f + '\"'); const c = document.createElement('canvas').getContext('2d'); c.font = '1000px \"' + f + '\"'; const m = c.measureText('0'); out[f] = [m.fontBoundingBoxAscent, m.fontBoundingBoxDescent]; } return out;"
```

## A face nothing uses

On a page with no code, each upright face of the code face read `unloaded` after `document.fonts.ready`, a `pre > code` probe then measured a fallback face, and after `await document.fonts.ready` the face's 0.6em at 14px. In `WKWebView` this printed `["iA Writer Mono S",["400 unloaded","700 unloaded"],8.654296875,8.40000732421875]`:

```sh
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/stylesheet/links.markdown --js "const q = (s) => s.replace(/[\"']/g, '').trim(); const faces = Array.from(document.fonts, (f) => [q(f.family), f.style, f.weight, f.status]); const code = document.body.appendChild(document.createElement('pre')).appendChild(document.createElement('code')); code.textContent = '0'.repeat(100); const name = q(getComputedStyle(code).fontFamily.split(',')[0]); const fallback = code.getBoundingClientRect().width / 100; await document.fonts.ready; return [name, faces.filter((f) => f[0] === name && f[1] === 'normal').map((f) => f[2] + ' ' + f[3]), fallback, code.getBoundingClientRect().width / 100];"
```

## A rebuilt page's faces

A style holding a rule that joins the page's head and leaves it rebuilds the page's styles, after which each face no text uses reads `unloaded`, whatever load it had. The first step loads every face, rebuilds, and reads the code face's faces before and after and `metrics()`; the second takes the bold character out of the probe and does the same.

`WKWebView` printed `[["400 normal loaded","400 italic loaded","700 normal loaded","700 italic loaded"],["400 normal loaded","400 italic unloaded","700 normal loaded","700 italic unloaded"],{"width":8.40000732421875,"height":24,"columns":95,"rows":29}]`, and WebKitGTK the same but for a width of `8.39996337890625`. Both then printed `[["400 normal loaded","400 italic unloaded","700 normal unloaded","700 italic unloaded"],null]`:

```sh
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/active-range/cell.markdown --js "window.faces = () => Array.from(document.fonts).filter((f) => f.family.includes('Writer')).map((f) => f.weight + ' ' + f.style + ' ' + f.status); window.rebuild = async () => { await Promise.all(Array.from(document.fonts, (f) => f.load())); const s = document.createElement('style'); s.textContent = 'p {}'; document.head.appendChild(s); void document.body.offsetHeight; s.remove(); void document.body.offsetHeight; }; window.__wolfInPlace.metrics(); await document.fonts.ready; await Promise.all(Array.from(document.fonts, (f) => f.load())); const before = faces(); await rebuild(); return [before, faces(), window.__wolfInPlace.metrics()];" --js "document.querySelector('.wolf-src pre code').lastChild.remove(); await rebuild(); return [faces(), window.__wolfInPlace.metrics()];"
```

## A corrupt payload

[Face loading](crates-wolf-core-src-markdown-decisions.md#face-loading): with Source Sans 3's italic `@font-face` given a payload that holds no font, the face read `error` after `document.fonts.ready`, and `document.fonts.check()` answered `true` for it. Both engines printed `["error",true]`:

```sh
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/stylesheet/links.markdown --js "const sheet = document.querySelector('style').sheet; const at = Array.from(sheet.cssRules).findIndex((r) => r instanceof CSSFontFaceRule && r.style.getPropertyValue('font-family').includes('Sans') && r.style.getPropertyValue('font-style') === 'italic'); sheet.deleteRule(at); sheet.insertRule(\"@font-face{font-family:'Source Sans 3';font-weight:200 900;font-style:italic;font-display:swap;src:url('data:font/woff2;base64,AAAA') format('woff2')}\", at); document.querySelector('h2').appendChild(document.createElement('em')).textContent = 'italic'; document.body.offsetHeight; await document.fonts.ready; const face = Array.from(document.fonts).find((f) => f.family.includes('Sans') && f.style === 'italic'); return [face.status, document.fonts.check('italic 200 16px \"Source Sans 3\"')];"
```

## A failed face settling

[Measuring the cell](crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell): when a load of the code face fails, what each engine reports as the load settles, and when the page's `wolfcell` comes. The readings are of `WKWebView` 22626.1.17.11.7 on macOS 27.3.1 (26C91) and of WebKitGTK 2.54.1. Each command ran from the repository root over a scratch directory `$p` holding the files under [The failing face's files](#the-failing-faces-files), on Linux as `./tools/webview-probe.sh` through `regina on linux`.

The `face.js` and `events-*.js` readings in `WKWebView` ran on the page logic of commit `529c6bb30cf604bd0c6a93c1293502ef615d8bc2`, which sends no `wolfcell`; the rest ran on that of commit `6576f149c9788cc2970672337edf2ff88949f728`. Each script but `first-cell.js` appends, as the checker's `fail-face` step does, a style giving code a `swap` face whose `data:` URL holds no font, and asks `metrics()` in that task.

`face.js` first loads every face and rebuilds the page's styles, with a rule that joins the head and leaves it, and then reads `metrics()` and the set's status at `document.fonts.ready`, 600 ms later and at `ready` again. `face-norestyle.js` does the same with no rebuild:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/cell.md" --js-file "$p/face.js"
nix develop --command tools/webview-probe.sh --markdown "$p/cell.md" --js-file "$p/face-norestyle.js"
```

In `WKWebView`, four runs of `face.js` read `afterReady` as `{"cell":false,"status":"loading"}` in two and `{"cell":true,"status":"loaded"}` in two, and `later` and `readyAgain` read a cell with `loaded` in all four. Four runs of `face-norestyle.js` read `afterReady` `{"cell":true,"status":"loaded"}`. In WebKitGTK, three runs of `face.js` and two of `face-norestyle.js` each read `inTask` `{"cell":false,"status":"loading"}` and `afterReady` `{"cell":true,"status":"loaded"}`. So `ready` comes before the set reads `loaded` only after a rebuild, and only in `WKWebView`.

`events-r.js` listens on `document.fonts` for `loading`, `loadingdone` and `loadingerror`, rebuilds as `face.js` does, appends the failing style, and logs when the `ready` it reads in that task resolves, when the failed face's own `loaded` promise settles, and each change of the set's status over 2.5 s. `events-n.js` does the same with no rebuild:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/cell.md" --js-file "$p/events-r.js"
nix develop --command tools/webview-probe.sh --markdown "$p/cell.md" --js-file "$p/events-n.js"
```

- `WKWebView`, six runs of `events-r.js`: `ready` resolved with the set reading `loading` and `metrics()` `null` in four, within 2 ms of the ask. The face's `loaded` promise rejected 0 to 1 ms after `ready` in every run, with the set reading `loaded`. One run with `--theme manuscript` read `loaded` at `ready`, and four runs of `events-n.js` read `loaded` at `ready`, the rejection coming with it.
- WebKitGTK, three runs of `events-r.js`: `inTask` read `loading` at 21 to 22 ms, and `ready` and the rejection came at 25 to 26 ms, `ready` first in two runs and the rejection first in one, each with the set reading `loaded` and `metrics()` a cell. Two runs of `events-n.js` read the same at 9 to 10 ms, one in each order.
- Every event either engine fired read type `loading`, some with the set reading `loaded`: no `loadingdone` or `loadingerror` came.

`first-cell.js`, on a page with no code, reads when `wolfcell` and `ready` come after a first `metrics()`. `fail-cell-r.js` races `wolfcell` against a 3 s timer after the failing style, with a rebuild before it, and reads `ready` too; `fail-cell-n.js` does the same with no rebuild:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/empty-li.md" --js-file "$p/first-cell.js"
nix develop --command tools/webview-probe.sh --markdown "$p/cell.md" --js-file "$p/fail-cell-r.js"
nix develop --command tools/webview-probe.sh --markdown "$p/cell.md" --js-file "$p/fail-cell-n.js"
```

- `WKWebView`: three runs of `first-cell.js` read the first `metrics()` `null`, then `wolfcell` at 4 ms with a cell and `ready` at 4 or 5 ms. Three of `fail-cell-r.js` read `inTask` `{"cell":false,"status":"loading"}` and `wolfcell` at 0 to 1 ms with a cell and `loaded`, while `ready` read a cell at 1 ms in two runs and `{"cell":false,"status":"loading"}` at 0 ms in one. Two of `fail-cell-n.js` read `wolfcell` and `ready` at 0 ms, each with a cell.
- WebKitGTK: three runs of `first-cell.js` read `wolfcell` at 8 or 9 ms and `ready` at 9 ms, each with a cell. Three of `fail-cell-r.js` read `wolfcell` at 1 ms and `ready` at 1 to 2 ms, and two of `fail-cell-n.js` both at 1 or 2 ms, each with a cell and `loaded`.

[Face loading](crates-wolf-core-src-markdown-decisions.md#face-loading): on `cell.md`, each face no text of the page uses read `unloaded` after `ready`, in `WKWebView` on the page logic of commit `529c6bb30cf604bd0c6a93c1293502ef615d8bc2` too. WebKitGTK printed `["Source Serif 4 italic 200 900 unloaded","Source Sans 3 normal 200 900 unloaded","Source Sans 3 italic 200 900 unloaded","iA Writer Mono S italic 400 unloaded","iA Writer Mono S normal 700 unloaded","iA Writer Mono S italic 700 unloaded","Latin Modern Math normal normal unloaded"]`:

```sh
nix develop --command tools/webview-probe.sh --markdown "$p/cell.md" --js "return Array.from(document.fonts, (f) => f.family.replace(/[\"']/g, '') + ' ' + f.style + ' ' + f.weight + ' ' + f.status).filter((s) => !s.endsWith(' loaded'));"
```

A face a script's `load()` loads reads `loaded` though no text uses it, as [A rebuilt page's faces](#a-rebuilt-pages-faces) reads before its rebuild.

### The failing face's files

`cell.md`:

````markdown
Alpha is one short paragraph.

```text
code under the paragraph
```
````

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

`face.js`:

```js
const L = window.__wolfInPlace;
const faces = () => Array.from(document.fonts, (f) => f.family.replace(/["']/g, "") + "/" + f.style + "/" + f.weight + "=" + f.status);
const notLoaded = () => faces().filter((s) => !s.endsWith("=loaded"));
const out = {};
L.metrics();
await document.fonts.ready;
out.first = { cell: L.metrics() !== null, status: document.fonts.status };
await Promise.all(Array.from(document.fonts, (f) => f.load().catch(() => {})));
const sheet = document.createElement("style");
sheet.textContent = "p {}";
document.head.appendChild(sheet);
void document.body.offsetHeight;
sheet.remove();
void document.body.offsetHeight;
out.restyled = { cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded().length };
await document.fonts.ready;
out.restyledReady = { cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded().length };
const style = document.createElement("style");
style.textContent = "@font-face { font-family: 'Wolf Unloadable'; font-display: swap; src: url(data:font/ttf;base64,AAAA); } body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }";
document.head.appendChild(style);
L.metrics();
out.inTask = { cell: L.metrics() !== null, status: document.fonts.status, un: faces().filter((s) => s.startsWith("Wolf Unloadable")) };
await document.fonts.ready;
out.afterReady = { cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded() };
await new Promise((r) => setTimeout(r, 600));
out.later = { cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded() };
await document.fonts.ready;
out.readyAgain = { cell: L.metrics() !== null, status: document.fonts.status };
return out;
```

`face-norestyle.js`:

```js
const L = window.__wolfInPlace;
const faces = () => Array.from(document.fonts, (f) => f.family.replace(/["']/g, "") + "/" + f.style + "/" + f.weight + "=" + f.status);
const notLoaded = () => faces().filter((s) => !s.endsWith("=loaded"));
const out = {};
L.metrics();
await document.fonts.ready;
out.first = { cell: L.metrics() !== null, status: document.fonts.status };
out.restyledReady = { cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded().length };
const style = document.createElement("style");
style.textContent = "@font-face { font-family: 'Wolf Unloadable'; font-display: swap; src: url(data:font/ttf;base64,AAAA); } body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }";
document.head.appendChild(style);
L.metrics();
out.inTask = { cell: L.metrics() !== null, status: document.fonts.status, un: faces().filter((s) => s.startsWith("Wolf Unloadable")) };
await document.fonts.ready;
out.afterReady = { cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded() };
await new Promise((r) => setTimeout(r, 600));
out.later = { cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded() };
await document.fonts.ready;
out.readyAgain = { cell: L.metrics() !== null, status: document.fonts.status };
return out;
```

`events-r.js`:

```js
const L = window.__wolfInPlace;
const t0 = performance.now();
const ms = () => Math.round(performance.now() - t0);
const fam = (f) => f.family.replace(/["']/g, "");
const faces = () => Array.from(document.fonts, (f) => fam(f) + "/" + f.style + "/" + f.weight + "=" + f.status);
const notLoaded = () => faces().filter((s) => !s.endsWith("=loaded"));
const log = [];
for (const type of ["loading", "loadingdone", "loadingerror"]) {
  document.fonts.addEventListener(type, (e) => log.push({ ev: type + "|" + e.type, t: ms(), status: document.fonts.status, faces: Array.from(e.fontfaces || [], (f) => fam(f) + "/" + f.weight + "=" + f.status) }));
}
L.metrics();
await document.fonts.ready;
log.push({ at: "first", t: ms(), cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded().length });
await Promise.all(Array.from(document.fonts, (f) => f.load().catch(() => {})));
const sheet = document.createElement("style");
sheet.textContent = "p {}";
document.head.appendChild(sheet);
void document.body.offsetHeight;
sheet.remove();
void document.body.offsetHeight;
log.push({ at: "restyled", t: ms(), cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded() });
await document.fonts.ready;
log.push({ at: "restyledReady", t: ms(), cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded().length });
const readyBefore = document.fonts.ready;
const style = document.createElement("style");
style.textContent = "@font-face { font-family: 'Wolf Unloadable'; font-display: swap; src: url(data:font/ttf;base64,AAAA); } body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }";
document.head.appendChild(style);
const tIns = ms();
L.metrics();
const readyAfter = document.fonts.ready;
log.push({ at: "inTask", t: tIns, cell: L.metrics() !== null, status: document.fonts.status, sameReady: readyBefore === readyAfter, un: faces().filter((s) => s.startsWith("Wolf Unloadable")) });
const un = Array.from(document.fonts).find((f) => fam(f) === "Wolf Unloadable");
if (un) {
  un.loaded.then(
    () => log.push({ at: "faceLoaded", t: ms() }),
    () => log.push({ at: "faceRejected", t: ms(), status: document.fonts.status }),
  );
}
readyAfter.then(() => log.push({ at: "readyAfter", t: ms(), status: document.fonts.status, cell: L.metrics() !== null, notLoaded: notLoaded() }));
let last = null;
const end = performance.now() + 2500;
while (performance.now() < end) {
  const s = document.fonts.status + " " + (un ? un.status : "-");
  if (s !== last) {
    log.push({ at: "poll", t: ms(), s, cell: L.metrics() !== null, notLoaded: notLoaded() });
    last = s;
  }
  await new Promise((r) => setTimeout(r, 5));
}
log.push({ at: "end", t: ms(), sameReady: document.fonts.ready === readyAfter, status: document.fonts.status, cell: L.metrics() !== null });
return log;
```

`events-n.js`:

```js
const L = window.__wolfInPlace;
const t0 = performance.now();
const ms = () => Math.round(performance.now() - t0);
const fam = (f) => f.family.replace(/["']/g, "");
const faces = () => Array.from(document.fonts, (f) => fam(f) + "/" + f.style + "/" + f.weight + "=" + f.status);
const notLoaded = () => faces().filter((s) => !s.endsWith("=loaded"));
const log = [];
for (const type of ["loading", "loadingdone", "loadingerror"]) {
  document.fonts.addEventListener(type, (e) => log.push({ ev: type + "|" + e.type, t: ms(), status: document.fonts.status, faces: Array.from(e.fontfaces || [], (f) => fam(f) + "/" + f.weight + "=" + f.status) }));
}
L.metrics();
await document.fonts.ready;
log.push({ at: "first", t: ms(), cell: L.metrics() !== null, status: document.fonts.status, notLoaded: notLoaded().length });
const readyBefore = document.fonts.ready;
const style = document.createElement("style");
style.textContent = "@font-face { font-family: 'Wolf Unloadable'; font-display: swap; src: url(data:font/ttf;base64,AAAA); } body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }";
document.head.appendChild(style);
const tIns = ms();
L.metrics();
const readyAfter = document.fonts.ready;
log.push({ at: "inTask", t: tIns, cell: L.metrics() !== null, status: document.fonts.status, sameReady: readyBefore === readyAfter, un: faces().filter((s) => s.startsWith("Wolf Unloadable")) });
const un = Array.from(document.fonts).find((f) => fam(f) === "Wolf Unloadable");
if (un) {
  un.loaded.then(
    () => log.push({ at: "faceLoaded", t: ms() }),
    () => log.push({ at: "faceRejected", t: ms(), status: document.fonts.status }),
  );
}
readyAfter.then(() => log.push({ at: "readyAfter", t: ms(), status: document.fonts.status, cell: L.metrics() !== null, notLoaded: notLoaded() }));
let last = null;
const end = performance.now() + 2500;
while (performance.now() < end) {
  const s = document.fonts.status + " " + (un ? un.status : "-");
  if (s !== last) {
    log.push({ at: "poll", t: ms(), s, cell: L.metrics() !== null, notLoaded: notLoaded() });
    last = s;
  }
  await new Promise((r) => setTimeout(r, 5));
}
log.push({ at: "end", t: ms(), sameReady: document.fonts.ready === readyAfter, status: document.fonts.status, cell: L.metrics() !== null });
return log;
```

`first-cell.js`:

```js
// On a page whose code face nothing uses yet: when `wolfcell` and `document.fonts.ready` come.
const L = window.__wolfInPlace;
const t0 = performance.now();
const at = () => Math.round((performance.now() - t0) * 10) / 10;
const out = { status0: document.fonts.status };
out.first = L.metrics() !== null;
const cellP = new Promise((r) => window.addEventListener("wolfcell", () => r({ t: at(), cell: L.metrics() !== null, status: document.fonts.status }), { once: true }));
const readyP = document.fonts.ready.then(() => ({ t: at(), cell: L.metrics() !== null, status: document.fonts.status }));
const timeout = new Promise((r) => setTimeout(() => r("timeout"), 3000));
out.cell = await Promise.race([cellP, timeout]);
out.ready = await Promise.race([readyP, timeout]);
return out;
```

`fail-cell-r.js`:

```js
const L = window.__wolfInPlace;
L.metrics();
await document.fonts.ready;
const before = L.metrics() !== null;
await Promise.all(Array.from(document.fonts, (f) => f.load().catch(() => {})));
const sheet = document.createElement("style");
sheet.textContent = "p {}";
document.head.appendChild(sheet);
void document.body.offsetHeight;
sheet.remove();
void document.body.offsetHeight;

await document.fonts.ready;

const style = document.createElement("style");
style.textContent = "@font-face { font-family: 'Wolf Unloadable'; font-display: swap; src: url(data:font/ttf;base64,AAAA); } body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }";
document.head.appendChild(style);
L.metrics();
const t0 = performance.now();
const inTask = { cell: L.metrics() !== null, status: document.fonts.status };
const at = () => Math.round((performance.now() - t0) * 10) / 10;
const readyP = document.fonts.ready.then(() => ({ t: at(), cell: L.metrics() !== null, status: document.fonts.status }));
const got = await Promise.race([new Promise((r) => window.addEventListener("wolfcell", () => r({ t: at(), cell: L.metrics() !== null, status: document.fonts.status }), { once: true })), new Promise((r) => setTimeout(() => r("timeout"), 3000))]);
const ready = await readyP;
return { before, inTask, wolfcell: got, ready, after: L.metrics() !== null };
```

`fail-cell-n.js`:

```js
const L = window.__wolfInPlace;
L.metrics();
await document.fonts.ready;
const before = L.metrics() !== null;
const style = document.createElement("style");
style.textContent = "@font-face { font-family: 'Wolf Unloadable'; font-display: swap; src: url(data:font/ttf;base64,AAAA); } body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }";
document.head.appendChild(style);
L.metrics();
const t0 = performance.now();
const inTask = { cell: L.metrics() !== null, status: document.fonts.status };
const at = () => Math.round((performance.now() - t0) * 10) / 10;
const readyP = document.fonts.ready.then(() => ({ t: at(), cell: L.metrics() !== null, status: document.fonts.status }));
const got = await Promise.race([new Promise((r) => window.addEventListener("wolfcell", () => r({ t: at(), cell: L.metrics() !== null, status: document.fonts.status }), { once: true })), new Promise((r) => setTimeout(() => r("timeout"), 3000))]);
const ready = await readyP;
return { before, inTask, wolfcell: got, ready, after: L.metrics() !== null };
```

# Preview face measurements

Last verified at commit `b82eca2a18c3149a4663d19aa40514a3c983e1e5`.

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

# The preview's typing path

Last verified at commit `e039e7cd4174b688dffc89951892aece6043ded8`.

What a keystroke does to a preview's page on each platform, what made the macOS preview reload its page while the user typed, and why both typing paths patch the body. The macOS decisions are in [How a preview reaches its web view](crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view).

Both wrap the patch rule `PREVIEW_PATCH_JS` of [`markdown.rs`](../crates/wolf-core/src/markdown.rs), whose doc comment states it. The macOS code is `__wolfUpdate` in [`PreviewScrollSeam.swift`](../crates/wolf-macos/Sources/WolfKeyMap/PreviewScrollSeam.swift), whose ordering contract says how the update works. GNOME's is `preview_patch_script` in [`pane_view/preview.rs`](../crates/wolf-gnome/src/pane_view/preview.rs), whose `on_preview_load_finished` catches a pane up with the body `preview_ui::pushed_body_update` held back while a full load was in flight.

The GNOME load probes ran on 2026-12-24, the GNOME re-anchor probe and the probes of a body of parts on 2026-12-25, and every other probe on 2026-12-23. [How it was measured](#how-it-was-measured) gives their setup.

## A superseded navigation gets no callback

The probe issued load B `d` ms after load A, with the navigation delegate logging every callback per `WKNavigation`:

- At `d` = 0, 2, 10 and 33 ms, A got a policy decision but never `didStartProvisionalNavigation`, `didCommit`, `didFinish`, `didFail` or `didFailProvisionalNavigation`.
- At 60 ms, A started and committed but got neither `didFinish` nor a failure.
- Only at 120 ms, where A had finished before B was issued, did A get its `didFinish`.
- B got start, commit and finish every time, and both loads' policy decisions arrived, so `PreviewSeam.AppLoads` stays balanced.

So a window that counts its issued navigations, and keeps `PreviewScrollSeam.updateStrategy`'s rule 2 on while the count is above zero, never sees the count return below 1 after one straddle. Rule 2 then sends every later body of that window down the full-load path, until the web view is removed or a restart resets the window. When the straddle happens at first bind, no live document is ever committed either, so rule 3 forces a full load as well. This is why `PaneContainerView` waits for the window's latest navigation by identity, in `previewNavigations`.

Any body pushed while a first bind, a source switch, a cross-file fragment or a recovery load is in flight starts a straddle, since rule 2 makes that body itself the second load. A likely case, unmeasured in the app itself, is typing in the source within the first load of a fresh preview, as after `:WolfPreviewInOtherPane`, which leaves focus in the source. Core renders the first keystroke after an idle gap at once, at the leading edge of `preview/coalescer.rs`.

Without a straddle, a keystroke takes the full-load path only when its body is pushed while a load is in flight, for roughly 40 to 260 ms after one is issued, by the timings below. `PreviewPatchTests`' PP8 straddles two loads in the real container; with a count in place of `previewNavigations` it fails at its settle wait, the window holding no live document 30 s after the loads were issued. In the runs of PP1 and PP2 with that count, the fixture's own first bind did not straddle.

## What a full load shows

- **Its cost.** The first `loadHTMLString` of the 2,215,400-byte page took 257 ms to `didFinish`, which includes starting the WebContent process. In fresh web views `didFinish` came 92 to 161 ms after the call, and a reload in a warm view took 43 ms.
- **The top of the page.** With the page at `scrollY` 1500, a reload of the same page committed at `scrollY` 0, with its fonts `loaded` and `readyState` `complete`. `scrollY` was still 0 at `didFinish`, 43 ms after the call and before any restore script ran.

So a window pinned on full loads shows what the person saw: on each keystroke the page commits at its top and jumps back when `PreviewScrollSeam.restoreJS` runs from `didFinish`, and every image, math block and code block is rebuilt in a new document.

## What a swap of the whole body costs

A whole-body swap, `DOMParser` and one `replaceChildren`, is not what flickers, on either platform:

- **The private world.** On macOS, `callAsyncJavaScript(PreviewScrollSeam.inPlaceUpdateJS(), …)` in the `wolf-preview` world returned `1`, and `typeof window.__wolfUpdate` there was `function`.
- **Images.** After the swap, in the swap's own task, every image read `complete` with its natural 200×150 size, and the scheme handler served no request, for a 21,028-byte body or a 213,885-byte one. A `takeSnapshot` right after showed the image's centre red. WebKitGTK 2.54.1 kept the same at the swap's task and at each of the next two animation frames.
- **Pixels.** With the page at `scrollY` 1500, swapping in the identical body changed 0 of 120,000 sampled pixels on macOS and kept `scrollY` 1500, and an edit above the viewport at the same height changed 0. On GNOME, a swap that kept the blocks in view unchanged changed 0 of 218,240 sampled pixels.

The swap still replaces every node, which loses each element's identity and the page's selection. That is why both front-ends patch.

## GNOME

- **A body pushed during a full load waits for its finish.** A patch or swap evaluated while a `load_html` was in flight landed in the outgoing document, and the load's commit then showed its own older body. In a warm view that happened at 0 and 10 ms after the call, and with the web process stopped across the load in 6 of 6 runs. So `preview_ui::pushed_body_update` hands the view no body while its `LoadInFlight` is pending, and `on_preview_load_finished` catches the pane up: it patches the latest body in, or issues the full load that body needs.
- **A superseded load gets no callback.** A `load_html` followed by a second one 0 or 2 ms later got a `decide-policy` and nothing else, neither `load-changed` nor `load-failed`; at 10 ms and above both loads ran to `Finished`, in order. `load-changed` names no navigation either, so the pane cannot tell its loads apart, and it never hands a view a second load while one is in flight.
- **The catch-up waits for `Finished`.** `Committed` came 1 to 2 ms after `Started`, and `Finished` about 6 ms later on the 2.2 MB page, but 484 ms later on a 5.9 MB one. A script evaluated from the `Committed` handler ran only after the page had parsed, so catching up at `Committed` gains nothing.
- **A refused navigation can cancel the pane's own load.** A navigation the pane refused, decided before its load's `Started`, cancelled that load with no `load-changed` or `load-failed`, and the page kept the outgoing document. A refusal raised from the load's `Started` or `Committed` handler, or 3 or 6 ms after the call, was decided only after that load's `Finished` in every run, and the load finished.
- **Its reissue.** So `LoadInFlight::refuse` drops a load that has not started, and the pane issues it again from an idle callback; such a reissue finished in 3 of 3 runs. A started load is kept, since dropping one could reissue it forever under a page whose own meta refresh the pane refuses.
- **An ended web process sends no `Finished`.** With the process stopped, a `load_html` and then a `SIGKILL` brought `web-process-terminated` with reason `CRASHED` and no `Finished`. The next `load_html` started a new web process and finished, so `on_preview_web_process_terminated` drops the load in flight and issues nothing.
- **Typing never full-loads.** `preview_ui::document_update` answers `InPlaceEligible` for every push of the source and theme the view's document holds, since `loaded` is set when a body is patched in or a full load finishes, and nothing counts navigations. A full load happens only for a first load, a source switch, a theme change, a pending fragment or a JSON encoding failure. `preview_in_flight.rs`'s `an_edit_beside_a_scrolled_preview_keeps_its_scroll_under_cage` shows that an edit with no load in flight keeps the page's scroll, which a full load resets to the top.
- **WebKitGTK's own anchoring.** At `scrollY` 1500 on a 182-element page, growing a paragraph far above the viewport by 216 px left `scrollY` at 1500 under the whole-body swap and at 1716 under the bare patch, which WebKit's anchoring moves, each still so 500 ms later. Shrinking it as much gave 1500 and 1284.
- **The re-anchor.** `preview_patch_script` keeps the cursor's anchor at its viewport offset as `__wolfUpdate` does, which WebKit's anchoring alone does only for an edit wholly above the viewport. At `scrollY` 600 in a 681 px viewport, with the anchor at 384 px, a paragraph above the viewport growing from 24 to 264 px left it at 384 under the re-anchor and the bare patch, and at 624 under a scroll-back. One inside the viewport above the anchor, growing from 24 to 288 px, left it at 384 under the re-anchor, at `scrollY` 864, and at 648 under the other two.
- **What the re-anchor leaves.** Each case held 500 ms later, and shrinking the paragraph back returned each to its offset before the edit. After every re-anchor the page's scroll listener reported the new fraction, 864 / 2535 for the edit inside the viewport, while the scroll-back and the bare patch of that edit reported nothing, though the fraction moved from 600 / 2271 to 600 / 2535. On core's page, `preview_patch.rs`'s GP8 and GP9 assert the anchor and the report.

So typing does not flicker on GNOME, by these measurements, and the cursor's line keeps its place in the viewport as on macOS. What it lacks beside macOS is the cursor follow and the selection post.

On a 31-element body with a heading, two 200×150 images, display math and a code block, the whole-body swap kept none of the top-level elements and made both images new nodes. The patch kept 30 for an edit to one paragraph, to the first line or to the last, replacing only the edited element, and kept all 31, adding 3, for an insertion or an append. It kept 28 for a deletion and 27 for a join of two paragraphs.

In every case the patched body equalled the parsed new body, both images stayed the same nodes, `complete` at their natural width, and each update took 1 to 10 ms. No image fired `load` or `error` under the swap or the patch, so such events cannot tell a reloaded image from a kept one.

The GNOME numbers came from WebKitGTK 2.54.1 and GTK 4.22.4. The first full load of the 2.2 MB page took 124 and 135 ms in two runs, and a later one took 29 ms.

## Why the patch is shaped as it is

- **Renumbering.** An added or removed line renumbers every `.wolf-src` marker below it, so a patch that compared nodes only by `isEqualNode` would rebuild every node below an Enter. With `same`'s renumbering disabled, an insertion kept 41 of 139 nodes on the probe.
- **The lines of a body of parts.** Core's body also writes lines in both lines of each [unit tag](../specs/preview.md#unit-tags) and in each unit comment, so `same` gives each element with a `data-wolf-unit` its partner's `data-wolf-unit` and `data-wolf-unit-end`, besides a marker's `id`, `data-line` and `data-col`, and each unit comment its partner's text. Renumbering markers alone, an insertion on an eight-block body of parts kept none of the 4 parts below it, and renumbering these too it kept all 4 ([measured](#the-rule-on-a-body-of-parts)).
- **The key's span.** A body's first child is the [key's](../specs/preview.md#the-key) span, which holds the cell's probe once the page logic has measured or swapped, and core's body never holds the probe. So `patch` keeps the span when both bodies' first nodes declare one key. Without that, the rule kept 0 of 9 children on the insertion, since the run of kept nodes from the top ended at the span.
- **Correctness.** `same` mutates only a node that is then either equal to its parsed partner or removed, so the patched body always equals the parsed one, on a body of parts but for the probe in the key's span.
- **The rule in core, the wrapping in each front-end.** `same` and `patch` are core's `PREVIEW_PATCH_JS`, which `__wolfUpdate` reads through `wolf_ffi_preview_patch_js` and `preview_patch_script` embeds, so a change to the rule is made once, and `preview_patch_rule.rs` and `testStateScriptJSCarriesCoresPatchRule` fail a script without it. Each front-end keeps what it measures before the patch, what it does after and how it reports: macOS through the ordering contract's `moveTo`, `__wolfFollow` and selection post, GNOME through a `scrollTo` and its scroll listener.
- **Rejected for a preview's page: keys core gives each block.** The rule finds a kept node by `same`, so a preview's page needs no identity from core for a block. An edit-in-place page takes core's patch, which names the runs of [parts](../specs/markdown-stylesheet.md#parts) it replaces by their index ([The patch](../specs/edit-in-place-page.md#the-patch)).
- **Rejected for a preview's page: a diff in core.** It would be relative to the last body core published, which a preview's page may not hold. An edit-in-place page takes core's patch between two bodies, which a page that holds another body refuses ([The patch](../specs/edit-in-place-page.md#the-patch)).
- **The selection.** The container clears its selection cache before every update, and the patch can keep the page's selection, so `__wolfUpdate` ends by calling the selection script's push, `__wolfSelectionPost`. Without it Copy would see no selection while text stays selected.

On the probe's synthetic body of 139 top-level elements, each case started from a fresh body and compared `document.body.innerHTML` with the parsed new body:

| Case                            | Equal | Elements kept       |
| ------------------------------- | ----- | ------------------- |
| Edit one paragraph              | yes   | 138 of 139          |
| Insert a paragraph mid-document | yes   | 139 of 139, 3 added |
| Delete a paragraph              | yes   | 136 of 139          |
| Join two paragraphs             | yes   | 135 of 139          |
| Edit line 1                     | yes   | 138 of 139          |
| Append at the end               | yes   | 139 of 139          |

No image was re-requested in any case, and each update returned `1` in 2 to 9 ms of round trip. A selection in a kept paragraph survived an edit elsewhere, and the patch posted it.

With the cursor's anchor `wl-75-0` at 205.44 px in the viewport, making a paragraph above the viewport much taller left the anchor at 205.44 px, with `scrollY` going from 2500 to 2788. In PP7, line 7's paragraph grows from 24 to 96 px above a 600 px viewport and the anchor stays at 198 px, `scrollY` going from 830 to 902; with the re-anchor replaced by `moveTo(beforeY)`, the anchor moves to 270 px.

## The rule on a body of parts

On an eight-block body of core's renderer, whose children are the key's span and eight parts, a probe patched the page's body to a newer body's, rekeyed to the page's key ([commands](#the-body-of-parts)). With only the markers renumbered and the key's span not kept, an insertion after line 8 kept 5 of the 9 children and none of the 4 below it, the patched body equal to the parsed one. With the cell's probe in the key's span, as after `metrics()` or a `swap()`, it kept 0 of 9.

The rule as it stands, with the probe in the span, kept every child but the parts each case replaces, and every patched body equalled the parsed one but for the probe. A block added before the first part or after the last replaces the part whose start tag loses `wolf-first-part` or `wolf-last-part`. Kept reads one digit per child of the older body, the key's span first:

| Case                                                       | Kept                 |
| ---------------------------------------------------------- | -------------------- |
| Insert a paragraph after line 8                            | `111111111`, 1 added |
| Add a paragraph before the first block                     | `101111111`          |
| Add a paragraph after the last block                       | `111111110`          |
| Edit one paragraph                                         | `111110111`          |
| Edit a paragraph in a last part that a `<div>` leaves open | `110`                |

`PREVIEW_PATCH_JS`'s own checks over core's bodies are `patch_metrics`' `preview` group, which `PreviewStylesheetDomTests` and `preview_dom.rs` run in each engine.

## WebKit's own scroll anchoring

WebKit's CSS scroll anchoring is on in the preview: with `overflow-anchor: auto`, inserting a 500 px block above the viewport moved `scrollY` from 2500 to 3024 by itself. It is left on, and the re-anchor reads the anchor's rect after it, which the probes confirmed on both platforms.

One consequence is unmeasured, since `requestAnimationFrame` never fires in a never-shown window. When WebKit's anchoring has already placed the anchor, `moveTo` arms nothing, so the page's `scroll` listener can count WebKit's own scroll as the user's. That only gates `restoreJS`'s late re-applies, which belong to a full load.

## How it was measured

**macOS.** A scratch Swift program, built with `xcrun swiftc` and run under the worker's Seatbelt, hosted a `WKWebView` built like `ensurePreviewWebView`: `allowsContentJavaScript = false`, `PreviewScrollSeam.stateScriptJS()` and `PreviewCopySeam.selectionScriptJS()` as document-start user scripts in the `wolf-preview` content world, and a `wolf-preview` `WKURLSchemeHandler` serving a 200×150 PNG. The seam sources were compiled in, with the bridge's stride replaced by 100. The system was macOS 27.0.1 (26A434), WebKit 22625.1.29.11.28.

**The page.** Its head was built like `build_head`: the `Content-Security-Policy` meta, the six text faces and the math face read from `crates/wolf-core/src/markdown/assets/*.b64`, `base.css`, `math.css` and `themes/default.css`, 2,215,400 bytes in all. Its body was synthetic, with core's marker placement: a `wl-L-0` span before each block and for each blank line, a `wl-L-100` span inside each line over 100 characters, and images, `<math display="block">` and `<pre><code>` blocks.

**GNOME.** A C program against WebKitGTK 2.54.1 and GTK 4.22.4 in the Linux dev shell, under `cage` with a private `dbus-run-session`, built the same head and body. It evaluated the swap and the patch with `webkit_web_view_evaluate_javascript` in the default world, with `enable-javascript-markup` off, as `load_preview_document` does.

**GNOME's loads.** The load probes were C programs of the same build, run under the smokes' bus configuration and `GSETTINGS_BACKEND=memory`, with a registered `wolf-preview` scheme. Each loaded a page of 2,203,130 or 5,911,879 bytes, a head built the same way and a body of filler paragraphs, with `load_html` on a `wolf-preview:///probe/<name>.md` base. They logged every `load-changed`, `load-failed`, `decide-policy` and `web-process-terminated`, and refused navigations as the pane does.

A probe held a load in flight by sending the web process `SIGSTOP`, as [`preview_in_flight.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_in_flight.rs)'s first smoke does across a source switch and an edit; a 4 s stop left the load to finish after `SIGCONT`.

**GNOME's re-anchor.** A C program of the same build hosted a view in a window under `cage`, with the smokes' bus configuration and `preview_ui::SCROLL_REPORT_JS`'s text as its user script, and logged each report. Its page was a heading and sixty one-line paragraphs, with core's marker placement and a stylesheet of its own, in which the probe ran `preview_patch_script`'s resolve, patch and re-anchor, the patch followed by a scroll-back to the old offset, and the bare patch, each with the cursor on paragraph 20's line.

**Neovim.** `PreviewPatchTests` edit from the source's own window, because a buffer changed from another window fires no `TextChanged` for it, and core would never re-render. With a Lua probe recording `TextChanged` and `TextChangedI`, `tools/nvim-probe.sh` printed these after `setbufline(1, 3, …)` from another window, then `setline`, `append` and `:delete` from the source's own:

```text
[]
["TextChanged:1","TextChanged:1"]
["TextChanged:1","TextChanged:1","TextChanged:1"]
["TextChanged:1","TextChanged:1","TextChanged:1","TextChanged:1"]
```

The first line follows the `setbufline` from another window, and the others follow `setline`, `append` and `:delete` in the source's own window, each of which fires `TextChanged`.

### The body of parts

Each command runs from the repository root on macOS, in `WKWebView`, in a scratch directory made by `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")`. The documents: `a.md` is eight blocks, a heading, a paragraph, a two-item list, two paragraphs, a `text` fence, a quote and a last paragraph, and each newer document prints its key and body.

````sh
printf '# Patch probe\n\nThe first plain paragraph.\n\n- one item\n- two item\n\nThe second plain paragraph.\n\nThe third plain paragraph.\n\n```text\ncode line\n```\n\n> A quote.\n\nThe last plain paragraph.\n' >"$p/a.md"
perl -pe 'if ($. == 8) { $_ .= "\nAn inserted paragraph.\n" }' "$p/a.md" >"$p/b.md"
printf 'Intro.\n\n' | cat - "$p/a.md" >"$p/c-before.md"
{ cat "$p/a.md"; printf '\nEcho last.\n'; } >"$p/c-after.md"
perl -pe 's/The third plain paragraph\./The third plain paragraph, edited./' "$p/a.md" >"$p/c-edit.md"
printf '# Open\n\n<div>\n\nOne.\n\nTwo.\n\nThree.\n' >"$p/o-a.md"
printf '# Open\n\n<div>\n\nOne x.\n\nTwo.\n\nThree.\n' >"$p/o-b.md"
for n in b c-before c-after c-edit o-b; do
  nix develop --command tools/webview-probe.sh --markdown "$p/$n.md" \
    --js "return { key: document.body.firstChild.getAttribute('data-wolf-key'), html: document.body.innerHTML }" >"$p/$n.json"
done
````

Each process draws its own key, so each measuring script writes the newer body's key as the page's own before it parses it, which leaves the body core would render in the measuring process.

**Markers alone.** `rule.js` is the rule with only the markers renumbered and the key's span not kept, `main`'s at `3808562b8a0138fa954252b2459dfdad8a4b4e02`: `git show 3808562b8a0138fa954252b2459dfdad8a4b4e02:crates/wolf-core/src/markdown.rs | perl -0ne 'print $1 if /pub const PREVIEW_PATCH_JS: &str = "(.*?)";\n/s' >"$p/rule.js"`. The step is `{ printf 'const next = %s;\n' "$(cat "$p/b.json")"; cat "$p/rule.js" "$p/m1.js"; } >"$p/s1.js"`, run as `nix develop --command tools/webview-probe.sh --markdown "$p/a.md" --js-file "$p/s1.js"`, with `m1.js`:

```js
const key = document.body.firstChild.getAttribute("data-wolf-key");
const html = document.body.innerHTML;
const rekeyed = next.html.split(next.key).join(key);
const run = (probe) => {
  window.__wolfInPlace.swap(html);
  if (!probe) {
    const head = document.body.firstChild;
    while (head.childNodes.length > 1) {
      head.removeChild(head.lastChild);
    }
  } else {
    window.__wolfInPlace.metrics();
  }
  const before = Array.prototype.slice.call(document.body.childNodes);
  const inserted = before.findIndex((n) => n.textContent.includes("The second plain paragraph"));
  const parsed = new DOMParser().parseFromString(rekeyed, "text/html").body;
  const expected = parsed.innerHTML;
  patch(document.body, parsed);
  const kept = before.map((n) => n.parentNode === document.body);
  return {
    probe,
    children: before.length,
    kept: kept.filter(Boolean).length,
    keptBelow: kept.slice(inserted + 1).filter(Boolean).length,
    below: before.length - inserted - 1,
    keySpanKept: kept[0],
    equal: document.body.innerHTML === expected,
  };
};
return [run(false), run(true)];
```

It printed:

```json
[
  { "probe": false, "children": 9, "kept": 5, "keptBelow": 0, "below": 4, "keySpanKept": true, "equal": true },
  { "probe": true, "children": 9, "kept": 0, "keptBelow": 0, "below": 4, "keySpanKept": false, "equal": true }
]
```

**The rule as it stands.** `rule2.js` is the tree's rule at `9c71f60d990ab6e528189e168200a537928a2e7f`, cut as `rule.js` is but from `crates/wolf-core/src/markdown.rs`. For each pair, `a b`, `a c-before`, `a c-after`, `a c-edit` and `o-a o-b`, the step is `{ printf 'const next = %s;\n' "$(cat "$p/<newer>.json")"; cat "$p/rule2.js" "$p/m2.js"; } >"$p/s2.js"`, run as `nix develop --command tools/webview-probe.sh --markdown "$p/<older>.md" --js-file "$p/s2.js"`, with `m2.js`:

```js
const key = document.body.firstChild.getAttribute("data-wolf-key");
const html = document.body.innerHTML;
const rekeyed = next.html.split(next.key).join(key);
window.__wolfInPlace.swap(html);
window.__wolfInPlace.metrics();
const before = Array.prototype.slice.call(document.body.childNodes);
const parsed = new DOMParser().parseFromString(rekeyed, "text/html").body;
const expected = parsed.innerHTML;
const m = parsed.childNodes.length;
patch(document.body, parsed);
const kept = before.map((n) => n.parentNode === document.body);
const c = document.body.cloneNode(true);
const h = c.firstChild;
while (h.childNodes.length > 1) {
  h.removeChild(h.lastChild);
}
return { children: before.length, after: m, kept: kept.map((k) => (k ? 1 : 0)).join(""), equalSansProbe: c.innerHTML === expected };
```

It printed `{"children":9,"after":10,"kept":"111111111","equalSansProbe":true}` for `a b`, then the `kept` strings `"101111111"`, `"111111110"` and `"111110111"`, each with `equalSansProbe` true, and `{"children":3,"after":3,"kept":"110","equalSansProbe":true}` for `o-a o-b`.

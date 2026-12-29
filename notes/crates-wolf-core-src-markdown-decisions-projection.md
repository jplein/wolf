# wolf-core/src/markdown decisions: the projection

Last verified at commit `8d3e512d993baf3476e9dd46094378220946342e`.

A part of [the decisions of `src/markdown/`](crates-wolf-core-src-markdown-decisions.md#the-projection), the rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that concern the projection of a body and its painting.

## Offsets and stretches

Offsets count UTF-8 bytes, as a source range does, so core maps a byte for byte stretch with arithmetic and keeps no text: byte `b` of a stretch from source byte `start` lies at `at + (b - start)`. The page converts as it walks each text node's `data`, and `paint.markdown` puts non-ASCII text before a match so that a count of UTF-16 units fails.

Consecutive byte for byte stretches of one unit that are contiguous in the source merge into one, so a fenced block, plain or highlighted, is one stretch whatever its length. The line table, one offset per line Neovim counts, is what lets a range given by its line find its bytes.

## Where it rides

The projection rides beside the body in the snapshot, as `PreviewBody.projection`, so the body's HTML string, and so what a page receives, is unchanged. A session client receives it inside every `Published::PreviewBody` and in the bodies of its attach's snapshot, so a client's replica can build a paint string from its snapshot as `presentation::build` builds a presentation. A field map with no projection reads as the empty one, which maps every range to nothing.

Measured on the Linux worker in a debug build, the median of five renders of each input, with the `Projector` taken out of the pipeline for the last column; the line table is built either way, and the wire sizes are `wire::to_value`'s:

| Input                                        | Body         | Projection on the wire | Render   | Without the `Projector` |
| -------------------------------------------- | ------------ | ---------------------- | -------- | ----------------------- |
| A 600,028-byte image line                    | 1,072,015 B  | 24 B                   | 26.3 ms  | 26.9 ms                 |
| A 100,000-row highlighted block              | 11,778,187 B | 473,762 B              | 132.3 ms | 133.5 ms                |
| 10,000 paragraphs with bold, code and a link | 3,744,578 B  | 1,265,356 B            | 228.4 ms | 213.4 ms                |

The block's projection is almost all line table, its text one stretch. Prose pays a stretch per run of text, about a third of its body on the wire, and the `Projector` costs it about 7% of its render. `markdown_render_scale`, which renders the first two inputs, read 29.40 and 127.82 ms on macOS without the projection and 32.15 and 129.58 ms with it.

## How each kind maps

Text maps byte for byte where pulldown-cmark's payload is its source slice, which `markdown.rs` relies on for every text run. A character reference, a hard break's line end, a soft break's line end from `\r\n`, a footnote reference's number and inline code whose content is not its source slice, as one across a line end, render text that is not their bytes, so a range over any of their bytes covers all of it.

Math renders MathML, which the page leaves out of a unit's text, and a failed render the `Text` the page shows, which maps. An image's alt text becomes an attribute, which holds no text node, so it does not map. pulldown-cmark gives the line end after a task list's checkbox and a tab's spaces in a code block's indentation an empty source range, so each sits at a point and is covered only by a range across it.

A raw-markup block is the author's markup, which core does not parse, so it maps only the text a page read of it once core holds that text: each node found in the block's source, from the end of the node before it that was found, maps byte for byte, and the rest from no byte ([why](crates-wolf-core-src-markdown-decisions-raw-text.md#lining-up-by-content)).

The `Projector` numbers footnotes with `FootnoteNumbers`, as `FootnoteWriter` writes them, because no event carries a number. Both take pulldown-cmark 0.12.2's `HtmlWriter`'s order, first appearance among references, definitions and references in an image's alt text, so a page numbers its notes as the writer would, and a bump of pulldown-cmark checks that order against its `html.rs`.

## The adapter's place

The `Projector` sits after `MathRenderer`, so it sees math as the `InlineHtml` the page shows, and before `CodeHighlighter`, which replaces a block's `Text` events with one `InlineHtml`. It steps a `LeafWalk` through the events as `UnitBounds` does, so a stretch's unit comes from the classification the tags come from, for the reason [The unit tags](crates-wolf-core-src-markdown-decisions.md#the-unit-tags) gives.

The same `Projector` calls feed the preview text's `Builder`, with the lengths the projection's records, because a [line's map](../specs/preview-navigation.md#the-map) is an offset into its unit's rendered text. A stretch recorded in one builder and not the other shifts every later line of that unit off the page's text, which `each_line_of_a_previews_text_covers_its_text_on_the_page` in [`markdown_projection.rs`](../crates/wolf-core/tests/markdown_projection.rs) catches.

Core's own spans, the marker, unit and key spans, hold no text, so the page leaves out no `.wolf-src` element. It leaves out text under `math`, which core records nothing for, under the slot, which is the page's own, and the children of a table's structure elements, which hold only the line ends pulldown-cmark's writer puts between rows.

Authored markup inside a unit that writes a `math` element, or a raw-text element such as `style`, around text shifts that unit's later offsets, since the page then leaves out text core records, or counts as text markup core parsed. That residual is accepted, and no test holds it.

## The page's ranges

`paint()` finds a unit by its keyed tags, as `activate()` does, so authored markup that copies a unit's tag without the key takes no highlight ([The key in each tag](crates-wolf-core-src-markdown-decisions.md#the-key-in-each-tag)); `paint.markdown` holds such a `div`.

The page keeps the latest string and paints it again in the task of every call that changes the body or the active range, so a released unit is painted with no string from core, and no frame shows a swapped body without its ranges. `present()` skips that repaint when the body it shows and its active range are those it painted last, since it would paint the same ranges.

Its ranges are `StaticRange`s, because every live range a document holds makes each change to the body's children dearer and lives until the engine collects it, so a live range for each match would make each later `swap()` cost more. The check and both front-ends' search tests read a registered range's text through one live range each keeps, since a `StaticRange` has no `toString()`.

WebKitGTK draws a `StaticRange`'s highlight, as `a_painted_range_draws_its_colours_under_cage` in wolf-gnome's `preview_dom.rs` reads from the view's snapshot.

In `WKWebView` on the macOS worker the program below drew a `StaticRange`'s highlight as it drew a live `Range`'s when a page script registered both as the page parsed. Registered by a page script 500 ms later, or after the load from a content world with page script off, as the app registers its ranges, neither drew in the view's snapshot.

The orchestrator ran the same program unchanged outside the worker, on the same Mac, on 2026-12-25, and each of its lines ended `row a 10656 red 0 blue, row b 0 red 10656 blue, row c 0 red 0 blue`, so the worker's snapshot is what misses a late highlight. No macOS test reads a painted range's pixels, since the tests run on the worker, and whether the app's own view draws one is [a person's check](../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-only-a-person-checks).

On macOS, in `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")` with the program as `$p/late.swift`, `xcrun swiftc -module-cache-path "$p/mc" -o "$p/late" "$p/late.swift"` built it and `"$p/late"` printed `a page script as the page parses, registry [live,stat]: row a 10656 red 0 blue, row b 0 red 10656 blue, row c 0 red 0 blue`. Its lines for `a page script 500 ms after` and `page script off, a world's script after the load` each ended `row a 0 red 0 blue, row b 0 red 0 blue, row c 0 red 0 blue`.

```swift
// Scratch probe: does WKWebView's snapshot draw a Highlight registered after the first rendering?
// Each case loads three rows of text, puts row a under a live Range's highlight (red) and row b
// under a StaticRange's (blue), takes a snapshot, and prints the red and blue pixels of each row.
import AppKit
import WebKit

let page = """
<!doctype html><html><head><meta charset="utf-8"><style>
html, body { margin: 0; background: rgb(255, 255, 255); }
p { margin: 0; height: 100px; line-height: 100px; font: 60px Menlo; color: rgb(0, 0, 0); }
::highlight(live) { background-color: rgb(255, 0, 0); color: rgb(0, 0, 0); }
::highlight(stat) { background-color: rgb(0, 0, 255); color: rgb(0, 0, 0); }
</style></head><body><p id="a">MMMMMMMMMM</p><p id="b">MMMMMMMMMM</p><p id="c">MMMMMMMMMM</p>
"""
let register = """
const a = document.getElementById('a').firstChild;
const b = document.getElementById('b').firstChild;
const r = document.createRange();
r.setStart(a, 0);
r.setEnd(a, 10);
CSS.highlights.set('live', new Highlight(r));
const s = new StaticRange({ startContainer: b, startOffset: 0, endContainer: b, endOffset: 10 });
CSS.highlights.set('stat', new Highlight(s));
"""

final class Delegate: NSObject, WKNavigationDelegate {
  var loaded = false
  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { loaded = true }
}

func spin(_ done: () -> Bool) {
  let deadline = Date().addingTimeInterval(20)
  while !done() && Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
}

// `script` goes into the page; `later`, when given, runs 300 ms after the load in `world`.
@MainActor
func run(_ name: String, pageScript: Bool, script: String, later: String?, world: WKContentWorld) {
  let config = WKWebViewConfiguration()
  config.defaultWebpagePreferences.allowsContentJavaScript = pageScript
  let frame = NSRect(x: 0, y: 0, width: 600, height: 300)
  let view = WKWebView(frame: frame, configuration: config)
  let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
  window.contentView = view
  let delegate = Delegate()
  view.navigationDelegate = delegate
  view.loadHTMLString(page + "<script>" + script + "</script></body></html>", baseURL: nil)
  spin { delegate.loaded }
  var answer: Any?
  var answered = false
  let wait = "await new Promise((done) => setTimeout(done, 300));\n"
  let body = wait + (later ?? "") + "\n" + wait + "return Array.from(CSS.highlights.keys()).join();"
  view.callAsyncJavaScript(body, arguments: [:], in: nil, in: world) { result in
    answer = (try? result.get()) ?? "error"
    answered = true
  }
  spin { answered }
  var image: NSImage?
  var done = false
  view.takeSnapshot(with: WKSnapshotConfiguration()) { snapshot, _ in
    image = snapshot
    done = true
  }
  spin { done }
  guard let image, let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff) else {
    print("\(name): no snapshot")
    return
  }
  let scale = Double(rep.pixelsHigh) / 300.0
  var rows: [String] = []
  for (row, label) in ["a", "b", "c"].enumerated() {
    var red = 0, blue = 0
    let top = Int(Double(row * 100 + 10) * scale), bottom = Int(Double(row * 100 + 90) * scale)
    for y in top..<bottom {
      for x in Int(10 * scale)..<Int(300 * scale) {
        guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
        if c.redComponent > 0.8 && c.greenComponent < 0.25 && c.blueComponent < 0.25 { red += 1 }
        if c.blueComponent > 0.8 && c.greenComponent < 0.25 && c.redComponent < 0.25 { blue += 1 }
      }
    }
    rows.append("row \(label) \(red) red \(blue) blue")
  }
  print("\(name), registry [\(answer ?? "none")]: " + rows.joined(separator: ", "))
  _ = window
}

_ = NSApplication.shared
MainActor.assumeIsolated {
  let world = WKContentWorld.world(name: "probe")
  run("a page script as the page parses", pageScript: true, script: register, later: nil, world: .page)
  run(
    "a page script 500 ms after", pageScript: true,
    script: "setTimeout(() => {\n" + register + "\n}, 500);", later: nil, world: .page)
  run("page script off, a world's script after the load", pageScript: false, script: "", later: register, world: world)
}
```

What held ranges cost a swap, over the long document with its parts: three `swap()`s in ms, the first before the ranges were made and two after, on 2026-12-25 on the workers [Typing in a long document](edit-in-place-measurements-typing.md#the-readings) names. A live range costs a swap in proportion to the count held, and a static one nothing that reads.

| Held while the body is swapped | `WKWebView`  | WebKitGTK    |
| ------------------------------ | ------------ | ------------ |
| nothing                        | 39, 39, 37   | 92, 89, 94   |
| one live `Range`               | 43, 43, 42   | 91, 90, 95   |
| 5,000 live `Range`s            | 38, 217, 210 | 91, 511, 510 |
| 5,000 live, registered         | 38, 214, 206 | 90, 508, 513 |
| 5,000 `StaticRange`s           | 38, 41, 37   | 91, 89, 96   |
| 5,000 static, registered       | 38, 38, 36   | 91, 91, 96   |
| 50,000 static, registered      | 38, 39, 36   | 91, 90, 98   |

Each row ran as this command, with `$style`, `doc.md` and `swap-once.js` as [Live ranges from `view()`](edit-in-place-measurements-typing-causes.md#live-ranges-from-view) gives them, `KIND` one of `live` and `static`, `REGISTERED` one of `true` and `false`, and `N` the count:

```sh
nix develop --command tools/webview-probe.sh --size 900x800 --root-style "$style" --markdown "$p/doc.md" --js "window.__kind = 'KIND'; window.__registered = REGISTERED; window.__n = N; return 1" --js-file "$p/swap-once.js" --js-file "$p/hold-kind.js" --js-file "$p/swap-once.js" --js-file "$p/swap-once.js"
```

`hold-kind.js`:

```js
// Holds window.__n ranges of window.__kind, each over one paragraph's contents, in a registered Highlight or bare.
const items = [...document.querySelectorAll("p[data-wolf-unit]")];
const make = (el) => {
  if (window.__kind === "static") {
    return new StaticRange({ startContainer: el, startOffset: 0, endContainer: el, endOffset: el.childNodes.length });
  }
  const r = document.createRange();
  r.selectNodeContents(el);
  return r;
};
let error = null;
try {
  window.__held = Array.from({ length: window.__n }, (_, i) => make(items[i % items.length]));
  if (window.__registered) {
    const h = new Highlight();
    for (const r of window.__held) {
      h.add(r);
    }
    CSS.highlights.set("probe", h);
  }
} catch (e) {
  error = String(e);
}
return [window.__kind, window.__registered, window.__held ? window.__held.length : 0, items.length, error];
```

It answered no error in any row.

## A match with no rendered text

The marker of [a match with no rendered text](../specs/page-search.md#a-match-with-no-rendered-text) is a box out of flow in one layer inside the key's span, never an element among the unit's text. An element there would split the text nodes, could change the text's shaping and line breaks, and would stand among the nodes `patch()` replaces and the projection's offsets count. In the key's span no node joins the body's children, so the parts, the unit tags and a patch see none.

The layer stacks below the text, at `z-index: -1`, so a glyph the marker overlaps paints over it and stays readable. The cost is that a background the document paints hides the marker: a code block's, a table header cell's, inline code's. A layer above the text would show those markers, and cover the characters they overlap.

A marker is as tall as the caret, because that is the height WebKit paints a highlight's background over, not the line box, so it reads as the band a painted match shows. It takes its colour from the theme's `.wolf-mark` rule, the background `::highlight(wolf-search)` takes, and never from an inline style, as the slot takes its colour.

On 2026-12-27 on the macOS worker, `hl.swift` lays out 16px Menlo at `line-height` 48px, paints line a under a highlight, and puts a `z-index: -1` box at a caret of line b and of a `pre`. In `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")`, `xcrun swiftc -module-cache-path "$p/mc" -o "$p/hl" "$p/hl.swift" && "$p/hl"` printed:

```text
answer: b 62.6875 18.625 48 48; c 110.6875 18.625 96 48, scale 1.0
red: y 15.0..33.0 x 0.0..96.0 count 988
blue: y 63.0..81.0 x 19.0..35.0 count 170
```

The highlight paints 15 to 33, the caret's 18.625 px, not the 48 px line. The box at line b's caret shows 170 of its 288 pixels, the rest under the glyphs drawn over it, and the box at the `pre`'s caret shows none, under the `pre`'s background.

`hl.swift`, which takes `Delegate` and `spin` from `late.swift` above:

```swift
// Scratch probe: the vertical extent WKWebView paints a ::highlight background over, against the
// text's line box and its caret rect; and whether a z-index -1 box shows over a paragraph and a pre.
import AppKit
import WebKit

let page = """
<!doctype html><html><head><meta charset="utf-8"><style>
html { margin: 0; }
body { margin: 0; background: rgb(255, 255, 255); font: 16px Menlo; line-height: 48px; color: rgb(0, 0, 0); }
p { margin: 0; }
pre { margin: 0; background: rgb(200, 200, 200); font: 16px Menlo; line-height: 48px; }
::highlight(h) { background-color: rgb(255, 0, 0); color: rgb(0, 0, 0); }
.m { position: absolute; z-index: -1; background-color: rgb(0, 0, 255); }
</style></head><body><p id="a">MMMMMMMMMM</p><p id="b">WWWWWWWWWW</p><pre id="c">MMMMMMMMMM</pre>
<script>
const a = document.getElementById('a').firstChild;
const s = new StaticRange({ startContainer: a, startOffset: 0, endContainer: a, endOffset: 10 });
CSS.highlights.set('h', new Highlight(s));
</script></body></html>
"""
let marks = """
const add = (id) => {
  const t = document.getElementById(id).firstChild;
  const r = document.createRange(); r.setStart(t, 2); r.setEnd(t, 2);
  const c = r.getClientRects()[0];
  const d = document.createElement('div'); d.className = 'm';
  d.style.left = (c.left + scrollX) + 'px'; d.style.top = (c.top + scrollY) + 'px';
  d.style.width = '16px'; d.style.height = c.height + 'px';
  document.body.appendChild(d);
  const line = document.getElementById(id).getBoundingClientRect();
  return [id, c.top, c.height, line.top, line.height].join(' ');
};
return [add('b'), add('c')].join('; ');
"""

// Delegate and spin(_:) as late.swift above defines them.
_ = NSApplication.shared
MainActor.assumeIsolated {
  let frame = NSRect(x: 0, y: 0, width: 400, height: 200)
  let view = WKWebView(frame: frame, configuration: WKWebViewConfiguration())
  let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
  window.contentView = view
  let delegate = Delegate()
  view.navigationDelegate = delegate
  view.loadHTMLString(page, baseURL: nil)
  spin { delegate.loaded }
  var answer: Any?
  var answered = false
  view.callAsyncJavaScript(marks, arguments: [:], in: nil, in: .page) { result in
    answer = (try? result.get()) ?? "error"
    answered = true
  }
  spin { answered }
  RunLoop.main.run(until: Date().addingTimeInterval(0.5))
  var image: NSImage?
  var done = false
  view.takeSnapshot(with: WKSnapshotConfiguration()) { snapshot, _ in image = snapshot; done = true }
  spin { done }
  guard let image, let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff) else {
    print("no snapshot"); return
  }
  let scale = Double(rep.pixelsHigh) / 200.0
  print("answer: \(answer ?? "none"), scale \(scale)")
  for (name, test) in [
    ("red", { (c: NSColor) in c.redComponent > 0.8 && c.greenComponent < 0.3 && c.blueComponent < 0.3 }),
    ("blue", { (c: NSColor) in c.blueComponent > 0.8 && c.greenComponent < 0.3 && c.redComponent < 0.3 }),
  ] {
    var ys: [Int] = []
    var xs: [Int] = []
    for y in 0..<rep.pixelsHigh {
      for x in 0..<rep.pixelsWide {
        guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
        if test(c) { ys.append(y); xs.append(x) }
      }
    }
    if ys.isEmpty { print("\(name): none"); continue }
    print("\(name): y \(Double(ys.min()!) / scale)..\(Double(ys.max()! + 1) / scale) x \(Double(xs.min()!) / scale)..\(Double(xs.max()! + 1) / scale) count \(ys.count)")
  }
  _ = window
}
```

The page draws only the markers of points in the parts from a viewport above the viewport to one below, because a caret read per point costs in proportion to the points. The checker requires a marker only from half a viewport above the viewport to half one below its bottom, which a scroll of half a viewport, the distance that places them again, leaves inside the band.

Without the band, placing 5,000 markers cost 70 ms in `WKWebView` and about 110 ms in WebKitGTK, against a typed patch of 6 to 15 ms, and with it a paint of 5,000 points cost 1 to 3 ms and a typed presentation 1 to 2 ms. The readings, their commands and the scripts are in [A match's marker](edit-in-place-measurements-marks.md).

Every caret is read before any marker is written, since writing each before reading the next lays the page out at each read: a prototype that did so took 1,702 ms after a slot change on the macOS worker on 2026-12-27.

## One swap

Both front-ends bring a pushed body into an edit-in-place page, and the active-range check's scenario into its page, through the page logic's `swap()` or `patch()`, macOS's `__wolfUpdate` given a version and GNOME's `preview_swap_script` among them, because a parse per caller can part from the others with no test noticing, and a fixture proves a swap only when it swaps as the front-ends do. `swap()` and `patch()` also tell the page its body changed, so the version it shows resets until the next `present()`.

A preview's page takes a body by the preview's patch rule instead ([Loading a page](../specs/preview.md#loading-a-page)).

It moves the parsed body's children into one fragment in a loop and commits one `replaceChildren`, because passing a long body's thousands of children as arguments, through `apply` or a spread, can throw `RangeError`.

## The search colours

Core reads `Search` from Neovim's `hl_group_set` events, which name the highlight the group draws in, and resolves that id as the grid does, so the page paints a match as the grid beside it does, a `reverse` group's colours swapped. Among its events this printed `hl_group_set ["Search",36]` at attach, and after the `:hi` an `hl_attr_define` of id 59 with both colours before `hl_group_set ["Search",59]`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only hl_group_set,hl_attr_define --eval '"mark"' --ex 'hi Search guifg=#123456 guibg=#abcdef' --eval '"after-search"'
```

The palettes' fallbacks follow the vendored Lighthouse at its pinned `d3dc28fd`, which sets only a background for `Search`, so the text takes the palette's foreground. `colors/lighthouse.lua` gives `Search` `{ bg = search2BG }`.

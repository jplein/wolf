# wolf-core/src/markdown decisions: the parts

Last verified at commit `6fa12c883b64f8af6ffc1261ce765e8dde2333ab`.

A part of [the decisions of `src/markdown/`](crates-wolf-core-src-markdown-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that concern the [parts](../specs/markdown-stylesheet.md#parts) of a body.

Unless a paragraph names another source, each reading here is a step of [the probe](crates-wolf-core-src-markdown-decisions-parts-probes.md#the-probe), run from the repository root on 2026-12-24 over the long document, the workers' web views as [Typing in a long document](edit-in-place-measurements-typing.md#the-readings) names them. Its `parts.js` wraps the loaded body as the renderer does: a part for each top-level block, holding the markers before it, the first and the last classed, and the sheet's edge rules in their parts' forms.

## A part for each block

In a flat body a block that gets shorter, is hidden or is left by the active range lays out every block below it, as [the second cause](edit-in-place-measurements-typing.md#the-causes) of a slow page has it. In a part it lays out its own part, and the parts below it move as wholes. The person chose to keep `text-wrap: pretty`, which makes each paragraph's layout dearer, so the parts and not a cheaper wrap keep a change's layout to its block.

Each change near the top as a fraction of a layout of the whole body, by the probe's `cost` steps. A layout of the whole body took 305 ms flat and 282 ms with parts in `WKWebView`, and 1,362 ms and 1,221 ms in WebKitGTK.

| Near the top                                    | Flat, `WKWebView` | Parts, `WKWebView` | Flat, WebKitGTK | Parts, WebKitGTK |
| ----------------------------------------------- | ----------------- | ------------------ | --------------- | ---------------- |
| a spacer that loses a row                       | 0.875             | 0.004              | 0.855           | 0.007            |
| a paragraph hidden                              | 0.902             | 0.017              | 0.884           | 0.024            |
| the body's child holding it replaced by a parse | 0.024             | 0.020              | 0.025           | 0.020            |

`FRACTION` lies between the flat body's readings, at least 0.855 of a layout of the whole body in the table, and the parts'. With parts the hidden paragraph, the dearest change, read 0.036 to 0.041 in the Linux gate's runs that [The swap check](crates-wolf-core-src-markdown-decisions.md#the-swap-check) names, too near any fraction under the positional selectors' readings in [The edge rules' classes](#the-edge-rules-classes) for `FRACTION` to catch those selectors too.

With the parts, by its `layout` step, the page stayed as tall and every element that carries a `data-wolf-unit` kept its box on each engine. The swap check's bodies, a part for each paragraph, read a ratio of 4.2 to 4.3 in `WKWebView`, against 4.4 to 4.5 flat, and 4.2 to 4.4 in WebKitGTK, against 4.6 to 4.7 flat ([The swap check](crates-wolf-core-src-markdown-decisions.md#the-swap-check)).

## Why a custom element

A part is a `wolf-part` element and not a `div`, because the HTML parser treats a document's own markup with less harm around it. Each line of the probe's `elements` step parses a body that holds a wrapper, a custom element or a `div class="part"`, around a document's markup, and both engines answered alike.

A `div` wrapper's end tag closes the document's open `div`, and a document's stray `</div>` ends a `div` wrapper early. A custom element's end tag closes an open `span`, which [core never leaves open](#core-proves-what-it-cuts) at a part's end, and an open `div`, `details` or table cell keeps it from closing, so the parts after nest in that element, as the blocks after nest in a flat body. The parser rebuilds an open formatting element such as `b` around the next custom element, so no part starts while one is open.

## What a part may declare

A slot of the active range can stand in a part, and the window shown whole draws a box fixed over the viewport inside that slot. By the probe's `stacking` step, sixty wrappers of a paragraph each with a fixed box in the eleventh's slot, the box kept the viewport's box and lay over a later paragraph under no style, `display: flow-root`, `contain: style` or `overflow-x: clip`, on both engines.

`contain: layout`, `paint` or `content`, a `transform` or `will-change: transform` gave the box its wrapper's box instead, `content-visibility: auto` gave it none and left the page as tall as the viewport, and `isolation: isolate` or a `z-index` of `0` on a positioned wrapper drew the later paragraph over it. So the part's rule sets `display: block` alone, whatever layout a containment would save.

## Core proves what it cuts

A part's end tag closes what the document's markup leaves open, and a start tag can be wrapped in a formatting element the parser rebuilds, so core cuts a body into parts only where it proves that markup closed. It reads the markup with a hand-written tokenizer and a model of the open elements, which may take an element for open that the parser has closed, never the reverse; being wrong that way costs a part, the other way a document's look. No crate answers whether a cut is safe, and a parser of the whole document would read core's own markup too.

The probe's `tree` step builds each case's body by hand as the renderer writes it and compares the trees as `swap()` parses them. Every case the renderer cuts as specified answered equal with no part below the body's children on both engines, and each case cut otherwise did not.

- A part for each block after a `<span>` nothing closes: not equal, as the end tag of the span's part closes the span.
- A part for each block after an inline `<b>` a paragraph never closes: not equal, with a part below the body's children inside the rebuilt `b`.
- A part for each block after an inline `<div>` a paragraph never closes: equal, with a part nested in the `div`.
- A `<style>` nothing closes with the last part's end tag kept: not equal, as the end tag stands in the style's text; with it left out, as the renderer leaves it, equal.

## The edge rules' classes

The edge rules reach the parts of the first and the last block by the classes the renderer writes, because a selector that finds the first part by its place among the body's children costs a change to a part in proportion to the parts after it. By the probe's `cost` steps, with the first part found by `:first-of-type` or `:nth-child(2)`, a part near the top replaced by a parse of itself took 44 ms in `WKWebView`, 0.155 of a layout of the whole body, against 0.020 with the class, and 108 ms in WebKitGTK, 0.177 of it, against 0.020.

The forms for a block among the body's children stay beside the parts' forms, and with them kept the same change took 0.021 of a layout in `WKWebView` and 0.020 in WebKitGTK.

The classes go on the first and the last part that holds an element, because a raw-markup block of comments alone keeps a part of its own, which holds nothing an edge rule could reach, and every stylesheet fixture ends with such a block. By [the edge probe](crates-wolf-core-src-markdown-decisions-parts-probes.md#the-edge-probe), with the classes on the first and the last part a heading after a leading comment stood a line low and a paragraph before a trailing one kept its bottom margin, and with them on those blocks' parts both stood as with no part, in `WKWebView` and WebKitGTK alike.

The classes stay where the renderer writes them, so a slot in a part of comments alone stands flush against the block beside it, which keeps its edge margin, as [The slot](../specs/edit-in-place-page.md#the-slot) has the blocks around a slot keep their own. With no part the slot takes the edge rule from that block, which then stands a line from it, by the edge probe on both engines.

## A node that joins the body's children

By the probe's `append` steps, a box fixed over the viewport, appended to the body and removed with a layout after each, took 61 ms flat in `WKWebView` and 149.3 ms in WebKitGTK, moving the page's end by a line, since the last block's edge rule stopped matching, and 8.2 ms and 17.2 ms with parts, moving nothing.

The cell's probe as `measure()` appended it to the body at each `present()`, a marker the edge rules pass over, took 2.55 ms flat and 8.2 ms with parts in `WKWebView`, and 6.9 ms and 17.35 ms in WebKitGTK. So with parts a `present()` of a typed character paid more for that probe than it did flat, as [the page's costs](edit-in-place-measurements-typing.md#the-readings) show, and the page keeps its probe out of the body's children ([Measuring the cell](crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell)).

## The patch

Core answers a [patch](../specs/edit-in-place-page.md#the-patch) as a pure function of the older and the newer body, with no state of its own, because a front-end keeps the body its page holds, which is one `Arc` clone, and a frame can name a body several versions after it, since Neovim takes a unit table only at a pause. State in core would have to follow the body each page holds, and two pages of one source can hold two bodies.

A part's text decides whether the patch keeps it, never a digest of the text: two texts can share a digest, and a part kept on a shared one would show a stale block.

A part whose start tag gains or loses an edge class is replaced, rather than kept with the class's move in the patch. That costs the part's HTML in the patch and a parse and a layout of that part in the page, which `a paragraph replaced by a copy` reads in [Reading through the parts](edit-in-place-measurements-typing.md#reading-through-the-parts). Naming the class would save them, at the cost of a comparison that reads a part's start tag apart from the rest of it and a step of the page that moves the class.

`SHARE` is 0.75 by [the share probe](crates-wolf-core-src-markdown-decisions-parts-probes.md#the-share-probe), on the long document. In `WKWebView` a swap of the whole body with its layout took 355 and 357 ms, a run of parts that held 0.75 of the body's HTML replaced by a parse of that HTML, with its layout, 323 and 326 ms, and the lines of every part from the sixth on moved by one 8 and 8.5 ms more, so a patch of that share costs less than a swap, and one of the whole body, at 433 and 434 ms, costs more.

In WebKitGTK the same probe read 814 and 822 ms for the swap of the whole body with its layout, 702 and 709 ms for the run that held 0.75 of the body's HTML, and 19.5 and 20.5 ms more for the moved lines, so there too a patch of that share costs less than a swap, and one of the whole body, at 950 and 951 ms, costs more.

## The page's patch

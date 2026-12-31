# wolf-core/src/markdown decisions: checking the active range

Last verified at commit `6576f149c9788cc2970672337edf2ff88949f728`.

A part of [the active range's decisions](crates-wolf-core-src-markdown-decisions-active-range.md): the rationale behind the decision of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) on how `active_range_metrics::check` judges the page logic.

## Checking the active range

`active_range_metrics` follows [Checking the stylesheet from the DOM](crates-wolf-core-src-markdown-decisions.md#checking-the-stylesheet-from-the-dom): a script reads the page after each step, and `check`, pure and in core, judges the readings once for both front-ends. Because `scrollY` drops a fraction, a whole `scrollY` cannot fail in WebKit, so the scenario wraps every scroll API before it installs the logic and records each call, and `check` judges the calls: only that record shows a fractional or `scrollBy` scroll.

The steps run in one script, and every step but `scroll`, `fail-face` and `restyle` runs and is read in one task, so no other task runs between a change and its reading, as none may run between a swap and its `reapply`. In a regina worker's offscreen window, `requestAnimationFrame` never ran within 2 s and `scrollTo` fired no `scroll` event within 100 ms, so no step awaits a frame and a `scroll` step waits on a timer. Under `cage` the engine's own event comes within that wait, and outside a worker in `WKWebView` too, as `EditInPlaceScrollTests` measures.

Each front-end's viewport has its own height, so a step that is meant to place its slot below the viewport may not on another. A step's premise says where its slot lies before the step, and `check` judges it, so a viewport that does not set up the case fails rather than passing the step unjudged.

A present step's reading holds the records of a `MutationObserver` that stood on the slot before the call, so the check sees which rows a presentation of one changed row rewrote. That shows a rewrite even when it leaves the page alike: measured in an offscreen `WKWebView`, a style write of the same value made no record, and a changed one made one `attributes` record.

The reading measures every position against the corner of the root's margin box, from the root's box and its used margins, never with the logic's origin, so the check compares `slot()` with the slot's box in the document rather than in a frame the two share. `getComputedStyle` reads an `auto` margin as its used length: 100 px for the 760 px root in a 960 px `WKWebView` ([The scroll hold](crates-wolf-core-src-markdown-decisions-active-range.md#the-scroll-hold)).

A `present()` whose range the body lacks places no slot, and it drops the rows it drew, because a later `reapply()` would otherwise put the rows of an earlier presentation in the slot it places. Every front-end presents after swapping to the body a frame names, and a fixture's `swap` brings back its own pushed body, so no other step leaves the page lacking a range. The `cut` step removes a unit's elements from the page so a fixture can present a range the page lacks.

Every reading asks `cell()` for the first cell of each run of the latest presentation composed, and for the row below its last, and records the document's origin. The check moves each answer into the document's coordinates and compares it with the run element's box, cut to that cell. A step that leaves no presentation drawn, such as an `activate`, asks the same cells and wants `null`.

A paint step declares the text each match paints in each unit it covers, as data in the fixture like the stylesheet fixtures' data, since the checker could read it from the source only by re-implementing the projection. Each reading lists the highlight registry's ranges by their text against those texts, read through one live range the reading keeps, and a `MutationObserver` on the body during a paint step shows any node or style the paint changed ([The page's ranges](crates-wolf-core-src-markdown-decisions-projection.md#the-pages-ranges)).

The `fail-face` step's face has `font-display: swap`, as the page's own faces do. The step asks `metrics()` again in the task that started the load, where its premise is a face reading `error` with `document.fonts.status` reading `loading`, and the check wants `null` there. The step then awaits the page's `wolfcell` for at most `SETTLE_CEILING_MS`, as a front-end awaits it, and not `document.fonts.ready`, which can come before that load has settled ([Measuring the cell](crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell)).

Its premise is then a face reading `error`, and the check wants the event within that bound, a cell from `metrics()` as it comes, and the cell at the step's reading.

At a step that releases a range for another, the check judges each unit that range held against the latest reading with nothing active, since only a deactivate's reading is compared with the page before the first step, and in `WKWebView` a release by another range left an empty item with no line until the page rebuilt its box ([Hiding in place](crates-wolf-core-src-markdown-decisions-active-range.md#hiding-in-place)).

It wants a unit's height and its left and right edges, and its top only while the unit lies above the new range, since the new slot moves every block below it by what it changes of the body's height. A unit whose box holds the new slot is left out, being an ancestor item, which grows by the slot.

A deactivate is left to the comparison with the page before the first step, and a swap's present step to none, since no reading with nothing active follows its swap.

A shown footnote label's place is its box against the box of its definition's first tag, so a slot above the note, which moves the whole note down the page, moves nothing the check compares. It is read against that tag and not the definition, because a label left on a line of its own above its note's first paragraph lays its text where the floated label lays it within the definition: only the paragraph moves, a line down. A label whose definition holds no tag is read against the definition.

A fixture can count its labels under `footnotes`, and `check` then holds the reading before the first step to that count: each judgment of a label loops over the labels a reading holds, so a scenario that read none would pass every step.

The slot's left edge is judged against the latest reading with no slot whose tag for the slot's first unit laid out a box, since that is where the block's text stood with nothing active. A swap, a cut or a failed face does not drop that reading, as they drop the one `grown` is judged against, because none moves a block's left edge.

A reading measures the code face's advance at each block's font size with a probe of its own, in a holder of no class, so `check` judges the cell's width from what the page laid out and never from the page logic's own figures. A reading that carries no line height for the cell, as a test's hand-written one does, is judged at the baseline unit.

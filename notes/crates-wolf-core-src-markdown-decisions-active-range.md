# wolf-core/src/markdown decisions: the active range

Last verified at commit `8d9bbf04873124048c9bca094da6b84b5524a034`.

A part of [the decisions of `src/markdown/`](crates-wolf-core-src-markdown-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that concern the page logic of an edit pane that edits in place and its check.

## One page logic

`ACTIVE_RANGE_SCRIPT` is one source in core, as `MEASURE_SCRIPT` is, so the two front-ends' pages cannot disagree on what an active range hides or where its slot stands, and the [check](crates-wolf-core-src-markdown-decisions-active-range-check.md#checking-the-active-range) judges the script a pane runs rather than a copy of it. Page script is off in both web views ([Preview trust](../specs/preview-trust.md)), so a front-end evaluates the source in its page as it evaluates its own page functions.

The script defines `window.__wolfInPlace` only when the page has none, and installing it touches no node, so a test can install it before `MEASURE_SCRIPT` and measure a page on which nothing is active.

## Hiding in place

A unit's nodes are hidden where they stand rather than wrapped or removed, for the reason [The unit tags](crates-wolf-core-src-markdown-decisions.md#the-unit-tags) gives against a wrapper: `base.css`'s child selectors select a block by its parent. A holder takes the place of the nodes it holds, inside the same parent, and like an element with `display: none` it lays out no box. Release moves each node back and restores each element's whole `style` attribute, an absent one included, so a page after `deactivate()` is the page before.

A list item is never hidden, because hiding it would hide its nested lists, which stay rendered, and because CSS's `list-item` counter counts only an item that lays out a box, so a hidden item of an ordered list would renumber the items after it (CSS Lists 3, unmeasured here). Its bullet goes by `list-style-type: none`. Measured in an offscreen `WKWebView`, an empty `li` read 24 px tall, and 0 with `list-style-type: none`, which is why that is an empty item's whole hiding.

The slot goes before the first tag of the range's first unit, never after a run's start span: a `Range` from after a start span to before its end span holds whatever stands between them, a slot too, and that `Range` is how the check reads whether a run is displayed.

A holder stops before the first node that is or holds another unit's tag, because markup that leaves an element open moves a unit's end tag off its start tag's level, and a holder that ran to the end of the parent would take every later block of the document with it.

Measured in an offscreen `WKWebView`, a `<details>` opened in one raw-markup block and closed in a later one put the first block's closing comment inside the `details`, after its `summary` and before the units it holds. An unclosed inline `<span>` in a tight item put that item's end span and its nested list inside the author's `span`, and left the item's sibling untouched. The fixture [`unbalanced.markdown`](../crates/wolf-core/tests/testdata/active-range/unbalanced.markdown) holds both.

## Reading through the parts

A walk of the body at each key, frame and click costs the document's length: with walks, most calls of [the cost check](crates-wolf-core-src-markdown-decisions-active-range-costs.md#the-cost-check) took five to forty times as long in the long document as in a tenth of it. So each function reads only the parts its range, the viewport or its point reaches, found among the body's children by halves.

The page indexes the body's children once for each change to them, and keeps the index until a `MutationObserver` on the body's child list holds records, which each call takes, so a change any script makes is seen at the next call, in the same task. A part's line is the first line of its first tag, kept with the index. A script that removes that tag, as a fixture's `cut` step does, leaves the kept line below the part's own, and since units do not overlap the search still reaches the part for each range its tags share.

A part counts only as a `wolf-part` that carries the key, and a part's line comes only from a tag, never from a position marker, so a document's own part element or `wl-` marker misleads no search.

[`authored-part.markdown`](../crates/wolf-core/tests/testdata/active-range/authored-part.markdown) leaves blocks among the body's children and a part with no key, so every function reads that body whole, and [`authored-marker.markdown`](../crates/wolf-core/tests/testdata/active-range/authored-marker.markdown) writes a marker's `id` ahead of the real one. In [`long-part.markdown`](../crates/wolf-core/tests/testdata/active-range/long-part.markdown) a `div` nothing closes holds every block after it in one long part.

`apply()` and `paint()` read the last part whose line is at most the range's first and each later part whose line is at most its last, since a unit's tags stand in one part. `hit()` reads first the part that holds the node of the engine's caret position, then later parts only while no form after the point has rendered text, and earlier ones only while none before it has, so it answers what a reading of every tag answers. How `view()` finds its parts is in [What the view shows](#what-the-view-shows).

A change still moves every part below it, so a call that changes the page costs more in a longer document though it reads only its own parts, and one bound for every call could not tell a walk from that layout. So each call of the cost check has its own bound in `call_metrics.rs`' `BOUNDS`. No call leaves a live range behind it ([The page's ranges](crates-wolf-core-src-markdown-decisions-projection.md#the-pages-ranges)), which the [swap check](crates-wolf-core-src-markdown-decisions-active-range-costs.md#the-swap-check) reads.

## The scroll hold

WebKit anchors scroll, so a change of the page above the viewport moves `scrollY` with no scroll call. Measured in an offscreen `WKWebView`, at `scrollY` 1500, growing a paragraph above the viewport from 24 to 300 px read 1776 in the same task, and hiding the block at the viewport's top behind a 200 px `div` moved 1510 to 1662.

WebKitGTK anchors too: with the hold removed, the scrolling fixture's retarget from a range above the viewport read `scrollY` 4 px off on both front-ends. So each change scrolls back to the position it read before it, or [Page rules](../specs/edit-in-place-page.md#page-rules) fails on a retarget.

A swap that leaves the page shorter than its scroll position clamps the scroll at the next read, and the clamp outlives the page growing back. Measured in an offscreen 800 by 600 `WKWebView`, a 4000 px page scrolled to 3400 read 2400 after a 1000 px block was removed, and still 2400 once the block was back; with no read in between, it read 3400.

WebKitGTK clamps too: with the position read after the swap, the `swap` fixture read 799 where it wants 1056 under `cage`, as it read 880 where it wants 1137 in WebKit. A body swapped in without its slot can be that short, so `reapply` takes the position its caller read before the swap, and reads `scrollY` only when given no number.

`scrollY` drops a fraction: in the same `WKWebView`, `scrollTo(0, 100.5)` read 100, and so did `documentElement.scrollTop`, `pageYOffset` and `visualViewport.pageTop`. The root's box top read −100 too, and an anchoring adjustment by 20.25 px or by 7.5 px read whole in `scrollY` and in the root's top alike. The hold compares the root element's offset, read from its box, with the position to hold. Why every scroll is a whole-pixel `scrollTo` is the spec's.

A top is read against the root's box, which no front-end gives a vertical margin. A left edge is the client rect's plus `scrollX`, never one read against the root's box, because a capped page's root has auto side margins: [`root_style`](../crates/wolf-gnome/src/preview/preview_width.rs) in wolf-gnome, and `PreviewWidthSeam.rootStyle` on macOS. Measured in an offscreen `WKWebView` 960 px wide, a 760 px root's box sat 100 px right of the document's left edge, so a left edge read against it came out 100 px short.

## The slot colour

A slot with no background shows its container's, such as a block quote's, so the theme paints it in the body's colour. That is a rule of the theme rather than a colour the script reads and sets inline, because the colours ride the root style ([The page colours](crates-wolf-core-src-markdown-decisions.md#the-page-colours)), and a colour read once would go stale when a colorscheme change restyles the page.

## Every row each time

A presentation carries every row of its range the grid holds, though the grid frame's `row_versions` could say which changed. A delta would need a contract for which presentation it follows, and a page that missed one would draw a stale row until the next change to it. The page already keeps what it drew, so it compares each row with the row it drew and writes only what differs, and a presentation holds no more rows than the window's grid, which `metrics()` sizes to the viewport and its overscan.

## Pinned runs

The page's character advance is its own, not the host's cell: the presentation prototype's page measured about 7.8 px a character against the Linux host's 8.0 px cell ([Presentation](edit-in-place-plan.md#presentation)), so text left to flow drifted off its cells along a row. Each run therefore sits at its column times the page's cell width and is as wide as its cells, so nothing a run draws moves the run after it.

A glyph the code face lacks is drawn from a fallback face, at that face's advance. Core cannot know which glyphs a face covers, and the code face lacks some beyond ASCII ([its glyphs](build-recipes.md#whether-a-bundled-face-has-a-glyph)). So every grapheme that is not printable ASCII is a run of its own, pinned to its column, and a wide character's run covers its empty second cell.

## The page's cell

The rows are drawn in the page, in the page's code face, so the cell is the page's: its width is that face's advance as the page measures it, and its height a line of the block the rows stand for, so a heading's rows are as tall as its lines are previewed. A front-end's native cell would place runs at the native face's advance, off the page's glyphs. Every block's line in the themes is a whole number of baseline units, so a slot of whole rows still keeps the blocks below it on the grid.

The slot and the cell take the place and size of the range's first block, since the person asked for the block's formatting as a whole: its own element, or the element that holds the nodes of a tight item's text or a raw-markup block, which have none. The left edge is that element's content left plus a positive first-line indent, the more deeply nested of the two, so a hanging first line counts none. A footnote's first paragraph, whose label the range hides, starts where the label stood ([readings](edit-in-place-measurements-slot.md#the-slot-and-the-cell-of-each-block)).

With no range active the cell is the body's, the code face at the body's size on the body's lines, so a preview's cell is the height its [keys](../specs/preview-navigation.md#the-keys) count in. A paragraph's rows in Traditional and Modern are therefore 16 px, where a code block's are 14.

The grid's rows are counted in the body's line height, the same for every range, so a move between blocks changes the grid's columns and never its rows. They cover the viewport at every block's cell, since no block of the themes has lines shorter than the body's. For such a block they would cover only the rows times its line, short of the viewport whenever the overscan does not make up the difference.

Every count of `view()`, and every scroll command's cell, is in the presented range's cell, since a row of the window is a row of that range: `Ctrl-E` in a heading's slot scrolls the page by one of the heading's lines, 48 px in Traditional. For the same reason, `activate()`'s follow with no cursor takes the slot's first row as one such cell.

So width flows from the page to Neovim: a front-end sizes the pane's grid from `metrics()`, in the page's cells. The overscan rows are core's `OVERSCAN_ROWS`, which `ACTIVE_RANGE_SCRIPT` writes into its source through `concat!` and a macro, so the script and the check that judges `metrics()` read one value. It is declared inside the script's function, because a second evaluation in one realm would redeclare a top-level `const`.

`present()` sends `wolfgrid` when the columns that fit its slot differ from those `metrics()` last answered, a front-end's own asks included, and not from those it last sent the event for. Compared with the last sent, a pane resize the front-end asked about, then a move to a block whose columns equal that count, would leave the grid at the resize's count. Since the page sends the event only for a change, nothing is asked of it at each frame while the columns stand ([readings](edit-in-place-measurements-slot.md#a-present-a-point-in-the-indent-and-the-announcement)).

The grid follows the range while a `/` or `?` line is open too, since `present()` sends the event after a search frame as after any, so a match in a heading draws its rows at the heading's columns. Neovim keeps the line open across the resize, refits the window at the new width with no new act, and lands back as it does with no resize ([measured](edit-in-place-measurements-slot.md#a-grid-resize-while-a-search-line-is-open)).

## Measuring the cell

The code face loads lazily in WebKit: on a page that uses none of it, each of its upright faces reads `unloaded` after `document.fonts.ready`, and a `pre > code` probe measures a fallback face until it loads ([measured](preview-face-measurements.md#a-face-nothing-uses)).

So `metrics()` answers `null` while a `normal` face of the probe's first family reads `unloaded` or `loading`, or reads `error` while `document.fonts.status` reads `loading`, and measuring starts its load. A face whose load failed has settled, since a `null` for good would leave a pane no grid size, and the engine then draws the rows in a fallback face, which the probe measures. The probe's bold character rests on a rebuild of the page's styles unloading each face no text uses, in both engines ([measured](preview-face-measurements.md#a-rebuilt-pages-faces)).

`error` alone is no failure: WebKit's `FontFace::status()` reads it for `CSSFontFace::Status::TimedOut`, the end of a face's block period, while its load goes on, and `font-display: swap`, which every `@font-face` rule of `markdown.rs` gives its face, makes that period zero. So the code face reads `error` from the moment its load starts until it loads. Such a face keeps `CSSFontFaceSet`'s count of active loads above zero, which only a success or a failure lowers, so the set reads `loading` until it ends.

Measured in an offscreen `WKWebView`, a `swap` face read `error` with the set `loading` while its load was in progress, and a failed one read `error` with the set `loaded` after `document.fonts.ready`. A face's own `load()` promise is no signal: after `document.fonts.ready`, most failed faces' rejection handlers had not yet run. Counting every `error` as settled let a pane's grid take the fallback face's cell, 93 columns where the page answered 96.

The probe is a `pre > code` whose first span holds a hundred characters, so the width is the code face's advance to a hundredth, and its computed face is the rows', so the script never names a face. The page sets the size it measures on that span, so no size a theme gives `pre`, or the holder's, enters the cell.

The page keeps the probe in the key's span, under a `.wolf-src` holder out of flow, of no size and clipping, so a measurement adds no node. A probe appended to the body at each measurement would change the body's children at each `present()`, which costs more with parts than in a flat body ([A node that joins the body's children](crates-wolf-core-src-markdown-decisions-parts.md#a-node-that-joins-the-bodys-children)). A swap replaces the key's span, so `swap()`, and the first measurement of a body, move the probe into the new one.

The page keeps one probe for its life, with one span it sets each size on, because a [patch](../specs/edit-in-place-page.md#the-patch) must leave the page as a swap does. A probe with a span per size it had measured told a patched page from a swapped one: the patch kept spans a swap's new probe lacked, and a span's width depends on where it starts in the line. `testAPatchLeavesThePageAsASwapDoes` with such a probe read the bodies apart at the key's span, with `metrics()` widths 9.599990234375 against 9.599991455078126.

A new probe at each swap tells the two apart too, after a call that measures nothing: the patched page's span keeps the size last measured, and the swap's holds none ([readings](edit-in-place-measurements-slot.md#a-patch-and-a-swap-after-a-headings-size-was-measured)). The first span starts the line, so its width at a size is the same whatever was measured before, and the size is written only when it differs, so typing in one block writes nothing to the probe.

The clip keeps the probe out of the scroll overflow whatever the sheets give `pre`. Nothing keeps the cell, so whatever changes the code face's advance, a face that finishes loading or a root style, changes the next measurement, as wolf-gnome's DG12 and wolf-macos's D20 read with a root `letter-spacing`. Once placed, the probe's `pre` is the page's first, so `MEASURE_SCRIPT` reads `pre`'s colours from it, and the probe takes no colour the sheets do not give every `pre`, as DG13 and D21 check with the probe in place.

## A cell's box

`cell()` answers in the viewport's coordinates because a front-end places a native widget over its web view, whose origin is the viewport's, so it adds that origin alone. The document's coordinates would need the page's scroll too, which reaches a front-end only by a later report.

The box is where `draw()` pins the cell's run, in the cell it last drew with, whatever glyph is there. A row the page did not draw has nothing to anchor to, so it answers `null`.

A point left of the slot at a drawn row's height lands on that row's first cell, since the block's indent stands beside the row's text, as the space past a row's last run stands beside its last cell. One at the height of a row the page did not draw answers `null`, as one in the slot does.

## Following the cursor

A presentation that answers a scroll must not scroll the page. The window is taller than the viewport by the overscan, and once the range has scrolled out of view the cursor stays on its first or last row, so a follow there would pull the page back against the gesture. The refit counts the user's acts ([Acts](runtime-nvim-decisions-edit-in-place.md#acts)), and the page compares the count.

A count compared with the presentation drawn before, and not a flag, keeps a presentation drawn again from scrolling a second time. A front-end presents again after a re-render, a change of focus or a late highlight, and a flag set by the act would still be set then. The page drew nothing before the first presentation after `activate()` or `deactivate()`, so that one follows.

A presentation that acted and was wrapped at columns its slot does not fit passes its act on to the next, because the frame the resized grid brings counts no act of its own, and without it the page would not follow the cursor at the new wrap, which can put the cursor's row out of view. A retarget wrapped so is [held back](crates-wolf-core-src-markdown-decisions-active-range-held.md#holding-a-presentation-back) instead. A frame with no `columns`, or `0`, fits, so a fixture's presentation acts by its `act` alone.

A frame whose `search` is set follows no cursor, since its cursor stands where it stood as the line opened. The page puts the range where Neovim's own view shows it, for the reason [The landing range](runtime-nvim-decisions-edit-in-place.md#the-landing-range) gives ([measurement](edit-in-place-measurements-landing.md#neovims-placement-in-a-page)). It moves only when it must, so further keys on one match leave the page still, and past that placement only for a cursor's row it leaves out of view.

A search line's landing follows whether or not its frame counts an act, since `<Esc>` moves no cursor, and it follows the cursor's row alone. After a `/` or `?` line it holds while that row shows, since the page already stands by Neovim's view. Otherwise the landing puts the row where Neovim's view drew it, and the rule that shows a short slot whole would move it from there, so the page scrolls further only to bring a row not wholly in view into it.

## The window shown whole

The second slot stands inside the active range's slot, the one place that lays out nothing of the document and takes the theme's colour ([measurement](edit-in-place-measurements-whole-page.md#where-the-second-slot-can-stand)). As the body's last child it laid out a long document each way and moved the last block's margin by the [edge rules](crates-wolf-core-src-markdown-decisions.md#the-edge-selectors). The theme's `.wolf-slot` rule misses a child of `<html>`, and an inline colour would go stale ([The slot colour](#the-slot-colour)).

The range, its slot's height and every unit stay as they stand under the second slot, so neither turn hides or shows a unit, which lays out the blocks below it. A turn measures the cell as every presentation does, since a measurement adds no node and writes only the probe's size ([Measuring the cell](#measuring-the-cell)).

`view()` and `hit()` answer `null` while the window is shown whole, so neither front-end forwards a view or a click. A view would ask for a slice of a window no slice may move, and a point on the second slot lies on rows no frame places among the units.

The state ends at every presentation the page draws whose frame is not whole, as [Page rules](../specs/edit-in-place-page.md#page-rules) says, and not at a landing alone. It is the simpler rule, says what a presentation that is neither whole nor a landing does to the second slot, and cannot send a later landing back to a position recorded before a restarted Neovim's first frame. `init.lua` sends no such presentation between a whole one and its landing, since it suppresses every refit between them ([The window shown whole](runtime-nvim-decisions-edit-in-place.md#the-window-shown-whole)).

## Scroll commands

`present()` runs a frame's [scroll commands](../specs/edit-in-place.md#the-page-commands) from Neovim's running counts, against the presentation it drew before, for the reasons [The running counts](runtime-nvim-decisions-scroll-commands.md#the-running-counts) gives. It runs nothing when it drew none since the last `activate()` or `deactivate()`, because the counts run from Neovim's start and the page has nothing to take them from.

With a reference of zero counts in place of none, the present with `commands 12 5` after `commands.markdown`'s `deactivate` scrolled to the maximum, `scrollY` 1504 where the rule wants 1480.

An alignment scrolls by the frame's whole `cells`, since an alignment sets `cells` to `0` in Neovim and so every cell counted since was typed after it. Each step of a scroll is clamped to the page's maximum, and not left to the engine's clamp of the last `scrollTo`, so cells typed after an alignment past the end count from where the page can stand. With the clamp removed, `commands.markdown`'s step that aligns past the maximum and then scrolls a cell up read `scrollY` 1528 where the rule wants 1504.

An alignment places the cursor's row itself, so no follow runs after one, which would move the row it placed, as when cells that rode in the same presentation took the row out of view. The follow keeps no margin of rows around the cursor: Wolf's runtime leaves `scrolloff` at Neovim's `0`, as [How the keys are built](runtime-nvim-decisions-scroll-commands.md#how-the-keys-are-built) read it, so a plain window keeps none either.

## What the view shows

`view()` names what the page draws at each cell row from a viewport above to one below, so that `Ctrl-D`, `Ctrl-U`, `Ctrl-F` and `Ctrl-B`, whose target lies within a viewport of the cursor's row, resolve inside Neovim with `H`, `M` and `L`. A unit is named by its first line in the table, which is what the marks map exactly to the buffer.

It names a row by the units' boxes and never by the `wl-` markers, because `markdown.rs`'s module doc, tier 1, flushes every column-0 marker before the block that claims it. So the markers of a paragraph's later lines, and of every item of a list, stand at the block's top, and the markers cannot tell a row over a list's later item from one over its first.

The units of the active range are left out of the boxes, since an active empty item's `li` stays laid out around the slot. A height below every box's bottom names the box whose top is greatest, the last on the page.

`view()` reads the units of the parts from the first whose bottom lies below a viewport above it to the first that holds a box below a viewport under it. That answers what a reading of every box answers, since parts stack in document order and a unit's box lies inside its part's: a box in an earlier part ends above every height `view()` names, and one in a later part starts below a box already read. Past the last part it reads parts back until one holds a box, the last on the page ([Reading through the parts](#reading-through-the-parts)).

`grown` lets Neovim place a step's target below the slot where the unit will stand once the retarget renders the range left ([The step keys](runtime-nvim-decisions-scroll-commands.md#the-step-keys)). The page measures it as the change the slot made to the body's height when `apply()` places the slot, because the range's rendered form lays out no box while it is hidden, and so cannot be read once the slot stands.

## The marker rows

Neovim marks a view that starts inside a wrapped line, one whose `skipcol` is above `0`, with `<<<` in the first three cells of its first row. It ends with `@@@` a last row that shows a line below the view's first that the window's end cuts. Core gives a row of the range no runs only where Neovim put a marker, rather than the page skipping rows, so wolf-core's suite checks the rule against a real Neovim.

A row above a range that starts below the window's first row has no runs either, and the page draws no row element for it, since one would stand above the slot, over rendered text, and take `elementFromPoint`, the caret position `hit()` reads and the press the rows' container cancels.

The measurements are premises of [`edit_in_place_presentation.rs`](../crates/wolf-core/tests/edit_in_place_presentation.rs), which quote their commands: P3 for both markers, P6 and P7 for a cursor in a `<<<` row, and P8 for a line taller than the window.

`init.lua` reports `cut` because nothing else in the frame says where a line ends inside the window. Its anchor and rows say only that range rows lie below the window, and in P3 they do both after `3G`, whose last row is a whole `code 06`, and after the slice at anchor 1, whose last row is a long line's first, ended with `@@@`. A row's cells cannot tell the marker from text either, since a code line can hold `@@@`.

So the refit asks `nvim_win_text_height` from the view's top, `start_vcol` its `skipcol`, with the window's height as `max_height`. `cut` is set when that answers more rows than the window holds and ends on a line below the view's first, and that matched Neovim's `@@@` in every view of P3 and P8.

The `end_row` clause is there because a top line taller than the window draws no `@@@`. With `$TALL` and `$CUT` as `edit_in_place_presentation.rs`'s module doc gives them, this command printed `[3,0,24,6,3,1]`, `[7,0,20,6,7,1]` and `[7,160,16,6,7,601]`, and of those views only the first ends in `@@@` (P8):

```sh
nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf --only '' --ex 'edit doc.md' --ex "$TALL" --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 2}, {3, 25}, {26, 26}})")' --ex "$CUT" --keys 3G --eval 'luaeval("_G.cut()")' --keys 7G --eval 'luaeval("_G.cut()")' --keys 15gj --eval 'luaeval("_G.cut()")'
```

The cursor can stand in a `<<<` row. With the cursor in cell 3 or past, Neovim keeps `skipcol` and the cursor stands on row 0; in cell 2 (P6), or on the view's first cell (P7), it drops `skipcol` to `0`. So `presentation::build` draws the cursor's row from the column past the marker, `MARKER_CELLS` in `presentation.rs`, and the page never shows `<<<`.

The cursor never stands in a row Neovim ends with `@@@`. Moved onto a cut line that fits, the cursor has Neovim scroll the line whole into view, as P3's third view shows, and a line taller than the window becomes the top line, which draws no `@@@` (P8). So the last row needs no exception for the cursor. `slice::request` counts the same marked rows as unpainted, the cursor's included, which at worst asks for a slice core could have skipped.

## The slice request

The pump resolves a view behind every event queued before it, so its call reaches Neovim after those events. The snapshot the pump reads can still hold the frame from before keys sent ahead of the view, in an earlier batch or the same one, because `nvim_input` answers before Neovim runs them. So `wolf_show_slice` checks the range again and does nothing for one that is no longer the window's.

The view names the range and not its anchor or `act`, so a frame that moves the slice leaves the page's answer as it was, and a front-end that drops a repeated answer sends nothing for it. That also keeps two session clients from moving the slice back and forth between their viewports.

# wolf-core/src/markdown decisions: holding a presentation back

Last verified at commit `6da5e43abe2b4700faf00f0d5fb5181d22ee5f07`.

A part of [the active range's decisions](crates-wolf-core-src-markdown-decisions-active-range.md): the rationale behind the decision of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that `present()` holds back a presentation wrapped at columns its range's slot would not fit.

## Holding a presentation back

Neovim wraps a frame at the grid's columns as they stand, so when the cursor moves to a block whose slot fits another count, the new range's first frame comes wrapped at the old one: its rows run past the slot's right edge or stop short of it. Drawn, it would show until the front-end resized the grid and Neovim sent the frame wrapped there. Held back, the page goes on showing what it showed while `metrics()` answers the held range's grid, so the front-end resizes for it at the `wolfgrid` the hold sends.

The page drew neither the held presentation nor the one that fits, and the frame the resized grid brings repeats the held one's running counts. So the rules that read the presentation drawn before find its act, its click, its landing and its scroll commands there, and a presentation held back is one the page reads as a front-end's skipped one, which it already handles.

A presentation of the range that stands is never held back, so typing in a block is drawn as it is typed, whatever its columns. The first after `activate()` or `deactivate()` follows no frame the page could keep showing, and a window shown whole draws in the cell of the range that stands whatever its columns. A search line's frame and a landing are held back, since the grid follows the range during a search line too ([The page's cell](crates-wolf-core-src-markdown-decisions-active-range.md#the-pages-cell)).

The bound keeps a grid that never takes the columns, a resize that changes nothing or a Neovim that has stopped from leaving the page on the frame before. It runs from the first presentation held back since one was drawn, not from the latest, so presentations that keep coming at the wrong count, as when `j` repeats across blocks of other sizes, still reach the page once each bound. A page never shown, as a regina worker's `WKWebView` is, can run its timers late, so a test of the bound waits on the page's own state ([readings](edit-in-place-measurements-slot.md#a-presentation-held-back)).

A swap or a patch takes the slot away in the task that presents the new body, and the old body is gone with it, so the page applies the range that stands to the new body, as `reapply()` would, before it holds the presentation back. That range is named by its lines, so after an edit that moved lines its slot can stand over other units than it did until the presentation is drawn ([readings](edit-in-place-measurements-slot.md#a-presentation-held-back)).

The page draws at the bound by itself, and a front-end asks the page's view only after its own `present()`, at a scroll and at a grid answer, so until one of those Neovim holds the view of the presentation drawn before, as [When the view lags](../specs/edit-in-place.md#when-the-view-lags) says of any view not yet answered. The bound is core's `HOLD_MS`, which `ACTIVE_RANGE_SCRIPT` writes into its source through `concat!` as it does `OVERSCAN_ROWS`, so the check that judges the bound reads the page's value.

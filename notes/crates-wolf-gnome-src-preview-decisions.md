# wolf-gnome/src/preview decisions

Last verified at commit `24af6404466d9cc099af52ccec8d7c89155bc6f5`.

The rationale behind the decisions of [`crates/wolf-gnome/src/preview/README.md`](../crates/wolf-gnome/src/preview/README.md). [Following a link in the preview](wolf-gnome/following-a-link-in-the-preview.md) is a part of it. Those of `src/` itself are in [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md).

## The preview render's budget

Typing beside a live Markdown preview would issue one blocking `render_preview` per keystroke, which [The measured reading](wolf-gnome/frame-time-instrumentation.md#the-measured-reading) records as the largest single cost on the typing path. A burst collapses instead into three kinds of render and no others: one on the first edit after a quiet gap, one whenever the burst has run `PREVIEW_MAX_STALENESS` unrendered, and one after the burst ends. The rule is a pure seam, [`preview_coalescer.rs`](../crates/wolf-gnome/src/preview/README.md#preview_coalescerrs), which owns why the leading edge needs both of its conjuncts and why nothing cancels an armed fire.

The leading edge is the half a reader feels: opening a preview, or touching a document after a pause, puts the change on screen at once rather than after a debounce nobody asked for. A pause qualifies only when it exceeds roughly `PREVIEW_TRAILING_DELAY` plus `PREVIEW_LEADING_IDLE`, measured from the last keystroke, because the idle threshold is measured from the last render and a burst's trailing fire lands one trailing delay after its last key.

The trailing edge is a timer rather than the next wake, and that is the sharp half of the design: after the last keystroke there may be no further wake at all, so a wake-driven trailing edge is precisely the droppable one. The cap covers what a trailing debounce structurally cannot, since a user who never pauses would otherwise see no render until they stopped.

Sustained typing therefore renders on a period of `PREVIEW_MAX_STALENESS` plus the interval to the next request, never the cap alone: the cap render fires once the burst has been pending that long, recording it clears the pending burst, and the clock restarts only at the next keystroke — about 535 ms at a 35 ms inter-key interval. Measured directly, an uninterrupted 300-key burst over 10.343 s paid twenty renders — one leading edge, eighteen cap renders and one trailing fire — and a 60-key burst over 2.704 s paid six.

`preview_ui::may_render` is read twice per render, alone among the gates [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md) lists. The first read admits the request and touches no coalescer state; the second runs inside the pass itself, because a deferred blocking call can arrive at a Neovim that wedged after the arm. A refusal at fire time records no render, so the burst stays pending and the next due wake re-arms it at a zero delay.

The trailing edge is undroppable, and the cases that could drop it are answered rather than argued:

- The fire re-derives the pane set, the liveness reading and the document from live state, so a pane closed mid-burst is simply not due and there is no stale content to withdraw.
- A tab switched away mid-burst keeps its armed fire, which renders against that tab's own Neovim, so the render cannot land in another tab's document.
- A closing window is covered twice over: the armed closure holds a `Weak`, and the close handler's `core.borrow_mut().take()` leaves `may_render(None)` false — which is why that gate takes an `Option`.

## The preview's content width

A preview's web view spans its pane below the statusbar strip, through its margins on the host overlay, and the page caps its own content. A view framed to the capped grid rect puts the page's scrollbar beside the content and leaves the margins and padding gutters to the drawing area, dead to the wheel. The page instead carries an inline style on its root element, [`preview_width.rs`](../crates/wolf-gnome/src/preview/README.md#preview_widthrs)'s: the pane padding, plus a `max-width` of the column cap centred by auto side margins unless the source is full width, under the same `pane_cap` an editor's grid takes.

The style goes on `<html>`, never `<body>`, because `base.css` owns the body's box: its zero padding is what the first-block margin rules and the baseline grid rest on. It reaches the page two ways. Every full load carries it in the document's `<html>` tag, so a load never paints uncapped, and a script sets it on each change and once more after each finished load, which lands a change made while that load was in flight. Core's render is untouched, so the head stays byte-identical and the in-place body swap stays sound.

The view reaches its pane's edges with no band kept clear for a divider, because a `gtk::Paned` handle is a widget of its own, allocated between the two children. The statusbar strip stays chrome rather than a margin: GTK has no public way to hand a scroll event to a WebKitGTK view, and a `scrollBy` script cannot reproduce WebKit's own wheel and kinetic scrolling. Content wider than the cap, such as a wide table, spills into the right margin, and scrolled content passes under the top padding gutter up to the strip.

## Following a link in the preview

Every link clicked in a preview is cancelled and acted on out of band, every other navigation the pane did not issue is cancelled, and a link reaches the launcher only for an allowed scheme and a user's click. [Following a link in the preview](wolf-gnome/following-a-link-in-the-preview.md) records the decision handler, the base URI and its security bound.

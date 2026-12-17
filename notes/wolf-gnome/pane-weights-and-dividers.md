# Pane weights and dividers

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

**A weight is a proportion of width**, and it is that everywhere it appears: in core's tree, in the published layout, in core's capture of the saved tab, in the saved window state, and on screen.

`geometry::divider_position` therefore scales it by the paned's own span — its width for a horizontal paned, its height for a vertical one — so equal weights give equal widths, and `min_position` / `max_position` are the clamp and never the scale. Scaling by the travel instead spends the end child's minimum size at every fraction, so even a fresh, undragged split comes out lopsided by exactly that minimum.

`divider_position` and `divider_span_fraction` must share that denominator, and the inverse property does not pick which one it is: a round trip through any shared quantity returns the position it started from. Agreement is necessary and nowhere near sufficient — a pair that agrees on the wrong quantity round-trips perfectly while every split on screen is visibly uneven — so `equal_weights_give_equal_widths` is the other half of the contract and the two are read together.

**A drag moves the adjacent pair, as core's resize does.** An n-ary split renders as a right-leaning chain of binary `gtk::Paned`, so a paned sits at its head child's share of the whole remainder, `layout::divider_fraction`. A drag converts that share into core's pair fraction, `layout::pair_fraction`, and sends one `PaneOp::Resize`, after which every other paned re-derives its position from the published weights, so a divider the user did not touch keeps its place on screen.

The layout is session state every client will share, so one drag is one operation with one meaning ([Several clients](../session-implementation-plan.md#several-clients)). Emulating the chain's own suffix rescale with several pair operations would make a GNOME drag and a macOS drag write different layouts.

`gtk::Paned` owns the handle, the hit test, the cursor and the drag gesture, so this crate needs no analogue of the macOS `DividerHitTest` or `DividerDragSeam` seams: `layout.rs` converts between a paned's position and core's weights, and nothing else. A zero weight's hazard and the renormalization of a saved split are core's ([Proportions, pairs and the smallest pane](../wolf-core/pane-model.md#proportions-pairs-and-the-smallest-pane)).

**There are two floors under a divider and neither subsumes the other.** Core's is in cells: each side of the dragged pair keeps `MIN_PANE_COLS` columns or `MIN_PANE_ROWS` rows of the pane area, whose size the pane view reports as `PaneOp::SetArea`, and the paned takes the position core kept after each drag, so a drag past the floor stops there on screen and in the saved weights.

GTK's floor is in pixels: `divider_position`'s clamp into `min_position` / `max_position` keeps a position inside what GTK accepts for the two children's minimum sizes, over [`editor_inset.rs`](../../crates/wolf-gnome/src/editor_inset.rs)'s content floor. Where the pixel clamp binds, a span too small for both floors, equal widths are unreachable and the clamp is the right answer, since averaging through a floor reflows both panes to one column.

**The terminal drawer's divider follows the same rules through `drawer::DrawerShare`**: the same span denominator and the same GTK clamp, but a drag sends the drawer's share, the complement of the position's fraction, as `PaneOp::ResizeDrawer`, and the paned takes the share core published. Core's share is outside its tree ([Sizes](../../specs/pane-model.md#sizes)), and `DrawerShare::restored` refuses one that is not strictly between 0 and 1, so a corrupt share never reaches the paned.

**A resize's clamp reaches the divider guard looking like a drag.** On a resize GTK rescales a set position in proportion, clamps it, and queues `position` and then `max-position` in one notify freeze, and GLib dispatches a frozen queue in reverse. So the `max-position` re-apply runs first and re-arms `DividerGuard`'s `last_max` and `last_span` at the new values, and GTK's queued `position` notify then passes both.

`DividerGuard::drag_span` therefore refuses a notify at `last_position`, the position the last re-apply set or the last accepted drag left, which is what that queued notify reports. Without the refusal, a shrink that clamps sends the clamp to core as a resize, and a grow back does not return what the user left. The `max` and `span` tests refuse only a notify GTK sends ahead of the re-apply, which [no smoke measures](../crates/wolf-gnome/tests/what-is-still-unproven-panes-and-terminals.md).

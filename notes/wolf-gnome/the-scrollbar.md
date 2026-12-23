# The scrollbar

Last verified at commit `2d864d14ad1285d561ba3bc3eaa36f37bda7829c`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

## The scrollbar is a control

A pane's scrollbar asks Neovim or a terminal's session to scroll, as [decision 5](../../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll) has it, through `scroll_to_row` and `terminal_scroll_to`. What a press on it and a drag of its thumb ask for is [`scrollbar.rs`](../../crates/wolf-gnome/src/scrollbar.rs)'s, whose doc comment names where it diverges from the macOS bar's rules, and the pane view's [`scrollbar_control.rs`](../../crates/wolf-gnome/src/pane_view/scrollbar_control.rs) carries them out.

The pane's gesture tries the bar before a pane drag's press, so a Ctrl+Alt press on its strip arms no drag, whose held press would reach the pane as a click when it came up short. A press on the bar focuses no pane, as a wheel scroll focuses none, and `scroll_to_row` needs no current window. Another button's press on a terminal pane's strip, and the pointer's motion there, reach no session.

The bar is painted, not a `gtk::Scrollbar`, for the reasons [Window structure](window-structure.md) gives.

## The track's click setting

A primary press on the track off the thumb reads GTK's `gtk-primary-button-warps-slider` at the press, so a change applies at the next click with no handler to keep. Set, the thumb's middle jumps to the press and the pointer goes on holding it there; unset, the window pages by its height toward the press. That is what a primary press does in a `GtkRange` trough of GTK 4.22.4, read from its `gtkrange.c`.

The range's other two behaviours are not taken: Shift or the middle button there does the press's other action, and a held paging press repeats. Here a press pages once, as on macOS.

## A drag's pace

A drag asks for at most one row a frame, the latest its moves left, from a tick callback on the pane view's container that a press holding the thumb adds and its release removes, and the release asks for the row a last move left. GTK cancels the gesture when another button is pressed or a rebuild unparents the pane's area ([What GTK cancels](the-pane-drag.md#what-gtk-cancels)), and the drag then ends with nothing more asked for.

## The fade

The fade is that of GTK 4.22.4's overlay scrollbars, read from its `gtkscrolledwindow.c`. A scrolled window uses its indicators only while `gtk-overlay-scrolling` is set, and has permanent scrollbars otherwise. An indicator stays shown for `INDICATOR_FADE_OUT_DELAY` after its last scroll and while the pointer is over it, then fades over `INDICATOR_FADE_OUT_DURATION` on `gtk_progress_tracker_get_ease_out_cubic`, and with `gtk-enable-animations` unset it hides at once. `scrollbar.rs` keeps the two times as `SCROLLBAR_FADE_DELAY_US` and `SCROLLBAR_FADE_DURATION_US`.

What shows the bars is the macOS bar's rule: a wheel scroll over any pane, a press on a bar, and the pointer on a strip or holding a thumb, whose leaving the strip or the thumb starts the delay. A GTK indicator also shows on any pointer motion over its window and on any change of its adjustment, so a scroll by keys shows it; here neither does. A bar shows at once, where an indicator fades in over the same duration it fades out.

One fade serves every pane of a tab, as a wheel scroll over one pane shows them all. Under an unset `gtk-overlay-scrolling` the bars always show, still with no track, for the reason `scrollbar.rs`'s doc comment gives.

The fade keeps to [Threading and the wake](../crates-wolf-gnome-src-decisions.md#threading-and-the-wake), which says how its one-shot timer and its tick run. A GTK indicator instead checks every `INDICATOR_FADE_OUT_TIME` while it is shown, a periodic timer this crate does not run.

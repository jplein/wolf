# The pane drag

Last verified at commit `72630fc0bcdfb35ed088a3c1731c664c3eb39fb2`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

## Ctrl+Alt, not Super

GNOME's window manager moves the whole window on a drag with `org.gnome.desktop.wm.preferences mouse-button-modifier` held, `<Super>` by default, so a Super drag never reaches Wolf. The drag's modifier is Ctrl+Alt instead, the user's choice: Control and Alt held together, whatever else is held. A Ctrl+Alt drag still reaches Neovim where no pane drag may start: in a tab of one pane, while a pane is zoomed, and in the drawer.

## The held press

A press that arms a drag is held back, as on macOS ([why](../crates-wolf-macos-Sources-WolfKeyMap-decisions.md#a-pane-drag-holds-its-press)), and delivered at its release with the modifiers it was pressed with, so a Ctrl+Alt click reaches Neovim as the `<C-A-LeftMouse>` and `<C-A-LeftRelease>` it is with no drag.

The threshold is the display's `gtk-dnd-drag-threshold` setting, compared along each axis as GTK 4.22.4's `gtk_drag_check_threshold` compares it, so a pane drag starts where a drag and drop in any GTK application would. An armed press parks keyboard focus on the command-line strip, as a click does, so the capture-phase key controller on the pane view's container takes Escape wherever focus was.

## What GTK cancels

GTK resets the gesture when another button is pressed during its sequence, emitting `cancel` and then `drag-end` with no button, and when a rebuild unparents the pane's area, emitting `cancel`, as a probe under `cage` measured against the pinned GTK. The drag ends there with nothing delivered, a held press included.

A move is sent from an idle callback, once `drag-end` has returned. Sent inside `drag-end`, its rebuild leaves the new `gtk::Paned` holding only its handle by the next idle, so every later press and wheel over the pane area reaches that paned and no pane, as a debug run of the pane-drag smokes under `cage` measured. The likely cause, read from GTK's source and not traced, is that the release holds the paned the rebuild replaces until `drag-end` returns, and a `gtk::Paned` disposed after its children are re-parented unparents them ([Window structure](window-structure.md)).

## A preview's page

A press on a preview's page is WebKit's, and GTK 4 has no call that hands a widget an event, so a press held back from the page could never reach it as a click. A Ctrl+Alt press on the page therefore stays the page's, and a preview pane drags by its title strip, which is its drawing area's.

## The fill

The fill is a child of the tab page's `gtk::Overlay`, placed in the pane view container's space as the completion popup is, so it paints above every pane and web view and below the empty state, the toast and the popup. It is `NSColor.systemBlue`'s light-appearance sRGB value, measured on macOS 27, at macOS's opacity: `pane_drag::DROP_FILL_RGB` and `DROP_FILL_OPACITY`.

## The ghost

The ghost is the overlay's next child after the fill, so it paints above the fill and every pane and web view, and below the empty state, the toast and the popup: the layering macOS gives its ghost, directly below `overlayFloor`. It paints the dragged pane's strip through the strip painter of the pane's own draw, as one group at `pane_drag::GHOST_OPACITY`, which is what macOS's `alphaValue` does to its copy: the strip's text and background fade together, and the copy blends over the fill as the fill blends over a pane.

A restart's rebuild unparents the pane's area, and GTK's cancel of the gesture then hides the ghost with the fill, as [What GTK cancels](#what-gtk-cancels) gives.

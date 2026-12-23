# wolf-macos/Sources/WolfMacOS decisions: the scrollbar

Last verified at commit `8b50b2a77d814b9c72adadb9a5e9e0941301946d`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern a pane's scrollbar.

## The scrollbar is a control

A pane's scrollbar asks Neovim or a terminal's session to scroll, as [decision 5](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll) has it, through `scroll_to_row` and `terminal_scroll_to`. What a press on it and a drag of its thumb ask for is [`ScrollbarGeometry`](../crates/wolf-macos/Sources/WolfKeyMap/ScrollbarGeometry.swift)'s, whose doc comment says why a thumb the floor lengthens travels the track less itself, and a drag's pace and the fade are [`ScrollbarSeam.swift`](../crates/wolf-macos/Sources/WolfKeyMap/ScrollbarSeam.swift)'s.

`mouseDown` tries the bar after a divider and the drawer's edge and before a pane drag's press, so a Command press on its strip arms no drag, whose held press would reach the pane as a click when it came up short. A press on the bar focuses no pane, as a wheel scroll focuses none, and `scroll_to_row` needs no current window. A right or middle press on a terminal pane's strip, and the pointer's motion there, reach no session either, since `terminalPane(at:)` leaves the strip out.

## The track's click setting

AppKit has no API for the "Click in the scroll bar to" setting: its headers name none, and [Chromium's `theme_helper_mac.mm`](https://chromium.googlesource.com/chromium/src/+/master/content/browser/theme_helper_mac.mm) reads it as the `AppleScrollerPagingBehavior` default, `true` for "Jump to the spot that's clicked". The view reads it at each press, so a change in System Settings applies at the next click, with no observer to keep.

## A drag's pace

A drag asks for at most one row a frame, the latest its moves left, through a repeating timer at the interval `ScrollbarDrag.frameInterval` gives for the window's screen, and its release asks for the row a last move left. A display link would follow the display itself, but in a scratch program one made by a view in a window with no screen, as the tests' offscreen windows are, fired no tick in half a second, where a timer fired on time. A display link also retains its target.

## When the bar shows

An `.overlay` bar shows while the pointer is on any pane's strip or holds a thumb, and fades as after a scroll once the pointer leaves. The view keeps one fade for every pane's bar, as a wheel scroll shows them all. The strip spans the track from its left edge to the pane's right edge, so the pointer finds the bar before it shows, through the tracking area's `mouseMoved` and `mouseExited`, which it reports only while its window is key.

# Edit in place

This spec owns what passes between [`runtime/nvim/init.lua`](../runtime/nvim/init.lua), core and a front-end for a window of an edit pane that edits in place: which windows those are, the unit marks and their lookup, the refit and the frame it reports, how a front-end presents frames and sizes the pane's grid, and the slice of a tall range that the page's view asks for. A difference between this file and the code is a bug in one of the two.

It links what it does not own. Which mode a pane takes, and the Toggle Edit in Place command, are in [Edit in place](pane-model.md#edit-in-place). The page itself, its unit tags, slot, rows, cell and page rules, is in [Active range](markdown-stylesheet.md#active-range). The snapshot fields of an `in_place` window are in [Output: preview](architecture.md#output-preview-core--front-end), and [the `init.lua` contract](init-lua-contract.md) lists every `_G.wolf_*` helper.

## Which windows edit in place

`_G.wolf_set_in_place(wins)` records `wins`, a list of window handles, as the windows of the panes that edit in place ([Edit in place](pane-model.md#edit-in-place)), replacing the list it held, then re-emits `wolf_windows`. The list decides what [`wolf_windows`](init-lua-contract.md#wolf_setup_window_trackingchan) reports as `in_place`, which buffers [the Markdown notifications](init-lua-contract.md#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent) are sent for, which hold [unit marks](#the-unit-marks), and which windows [the refit](#the-refit) pins to their active range.

A listed window's local `scrolloff` is `0`, and it takes back its own when it leaves the list: the local value it had when listed, one typed with `:set` or `:setlocal` while listed, or for a window split from a listed one, that window's own.

Each time core brings its pane layout up to date, it sends the whole list on its input channel when the list, or the restart generation the model last synced under, differs from what it last sent, whether or not the layout changed. A fresh Neovim starts with an empty list and numbers its windows as the dead one did, so the generation makes core send the list again after a restart, even when the windows it names keep their handles.

## The unit marks

`_G.wolf_set_unit_table(buf, tick, units)` holds `units`, the unit table core computed from buffer `buf`'s text at `changedtick` `tick`, as one extmark per unit in the namespace `wolf_units`, replacing the buffer's marks as a whole, [refits](#the-refit) each listed window showing `buf`, and returns `true`. `units` lists each unit's `{ first_line, last_line }`, 1-based and inclusive, the lines [Unit tags](markdown-stylesheet.md#unit-tags) names a unit by.

It takes nothing and returns `false` when `tick` is not the buffer's `changedtick` at that moment, which leaves the marks the buffer has ([why](../runtime/nvim/README.md#decisions)), or when the last window scan of [`wolf_setup_window_tracking`](init-lua-contract.md#wolf_setup_window_trackingchan) found no window that [`wolf_set_in_place`](#which-windows-edit-in-place) listed showing `buf`, named and with the `filetype` `markdown`.

Core calls it with the table of each body it publishes for a buffer such a window shows, unless the buffer's marks came from a table at that body's tick, and with the current body's when a window first shows such a buffer. The `tick` is the body's, the `changedtick` read with the lines the body renders, and the answer tells core whether the marks came from that table.

A unit's mark runs from the start of its first line to the start of the next unit's first line, or for the last unit to the end of the buffer, and its end has right gravity, so `o` on a unit's last line and `<CR>` inside it grow the unit at once. Each mark keeps its unit's first and last line in the table, and the table's tick. The window scan that finds no such window showing a buffer clears its marks, so a buffer two of them show has one set, and one that none shows has none.

### The lookup

`init.lua` also defines `_G.wolf_units_at(buf, line)`, the lookup, which core never calls. It answers the units whose marks cover 1-based `line` of buffer `buf`, in buffer order, each `{ first, last, table_first, table_last, tick }`: its first and last line as the buffer stands, and its first and last line in the table its mark came from, with that table's tick.

A mark that ends at a line's start ends its unit on the line above, so a mark whose lines were all deleted covers no line and is never answered, and one that `J` left inside a line covers that line, which the next unit's mark covers too. A line no mark covers, as one opened above the first unit's first line, takes the nearest unit above it, or the first unit when none is above. With no table taken for `buf` the lookup answers an empty list.

## The refit

[`wolf_setup_preview`](init-lua-contract.md#wolf_setup_previewchan) refits each window [`wolf_set_in_place`](#which-windows-edit-in-place) lists whose buffer took a [unit table](#the-unit-marks).

The window's active range is every unit whose mark covers its cursor's line, widened to that line when the lookup falls back on a unit that does not cover it, so it is one range of whole lines. `nvim_win_text_height` gives the range's rows in the window. When they fit the window's height, the view's top line is the range's first line with no `skipcol`; otherwise Neovim's own view stands, but never starts above that line.

A refit then notifies **`wolf_refit`** with flat scalars `(win, buf, tick, table_first, table_last, first_line, last_line, rows, top_line, skipcol, anchor, act)`, every line 1-based: the tick of the table the range's marks came from, the range's first and last line in that table, which [Unit tags](markdown-stylesheet.md#unit-tags) name, and as the buffer stands, its rows, the view's `winsaveview()` `topline` and `skipcol`, and `anchor`, the count of the range's rows above the window's first row, `0` while the view is pinned.

The last scalar, `act`, is how many times a refit of the window has found the user acting in it. A refit counts an act when `CursorMoved` or `CursorMovedI` ran it, or `TextChanged`, `TextChangedI` or `TextChangedP` ran it for the current window, and the window's buffer, cursor or `changedtick` differ from what its previous refit found. Every refit records what it found, so a cursor move [the slice](#the-slice) makes, a change of focus, a table taken and an edit made in another window count none.

The helper refits the current window on `CursorMoved` and `CursorMovedI`, each listed window showing the buffer on `TextChanged`, `TextChangedI` and `TextChangedP`, each window `WinScrolled` names, and on `SafeState` each listed window whose grid changed size since its last refit, since a resize through `nvim_ui_try_resize_grid` fires no `WinScrolled`. Each of these runs before Neovim draws the change that fired it, but `SafeState`'s.

It also refits every listed window after each `wolf_windows` report, each one showing a buffer that [`wolf_set_unit_table`](#the-unit-marks) takes a table for, the window [`wolf_set_window_cursor`](init-lua-contract.md#wolf_set_window_cursorwin-line-col-top_line) moves, and the window [`wolf_show_slice`](#the-slice) moves. Those refits, and `SafeState`'s, end with `nvim__redraw` flushing a refitted window, since a notification sent with nothing to redraw is followed by no `flush`, and core publishes a frame only at one.

## The frame

Core keeps each `wolf_refit` as its window's frame ([Output: render state](architecture.md#output-render-state-core--front-end)). A frame names by `body_version` the newest body at its tick, whose table numbers its lines, which core holds while a frame names it. A page shows a frame with the body it names, so a buffer that a preview and an `in_place` window both show has two bodies while a frame names an older one.

## Presenting frames

The page logic that presents a frame is core's `ACTIVE_RANGE_SCRIPT`, and what it draws of the frame is built by [`markdown::presentation::build`](../crates/wolf-core/src/markdown/presentation.rs), each as [Active range](markdown-stylesheet.md#active-range) specifies.

The page of an `in_place` window takes the body its window's frame names, and the frame chooses its active range. Each front-end presents the frame of each such window whose page it shows with `present()`, and again whenever the presentation changes, so the slot holds the frame's rows and is as tall as they are. It reads the presentation and the body the frame names in one snapshot read, which macOS makes through wolf-ffi's `in_place_frame`.

A presentation says the user acted when its frame's `act` differs from that of the presentation the page drew before, and `present()` follows the cursor only then ([Page rules](markdown-stylesheet.md#page-rules)).

Before the window's first frame its page joins `preview_bodies` as a preview's does ([Output: preview](architecture.md#output-preview-core--front-end)), with nothing active. Once it has a frame, the front-end swaps no body into the page but one a frame names: when the page shows another body, one script swaps the named body in and presents, in one JavaScript task.

Each front-end deactivates the range when its pane stops showing the page, so a preview's page never has one, and the page scrolls only as [Page rules](markdown-stylesheet.md#page-rules) says, following no cursor.

## The slice

When the active range is taller than the window, the window shows the slice of it that covers the page's viewport. The page's `view()` ([The view](markdown-stylesheet.md#the-view)) answers where the page is scrolled, and a front-end forwards that string unread as `InputEvent::PageView { win, view }` on the input channel, so it is ordered with the input around it and reaches a session server as an operation. The input pump fuses a run of queued views of one window into the last.

A front-end asks the page of an `in_place` window for its view when the page has scrolled, after each `present()`, and after a change of the pane's size that leaves the pane's grid at the size `metrics()` answers, since core can read a view sent with a resize against the grid from before it. It asks nothing of a preview's page or of a page whose full load is in flight, keeps at most one ask of a page out, and asks again once that one is answered when the page scrolled, was presented or changed size meanwhile. It forwards no `null` answer, and none equal to the last it forwarded.

When the pump reaches a view, it reads the window's frame and grid from the published snapshot, with [`markdown::slice::request`](../crates/wolf-core/src/markdown/slice.rs). It asks nothing for a view that does not name the frame's body version and table lines, or whose covered rows the page already paints: those from the anchor to the window's last row, less the window's first row while the anchor is above `0` and its last while range rows lie below it. A range that fits the window paints every row, so it is never asked.

The viewport covers the range rows from `floor(top)` to `ceil(top + height) - 1`, and covers whole those from `ceil(top)` to `floor(top + height) - 1`, each clamped into the range. Core asks for the anchor that puts the covered rows in the middle of the window's rows, the spare rows split with the smaller half above, clamped so the window never starts above the range's first row nor ends below its last.

`_G.wolf_show_slice(win, tick, table_first, table_last, anchor, low, high)` does nothing for a window [`wolf_set_in_place`](#which-windows-edit-in-place) does not list, or whose active range is not the one the frame named, since keys queued ahead of the view can move the cursor first. Otherwise it moves the cursor by the least screen rows onto a range row from `low` to `high`, the rows the viewport covers whole, so it never leaves the range. It then sets the window's `topline` and `skipcol` so its first row shows range row `anchor`, and refits and flushes.

The frame that follows reports where the view landed, as when Neovim drops `skipcol` to `0` with the cursor on the first cell of a view that starts inside a wrapped line, and the page draws its rows there.

## The pane's grid

While an edit pane that edits in place shows its page, its grid is sized in the page's cells, the columns and rows `metrics()` answers ([The cell](markdown-stylesheet.md#the-cell)), so a raw line wraps at the page's content column, and it is sized in the native cells again once the pane shows its plain grid.

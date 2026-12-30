# Edit in place

This spec owns what passes between [`runtime/nvim/init.lua`](../runtime/nvim/init.lua), core and a front-end for a window of an edit pane that edits in place: which windows those are, the unit marks and their lookup, the refit and the frame it reports, how a front-end presents frames and sizes the pane's grid, the slice of a tall range a page's view asks for, Vim's scroll commands remapped against the page's viewport, and its clicks; [Page search](page-search.md) owns its search matches and command lines. A difference between this file and the code is a bug in one of the two.

It links what it does not own. Which mode a pane takes, and the Toggle Edit in Place command, are in [Edit in place](pane-model.md#edit-in-place). The page itself, its slot, rows, cell and page rules, is in [Edit-in-place page](edit-in-place-page.md), its projection in [Page projection](page-projection.md), and its unit tags in [Unit tags](preview.md#unit-tags). The snapshot fields of an `in_place` window are in [Preview](preview.md), as is the theme its page renders in ([Edit-in-place pages](preview.md#edit-in-place-pages)).

[The `init.lua` contract](init-lua-contract.md) and its [on-demand helpers](init-lua-helpers.md) list every `_G.wolf_*` helper.

## Which windows edit in place

`_G.wolf_set_in_place(wins)` records `wins`, a list of window handles, as the windows of the panes that edit in place ([Edit in place](pane-model.md#edit-in-place)), replacing the list it held, then re-emits `wolf_windows`.

The list decides what [`wolf_windows`](init-lua-contract.md#wolf_setup_window_trackingchan) reports as `in_place`, which buffers [the Markdown notifications](init-lua-contract.md#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent) are sent for, which hold [unit marks](#the-unit-marks) and send their [search matches](page-search.md#search-matches), and which windows [the refit](#the-refit) pins to their active range.

A listed window's local `scrolloff` is `0`, and it takes back its own when it leaves the list: the local value it had when listed, one typed with `:set` or `:setlocal` while listed, or for a window split from a listed one, that window's own.

Each time core brings its pane layout up to date, it sends the whole list on its input channel when the list, or the restart generation the model last synced under, differs from what it last sent, whether or not the layout changed. A fresh Neovim starts with an empty list and numbers its windows as the dead one did, so the generation makes core send the list again after a restart, even when the windows it names keep their handles.

## The unit marks

`_G.wolf_set_unit_table(buf, tick, units)` holds `units`, the unit table core computed from buffer `buf`'s text at `changedtick` `tick`, as one extmark per unit in the namespace `wolf_units`, replacing the buffer's marks as a whole, [refits](#the-refit) each listed window showing `buf`, and returns `true`. `units` lists each unit's `{ first_line, last_line }`, 1-based and inclusive, the lines [Unit tags](preview.md#unit-tags) names a unit by.

It takes nothing and returns `false` when `tick` is not the buffer's `changedtick` at that moment, which leaves the marks the buffer has ([why](../runtime/nvim/README.md#decisions)), or when the last window scan of [`wolf_setup_window_tracking`](init-lua-contract.md#wolf_setup_window_trackingchan) found no window that [`wolf_set_in_place`](#which-windows-edit-in-place) listed showing `buf`, named and with the `filetype` `markdown`.

Core calls it with the table of each body it publishes for a buffer such a window shows, unless the buffer's marks came from a table at that body's tick, and with the current body's when a window first shows such a buffer. The `tick` is the body's, the `changedtick` read with the lines the body renders, and the answer tells core whether the marks came from that table.

A unit's mark runs from the start of its first line to the start of the next unit's first line, or for the last unit to the end of the buffer, and its end has right gravity, so `o` on a unit's last line and `<CR>` inside it grow the unit at once. Each mark keeps its unit's first and last line in the table, and the table's tick. The window scan that finds no such window showing a buffer clears its marks, so a buffer two of them show has one set, and one that none shows has none.

### The lookup

`init.lua` also defines `_G.wolf_units_at(buf, line)`, the lookup, which core never calls. It answers the units whose marks cover 1-based `line` of buffer `buf`, in buffer order, each `{ first, last, table_first, table_last, tick }`: its first and last line as the buffer stands, and its first and last line in the table its mark came from, with that table's tick.

A mark that ends at a line's start ends its unit on the line above, so a mark whose lines were all deleted covers no line and is never answered, and one that `J` left inside a line covers that line, which the next unit's mark covers too. A line no mark covers, as one opened above the first unit's first line, takes the nearest unit above it, or the first unit when none is above. With no table taken for `buf` the lookup answers an empty list.

## The refit

[`wolf_setup_preview`](init-lua-contract.md#wolf_setup_previewchan) refits each window [`wolf_set_in_place`](#which-windows-edit-in-place) lists whose buffer took a [unit table](#the-unit-marks).

The window's active range is every unit whose mark covers its cursor's line, widened to that line when the lookup falls back on a unit that does not cover it. In Visual, Visual Line, Visual Block and Select mode, which only the current window is in, it also takes the units of the selection's other end, `line("v")`, found the same way, and every line between the two ends, so a window that is not current keeps its own cursor's range. Either way the range is one range of whole lines.

`nvim_win_text_height` gives the range's rows in the window. The window holds them between refits and measures again only what changed, the lines the range gains or loses, or the whole range once the buffer's text or the window's text width changes or an option is set, so a fold or a virtual line made with no edit can be missing from them until then. When the rows fit the window's height, the view's top line is the range's first line with no `skipcol`; otherwise Neovim's own view stands, but never starts above that line.

Nothing pins a window a [search line](page-search.md#a-search-command-line) holds.

Wolf's stop of a window's scroll at its last screen ([`wolf_setup_scroll_rows`](init-lua-contract.md#wolf_setup_scroll_rowschan)) passes over a window that shows its page, whose view the refit sets, so its rows above can pass that stop.

A refit then notifies **`wolf_refit`** with flat scalars `(win, buf, tick, table_first, table_last, first_line, last_line, rows, top_line, skipcol, anchor, act, seq, cells, align, to, click, click_top, cut, whole, land, land_row, search, search_row)`, every line 1-based: the tick of the table the range's marks came from, the range's first and last line in that table, which [Unit tags](preview.md#unit-tags) name, and as the buffer stands, its rows, and the view's `winsaveview()` `topline` and `skipcol`.

The scalar `anchor` is the count of the range's rows above the window's first row: `0` while the view is pinned, and below `0` while the range starts below that row, at window row `-anchor`.

The scalar `act` is how many times a refit of the window has found the user acting in it. A refit counts an act when `CursorMoved`, `CursorMovedI`, `ModeChanged` or a [remapped scroll command](#vims-scroll-commands) ran it, or `TextChanged`, `TextChangedI` or `TextChangedP` ran it for the current window, and the window's buffer, cursor or `changedtick` differ from what its previous refit found. Every refit records what it found, so a cursor move [the slice](#the-slice) makes, a change of focus, a table taken and an edit made in another window count none.

While a `/` or `?` line holds the window, a refit that the line's `CmdlineChanged` or a `SafeState` runs counts an act when its range's lines differ from those of the window's last frame ([The landing range](page-search.md#the-landing-range)).

The scalars `seq`, `cells`, `align` and `to` are the window's running counts of the [remapped scroll commands](#the-page-commands), and `click` and `click_top` its count of [clicks](#clicks) on the page's rendered text and the `top` the last one gave.

The scalar `cut` is whether the window's end cuts a line below the view's first line, which Neovim then ends with `@@@` in the window's last row. The refit reads it from `nvim_win_text_height` from the view's top with the window's height as `max_height`: it is set when that answers more rows than the window holds and ends on a line below the view's first.

The scalar `whole` is whether the window is shown whole for a `:` line, `search` whether a `/` or `?` line holds it and `search_row` the window row its cursor stands on then, and `land` and `land_row` are its running count of the search lines that ended and where the last one landed, as [A search command line](page-search.md#a-search-command-line) says.

The helper refits the current window on `CursorMoved`, `CursorMovedI` and `ModeChanged`, each listed window showing the buffer on `TextChanged`, `TextChangedI` and `TextChangedP`, each window `WinScrolled` names, and on `SafeState` each listed window whose grid changed size since its last refit, since a resize through `nvim_ui_try_resize_grid` fires no `WinScrolled`. Each of these runs before Neovim draws the change that fired it, but `SafeState`'s, so leaving a selection collapses the range in the flush that draws the mode's end.

While a `/` or `?` line holds a window, the helper also refits it at each `CmdlineChanged` of the line and each `SafeState` ([The landing range](page-search.md#the-landing-range)).

A refit that `CursorMoved`, `CursorMovedI`, `ModeChanged`, `TextChanged`, `TextChangedI`, `TextChangedP` or `WinScrolled` runs, or a `/` or `?` line's `CmdlineChanged` or `SafeState`, sends nothing while the window's grid size, view, buffer, cursor, `changedtick`, selection's other end and the search line that holds it are those its last refit left, since it would repeat that refit's notification, as when that refit's own pin fires `WinScrolled` or one key fires several of these events.

It also refits every listed window after each `wolf_windows` report, each one showing a buffer that [`wolf_set_unit_table`](#the-unit-marks) takes a table for, the window [`wolf_set_window_cursor`](init-lua-helpers.md#wolf_set_window_cursorwin-line-col-top_line) moves, the window [`wolf_show_slice`](#the-slice) moves, and the window a remapped scroll command runs in. Those refits, and `SafeState`'s, end with `nvim__redraw` flushing a refitted window, since a notification sent with nothing to redraw is followed by no `flush`, and core publishes a frame only at one.

## The frame

Core keeps each `wolf_refit` as its window's frame ([Output: render state](architecture.md#output-render-state-core--front-end)). A frame names by `body_version` the newest body at its tick, whose table numbers its lines, which core holds while a frame names it. A page shows a frame with the body it names, so a buffer that a preview and an `in_place` window both show has two bodies while a frame names an older one.

A frame's `skipcol` and `cut` say which of the window's rows Neovim marks, which its [presentation](edit-in-place-page.md#the-presentation) leaves without runs.

`:WolfPreview` then `:WolfEdit` brings the page a body of a newer version than the one before. The report that shows the window back on its buffer comes before core lists the window in place again, so no page shows the buffer in between and its body goes. So the frame after the round trip, and the view the page answers then, name a newer body than the one before.

## Presenting frames

The page logic that presents a frame is core's `ACTIVE_RANGE_SCRIPT`, and what it draws of the frame is built by [`markdown::presentation::build`](../crates/wolf-core/src/markdown/presentation.rs), each as [Active range](edit-in-place-page.md#active-range) specifies.

The page of an `in_place` window takes the body its window's frame names, and the frame chooses its active range. Each front-end presents the frame of each such window whose page it shows with `present()`, and again whenever the presentation changes, so the slot holds the frame's rows and is as tall as they are. It reads the presentation, the body the frame names and the window's [match string](page-search.md#what-core-answers) in one snapshot read, which macOS makes through wolf-ffi's `in_place_frame`.

A presentation says the user acted when its frame's `act` differs from that of the presentation the page drew before, and `present()` follows the cursor only then ([Page rules](edit-in-place-page.md#page-rules)). A presentation handed to the page may be drawn later than it was handed, or never when a later one takes its place ([Page rules](edit-in-place-page.md#page-rules)).

Before the window's first frame its page takes each body pushed for its buffer by the page logic's [`swap()`](edit-in-place-page.md#active-range) with no version, with nothing active. Once it has a frame, the front-end brings no body into the page but one a frame names: when the page shows another body, one script brings the named body in and presents, in one JavaScript task.

That script hands the page core's [patch](edit-in-place-page.md#the-patch) from the body the front-end keeps for the page, when it keeps one and core answers one, and otherwise swaps the named body in with its version. A patch the page refuses changes nothing, and the front-end then swaps the named body in and presents in a second script, unless a full load of the page is in flight by then, whose finish presents the frame. The body it keeps is the one it last swapped in with its version or patched the page to, so it keeps none after a full load.

It hands the page's [`paint()`](page-projection.md#painting) the match string when core answers one that differs from the string it last handed that page, in the script that patches or swaps a body in when one runs, so a new body's ranges are painted in its task. It reads nothing in the string, and hands a preview's page its own window's string as [A preview's page](preview-navigation.md#a-previews-page) says.

Each front-end deactivates the range and clears the painted ranges, with `paint('')` in the same script, when its pane stops showing the page, so a preview's page has no active range and paints only its own window's matches, and that page scrolls only as [Page rules](edit-in-place-page.md#page-rules) says, following its scratch's cursor as [The cursor and the page](preview-navigation.md#the-cursor-and-the-page) says.

What a front-end records of a page, the presentation and the match string it handed it, the body it keeps for it and its asks of the page's view with the view it last forwarded, it drops when the page's kind changes and when a full load replaces the page, so it hands a page that comes back both strings again and forwards its view again.

Neither front-end presents a page whose full load is in flight, whether that load is the page's first, the one a change of its pane's theme takes ([Loading a page](preview.md#loading-a-page)) or any other, and the last load's finish presents the frame on the body that load brought. A body pushed during the load reaches the page once the last load finishes.

## The slice

When the active range is taller than the window, the window shows the slice of it that covers the page's viewport. The page's `view()` ([The view](edit-in-place-page.md#the-view)) answers where the page is scrolled, and a front-end forwards that string unread as `InputEvent::PageView { win, view }` on the input channel, so it is ordered with the input around it and reaches a session server as an operation. The input pump fuses a run of queued views of one window into the last.

A front-end asks the page of an `in_place` window for its view when the page has scrolled, after each `present()`, and each time it takes the page's answer for [the pane's grid](#the-panes-grid), asked or posted at a `wolfgrid`, and sends Neovim no resize, since core can read a view sent with a resize against the grid from before it.

A front-end asks a preview's page as [The view](preview-navigation.md#the-view) says, and nothing of a page whose full load is in flight, keeps at most one ask of a page out, and once that one is answered asks again when it would have asked meanwhile. It forwards no `null` answer, and none equal to the last it forwarded.

When the pump reaches a view, it reads the window's frame and grid from the published snapshot, with [`markdown::slice::request`](../crates/wolf-core/src/markdown/slice.rs). It asks nothing for a view that does not name the frame's body version and table lines, or whose covered rows the page already paints: those from the anchor to the window's last row, less the rows Neovim marks: the window's first row while the frame's `skipcol` is above `0`, and its last while range rows lie below it and the frame's `cut` is set. A range that fits the window paints every row, so it is never asked.

The viewport covers the range rows from `floor(top)` to `ceil(top + height) - 1`, and covers whole those from `ceil(top)` to `floor(top + height) - 1`, each clamped into the range. Core asks for the anchor that puts the covered rows in the middle of the window's rows, the spare rows split with the smaller half above, clamped so the window never starts above the range's first row nor ends below its last.

`_G.wolf_show_slice(win, tick, table_first, table_last, anchor, low, high)` does nothing for a window [`wolf_set_in_place`](#which-windows-edit-in-place) does not list, for one a [search line](page-search.md#a-search-command-line) holds, and for one whose active range is not the one the frame named, since keys queued ahead of the view can move the cursor first.

Otherwise it moves the cursor by the least screen rows onto a range row from `low` to `high`, the rows the viewport covers whole, so it never leaves the range. It then sets the window's `topline` and `skipcol` so its first row shows range row `anchor`, and refits and flushes.

In a selection the cursor is one of its ends, so a move would change what is selected and the range with it: there the helper moves no cursor, and does nothing when the cursor's row is not among `low` to `high`. The page then draws a selection taller than the window only around the window's view, and leaves the slot's other rows empty.

The frame that follows reports where the view landed, as when Neovim drops `skipcol` to `0` with the cursor on the first cell of a view that starts inside a wrapped line, and the page draws its rows there.

## Vim's scroll commands

Neovim's own scroll commands act on the window, whose top line is pinned to the active range and not to the page's viewport. So in a window the refit reports, one that [`wolf_set_in_place`](#which-windows-edit-in-place) lists whose buffer took a [unit table](#the-unit-marks), `init.lua` remaps them against the page's viewport:

| Commands                                                  | Meaning here                                            | Can change the active range |
| --------------------------------------------------------- | ------------------------------------------------------- | --------------------------- |
| `Ctrl-E`, `Ctrl-Y`, `zt`, `zz`, `zb`, `z<CR>`, `z.`, `z-` | scroll the page                                         | no                          |
| `Ctrl-D`, `Ctrl-U`, `Ctrl-F`, `Ctrl-B`                    | move the cursor by a viewport-sized step                | yes                         |
| `H`, `M`, `L`                                             | move the cursor to the viewport's top, middle or bottom | yes                         |

Each is mapped in Normal and Visual mode, where a cursor move extends the selection, and `H`, `M` and `L` in Operator-pending mode too, where each is a linewise motion. Insert mode keeps Neovim's own keys. The mappings are global and decide by the current window when the key is typed, since Neovim maps a key globally or for a buffer, and one buffer can show in place in one window and plain in another. In any other window, and for a key that needs a view while none is held, each key is Neovim's own, with the count typed.

`init.lua` defines them as it loads, before `init_user.lua`, so a user's own mapping of one of these keys replaces Wolf's in every window.

### The page commands

Neovim keeps four running counts for each listed window, which every [refit](#the-refit) reports after `act`: `seq`, the remapped scroll commands typed in the window; `cells`, the cells the scroll commands typed since the last alignment scroll the page by, down positive; `align`, the `seq` of the last `zt`, `zz`, `zb`, `z<CR>`, `z.` or `z-`, `0` before any; and `to`, that alignment's `"top"`, `"middle"` or `"bottom"`, `""` before any.

They run rather than name one command, because a front-end can skip a presentation, and several keys can reach one flush, as `jj<C-e>` does ([measurement](../notes/runtime-nvim-decisions-scroll-commands.md#how-the-keys-are-built)). Core carries them in the frame and its [presentation](edit-in-place-page.md#the-presentation), and the page runs each command once ([Page rules](edit-in-place-page.md#page-rules)). Each remapped scroll command refits its window and flushes it, so a key that changes nothing on screen still reaches a frame.

`Ctrl-E` and `Ctrl-Y` move `cells` by their count, one without, down and up, and move no cursor. `zt`, `zz` and `zb` name the top, the middle and the bottom, and set `cells` to `0`; with a count they first move the cursor to line `count`, clamped, keeping its column. `z<CR>`, `z.` and `z-` do as `zt`, `zz` and `zb` do and end on the line's first non-blank.

### What Neovim holds of the viewport

`_G.wolf_set_page_view(win, tick, view)` holds `view`, the page's [view](edit-in-place-page.md#the-view) as the string it answered, for window `win`, with `tick` the frame's tick, replacing the view it held. It ignores a window the list does not hold and a view that does not decode to an object with a non-empty `shows`, and Neovim drops a window's view and counts when the window leaves the list. A view held for another buffer than the window shows counts as none.

When the input pump reaches a view that names its window's frame, by body version and table lines, core calls it with the frame's tick before it asks for [the slice](#the-slice), so a key queued after the view reads it.

An entry of `shows` names a buffer line. `{line: f}` names the first line, as the buffer stands, of the unit whose table first line is `f` when the buffer's marks came from the table at the view's tick, and otherwise `f`, clamped to the buffer, so a line the page names lands on its text after an edit the body has not caught up with.

`{row: r}` names the line whose screen rows in the window hold row `r` of the range the view's frame names, that range's lines taken through the marks, or as the table gave them when the marks came from another table, and at most its last line. `null` names line 1 when no entry before it is non-null, and the buffer's last line otherwise.

### `H`, `M` and `L`

They pick among the viewport's rows, the middle third of `shows`, those whose entry is not `null`, in order. `{count}H` takes the count-th from the top, one without a count, `{count}L` the count-th from the bottom, and `M` the middle one, index `floor((k - 1) / 2)` of `k`, Vim's rule for the used lines, each clamped into the list. The cursor goes to the first non-blank of that row's line, and with no such row the key is Neovim's own. They add no jump.

### `Ctrl-D`, `Ctrl-U`, `Ctrl-F` and `Ctrl-B`

The step is `floor(n / 2)` rows for `Ctrl-D` and `Ctrl-U`, and `max(n - 2, 1)` for `Ctrl-F` and `Ctrl-B`, with `n` the viewport's rows, Vim's half window and window less two. None takes a count.

The cursor's row is the first entry of `shows` naming the cursor's place: `{row: R}` when the view's frame is the cursor's active range, by tick and table lines, with `R` the cursor's range row, and otherwise the first `{line: f}` whose `f` is the table first line of the cursor's unit. It is clamped into the viewport's rows. When no entry names the place, it is the viewport's first row if the cursor's line is above that row's line, and its last row otherwise.

The target is that row plus or minus the step. A target below the last entry naming a range row moves down by the view's `grown`, rounded, and stays below that entry: the retarget renders the range left, so the unit entered stands at the cursor's row once the page has scrolled by the step. The target is clamped into `shows`, the cursor moves to its line keeping its column, and `cells` moves by the signed step.

At the document's end the target falls on `null` rows, so the cursor goes on to the buffer's last line and stays there while the page stops scrolling, as Neovim's own `Ctrl-D` does.

### When the view lags

Neovim holds the page's last answer, which comes back only once a present or a scroll has run in the page. So a key typed after a scroll command and before that answer, as in one typed run or a macro, reads the view from before the scroll: `dH` then deletes to the line that stood at the viewport's top before it.

## The pane's grid

While an edit pane that edits in place shows its page, its grid is sized in the page's cells, the columns and rows `metrics()` answers ([The cell](edit-in-place-page.md#the-cell)), so a raw line wraps at the right edge of the active range's slot, and it is sized in the native cells again once the pane shows its plain grid. The cell and the columns are the active range's in the page's theme, so they change as the cursor moves to a block of another size or indent, a `/` or `?` line's landing range included.

A front-end takes the page's answer after each full load and each change of the page's size or root style. It learns that the columns changed from the page's `wolfgrid` event, which `present()` sends on `window` when the columns that fit its slot differ from those `metrics()` last answered, so nothing is asked of the page while they stand. It resizes the grid only when the answer differs from the size it last sent.

## Clicks

A front-end forwards what the page's [`hit(x, y)`](edit-in-place-page.md#what-is-under-a-point) answers at the pointer for each press, drag and release of the primary button over the page of an `in_place` window, unread, as `InputEvent::PageMouse { win, hit, button, action, clicks, ctrl, shift, alt }` on the input channel. So it is ordered with the keys around it and reaches a session server as input ([The driver](sessions.md#the-driver)).

A drag is a move with the button held after the press, to a point other than that of the last press, drag or release that the front-end's script in the page posted, and `clicks` is the front-end's count of the press's clicks.

It keeps one ask of a page's `hit()` out at a time, and each event that comes meanwhile waits for it, in order, a drag in the place of a drag that waits last, since `hit()` on rendered text takes longer the longer the page ([measurement](../notes/edit-in-place-measurements.md#clicks)), and a key typed while an ask is out reaches Neovim before the event asked about. It forwards no press, drag or release from a preview's page. A press on the pane outside its page, as on its statusbar strip, only focuses the pane, since Neovim would place the cursor at a cell of the grid the page hides.

The input pump reads each against the published snapshot when it reaches it. It holds one gesture from a press of the left button to its release, whose press decides what the gesture does. Any other button does nothing, since a right press, with `mousemodel` at Neovim's `popup_setpos`, opens a menu that waits on a key ([measurement](../notes/edit-in-place-measurements.md#clicks)).

- A press on a cell, whose answer names the window's frame by body version and table lines, goes to Neovim through `nvim_input_mouse` on the window's grid at that cell, with Neovim's click count, `2` to `4`, for `clicks` above `1`. Each drag on a cell of that grid and the release go there too, a release off the cells at the last cell sent, so a press places the cursor, a drag selects and a double click selects a word, as in a plain grid.
- A press on rendered text, whose answer names the body the window's frame names, makes a click of a release with no drag since. A drag that starts there is the page's own text selection and moves no cursor.
- A press on a link with Alt held, which is Option on macOS, is one on rendered text, and one without does nothing, since the front-end follows the link. A front-end follows no link clicked with Alt held.
- A press whose answer is `null` or does not parse, or names a frame or body the window does not show, starts a gesture that does nothing.

A click moves the window's cursor to the source position the [projection](page-projection.md#mapping) maps the press's unit and offset to, as a range's start, through `_G.wolf_page_click(win, tick, unit_first, line, col, top)`. `tick` is the body's, `unit_first` the unit's first line in the body's table and `top` the press's.

The helper does nothing for a window [`wolf_set_in_place`](#which-windows-edit-in-place) does not list. When the buffer's marks came from the table at `tick`, it takes `line` as far below the first line, as the buffer stands, of the unit whose table first line is `unit_first` as `line` is below `unit_first`, and at most that unit's last line; otherwise it takes `line` clamped to the buffer. So a click lands in the text the page showed after an edit the body has not caught up with, as nearly as the marks allow.

It then makes the window current, ends a selection as Neovim's own click does, moves the cursor to that line and byte column, raises the window's count of clicks with `top`, and [refits](#the-refit) and flushes the window, a refit that counts no act. The refit reports the count and `top` as `click` and `click_top`, which the frame and its [presentation](edit-in-place-page.md#the-presentation) carry, and the page scrolls once for each, as [Page rules](edit-in-place-page.md#page-rules) says.

# Edit in place

This spec owns what passes between [`runtime/nvim/init.lua`](../runtime/nvim/init.lua), core and a front-end for a window of an edit pane that edits in place: which windows those are, the unit marks and their lookup, the refit and the frame it reports, how a front-end presents frames and sizes the pane's grid, the slice of a tall range a page's view asks for, Vim's scroll commands remapped against the page's viewport, the search matches its page paints with the tentative match while a search is typed, and its clicks. A difference between this file and the code is a bug in one of the two.

It links what it does not own. Which mode a pane takes, and the Toggle Edit in Place command, are in [Edit in place](pane-model.md#edit-in-place). The page itself, its slot, rows, cell, page rules and projection, is in [Edit-in-place page](edit-in-place-page.md), and its unit tags in [Unit tags](markdown-stylesheet.md#unit-tags). The snapshot fields of an `in_place` window are in [Preview](preview.md), and [the `init.lua` contract](init-lua-contract.md) lists every `_G.wolf_*` helper.

## Which windows edit in place

`_G.wolf_set_in_place(wins)` records `wins`, a list of window handles, as the windows of the panes that edit in place ([Edit in place](pane-model.md#edit-in-place)), replacing the list it held, then re-emits `wolf_windows`.

The list decides what [`wolf_windows`](init-lua-contract.md#wolf_setup_window_trackingchan) reports as `in_place`, which buffers [the Markdown notifications](init-lua-contract.md#when-wolf_markdown_dirty-and-wolf_markdown_cursor-are-sent) are sent for, which hold [unit marks](#the-unit-marks) and send their [search matches](#search-matches), and which windows [the refit](#the-refit) pins to their active range.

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

The window's active range is every unit whose mark covers its cursor's line, widened to that line when the lookup falls back on a unit that does not cover it. In Visual, Visual Line, Visual Block and Select mode, which only the current window is in, it also takes the units of the selection's other end, `line("v")`, found the same way, and every line between the two ends, so a window that is not current keeps its own cursor's range. Either way the range is one range of whole lines.

`nvim_win_text_height` gives the range's rows in the window. The window holds them between refits and measures again only what changed, the lines the range gains or loses, or the whole range once the buffer's text or the window's text width changes or an option is set, so a fold or a virtual line made with no edit can be missing from them until then. When the rows fit the window's height, the view's top line is the range's first line with no `skipcol`; otherwise Neovim's own view stands, but never starts above that line.

A refit then notifies **`wolf_refit`** with flat scalars `(win, buf, tick, table_first, table_last, first_line, last_line, rows, top_line, skipcol, anchor, act, seq, cells, align, to, click, click_top, cut)`, every line 1-based: the tick of the table the range's marks came from, the range's first and last line in that table, which [Unit tags](markdown-stylesheet.md#unit-tags) name, and as the buffer stands, its rows, the view's `winsaveview()` `topline` and `skipcol`, and `anchor`, the count of the range's rows above the window's first row, `0` while the view is pinned.

The scalar `act` is how many times a refit of the window has found the user acting in it. A refit counts an act when `CursorMoved`, `CursorMovedI`, `ModeChanged` or a [remapped scroll command](#vims-scroll-commands) ran it, or `TextChanged`, `TextChangedI` or `TextChangedP` ran it for the current window, and the window's buffer, cursor or `changedtick` differ from what its previous refit found. Every refit records what it found, so a cursor move [the slice](#the-slice) makes, a change of focus, a table taken and an edit made in another window count none.

The scalars `seq`, `cells`, `align` and `to` are the window's running counts of the [remapped scroll commands](#the-page-commands), and `click` and `click_top` its count of [clicks](#clicks) on the page's rendered text and the `top` the last one gave.

The scalar `cut` is whether the window's end cuts a line below the view's first line, which Neovim then ends with `@@@` in the window's last row. The refit reads it from `nvim_win_text_height` from the view's top with the window's height as `max_height`: it is set when that answers more rows than the window holds and ends on a line below the view's first.

The helper refits the current window on `CursorMoved`, `CursorMovedI` and `ModeChanged`, each listed window showing the buffer on `TextChanged`, `TextChangedI` and `TextChangedP`, each window `WinScrolled` names, and on `SafeState` each listed window whose grid changed size since its last refit, since a resize through `nvim_ui_try_resize_grid` fires no `WinScrolled`. Each of these runs before Neovim draws the change that fired it, but `SafeState`'s, so leaving a selection collapses the range in the flush that draws the mode's end.

A refit that `CursorMoved`, `CursorMovedI`, `ModeChanged`, `TextChanged`, `TextChangedI`, `TextChangedP` or `WinScrolled` runs sends nothing while the window's grid size, view, buffer, cursor, `changedtick` and selection's other end are those its last refit left, since it would repeat that refit's notification, as when that refit's own pin fires `WinScrolled` or one key fires several of these events.

It also refits every listed window after each `wolf_windows` report, each one showing a buffer that [`wolf_set_unit_table`](#the-unit-marks) takes a table for, the window [`wolf_set_window_cursor`](init-lua-contract.md#wolf_set_window_cursorwin-line-col-top_line) moves, the window [`wolf_show_slice`](#the-slice) moves, and the window a remapped scroll command runs in. Those refits, and `SafeState`'s, end with `nvim__redraw` flushing a refitted window, since a notification sent with nothing to redraw is followed by no `flush`, and core publishes a frame only at one.

## The frame

Core keeps each `wolf_refit` as its window's frame ([Output: render state](architecture.md#output-render-state-core--front-end)). A frame names by `body_version` the newest body at its tick, whose table numbers its lines, which core holds while a frame names it. A page shows a frame with the body it names, so a buffer that a preview and an `in_place` window both show has two bodies while a frame names an older one.

A frame's `skipcol` and `cut` say which of the window's rows Neovim marks, which its [presentation](edit-in-place-page.md#the-presentation) leaves without runs.

`:WolfPreview` then `:WolfEdit` brings the page a body of a newer version than the one before. The report that shows the window back on its buffer comes before core lists the window in place again, so no page shows the buffer in between and its body goes. So the frame after the round trip, and the view the page answers then, name a newer body than the one before.

## Presenting frames

The page logic that presents a frame is core's `ACTIVE_RANGE_SCRIPT`, and what it draws of the frame is built by [`markdown::presentation::build`](../crates/wolf-core/src/markdown/presentation.rs), each as [Active range](edit-in-place-page.md#active-range) specifies.

The page of an `in_place` window takes the body its window's frame names, and the frame chooses its active range. Each front-end presents the frame of each such window whose page it shows with `present()`, and again whenever the presentation changes, so the slot holds the frame's rows and is as tall as they are. It reads the presentation, the body the frame names and the window's [match string](#what-core-answers) in one snapshot read, which macOS makes through wolf-ffi's `in_place_frame`.

A presentation says the user acted when its frame's `act` differs from that of the presentation the page drew before, and `present()` follows the cursor only then ([Page rules](edit-in-place-page.md#page-rules)).

Before the window's first frame its page joins `preview_bodies` as a preview's does ([Loading a page](preview.md#loading-a-page)), with nothing active. Once it has a frame, the front-end swaps no body into the page but one a frame names: when the page shows another body, one script swaps the named body in and presents, in one JavaScript task.

It hands the page's [`paint()`](edit-in-place-page.md#painting) the match string when core answers one that differs from the string it last handed that page, in the script that swaps a body in when one runs, so a swapped body's ranges are painted in its task. It reads nothing in the string, and hands a preview's page none.

Each front-end deactivates the range and clears the painted ranges, with `paint('')` in the same script, when its pane stops showing the page, so a preview's page never has either, and the page scrolls only as [Page rules](edit-in-place-page.md#page-rules) says, following no cursor.

What a front-end records of a page, the presentation and the match string it handed it and its asks of the page's view with the view it last forwarded, it drops when the page's kind changes and when a full load replaces the page, so it hands a page that comes back both strings again and forwards its view again.

## The slice

When the active range is taller than the window, the window shows the slice of it that covers the page's viewport. The page's `view()` ([The view](edit-in-place-page.md#the-view)) answers where the page is scrolled, and a front-end forwards that string unread as `InputEvent::PageView { win, view }` on the input channel, so it is ordered with the input around it and reaches a session server as an operation. The input pump fuses a run of queued views of one window into the last.

A front-end asks the page of an `in_place` window for its view when the page has scrolled, after each `present()`, and each time it takes the page's answer for [the pane's grid](#the-panes-grid) and sends Neovim no resize, since core can read a view sent with a resize against the grid from before it. It asks nothing of a preview's page or of a page whose full load is in flight, keeps at most one ask of a page out, and once that one is answered asks again when it would have asked meanwhile. It forwards no `null` answer, and none equal to the last it forwarded.

When the pump reaches a view, it reads the window's frame and grid from the published snapshot, with [`markdown::slice::request`](../crates/wolf-core/src/markdown/slice.rs). It asks nothing for a view that does not name the frame's body version and table lines, or whose covered rows the page already paints: those from the anchor to the window's last row, less the rows Neovim marks: the window's first row while the frame's `skipcol` is above `0`, and its last while range rows lie below it and the frame's `cut` is set. A range that fits the window paints every row, so it is never asked.

The viewport covers the range rows from `floor(top)` to `ceil(top + height) - 1`, and covers whole those from `ceil(top)` to `floor(top + height) - 1`, each clamped into the range. Core asks for the anchor that puts the covered rows in the middle of the window's rows, the spare rows split with the smaller half above, clamped so the window never starts above the range's first row nor ends below its last.

`_G.wolf_show_slice(win, tick, table_first, table_last, anchor, low, high)` does nothing for a window [`wolf_set_in_place`](#which-windows-edit-in-place) does not list, or whose active range is not the one the frame named, since keys queued ahead of the view can move the cursor first. Otherwise it moves the cursor by the least screen rows onto a range row from `low` to `high`, the rows the viewport covers whole, so it never leaves the range. It then sets the window's `topline` and `skipcol` so its first row shows range row `anchor`, and refits and flushes.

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

While an edit pane that edits in place shows its page, its grid is sized in the page's cells, the columns and rows `metrics()` answers ([The cell](edit-in-place-page.md#the-cell)), so a raw line wraps at the page's content column, and it is sized in the native cells again once the pane shows its plain grid.

## Search matches

For each buffer that a window [`wolf_set_in_place`](#which-windows-edit-in-place) lists shows, named and with the `filetype` `markdown`, as the last window scan of [`wolf_setup_window_tracking`](init-lua-contract.md#wolf_setup_window_trackingchan) found them, `init.lua` notifies **`wolf_search_matches`** with `(buf, tick, matches)`: the buffer's `changedtick` and the matches of the last search pattern, `@/`, as one flat list of a 1-based line, a 0-based byte offset and a byte length for each match. It sends no other buffer's.

The list holds the matches Neovim highlights while `'hlsearch'` is on and `v:hlsearch` is `1`, and is empty otherwise, as after `:nohlsearch` until `n` or a new search. `matchbufline()` finds them, each within one line, and applies `'ignorecase'`. `init.lua` adds `'smartcase'`, which `matchbufline()` leaves out: while both options are on, a pattern that holds an upper-case letter, as Neovim's own test reads it, matches with case.

Two differences from Neovim's own highlight remain: the list reads every pattern with `'magic'` on, and after `*`, `#`, `g*` or `g#` it applies `'smartcase'`, which Neovim's highlight then leaves out.

A match of no text is left out, so a pattern that matches only the empty string, such as `\zs`, sends an empty list, and so does one that does not compile, whose error the user never sees.

A list holds at most `MATCH_LIMIT` matches, a constant of `init.lua`, those of no text counted before they are left out: those on the lines nearest the cursor's line, the current window's when it shows the buffer and otherwise the first listed window's that does, so that one send stays short ([measurement](../notes/edit-in-place-measurements-search.md#search-matches)).

### When the matches are sent

`init.lua` checks each such buffer on `SafeState`, which Neovim triggers after each of `/`, `?`, `*`, `#`, `n`, `:let @/`, `:nohlsearch`, an option set and an edit, and in Insert mode after each typed key ([measurement](../notes/edit-in-place-measurements-search.md#search-matches)).

It sends a buffer's list when what the list is found from differs from what it was found from at the last send: while Neovim highlights matches, the pattern, `'ignorecase'`, `'smartcase'` and the `changedtick`, and while it highlights none, only that, so an edit then sends nothing.

A cursor move changes none of these, so it sends nothing, and a list cut at `MATCH_LIMIT` stays as it was found. A buffer the window scan drops forgets its last send, so it sends again when it comes back, and so does one whose [held search command line](#the-tentative-match) closes by `<CR>`.

### What core answers

Core keeps each buffer's latest list, its matches in buffer order, with its tick and the [tentative match](#the-tentative-match) it carries as `Snapshot.search_matches`, keyed by buffer, for a buffer an `in_place` entry shows, and drops it with the buffer's last such entry. A session client folds the notification as its server does.

For a window with a [frame](#the-frame), [`projection::search_paint`](../crates/wolf-core/src/markdown/projection.rs) answers the string the page's [`paint()`](edit-in-place-page.md#painting) takes: its buffer's matches, mapped through the projection of the body the frame names, in the set `wolf-search`. It maps them only against a body rendered at their own tick, so a highlight never lands on text an edit has moved: while that body is at another tick it answers none, and the page keeps the string it was given before. A window with no frame has none.

A buffer with no match, and no current one, answers the body's string with no range at any tick, so `:nohlsearch` clears the page at once. The string depends on nothing but the matches and that body, so a cursor move leaves it as it was. Without a tentative match it holds no current match, since the match under the cursor lies in the active range, whose rows draw Neovim's own `CurSearch`, and [What the page is told](#what-the-page-is-told) says what one adds.

## The tentative match

While a search pattern is typed in a window that shows its page, the page shows the match the search would land on. Neovim's own `'incsearch'` would move the window's view to that match with no refit, so the window would show lines from outside its active range ([measurement](../notes/edit-in-place-measurements-search.md#the-view-during-incremental-search)).

### The held options

A `/`, `?` or `:` command line entered from a window that shows its page, one that [`wolf_set_in_place`](#which-windows-edit-in-place) lists whose buffer took a [unit table](#the-unit-marks), holds the global `'incsearch'` and `'inccommand'` off until it closes, by `<CR>`, `<Esc>` or any other way. It then gives each the value it had when the line opened, before the line runs, so a `:set` typed in the line sets the user's value. A command line entered from any other window, or opened inside the held one, as by `<C-r>=`, changes neither.

A `:` line holds both, since with `'incsearch'` on `:%s/pat` moves the window's view to the first match, and `'inccommand'` draws the substitution's preview in the window's rows. Each is set with `:noautocmd`, so no `OptionSet` fires and no window measures its range's rows again for them.

### While the pattern is typed

On each change of a held `/` or `?` line, at once ([cost](../notes/edit-in-place-measurements-search.md#what-one-send-costs)), `init.lua` notifies `wolf_search_matches` for the window's buffer with the matches of the pattern typed so far and their tentative match, as `(buf, tick, matches, win, seq, to, current, row)`. `win` is the window, `seq` a count that rises with every such send, `to` `"match"`, `current` the current match as a line, a byte offset and a byte length, or empty for none, and `row` its row in the window's active range, or `-1`.

The pattern is the line up to the first terminator, the line's `/` or `?`, that no backslash escapes, so `/alp/e` searches for `alp` and `/a\/b` for `a/b`, and in a `?` line an escaped `?` stands for itself, as Neovim reads it. A terminator inside a `[]` collection ends the pattern too, where Neovim's own search reads on. An empty pattern, and one that `matchbufline()` raises on, such as `\(`, finds no match and shows no error.

`matches` holds the pattern's matches as [Search matches](#search-matches) finds a list, at most `MATCH_LIMIT` nearest the cursor's line when the line opened, while `'hlsearch'` is on, whatever `v:hlsearch` reads, and none while it is off, as Neovim's own incremental search highlights them.

The current match is the first that starts after the cursor's position when the line opened for `/`, and the last that starts before it for `?`, among the non-empty matches `matchbufline()` finds. With none there, it is the buffer's first for `/` and its last for `?` while `'wrapscan'` is on, and none while it is off. Once `'cpoptions'` lacks its default `c`, Neovim's own search can land elsewhere: from column 0 of a line `aaa`, `/aa` lands at column 1, where the current match is at column 0 ([measurement](../notes/edit-in-place-measurements-search.md#overlapping-matches)).

When the current match's line lies in the window's active range, `row` counts the range's rows above the one that holds its first byte, and `init.lua` adds a window-local match of it in `CurSearch` and flushes the window, so the range's rows draw it. No refit runs, so the cursor, the active range and the frame stay as they were, but for [the slice](#the-slice) of a range taller than the window, which keeps the range.

### When the line closes

The window-local match goes, and the cursor goes back to where it stood when the line opened, before the line runs. The slice of a range taller than the window moves the cursor, since in Command-line mode a redraw takes a window's view back to its cursor ([measurement](../notes/edit-in-place-measurements-search.md#the-view-during-incremental-search)), so `<CR>` searches from where the line opened.

After `<Esc>`, or any other way out that abandons the line, `init.lua` sends the buffer's own matches as Search matches finds them, with the tentative match `to` `"back"`, a new `seq` and no current match. After `<CR>` it sends nothing, and the next `SafeState` sends the buffer's own matches with no tentative match. A line that sent no tentative match sends nothing as it closes.

### What the page is told

Core keeps a send's tentative match with the buffer's matches. For the window it names, [`projection::search_paint`](../crates/wolf-core/src/markdown/projection.rs) adds the current match in the set `wolf-cur-search`, after `wolf-search`, and the scroll command `{seq, to, row}`, `row` `null` for none, which the page's [`paint()`](edit-in-place-page.md#painting) runs once. Any other window that shows the buffer is answered its matches alone. A current match is mapped only against a body at its tick, as a list that holds a match is.

A string with a new `seq` differs from the one before, so a front-end hands it to the page as it hands any string that changes, and does nothing else for a tentative match.

## Clicks

A front-end forwards what the page's [`hit(x, y)`](edit-in-place-page.md#what-is-under-a-point) answers at the pointer for each press, drag and release of the primary button over the page of an `in_place` window, unread, as `InputEvent::PageMouse { win, hit, button, action, clicks, ctrl, shift, alt }` on the input channel. So it is ordered with the keys around it and reaches a session server as input ([The driver](sessions.md#the-driver)).

A drag is a move with the button held after the press, to a point other than that of the last press, drag or release that the front-end's script in the page posted, and `clicks` is the front-end's count of the press's clicks.

It keeps one ask of a page's `hit()` out at a time, and each event that comes meanwhile waits for it, in order, a drag in the place of a drag that waits last, since `hit()` on rendered text takes longer the longer the page ([measurement](../notes/edit-in-place-measurements.md#clicks)), and a key typed while an ask is out reaches Neovim before the event asked about. It forwards nothing from a preview's page. A press on the pane outside its page, as on its statusbar strip, only focuses the pane, since Neovim would place the cursor at a cell of the grid the page hides.

The input pump reads each against the published snapshot when it reaches it. It holds one gesture from a press of the left button to its release, whose press decides what the gesture does. Any other button does nothing, since a right press, with `mousemodel` at Neovim's `popup_setpos`, opens a menu that waits on a key ([measurement](../notes/edit-in-place-measurements.md#clicks)).

- A press on a cell, whose answer names the window's frame by body version and table lines, goes to Neovim through `nvim_input_mouse` on the window's grid at that cell, with Neovim's click count, `2` to `4`, for `clicks` above `1`. Each drag on a cell of that grid and the release go there too, a release off the cells at the last cell sent, so a press places the cursor, a drag selects and a double click selects a word, as in a plain grid.
- A press on rendered text, whose answer names the body the window's frame names, makes a click of a release with no drag since. A drag that starts there is the page's own text selection and moves no cursor.
- A press on a link with Alt held, which is Option on macOS, is one on rendered text, and one without does nothing, since the front-end follows the link. A front-end follows no link clicked with Alt held.
- A press whose answer is `null` or does not parse, or names a frame or body the window does not show, starts a gesture that does nothing.

A click moves the window's cursor to the source position the [projection](edit-in-place-page.md#mapping) maps the press's unit and offset to, as a range's start, through `_G.wolf_page_click(win, tick, unit_first, line, col, top)`. `tick` is the body's, `unit_first` the unit's first line in the body's table and `top` the press's.

The helper does nothing for a window [`wolf_set_in_place`](#which-windows-edit-in-place) does not list. When the buffer's marks came from the table at `tick`, it takes `line` as far below the first line, as the buffer stands, of the unit whose table first line is `unit_first` as `line` is below `unit_first`, and at most that unit's last line; otherwise it takes `line` clamped to the buffer. So a click lands in the text the page showed after an edit the body has not caught up with, as nearly as the marks allow.

It then makes the window current, ends a selection as Neovim's own click does, moves the cursor to that line and byte column, raises the window's count of clicks with `top`, and [refits](#the-refit) and flushes the window, a refit that counts no act. The refit reports the count and `top` as `click` and `click_top`, which the frame and its [presentation](edit-in-place-page.md#the-presentation) carry, and the page scrolls once for each, as [Page rules](edit-in-place-page.md#page-rules) says.

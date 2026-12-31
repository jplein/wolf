# runtime/nvim decisions: windows that edit in place

Last verified at commit `81580b08a835de115ca36befff675437b863839c`.

A part of [the decisions of `runtime/nvim/`](runtime-nvim-decisions.md), the rationale behind the decisions of [`runtime/nvim/README.md`](../runtime/nvim/README.md) that concern a window that edits in place: which windows those are, their unit tables, the refit and the acts it counts, the slice, the landing range of a `/` or `?` line, the window shown whole for a `:` line, and the pattern typed in a `/` or `?` line. Those of its scroll commands are in [another part](runtime-nvim-decisions-scroll-commands.md).

## In-place windows

`init.lua` cannot see the pane model, which is core's, so core tells it which windows edit in place. It lists windows because two panes on one buffer can differ in mode. A list replaced whole needs no per-window cleanup when a pane closes or flips, and a fresh Neovim starts with none. A split copies no window variable, measured on the pinned Neovim as `exists("w:foo")` reading `0` after `let w:foo = 1` and `:split`, so a window variable would have to be set anew on every split, where the list is what core already holds.

## Unit tables

A table names the lines of the text its tick names. Text past that tick has moved those lines, and the marks moved with each edit as it landed, so they describe the text better than the stale table can. Adjusting a table would mean replaying the edits since its tick onto it, work Neovim's extmarks have already done, and a replay that differed from them by one line would put a line in two units or in none. A dropped table costs only the wait for the next: a typed edit sends `wolf_markdown_dirty`, which makes core render the buffer again.

Core learns which buffers are in place only from `wolf_windows`, and forgets what it offered a buffer at the report that no longer shows it in place, so that the buffer is offered its table again when it comes back. Marks cleared at any other point, as at `WinClosed`, would leave a buffer that core believes marked with none until its next render.

## The refit

The pane's own window is the unit window, pinned to the active range, as [Which window](edit-in-place-plan.md#which-window) chose over a float and a grid resized to the range. `scrolloff` is `0` while a window is listed because a nonzero one leaves the top line above the range's first line after a jump, as that measurement found for `scrolloff=3`.

On the pinned Neovim, `:split` copies the window's local `scrolloff` into the new window, and `WinNew` fires with the new window current and `winnr('#')` the window split, so a split of a listed window takes that window's own value rather than keep `0` once it leaves the list. `:set scrolloff` clears the current window's local value where `:setglobal` leaves it, and a set made inside `OptionSet` does not fire it again. A set `wolf_set_in_place` makes from an RPC call does fire it, so the helper writes each window's value while `own_scrolloff` holds no entry for that window.

Neovim keeps a window's local options for each buffer it has shown, and `vim.wo[win][0]` writes those of the buffer the window shows at that moment. So a window that leaves the list while it shows another buffer, as Preview leaves an in-place pane's window on the preview's scratch before core sends the list, takes its own `scrolloff` back in that buffer alone. It reads `0` again when Edit brings back the buffer it was listed on, short of [Which windows edit in place](../specs/edit-in-place.md#which-windows-edit-in-place).

On Linux this probe printed `[0,"pm.md"]`, `[-1,1]` and `[0,"pm.md"]`, one to a line, and with `wolf_set_in_place({})` before `wolf_open_preview()` the window read `-1` on the scratch and on `pm.md` after:

```sh
tools/nvim-probe.sh --ui 80x24 --wolf --only '' --ex 'e pm.md' --ex 'lua _G.wolf_set_in_place({vim.api.nvim_get_current_win()})' --eval '[&l:scrolloff, expand("%:t")]' --ex 'lua _G.wolf_open_preview()' --ex 'lua _G.wolf_set_in_place({})' --eval '[&l:scrolloff, exists("b:wolf_preview_source")]' --ex 'lua _G.wolf_edit_source()' --eval '[&l:scrolloff, expand("%:t")]'
```

With a UI attached to the pinned Neovim, a notification sent from an `nvim_exec_lua` that changes nothing on screen is followed by no `flush`, nor is one after `:redraw`, `nvim__redraw({ flush = true })` or `nvim__redraw({ cursor = true, flush = true })`, while `nvim__redraw({ win = <win>, valid = true, flush = true })` sends a `win_viewport` and a `flush`. A refit from an RPC call, a report or `SafeState` therefore ends with that call, or a table taken with the view unchanged would wait for the next key. `nvim__redraw` is experimental, so a Neovim upgrade checks it again.

The refits from `CursorMoved`, `CursorMovedI`, `ModeChanged`, `TextChanged`, `TextChangedI`, `TextChangedP` and `WinScrolled` flush nothing themselves: each runs before Neovim draws the change, and with a UI attached the notification, then the change's rows, arrived in one flush for `o`, typing that wraps, `<CR>` in Insert mode, `dd`, `u`, `J`, `j`, `G`, a search and Neovim's own `<C-e>`. A resize through `nvim_ui_try_resize_grid` fires none of `WinScrolled`, `WinResized`, `VimResized` and `OptionSet`, but `SafeState` runs after it is drawn and before the flush.

An edit made while the completion menu is open fires `TextChangedP` alone. Measured with a UI client attached as core attaches, after `<C-n>` every key typed in Insert mode fired `TextChangedP` and neither of the others, so with the refit listening only to those a line that wrapped left the frame's `rows` short of the grid until `<Esc>`. With `TextChangedP` among the events, every key's refit arrived before its flush.

`ModeChanged` is among the events because a selection's ends can change with no other event: `<Esc>` in Visual mode moves no cursor and fires none of the others, so without it the range stayed on the selection until the next key. `d` and `gv` fire `ModeChanged` first, after the edit or the move, so its refit is the one that counts the act. Measured with `tools/nvim-probe.sh --ui` on a list document, each of `v`, `j`, `<Esc>`, `gv`, `d` and `o` sent one refit, and `<Esc>` and `d` each reached the collapsed range's frame in the flush that carried its `mode_change`.

An autocommand's refit sends nothing while the window stands as its last refit left it ([The refit](../specs/edit-in-place.md#the-refit)), since every key otherwise sent the same `wolf_refit` twice: the `CursorMoved` refit's pin of the top line fires `WinScrolled`, whose refit repeated it, and `d` fires `CursorMoved`, `ModeChanged` and `TextChanged` together. With the skip, each key of [Visual mode across two units](edit-in-place-measurements.md#visual-mode-across-two-units) sends one.

The refit after each `wolf_windows` report runs once the report is sent, because core takes a frame only for a window whose `in_place` entry shows the frame's buffer, and a frame sent before the report that lists the window is dropped. A line no mark covers, as one `ggO` opens above the first unit, widens the range to it: without the widening the refit reported a top line of 2 over a view of line 1.

A line opened with `O` above a unit's first line belongs to the unit above until the next table, by the gravity of [the marks](../specs/edit-in-place.md#the-unit-marks): `2GOx<Esc>` under a heading gave the heading's unit, its lines 1 to 2.

## Acts

The page follows the cursor only for a presentation that says the user acted ([Page rules](../specs/edit-in-place-page.md#page-rules)), and only the refit sees which event moved the cursor. A `CursorMoved` refit is no act on its own: measured with `tools/nvim-probe.sh --ui` on two listed windows on one buffer, a focus change sent the windows report's refits, then `wolf_markdown_cursor` and a `CursorMoved` refit of the entered window, its cursor unchanged. So an act also needs the window's buffer, cursor or `changedtick` to differ from what its previous refit recorded.

Every refit records, `refit_and_flush`'s and `WinScrolled`'s too, so the cursor the slice helper moves is recorded by the helper's own refit, and the `CursorMoved` that follows finds nothing new. Through the real helper, [The slice helper](#the-slice-helper) shows `act` holding at 1 across four slices that each moved the cursor. A `TextChanged` refit counts only for the current window, since an edit fires it for every window on the buffer, another pane's included.

Core counting the `Key`, `Paste` and `Mouse` events it sends was set aside. Core counts when it sends, so a presentation built from a snapshot published before the key's flush would carry the new count with the old cursor, and the key's own frame no new count. A session client replays the redraw fold, which cannot read the pump.

## The slice

The cursor moves first because a `gj` from outside the view scrolls the view. Measured with the probe's UI mode, `winrestview` first and `22gj` after it settled the view at top line 17, not the 20 asked; with the cursor moved first, every case settled as asked. Moved by `gj` and `gk`, the cursor keeps the mode: after `3Gi` the mode stayed `i`.

In a selection the helper moves no cursor. The cursor is an end of the selection, and the active range runs to it, so a move would change both, and scrolling never changes the active range ([Page rules](../specs/edit-in-place-page.md#page-rules)). Measured with the probe on a selection of 20,000 lines made by `ggVG`, an ask whose `low` to `high` held the cursor's row set the view in 6 ms, with the rows [held](runtime/nvim/init.lua.md#held-range-rows), and two asks away from the cursor left the cursor, the mode `V`, the view and the frame unchanged.

The `skipcol` of a view that starts inside a wrapped line is the rows into the line times the window's width less its `textoff`, whatever `linebreak` does: Neovim's own `<C-e>` twice on a wrapped line of a 40-column window gave `skipcol` 40 and then 80, and a view at `skipcol` 40 counts 1 row of that line above it, though `linebreak` ends the line's first row at column 37.

### The slice helper

This ran through `tools/nvim-probe.sh` on macOS, with Wolf's runtime, on a 40 by 12 window whose code block, lines 3 to 45, takes 49 rows, two of its lines wrapping into 4 rows each. Each `wolf_show_slice` asks for an anchor and the rows the cursor may land on: mid range, inside a wrapped line, at the end and at the start.

````sh
nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf \
  --only wolf_refit,wolf_markdown_cursor,flush \
  --ex 'edit slice.md' \
  --ex 'call setline(1, ["# Slice", "", "```text"] + map(range(1, 40), {_, n -> index([10, 25], n) >= 0 ? printf("wrap%02d ", n) . repeat("word ", 30) : printf("code %02d", n)}) + ["```", "", "end"])' \
  --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' \
  --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 2}, {3, 45}, {46, 46}})")' \
  --keys 3G \
  --ex 'lua wolf_show_slice(1000, vim.b.changedtick, 3, 45, 20, 22, 29)' --eval 'winsaveview()' \
  --ex 'lua wolf_show_slice(1000, vim.b.changedtick, 3, 45, 11, 13, 20)' --eval 'winsaveview()' \
  --ex 'lua wolf_show_slice(1000, vim.b.changedtick, 3, 45, 37, 48, 48)' --eval 'winsaveview()' \
  --ex 'lua wolf_show_slice(1000, vim.b.changedtick, 3, 45, 0, 0, 0)' --eval 'winsaveview()'
````

From the `true` that `wolf_set_unit_table` answered on, it printed this, the order of `winsaveview()`'s keys varying between runs:

```text
true
wolf_markdown_cursor [2,3,0,1000]
wolf_refit [1000,2,4,3,45,3,45,49,3,0,0,1,0,0,0,""]
flush
wolf_refit [1000,2,4,3,45,3,45,49,20,0,20,1,0,0,0,""]
flush
wolf_markdown_cursor [2,22,0,1000]
flush
{"coladd":0,"lnum":22,"curswant":0,"skipcol":0,"col":0,"leftcol":0,"topfill":0,"topline":20}
wolf_refit [1000,2,4,3,45,3,45,49,13,40,11,1,0,0,0,""]
flush
wolf_markdown_cursor [2,20,0,1000]
flush
{"coladd":0,"lnum":20,"curswant":0,"skipcol":40,"col":0,"leftcol":0,"topfill":0,"topline":13}
wolf_refit [1000,2,4,3,45,3,45,49,34,0,37,1,0,0,0,""]
flush
wolf_markdown_cursor [2,45,0,1000]
flush
{"coladd":0,"lnum":45,"curswant":0,"skipcol":0,"col":0,"leftcol":0,"topfill":0,"topline":34}
wolf_refit [1000,2,4,3,45,3,45,49,3,0,0,1,0,0,0,""]
flush
wolf_markdown_cursor [2,3,0,1000]
flush
{"coladd":0,"lnum":3,"curswant":0,"skipcol":0,"col":0,"leftcol":0,"topfill":0,"topline":3}
```

Every slice settled as asked, at anchors 20, 11, 37 and 0, with the cursor on range rows 22, 20, 48 and 0. The helper's own refit sends the new anchor in a flush of its own, and the `CursorMoved` and `WinScrolled` refits that follow send nothing, since the window stands as that refit left it, so `act` holds at 1. On an empty line `virtcol(".", 1)` answers `[1,1]`, so the helper counts a blank line's row.

## The landing range

A `/` or `?` line frames the blocks of the match it would land on because turning the window whole moves almost the whole view to raw rows, and the user then seems to have gone elsewhere in the document. The document stays in place, and the match's blocks are drawn from the rows of Neovim's window, never from the buffer's text, since the page fakes neither Neovim's line wrapping nor its colours. Neovim's view stands, and with it Neovim's placement of the match.

Nothing pins the window while the line is open, since a pin would move the view Neovim's search chose, and no view is set, since `'incsearch'` puts back at each typed key the view it saved before `CmdlineEnter` ran ([A view set as the line opens](edit-in-place-measurements-search.md#a-view-set-as-the-line-opens)). So the range can start below the window's first row, and `anchor` is signed for it. Every reader places window row `k` at range row `anchor + k`, so one signed number keeps one rule both ways, where a second scalar would make each reader combine two.

The match's first line is a search back from the cursor, `searchpos(pattern, "bnW")`, since at a key Neovim searched at, the cursor stands at the match's end, on its last line ([measurement](edit-in-place-measurements-landing.md#the-cursor-and-the-view-at-a-key)). That search changes nothing Neovim draws, lands on or keeps in `@/`, and applies `'smartcase'` as Neovim's does ([measurement](edit-in-place-measurements-landing.md#a-search-back-from-the-cursor)).

The search back takes no `c` flag, so a zero-width match at a line's start, as `/^` while it is typed, takes the line above too: the range errs larger, never missing the match.

While the cursor stands where the line opened, Neovim has found no match or searched for nothing yet, as at a key typed with others pending before any key Neovim searched at, so the range is the cursor's own, the one the line opened from. So is it while the line reads no pattern Neovim highlights, or the search back finds nothing.

At a key typed with others pending after one Neovim searched at, Neovim searches at none, so the cursor and the view stand as that key left them, and so the window stands as its last refit left it and the refit sends nothing. A search back from that cursor for the longer text could name a match far above, which Neovim never shows, so the range stands until a key Neovim searches at ([measurement](edit-in-place-measurements-landing.md#a-key-typed-with-others-pending)).

`state()` reads `m` at such a key, but the refit does not check it: the check would decide alone only for a pending key whose window changed otherwise, as by a grid resize between two keys of one input, which no test reaches.

Each frame of a held line carries `search_row`, the cursor's row in Neovim's own view, since the page places the range by that row ([Page rules](../specs/edit-in-place-page.md#page-rules)) and the presentation's cursor stands where the line opened. The range cannot give it, since its last unit can be taller than the cursor's line. Its `-1` while the cursor stands where the line opened tells a line that matches nothing from a match on the window's first row.

The window is refitted at each `CmdlineChanged` of the line at its own level, and at each `SafeState` in Command-line mode, since `<C-g>` and `<C-t>` move to another match with no `CmdlineChanged`, and a `SafeState` follows each before its rows reach the UI ([measurement](edit-in-place-measurements-landing.md#a-frame-and-the-rows-of-a-key)). The `CmdlineChanged` refit flushes nothing, since its frame reaches the UI in the flush that carries the key's rows.

Nothing refits as the line opens: a `SafeState` in Command-line mode follows `/` alone, and its refit sends the line's first frame, since whether a search line holds the window is part of what a refit compares with the last.

A refit of a held line counts an act only when its range's lines differ from the window's last frame's. Neovim's search moves the cursor at every key it searches at, and a move inside one range is not the user going anywhere; a new range is. The page follows no cursor for such a frame, and places it by Neovim's view instead ([Page rules](../specs/edit-in-place-page.md#page-rules)). Every refit still records the buffer, cursor and `changedtick` it found, so the landing's act counts as any.

The presentation of a held window presents the cursor only on a row of the range, since Neovim moves no grid cursor while a command line is open, so the snapshot's cursor stands where it stood as the line opened ([measurement](edit-in-place-measurements-landing.md#the-grid-cursor-while-a-line-is-open)). On a row above the range it would draw a stale cursor over rendered text.

A `/` or `?` line and a `:` line shown whole share one state, which tells them apart, since both hold the window to the first refit after the line ran and end alike: the close at the line's level, the `ModeChanged` skip and the `SafeState` end below, the landing count, the slice's no-op and the list's cleanup.

## The window shown whole

Wolf shows the window as Neovim draws it because nothing tells Wolf which lines the rows of a window hold while a `:` line is typed. With `'incsearch'` on, the view moves to the match with no `wolf_refit`, and with `'inccommand'` on, a `:%s` line redraws the rows with no `win_viewport` ([measurements](edit-in-place-measurements-search.md#the-view-during-incremental-search)).

A page that drew the rows among the rendered units would place lines from outside the active range where the range stands, so it draws every row of the grid over the viewport.

Every refit of the window but the one that shows it whole and the first after the line ran sends nothing, since one would read the cursor Neovim's incremental search moved: without that, a table taken mid-line framed the match's unit.

The `ModeChanged` refit as a search line closes sends nothing, because Neovim fires it with the cursor and view put back where the line opened, before the line runs ([The events around a line's close](edit-in-place-measurements-search.md#the-events-around-a-lines-close)). A frame there would send the page back to the range the line opened from before the landing frame: without the skip, `v/zeta<CR>` sent that range's frame before the selection's.

`<Esc>`, a search that finds nothing and one that lands on its own start move no cursor, so no `CursorMoved` refit ends the state. `SafeState` runs after each, `E486` included, so its handler ends a closed state that no refit ended.

The refit that shows the window whole pins nothing, and names the range of the cursor recorded as the line opened. At a `:` line's turn Neovim's incremental search can have moved the cursor and the view already, so a pin would move the view the page turns from, and the cursor's units would name a range the line did not open from.

A `/` line needs no cursor return of Wolf's, since Neovim puts the cursor back where the line opened before the line runs. Every `:` line from such a window keeps its return, turned or not: a slice can move the cursor while the line is open before it turns, and Neovim's incremental search puts the cursor back but its preview does not. For a turned line it is harmless, since `<CR>` and `<Esc>` find the cursor where Neovim's own restore puts it ([A colon line's close](edit-in-place-measurements-colon.md#a-colon-lines-close)).

The state belongs to the line's `v:event.cmdlevel`, as the cursor return does, for the reason [A nested line](edit-in-place-measurements-search.md#a-nested-line) gives.

### A colon line

A `:` line turns in `CmdlineChanged` because Neovim draws a key's preview and moves the view before it runs, but flushes those rows after it, so the turning frame and its flush reach core before any row that draws a line outside the range ([measurement](edit-in-place-measurements-colon.md#the-order-of-a-keys-preview-and-cmdlinechanged)). No earlier hook is needed, and no flush shows a moved row with a frame that is not whole.

A built-in command turns only once its parse has an argument. `:%s` with no argument previews nothing, a repeat included, and parses as `substitute` while it can still grow into `:%so` or `:%sort`, so waiting keeps `:'<,'>so` from flashing and is no later than Neovim's first move. A user command with a preview turns on its name, since Neovim previews it with no argument ([measurement](edit-in-place-measurements-colon.md#which-commands-move-the-view)).

The rule reads the lines of the active range that the window shows, not the whole range. For a range that fits the window the two are the same, since the window's top is pinned to its first line. In a range taller than the window, `:1,31s/row 20/X` lies inside the range but off the window's view, and Neovim moves the view to it, which would draw lines of the range at the wrong rows of the slot ([measurement](edit-in-place-measurements-colon.md#a-range-taller-than-the-window)).

A preview's rows are measured in a decoration provider's `on_win`, since a preview's text stands only while Neovim redraws: `CmdlineChanged` reads the buffer's own text, and `on_win` the preview's ([measurement](edit-in-place-measurements-colon.md#a-previews-rows)).

The range's lines come from the last frame sent, since a preview's edits move the unit marks, and its last line moves by the lines the text gained or lost, which lie in the range for a line that has not turned. The follower sends after the line closes too, until a frame says the last refit's rows again, so the rows after `<Esc>` are the buffer's own.

## The typed pattern

While a pattern is typed, `@/` holds the last search's pattern, and Neovim offers no list of the matches it highlights, so `init.lua` reads the pattern from the line's text with a port of Neovim's own reader ([measurement](edit-in-place-measurements-typed-search.md#what-a-line-holds-while-it-is-typed)).

A decoration provider reads the typed pattern as `@/`, but only in the redraw of Neovim's incremental search, which Neovim skips for a key typed while others are pending, so at that key's `CmdlineChanged` it reads the last search's pattern ([measurement](edit-in-place-measurements-typed-search.md#which-pattern-neovim-highlights)).

The pattern is read and sent in `CmdlineChanged`, which at a key that comes with no other pending runs after Neovim's incremental search moved the cursor to the match the line would land on, so a list cut at `MATCH_LIMIT` is cut around that match. A typed list travels as `wolf_search_matches` as the buffer's own does, so core and the pages take it as they take any.

At a key that comes with others, as each key of the pattern in `/alpha<CR>` sent at once does, Neovim has not searched, so a list cut there is cut around the line the cursor stood on before ([measurement](edit-in-place-measurements-typed-search.md#the-cursor-while-keys-are-pending)). The close sends such a list again, found nearest the cursor's line then. A list short of `MATCH_LIMIT` holds every match wherever it is found from, so the close does not send it again, and a `<CR>` whose search sets `@/` to the typed pattern sends nothing for it.

The preview scratches a window shows are held as `scratch_bufs`, apart from `in_place_bufs`, since `wolf_set_unit_table` reads that set as the buffers that take a unit table. The window scan that stops finding a scratch shown clears its last send, as it does an in-place buffer's, so a scratch shown again sends its list again. A typed line is held whichever window it was entered from, since every visible pane shows the typed pattern's matches over its own text.

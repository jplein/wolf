# Decisions of `runtime/nvim/`

Last verified at commit `81580b08a835de115ca36befff675437b863839c`.

The rationale for the decisions in [`runtime/nvim/README.md`](../runtime/nvim/README.md). The measurements behind the options are in [the captive Neovim's options](captive-nvim-options.md), those behind the command-line routing in [its own note](captive-nvim-command-line.md), and the mechanisms in [the `init.lua` mirror](runtime/nvim/init.lua.md).

## Sibling first

A treesitter tree beside `init.lua` wins over the environment because that keeps a bundle self-contained. A developer with the devShell's variables exported who launches the `.app` must not have its Mach-O parsers silently replaced by the Linux-built tree, and a `dlopen` failure inside a `pcall` would be the only symptom.

## Swap files

`WOLF_SWAP_DIR` is stable across respawns, so a fresh Neovim can recover a crashed one's edits. The trailing `//` on `'directory'` makes Neovim encode the full path into each swap name, so identical basenames in different directories do not collide. Setting `'directory'` to that one directory also drops the default leading `.` entry, which would put a `.swp` beside the user's file.

## Write backups

With `'writebackup'` off, a write that stops partway leaves the file truncated. `'backup'` is off, so a write that succeeds deletes its copy. `'backupcopy'` is `yes`, so the file is overwritten in place, never renamed away, keeping its inode, hard links, extended attributes and the file watcher's view of it.

`'backupskip'` is empty, since its default skips `$TMPDIR` and exists for a renaming backup. `'backupdir'` never holds the default's `.`, which puts a `file~` beside the user's file. Core creates the directory before launch, because one Neovim cannot create fails every save with `E303` ([measurements](captive-nvim-options.md#write-backups)).

## Modelines

With modelines on, prose such as `Some notes, ex: buy milk` in a file's first or last five lines reads as a modeline and raises `E518`, which refuses [`wolf_open_split_left`](../specs/init-lua-contract.md#wolf_open_split_leftpath) and shows as a toast on an open or a restore. A real modeline could also turn the document's swap file off or make its buffer `nofile`.

## Spell checking

Measured on the pinned Neovim, a `FileType` autocmd registered after `syntax on` never fires for a markdown startup file argument. The pattern is `*` because Neovim's reset from the global value on a buffer switch turns spell on everywhere once anything sets `vim.o.spell`. Core creates the spell directory before launch because Neovim never creates an explicitly set spellfile's parent, and `zg` would fail with `E484` silently.

## Spell file downloads

Neovim raises `SpellFileMissing` inside the core call that enters a buffer whose language has no spell file, and can raise it again afterwards. A prompt shown inside that call could not be answered by a front-end blocked on it, as on a split or a restore, so the handler waits for the call to return. It asks once per language because the plugin's own handler asks again after a decline.

The file lands through a `stdpath("data")/site/spell` link because that data directory is private, and `stdpath("data")/site` on `'runtimepath'` is where Neovim finds it ([mechanism](captive-nvim-options.md#spell-file-downloads)).

## Command-line routing

Each alternative fails ([measurements](captive-nvim-command-line.md#measurements)). A routed split drops `:tab`, since a tab's Neovim holds one tabpage, and a routed quit or close drops its modifiers, so `:confirm q` refuses as `:q` does rather than asking.

An abbreviation matches one spelling, `QuitPre` cannot refuse a quit, and a `<CR>` map stops the remaining abbreviations from expanding. A `WinNew` reporter cannot refuse a quit either, and would fire for the windows Wolf already reports on its own paths. `:WolfEx` takes no `bar`, so the rest of the line reaches it whole.

## Quit

Normal-mode `ZZ` and `ZQ` map onto the quit because the native keys quit Neovim on a tab's last pane, a crash that ends every wait in the tab with `1` ([§6](../specs/cli-and-file-open.md#6-waiting)). An unforced quit checks hidden buffers too, because the tab's Neovim and all its buffers end when the tab closes, and a forced `:q` passes over only its own window's buffer, the rule Vim's own `:q!` follows ([measurement](captive-nvim-command-line.md#measurements)).

In a session server's Neovim the tab's close detaches it and the session keeps every buffer, so `:q` on the last pane checks nothing. The `:qa` family ends the session, so it checks as before, and the server's end then refuses on a running program too, which only core sees.

## `:bd` and `:bw`

Neovim keeps a window showing the deleted buffer only when it is the tabpage's last non-floating window, which the drawer stops a pane from being. So when a deletion would empty every window but the drawer, and the drawer is not current, the current window first shows the buffer Neovim would pick there, or a new empty one, and Neovim's own command then runs, so a `wolf --wait` on the buffer still ends with `0`. That buffer is the one a port of Neovim 0.12's `do_buffer_ext` picks.

A target counts as deleted only with `!` or when unmodified, so a refused `:bd` of a modified buffer switches nothing. An error echoes as its `E…` message because a Lua user command would print a traceback.

## Buffer emits

Core's history fold pushes on every observed change, so an intermediate wrong emit persists even if a later emit is correct ([examples](runtime/nvim/init.lua.md#buffer-tracking-emits)).

What every window shows, its full width and its preview source travel in one `wolf_windows` notification, which core applies whole, so its per-window maps never disagree about which windows exist. The emit is scheduled rather than sent from the autocmd, because a window closed while another is current is still listed while its close autocmds run ([measurement](runtime/nvim/init.lua.md#buffer-tracking-emits)).

## Background binds

The bind's autocommands run with the target window current, so the current-file emit they drive describes the background pane, which `wolf_emit_current_file` after the bind corrects. `wolf_emit_windows`'s `nvim_list_wins()` sweep reads no current window, so its re-emit after a background bind only makes the update independent of autocmd ordering.

## Current-file notifications

One `:edit` of an unloaded file fires three of `wolf_current_file`'s events with the same state, and of a loaded one two, each a notification core must decode and compare with what it holds. The skip stays exact because core applies notifications in order and a restart starts both sides over.

## Markdown notifications

Nothing but a page, a preview's or an edit-in-place pane's, reads the Markdown cursor and dirty notifications, and each would cost core a write lock and a wake per keystroke. The opening sends so that either page starts from the current tick and cursor, not ones that went stale while nothing was sent.

## In-place windows

`init.lua` cannot see the pane model, which is core's, so core tells it which windows edit in place. It lists windows because two panes on one buffer can differ in mode. A list replaced whole needs no per-window cleanup when a pane closes or flips, and a fresh Neovim starts with none. A split copies no window variable, measured on the pinned Neovim as `exists("w:foo")` reading `0` after `let w:foo = 1` and `:split`, so a window variable would have to be set anew on every split, where the list is what core already holds.

## Unit tables

A table names the lines of the text its tick names. Text past that tick has moved those lines, and the marks moved with each edit as it landed, so they describe the text better than the stale table can. Adjusting a table would mean replaying the edits since its tick onto it, work Neovim's extmarks have already done, and a replay that differed from them by one line would put a line in two units or in none. A dropped table costs only the wait for the next: a typed edit sends `wolf_markdown_dirty`, which makes core render the buffer again.

Core learns which buffers are in place only from `wolf_windows`, and forgets what it offered a buffer at the report that no longer shows it in place, so that the buffer is offered its table again when it comes back. Marks cleared at any other point, as at `WinClosed`, would leave a buffer that core believes marked with none until its next render.

## The refit

The pane's own window is the unit window, pinned to the active range, as [Which window](edit-in-place-plan.md#which-window) chose over a float and a grid resized to the range. `scrolloff` is `0` while a window is listed because a nonzero one leaves the top line above the range's first line after a jump, as that measurement found for `scrolloff=3`.

On the pinned Neovim, `:split` copies the window's local `scrolloff` into the new window, and `WinNew` fires with the new window current and `winnr('#')` the window split, so a split of a listed window takes that window's own value rather than keep `0` once it leaves the list. `:set scrolloff` clears the current window's local value where `:setglobal` leaves it, and a set made inside `OptionSet` does not fire it again. A set `wolf_set_in_place` makes from an RPC call does fire it, so the helper writes each window's value while `own_scrolloff` holds no entry for that window.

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

## The scroll commands

[Vim's scroll commands](../specs/edit-in-place.md#vims-scroll-commands) act on the page only in a window the refit reports. Anywhere else Neovim's window is what the user sees, so Neovim's own keys are right there, a window that edits in place but shows a buffer that took no table included, since it shows its plain grid.

Neovim maps a key globally or for one buffer, never for one window, and a buffer can show in place in one window and plain in another, so each mapping is global and reads the current window when the key is typed. The mappings are made as `init.lua` loads, before `init_user.lua`, so a user's own mapping of one of these keys wins in every window. Made by a `wolf_setup_*` helper after core attaches, they would replace the user's mapping in plain windows too, where the fallback runs Neovim's own key and not the user's.

### How the keys are built

`H`, `M` and `L` resolve inside Neovim, with no round trip to the page, so that they work after an operator and in Visual mode. Each is an expression mapping that returns `<Cmd>call cursor(LINE, COL)<CR>`, with `V` before it in Operator-pending mode. All of this was measured with `tools/nvim-probe.sh` on the macOS worker. A `<Cmd>` that an expression mapping returns reads `v:count` and consumes it, `V<Cmd>…<CR>` is a linewise motion, and in Visual mode `<Cmd>call cursor()` extends the selection and keeps its kind:

```sh
nix develop --command tools/nvim-probe.sh --wolf --ui 40x12 --only '' \
 --ex 'call setline(1, map(range(1,30), {_,n -> "  line " . n}))' \
 --ex 'nnoremap <expr> Q "<Cmd>let g:c = v:count<CR>"' \
 --keys 5G --keys 3Qj --eval '[g:c, line("."), mode(1)]' \
 --ex 'onoremap <expr> Q "V<Cmd>let g:c = v:count \| call cursor(g:t, 1)<CR>"' \
 --ex 'let g:t = 12' --keys 5G --keys dQ --eval '[g:c, line("$"), getline(5), line("."), col(".")]' \
 --keys u --keys 5G --keys d3Q --eval '[g:c, line("$"), getline(5), line("."), col(".")]' \
 --keys u --ex 'let g:t = 2' --keys 5G --keys dQ --eval '[line("$"), getline(1), getline(2), line(".")]' \
 --keys u --ex 'xnoremap <expr> Q "<Cmd>let g:c = v:count \| call cursor(g:t, 3)<CR>"' --ex 'let g:t = 12' \
 --keys 5G --keys V3Q --eval '[g:c, mode(1), line("v"), line("."), col(".")]' --keys '<Esc>' \
 --keys 5G --keys vQ --eval '[mode(1), line("v"), line("."), col(".")]' --keys d --eval '[line("$"), getline(5)]'
```

It printed `[3,6,"n"]`, `[0,22,"  line 13",5,1]`, `[3,22,"  line 13",5,1]`, `[26,"  line 1","  line 6",2]`, `[3,"V",5,12,3]`, `["v",5,12,3]` and `[23,"  ine 12"]`.

A Lua expression mapping may read `nvim_win_text_height`, extmarks and `v:count`, so the expression needs no new `_G` function. The column is passed because a bare `<Cmd>20<CR>` lands on column 1, not on the first non-blank:

```sh
nix develop --command tools/nvim-probe.sh --wolf --ui 40x12 --only '' \
 --ex 'call setline(1, map(range(1,30), {_,n -> "    line number " . n}))' \
 --ex 'lua _G.ns = vim.api.nvim_create_namespace("t"); vim.api.nvim_buf_set_extmark(0, ns, 9, 0, {})' \
 --ex 'lua vim.keymap.set({"n","x","o"}, "Q", function() local h = vim.api.nvim_win_text_height(0, {start_row = 0, end_row = 4}).all; local m = vim.api.nvim_buf_get_extmarks(0, ns, 0, -1, {}); _G.seen = {h, #m, vim.v.count}; local line = m[1][2] + 1 + h; return (vim.fn.mode(1):sub(1,2) == "no" and "V" or "") .. "<Cmd>call cursor(" .. line .. ", 5)<CR>" end, { expr = true })' \
 --keys '3G' --keys '2Q' --eval '[luaeval("_G.seen"), line("."), col("."), mode(1)]' \
 --keys '3G' --keys 'dQ' --eval '[line("$"), getline(3), line(".")]' --keys u \
 --ex 'nnoremap R <Cmd>20<CR>' --keys '3G0' --keys 'R' --eval '[line("."), col(".")]'
```

It printed `[[5,1,2],15,5,"n"]`, `[17,"    line number 16",3]` and `[20,1]`.

The other keys are Lua callbacks. Where the page does not decide, a callback runs Neovim's own key through `:normal!` with `v:count` before it, which keeps the count, Visual mode and the column. Each read below is `[mode(1), line("w0"), line("."), col(".")]`, then `[&startofline, &scrolloff, &smoothscroll, &wrap]`:

```sh
E='[mode(1), line("w0"), line("."), col(".")]'; nix develop --command tools/nvim-probe.sh --wolf --ui 40x12 --only '' \
 --ex 'call setline(1, map(range(1,60), {_,n -> "  line number " . n}))' \
 --ex 'lua vim.keymap.set({"n","x"}, "<C-e>", function() vim.cmd("normal! " .. (vim.v.count > 0 and vim.v.count or "") .. vim.keycode("<C-e>")) end)' \
 --keys '5G06l' --eval "$E" --keys '<C-e>' --eval "$E" --keys '3<C-e>' --eval "$E" --keys 'V<C-e>' --eval "$E" \
 --eval '[&startofline, &scrolloff, &smoothscroll, &wrap]'
```

It printed `["n",1,5,7]`, `["n",2,5,7]`, `["n",5,5,7]`, `["V",6,6,7]` and `[0,0,1,1]`.

A step key moves the cursor by `:normal!` too, which keeps the mode and the column, as each read of `[mode(1), line("v"), line("."), col("."), curswant]` shows:

```sh
E='[mode(1), line("v"), line("."), col("."), getcurpos()[4]]'; nix develop --command tools/nvim-probe.sh --wolf --ui 40x12 --only '' \
 --ex 'call setline(1, map(range(1,30), {_,n -> "  line number " . n}))' \
 --ex 'xnoremap Q <Cmd>normal! 5j<CR>' --ex 'xnoremap R <Cmd>lua vim.api.nvim_win_set_cursor(0, {20, 9})<CR>' \
 --keys '3G08l' --keys VQ --eval "$E" --keys '<Esc>' --keys '3G08l' --keys vR --eval "$E" --keys '<Esc>' \
 --ex 'nnoremap Q <Cmd>normal! 5j<CR>' --keys '3G011l' --keys 'Q' --eval "$E"
```

It printed `["V",3,8,9,9]`, `["v",3,20,10,10]` and `["n",8,8,12,12]`.

A callback that acts refits its window and ends with `nvim__redraw({ win = win, valid = true, flush = true })`, since a key that changes nothing on screen otherwise reaches no flush, and core publishes a frame only at one ([The refit](#the-refit)). A stand-in `<C-e>` that notified and then made that call printed its notification, a `win_viewport` and a `flush`. After `jj<C-e>` it printed both `CursorMoved` refits, the notification, a `win_viewport`, a `grid_cursor_goto` and one `flush`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf --only wolf_refit,stand_in,grid_cursor_goto,win_viewport,flush \
 --ex 'edit units.md' --ex 'call setline(1, ["First unit,", "two lines.", "", "Second unit,", "its end.", "", "Third."])' \
 --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' \
 --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 3}, {4, 6}, {7, 7}})")' \
 --ex 'nnoremap <C-e> <Cmd>lua vim.rpcnotify(0, "stand_in", vim.fn.line(".")) vim.api.nvim__redraw({ win = vim.api.nvim_get_current_win(), valid = true, flush = true })<CR>' \
 --eval '"alone"' --keys '<C-e>' --eval '"j then C-e"' --keys 'jj<C-e>'
```

### The running counts

Neovim reports running counts of the scroll commands rather than the last command, because a front-end can skip a presentation: `presentPageFrames` in [`PaneContainerView+Preview.swift`](../crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift) presents the snapshot it reads on a wake.

Several keys can also reach one flush, as `jj<C-e>` above did, so a count keeps a held `Ctrl-E` whole where the last command would drop the ones before it. `seq` makes each command run once, and the page counts from `0` a `seq` below the one it drew, as a new Neovim's restarted counts are ([Counts across a restart](crates-wolf-core-src-markdown-decisions.md#counts-across-a-restart)). How the page runs them is in [Scroll commands](crates-wolf-core-src-markdown-decisions-active-range.md#scroll-commands).

### The step keys

`Ctrl-D`, `Ctrl-U`, `Ctrl-F` and `Ctrl-B` share one rule, at Vim's step sizes, half the window and the window less two. Measured on a 30-line buffer in a 40 by 12 UI with `scrolloff=0`, Neovim's own `Ctrl-D` and `Ctrl-U` stop the view at the buffer's ends and move the cursor on by `'scroll'` lines to the last or first line, where it stays. Its `Ctrl-F` scrolls past the end and its `Ctrl-B` at the top keeps the cursor. The page can scroll past neither end, so all four follow `Ctrl-D`:

```sh
E='[line("."), line("w0"), line("w$")]'; nix develop --command tools/nvim-probe.sh --ui 40x12 --only '' \
 --ex 'call setline(1, map(range(1,30), {_,n -> "line " . n}))' --ex 'set scrolloff=0' \
 --keys 3G --eval "$E" --keys '<C-d>' --eval "$E" --keys '<C-d>' --eval "$E" --keys '<C-d>' --eval "$E" \
 --keys '<C-d>' --eval "$E" --keys '<C-d>' --eval "$E" --keys '<C-u>' --eval "$E" --keys G --keys '<C-u>' --eval "$E" \
 --keys gg --keys '<C-f>' --eval "$E" --keys '<C-f>' --eval "$E" --keys '<C-f>' --eval "$E" --keys '<C-f>' --eval "$E" \
 --keys '<C-b>' --eval "$E" --keys '<C-b>' --eval "$E" --keys '<C-b>' --eval "$E" --keys '<C-b>' --eval "$E" \
 --keys '3G<C-u>' --eval "$E" --keys '<C-u>' --eval "$E"
```

After `[3,1,11]` it printed `[8,6,16] [13,11,21] [18,16,26] [23,20,30] [28,20,30]` for `Ctrl-D` and `[23,15,25] [25,15,25]` for the two `Ctrl-U`s. `Ctrl-F` printed `[10,10,20] [19,19,29] [28,28,30] [30,30,30]`, `Ctrl-B` `[29,19,29] [20,10,20] [11,1,11] [11,1,11]`, and the last two `Ctrl-U`s `[1,1,11] [1,1,11]`.

A target below the slot moves down by the view's `grown` because a one-line paragraph's slot draws its blank line as a row its rendered form does not take: both engines render the paragraph one cell tall, and its slot two rows. The retarget renders the range left, which moves every unit below it up by the difference. With the slot's extra row counted in the step, each `<C-d>`/`<C-u>` pair drifts up a paragraph. A target above the slot moves nothing, since a retarget moves nothing above the unit entered.

### When the view lags

Neovim resolves a key against the page's last answer, which comes back only once a present or a scroll has run in the page, so a key typed in one run after a scroll command, or in a macro, reads the view from before the scroll. Resolving in Neovim is what lets `H`, `M` and `L` be motions, so the lag is the price, and [When the view lags](../specs/edit-in-place.md#when-the-view-lags) states what `dH` then does.

## Cursor emit

Without `BufEnter` and `BufWinEnter`, a switch to a previewed buffer that keeps the window's cursor coordinates reports nothing, since it fires no `CursorMoved`. Without the `win_gettype()` guard, a `bufload()` of a previewed, unloaded source fires both inside Neovim's synthetic autocmd window and reports a fabricated line 1, where a background-loaded source must keep the `line == 0` unknown sentinel.

## Untitled naming

Beside a stale swap, the swap that naming creates lands on a `.swo`, which no later session offers. Yielding `Untitled 2.md` also keeps a fresh startup buffer from shadowing the Tier-1 reopen of the crashed `<cwd>/Untitled.md`, which would lose its unsaved edits. In session a live buffer's own swap already collides by name, so only a dead Neovim's leftovers add anything.

## Stale swaps

Nothing reaps a stale swap file because a wrong staleness predicate would silently delete the only copy of someone's unsaved edits. The only delete is the `SwapExists` recover branch's, after the contents are in a buffer.

## Textobjects

The textobjects tree has no environment fallback because nothing off the bundle produces such a tree, and, the tree being inert, no test could tell a fallback from its absence.

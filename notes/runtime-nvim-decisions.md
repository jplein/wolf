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

Each alternative fails ([measurements](captive-nvim-command-line.md#measurements)). An abbreviation matches one spelling, `QuitPre` cannot refuse a quit, and a `<CR>` map stops the remaining abbreviations from expanding. A `WinNew` reporter cannot refuse a quit either, and would fire for the windows Wolf already reports on its own paths. `:WolfEx` takes no `bar`, so the rest of the line reaches it whole.

## Quit

Normal-mode `ZZ` and `ZQ` map onto the quit because the native keys quit Neovim on a tab's last pane, a crash that ends every wait in the tab with `1` ([§6](../specs/cli-and-file-open.md#6-waiting)). An unforced quit checks hidden buffers too, because the tab's Neovim and all its buffers end when the tab closes, and a forced `:q` passes over only its own window's buffer, the rule Vim's own `:q!` follows ([measurement](captive-nvim-command-line.md#measurements)).

In a session server's Neovim the tab's close detaches it and the session keeps every buffer, so `:q` on the last pane checks nothing. The `:qa` family ends the session, so it checks as before, and the server's end then refuses on a running program too, which only core sees.

## `:bd` and `:bw`

Neovim keeps a window showing the deleted buffer only when it is the tabpage's last non-floating window, which the drawer stops a pane from being. So when a deletion would empty every window but the drawer, and the drawer is not current, the current window first shows the buffer Neovim would pick there, or a new empty one, and Neovim's own command then runs, so a `wolf --wait` on the buffer still ends with `0`. That buffer is the one a port of Neovim 0.12's `do_buffer_ext` picks. An error echoes as its `E…` message because a Lua user command would print a traceback.

## Buffer emits

Core's history fold pushes on every observed change, so an intermediate wrong emit persists even if a later emit is correct ([examples](runtime/nvim/init.lua.md#buffer-tracking-emits)).

What every window shows, its full width and its preview source travel in one `wolf_windows` notification, which core applies whole, so its per-window maps never disagree about which windows exist. The emit is scheduled rather than sent from the autocmd, because a window closed while another is current is still listed while its close autocmds run ([measurement](runtime/nvim/init.lua.md#buffer-tracking-emits)).

## Background binds

`wolf_emit_windows`'s `nvim_list_wins()` sweep reads no current window, so its re-emit after a background bind only makes the update independent of autocmd ordering.

## Current-file notifications

One `:edit` of an unloaded file fires three of `wolf_current_file`'s events with the same state, and of a loaded one two, each a notification core must decode and compare with what it holds. The skip stays exact because core applies notifications in order and a restart starts both sides over.

## Markdown notifications

Nothing but a page, a preview's or an edit-in-place pane's, reads the Markdown cursor and dirty notifications, and each would cost core a write lock and a wake per keystroke. The opening sends so that either page starts from the current tick and cursor, not ones that went stale while nothing was sent.

## In-place windows

`init.lua` cannot see the pane model, which is core's, so core tells it which windows edit in place. A list replaced whole needs no per-window cleanup when a pane closes or flips, and a fresh Neovim starts with none. A split copies no window variable, measured on the pinned Neovim as `exists("w:foo")` reading `0` after `let w:foo = 1` and `:split`, so a window variable would have to be set anew on every split, where the list is what core already holds.

## Unit tables

A table names the lines of the text its tick names. Text past that tick has moved those lines, and the marks moved with each edit as it landed, so they describe the text better than the stale table can. Adjusting a table would mean replaying the edits since its tick onto it, work Neovim's extmarks have already done, and a replay that differed from them by one line would put a line in two units or in none. A dropped table costs only the wait for the next: a typed edit sends `wolf_markdown_dirty`, which makes core render the buffer again.

Core learns which buffers are in place only from `wolf_windows`, and forgets what it offered a buffer at the report that no longer shows it in place, so that the buffer is offered its table again when it comes back. Marks cleared at any other point, as at `WinClosed`, would leave a buffer that core believes marked with none until its next render.

## The refit

The pane's own window is the unit window, pinned to the active range, as [Which window](edit-in-place-plan.md#which-window) chose over a float and a grid resized to the range. `scrolloff` is `0` while a window is listed because a nonzero one leaves the top line above the range's first line after a jump, as that measurement found for `scrolloff=3`.

On the pinned Neovim, `:split` copies the window's local `scrolloff` into the new window, and `WinNew` fires with the new window current and `winnr('#')` the window split, so a split of a listed window takes that window's own value rather than keep `0` once it leaves the list. `:set scrolloff` clears the current window's local value where `:setglobal` leaves it, and a set made inside `OptionSet` does not fire it again. A set `wolf_set_in_place` makes from an RPC call does fire it, so the helper writes each window's value while `own_scrolloff` holds no entry for that window.

With a UI attached to the pinned Neovim, a notification sent from an `nvim_exec_lua` that changes nothing on screen is followed by no `flush`, nor is one after `:redraw`, `nvim__redraw({ flush = true })` or `nvim__redraw({ cursor = true, flush = true })`, while `nvim__redraw({ win = <win>, valid = true, flush = true })` sends a `win_viewport` and a `flush`. A refit from an RPC call, a report or `SafeState` therefore ends with that call, or a table taken with the view unchanged would wait for the next key. `nvim__redraw` is experimental, so a Neovim upgrade checks it again.

The refits from `CursorMoved`, `CursorMovedI`, `TextChanged`, `TextChangedI`, `TextChangedP` and `WinScrolled` flush nothing themselves: each runs before Neovim draws the change, and with a UI attached the notification, then the change's rows, arrived in one flush for `o`, typing that wraps, `<CR>` in Insert mode, `dd`, `u`, `J`, `j`, `G`, a search and `<C-e>`. A resize through `nvim_ui_try_resize_grid` fires none of `WinScrolled`, `WinResized`, `VimResized` and `OptionSet`, but `SafeState` runs after it is drawn and before the flush.

An edit made while the completion menu is open fires `TextChangedP` alone. Measured with a UI client attached as core attaches, after `<C-n>` every key typed in Insert mode fired `TextChangedP` and neither of the others, so with the refit listening only to those a line that wrapped left the frame's `rows` short of the grid until `<Esc>`. With `TextChangedP` among the events, every key's refit arrived before its flush.

The refit after each `wolf_windows` report runs once the report is sent, because core takes a frame only for a window whose `in_place` entry shows the frame's buffer, and a frame sent before the report that lists the window is dropped. A line no mark covers, as one `ggO` opens above the first unit, widens the range to it: without the widening the refit reported a top line of 2 over a view of line 1.

A line opened with `O` above a unit's first line belongs to the unit above until the next table, by the gravity of [the marks](../specs/edit-in-place.md#the-unit-marks): `2GOx<Esc>` under a heading gave the heading's unit, its lines 1 to 2.

## Acts

The page follows the cursor only for a presentation that says the user acted ([Page rules](../specs/markdown-stylesheet.md#page-rules)), and only the refit sees which event moved the cursor. A `CursorMoved` refit is no act on its own: measured with `tools/nvim-probe.sh --ui` on two listed windows on one buffer, a focus change sent the windows report's refits, then `wolf_markdown_cursor` and a `CursorMoved` refit of the entered window, its cursor unchanged. So an act also needs the window's buffer, cursor or `changedtick` to differ from what its previous refit recorded.

Every refit records, `refit_and_flush`'s and `WinScrolled`'s too, so the cursor the slice helper moves is recorded by the helper's own refit, and the `CursorMoved` that follows finds nothing new. Through the real helper, [The slice](edit-in-place-plan.md#the-slice-helper) shows `act` holding at 1 across four slices that each moved the cursor. A `TextChanged` refit counts only for the current window, since an edit fires it for every window on the buffer, another pane's included.

Core counting the `Key`, `Paste` and `Mouse` events it sends was set aside. Core counts when it sends, so a presentation built from a snapshot published before the key's flush would carry the new count with the old cursor, and the key's own frame no new count. A session client replays the redraw fold, which cannot read the pump.

## The slice

The cursor moves first because a `gj` from outside the view scrolls the view. Measured with the probe's UI mode, `winrestview` first and `22gj` after it settled the view at top line 17, not the 20 asked; with the cursor moved first, every case settled as asked. Moved by `gj` and `gk`, the cursor keeps the mode: after `3Gi` the mode stayed `i`, and after `30Gv` the selection's start stayed on line 30, extended as Vim's own scroll extends it.

The `skipcol` of a view that starts inside a wrapped line is the rows into the line times the window's width less its `textoff`, whatever `linebreak` does: `<C-e>` twice on a wrapped line of a 40-column window gave `skipcol` 40 and then 80, and a view at `skipcol` 40 counts 1 row of that line above it, though `linebreak` ends the line's first row at column 37.

## Cursor emit

Without `BufEnter` and `BufWinEnter`, a switch to a previewed buffer that keeps the window's cursor coordinates reports nothing, since it fires no `CursorMoved`. Without the `win_gettype()` guard, a `bufload()` of a previewed, unloaded source fires both inside Neovim's synthetic autocmd window and reports a fabricated line 1, where a background-loaded source must keep the `line == 0` unknown sentinel.

## Untitled naming

Beside a stale swap, the swap that naming creates lands on a `.swo`, which no later session offers. Yielding `Untitled 2.md` also keeps a fresh startup buffer from shadowing the Tier-1 reopen of the crashed `<cwd>/Untitled.md`, which would lose its unsaved edits. In session a live buffer's own swap already collides by name, so only a dead Neovim's leftovers add anything.

## Stale swaps

Nothing reaps a stale swap file because a wrong staleness predicate would silently delete the only copy of someone's unsaved edits. The only delete is the `SwapExists` recover branch's, after the contents are in a buffer.

## Textobjects

The textobjects tree has no environment fallback because nothing off the bundle produces such a tree, and, the tree being inert, no test could tell a fallback from its absence.

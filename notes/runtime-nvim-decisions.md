# Decisions of `runtime/nvim/`

Last verified at commit `88b10801c5e5adba6d663162fc4095e5c8cb8bcb`.

The rationale for the decisions in [`runtime/nvim/README.md`](../runtime/nvim/README.md). The measurements behind the options are in [the captive Neovim's options](captive-nvim-options.md), those behind the command-line routing in [its own note](captive-nvim-command-line.md), and the mechanisms in [the `init.lua` mirror](runtime/nvim/init.lua.md). Those that concern a window that edits in place are in [a part of their own](runtime-nvim-decisions-edit-in-place.md), and those of its scroll commands in [another](runtime-nvim-decisions-scroll-commands.md).

## Sibling first

A treesitter tree beside `init.lua` wins over the environment because that keeps a bundle self-contained. A developer with the devShell's variables exported who launches the `.app` must not have its Mach-O parsers silently replaced by the Linux-built tree, and a `dlopen` failure inside a `pcall` would be the only symptom.

## Swap files

`WOLF_SWAP_DIR` is stable across respawns, so a fresh Neovim can recover a crashed one's edits. The trailing `//` on `'directory'` makes Neovim encode the full path into each swap name, so identical basenames in different directories do not collide. Setting `'directory'` to that one directory also drops the default leading `.` entry, which would put a `.swp` beside the user's file.

## Write backups

With `'writebackup'` off, a write that stops partway leaves the file truncated. `'backup'` is off, so a write that succeeds deletes its copy. `'backupcopy'` is `yes`, so the file is overwritten in place, never renamed away, keeping its inode, hard links, extended attributes and the file watcher's view of it.

`'backupskip'` is empty, since its default skips `$TMPDIR` and exists for a renaming backup. `'backupdir'` never holds the default's `.`, which puts a `file~` beside the user's file. Its trailing `//` lets one global directory serve every project. Core creates the directory before launch, because one Neovim cannot create fails every save with `E303` ([measurements](captive-nvim-options.md#write-backups)).

## Modelines

With modelines on, prose such as `Some notes, ex: buy milk` in a file's first or last five lines reads as a modeline and raises `E518`, which refuses [`wolf_open_split_left`](../specs/init-lua-helpers.md#wolf_open_split_leftpath) and shows as a toast on an open or a restore. A real modeline could also turn the document's swap file off or make its buffer `nofile`.

## Spell checking

Measured on the pinned Neovim, a `FileType` autocmd registered after `syntax on` never fires for a markdown startup file argument. The pattern is `*` because Neovim's reset from the global value on a buffer switch turns spell on everywhere once anything sets `vim.o.spell`. Core creates the spell directory before launch because Neovim never creates an explicitly set spellfile's parent, and `zg` would fail with `E484` silently. `'spelllang'` defaults to `en` because it is the only `.spl` the pinned runtime ships.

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

## Tabpages

Tabpage navigation and creation chords map to `<Nop>`, and the typed `:tab*` commands expand to an empty command line, because a tab's Neovim holds one tabpage ([Input: events](../specs/architecture.md#input-events-front-end--core)). `:tcd`, `:lcd` and `:cd` stay open on purpose: the whole-word abbreviations never catch them, and core's `Chdir` applies `:tcd`.

## Buffer emits

Core's history fold pushes on every observed change, so an intermediate wrong emit persists even if a later emit is correct ([examples](runtime/nvim/init.lua.md#buffer-tracking-emits)).

What every window shows, its full width and its preview source travel in one `wolf_windows` notification, which core applies whole, so its per-window maps never disagree about which windows exist. The emit is scheduled rather than sent from the autocmd, because a window closed while another is current is still listed while its close autocmds run ([measurement](runtime/nvim/init.lua.md#buffer-tracking-emits)).

## Background binds

The bind's autocommands run with the target window current, so the current-file emit they drive describes the background pane, which `wolf_emit_current_file` after the bind corrects. `wolf_emit_windows`'s `nvim_list_wins()` sweep reads no current window, so its re-emit after a background bind only makes the update independent of autocmd ordering.

## Current-file notifications

One `:edit` of an unloaded file fires three of `wolf_current_file`'s events with the same state, and of a loaded one two, each a notification core must decode and compare with what it holds. The skip stays exact because core applies notifications in order and a restart starts both sides over.

## The scroll limit

Neovim has no option that stops a scroll at a window's last screen: near the end, `<C-e>`, the wheel, `<C-f>`, `zt` and `zz` scroll a window past it, up to its last row at the top. So the row tracking scrolls a window back while it shows rows past the end, by `<C-y>` for the reason `wolf_scroll_to_row` scrolls by `<C-e>` and `<C-y>`. It counts those rows afresh, since the counts lag an edit and a fold opened with no edit, which would stop a scroll short of the end.

`WinScrolled` fires before the redraw, but a clamp there alone lets an overshoot reach the UI: Neovim records each window's view before it runs the callback, so after the callback scrolls a window back, a scroll that returns it to the recorded view fires none. The `SafeState` check catches that scroll before the redraw ([measurement](wolf-core/scroll-rows.md#what-stops-a-scroll-at-the-last-screen)).

No key is mapped to stop at the limit, since with the check no flushed frame of `<C-e>`, `<ScrollWheelDown>`, `<C-d>` or `<C-f>` shows past it, and a user's own mapping of a key stays the user's. A pane grown taller waits for the count, since a grid resize fires no event and `wolf_recount_scroll_rows` schedules the count.

A window that shows its edit-in-place page is never scrolled back. The refit puts its active range at its top, which near the document's end shows rows past it, and while a search line holds the window only Neovim's own search sets its view. A scroll back would move the window off the rows its frame names, so the page would read other lines in the range's rows. The window stays counted, so its rows still reach `Snapshot.scroll_rows`.

## Markdown notifications

Nothing but a page, a preview's or an edit-in-place pane's, reads the Markdown cursor and dirty notifications, and each would cost core a write lock and a wake per keystroke. The opening sends so that either page starts from the current tick and cursor, not ones that went stale while nothing was sent.

## Preview text

Core writes a preview's scratch through `wolf_set_preview_text` alone, as [The buffer](../specs/preview-navigation.md#the-buffer) gives. The scratch stays `nomodifiable` between writes, so that no key typed in a preview, an `x`, a `p` or an `i`, changes text its page does not show, and the helper lifts `modifiable` for its own write and restores it whether or not the write took.

The write holds `undolevels` at `-1`, so it makes no undo entry and a `u` typed in a preview has nothing to undo: under the scratch's default undo levels a write leaves an entry ([measurement](preview-navigation-measurements.md#a-scratch-write)). Nothing resets `modified`, since Neovim never marks a `nofile` buffer modified, as the same probe read.

A write sends the run of lines from the first that changed to the last, because a keystroke changes one block, and Neovim's own time for a write of one line is a small part of that of the whole text ([measurement](preview-navigation-measurements.md#the-writes-cost)).

A run is right only against the text core last wrote, so the helper writes one only into the buffer at the `changedtick` its last write returned and refuses any other, which core then writes whole.

That buffer and tick are another pair for a scratch edited after `:setlocal modifiable`, for one `:edit` reloads and for one wiped and made again, since Neovim reuses no buffer number within its run and moves a buffer's tick at each change and each reload ([measurement](preview-navigation-measurements.md#the-helpers-guard), [reload](preview-navigation-measurements.md#a-deleted-or-reloaded-scratch)). A restarted Neovim numbers its buffers again, so core writes its scratch whole without a guard.

A report that shows a source in a preview window when the report before showed it in none has core write the scratch whole, since while no window showed it `:bunload` may have emptied it, or `:bdelete` or `:bwipeout` had `wolf_ensure_preview_buf` make another, and none of them sends core anything ([measurement](preview-navigation-measurements.md#a-deleted-or-reloaded-scratch)).

`wolf_ensure_preview_buf` wipes a scratch Neovim unloaded rather than reuse it, because after `:bdelete` it is a modifiable buffer with `swapfile` set and no `b:wolf_preview_source`, which no window scan reports as a preview, and it keeps the name the new scratch takes.

The helper takes the source's buffer number, the key of `_G.wolf_preview_bufs`, rather than the scratch's, so core writes a scratch whose number it has never seen.

## Cursor emit

Without `BufEnter` and `BufWinEnter`, a switch to a previewed buffer that keeps the window's cursor coordinates reports nothing, since it fires no `CursorMoved`. Without the `win_gettype()` guard, a `bufload()` of a previewed, unloaded source fires both inside Neovim's synthetic autocmd window and reports a fabricated line 1, where a background-loaded source must keep the `line == 0` unknown sentinel.

## Untitled naming

The `SwapExists` autocmd fires only on the file-load path, so the naming path is defended by name avoidance. Beside a stale swap, the swap that naming creates lands on a `.swo`, which no later session offers. Yielding `Untitled 2.md` also keeps a fresh startup buffer from shadowing the Tier-1 reopen of the crashed `<cwd>/Untitled.md`, which would lose its unsaved edits. In session a live buffer's own swap already collides by name, so only a dead Neovim's leftovers add anything.

## Stale swaps

Nothing reaps a stale swap file because a wrong staleness predicate would silently delete the only copy of someone's unsaved edits. The only delete is the `SwapExists` recover branch's, after the contents are in a buffer.

## Textobjects

The textobjects tree has no environment fallback because nothing off the bundle produces such a tree, and, the tree being inert, no test could tell a fallback from its absence.

# A window's rows for its scrollbar

Last verified at commit `e039e7cd4174b688dffc89951892aece6043ded8`.

`wolf_setup_scroll_rows` in `runtime/nvim/init.lua` counts each window's document in screen rows for its scrollbar and stops every scroll at the last screen of a window that does not show its edit-in-place page, and [`wolf_scroll_to_row`](../../specs/init-lua-helpers.md#wolf_scroll_to_rowwin-row) scrolls a window to one of its rows; [the `init.lua` contract](../../specs/init-lua-contract.md#wolf_setup_scroll_rowschan) says what each does. This note holds what was measured on the pinned Neovim 0.12.6 when they were designed, on 2026-12-22, and the stop on 2026-12-23.

## What a count costs

Each time below is in milliseconds, taken with `vim.uv.hrtime` around the tracking's own functions in a headless Neovim that `tools/nvim-probe.sh` started, on the macOS worker and on the Linux worker. The window was 100 columns wide, with `wrap`, `linebreak` and `smoothscroll` on as `init.lua` sets them, and held 200,000 identical lines of words: 279 characters long, 3 rows each and 600,000 rows in all, or 559 characters long, 6 rows each and 1,200,000 rows in all.

| What was timed                                             | 279 chars, macOS | 279 chars, Linux | 559 chars, macOS | 559 chars, Linux |
| ---------------------------------------------------------- | ---------------- | ---------------- | ---------------- | ---------------- |
| Counting the whole document, as the setup does             | 360              | 370              | 696              | 754              |
| Counting it again after an edit                            | 331              | 380              | 681              | 770              |
| Following a scroll of one row                              | 0.05             | 0.04             | 0.05             | 0.10             |
| Following `G` from the middle, counted from the end        | 0.05             | 0.05             | 0.05             | 0.06             |
| Following `gg`, counted from the start                     | 0.03             | 0.03             | 0.03             | 0.04             |
| Following `100000G` from the top, across half the document | 183              | 185              | 327              | 383              |
| `wolf_scroll_to_row` by 100 rows, either way               | 0.18 to 0.25     | 0.21 to 0.23     | 0.20 to 0.21     | 0.23 to 0.30     |
| `wolf_scroll_to_row` from the top to the middle            | 354              | 385              | 666              | 778              |
| `wolf_scroll_to_row` from the middle to the end            | 170              | 192              | 336              | 388              |
| `wolf_scroll_to_row` from the end to the middle            | 512              | 567              | 1021             | 1143             |

On macOS, `nvim_win_text_height` over the whole 279-character document took 339 ms with `linebreak` on and 111 ms with it off, so `linebreak` is most of what a count costs.

A scroll of a page or less costs a fraction of a millisecond at any size, and no scroll counts the whole document. A count after an edit holds Neovim's main loop for as long as a whole count, once `SCROLL_ROWS_RECOUNT_MS` passes with no further change: about a third of a second at 200,000 such lines. Following a jump costs about the rows between its new view and the nearest of its old view, the start and the end. `wolf_scroll_to_row` also scrolls across every row to its target, and `<C-y>` crosses them at about half the speed of `<C-e>`.

## What Neovim does that the design rests on

A view restore, `winrestview()` with a `topline` and a `skipcol`, that leaves the cursor outside the new view is undone: the next redraw scrolls back to the cursor. That is why `wolf_scroll_to_row` scrolls with `<C-e>` and `<C-y>`, which move the cursor as Neovim keeps it in view.

`<C-e>` with a count always lands that many rows on, short of the document's end. In a window Neovim has redrawn, `<C-y>` with a count larger than the window's height, or across a closed fold, can land a row short: 465 of 14,400 pairs of rows in a document of wrapped lines, and 226 of 8,281 in one with a closed fold. A second scroll by the rows left landed every time, which is why `wolf_scroll_to_row` scrolls a miss once more.

Over 105,776 pairs of a first row and a target in three documents, one with a closed fold and virtual lines, `wolf_scroll_to_row` landed on the line and offset that `nvim_win_text_height` with `max_height` gives. It moved the cursor where Neovim's own scroll by the same rows moves it, in every pair where that scroll lands on the target.

With the cursor on a closed fold at the window's bottom edge, the redraw after a `<C-y>` can scroll the window back once `WinScrolled` has fired, and the `WinScrolled` for that waits for the next input. Through core, with no input after the last of 100 one-row `<C-y>` steps through such a document, the published rows above read 34 where Neovim counted 36 for the 500 ms that followed, and matched Neovim's count once the tracking followed every window again from a `vim.schedule` callback.

`nvim_win_text_height` refuses a `max_height` of 0, and a `max_height` reached within a line's virtual lines gives a negative `end_vcol`.

`nvim_ui_try_resize_grid`, with which each front-end sizes its panes, fires no `WinScrolled`, `WinResized` or `VimResized`, though a whole-UI resize fires each of them. By the next request it has changed the window's `winwidth()`, `winheight()` and `nvim_win_text_height` count, but not `nvim_win_get_width` or `nvim_win_get_height`, which keep the layout's size: in Wolf's runtime at 80 by 24, a grid of 60 by 20 read 20 rows by `winheight()` and 24 by `nvim_win_get_height`. So core calls `wolf_recount_scroll_rows` after each grid resize, and the height sent is `winheight()`'s.

## What stops a scroll at the last screen

Each finding below holds on both workers. Frames were read by a UI client that `nvim_ui_attach` attached to the pinned Neovim with core's options, `init.lua` loaded as core loads it, in a window 24 rows high over 60 wrapped lines of 3 rows each: an overshoot is a flushed window grid whose last row shows `~`.

With no stop, every scroll past the last screen flushes a frame that shows it. With the stop in `WinScrolled` alone, five `<C-e>` in one `nvim_input` at the last screen fired `WinScrolled` after the first, third and fourth, the others returning the window to the view Neovim held before the callback scrolled it back, and the last of them flushed a frame past the last screen, as did two `<C-e>`, two `zt` or two `<C-f>` typed ahead together.

With the `SafeState` check too, no flushed frame or `wolf_scroll_rows` passed the last screen: for `<C-e>`, the wheel, `<C-d>`, `<C-f>`, `zt`, `zz` and a mapping's `winrestview()` in normal mode, alone or typed ahead, `<C-e>` in visual mode, and the wheel, `<PageDown>` and `<S-Down>` in insert mode. A document shorter than the window stayed at its first row, and a last line that wraps to more rows than the window holds stopped partway into it. As Neovim 0.12.6's source reads, `normal_check` and insert mode's `ins_redraw` trigger `SafeState` after `WinScrolled` and before the redraw.

Neovim's own `<C-d>` never passed the last screen. Lines deleted while a window shows the document's end leave its view in place, which the stop on the text change scrolls back before the redraw. So does a window grid grown taller under `splitkeep=topline`, where the default `cursor` keeps the cursor's place in the window, and it shows rows past the end until the count. With the rows to the end read from the counts instead, a fold opened near the end with no edit held the wheel 3 rows short of the end.

In insert mode `:normal!`, which both the stop and `wolf_scroll_to_row` scroll with, moves a cursor past its line's end onto the last character, so a character typed next lands before it. It does so even where `<C-y>` scrolls nothing, and fires a `ModeChanged` into insert mode: a stop that ran `<C-y>` at a window's first row turned `abcd`, typed one key at a time at a line's end in a document that fits, into `bcda`, with a `ModeChanged` for each key.

So the stop runs no `<C-y>` at a window's first row, and puts back a cursor it moved within its line, or under `smoothscroll` one it moved to another line; `wolf_scroll_to_row` leaves it moved. The first row counts the filler and virtual lines above line 1, which Neovim leaves hidden at the top until `<C-y>` scrolls them in: in a document that fits, two virtual lines there read 2 rows above with `topfill` 0 until the stop scrolled them in.

Without `smoothscroll` the stop can end short of the last screen, at a line's start: on a last line taller than the window, `G$` then `<C-f>` ended at the start of the line before it, 57 rows down where the limit was 74.

The `SafeState` check runs each time Neovim waits for input, and reads each counted window's view: 3.5 µs with one window and 5.2 µs with four on macOS, and 2.2 and 4.2 µs on Linux, through `nvim_exec_autocmds` 20,000 times. On each change to a buffer's text the stop checks each window showing it, counting up to the window's height from its first visible row: 12.3 µs a window on macOS and 13.2 µs on Linux. The scroll back is a `<C-y>` of fewer rows than the window's height, which the table's `wolf_scroll_to_row` by 100 rows bounds.

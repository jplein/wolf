# A window's rows for its scrollbar

Last verified at commit `961cba306f5b9ecfe07f37874217e05a832096c3`.

`wolf_setup_scroll_rows` in `runtime/nvim/init.lua` counts each window's document in screen rows for its scrollbar, and `wolf_scroll_to_row` scrolls a window to one of them; [the `init.lua` contract](../../specs/init-lua-contract.md#wolf_setup_scroll_rowschan) says what each does. This note holds what was measured on the pinned Neovim 0.12.6 when they were designed, on 2026-12-22.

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

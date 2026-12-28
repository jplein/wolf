# runtime/nvim decisions: the scroll commands

Last verified at commit `9dd1894869378b620dcacea8f321ec80da7d8c7e`.

A part of [the decisions of `runtime/nvim/`](runtime-nvim-decisions.md), the rationale behind the decisions of [`runtime/nvim/README.md`](../runtime/nvim/README.md) that concern Vim's scroll commands in a window that edits in place and the keys that scroll a preview's page.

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

A callback that acts refits its window and ends with `nvim__redraw({ win = win, valid = true, flush = true })`, since a key that changes nothing on screen otherwise reaches no flush, and core publishes a frame only at one ([The refit](runtime-nvim-decisions-edit-in-place.md#the-refit)). A stand-in `<C-e>` that notified and then made that call printed its notification, a `win_viewport` and a `flush`. After `jj<C-e>` it printed both `CursorMoved` refits, the notification, a `win_viewport`, a `grid_cursor_goto` and one `flush`:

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

## The pager keys

A scratch shows only in a preview window, so a mapping of the scratch acts exactly where a page is a preview's. [The scroll commands](#the-scroll-commands) are global and decide by window because one buffer can show in place in one window and plain in another, which a scratch cannot. So a preview's [keys](../specs/preview-navigation.md#the-keys) are the scratch's own, which `wolf_ensure_preview_buf` maps when it makes a scratch, one made again after `:bdelete` or `:bwipeout` included.

A buffer-local mapping beats a global one ([A scratch's mappings](preview-navigation-measurements-scroll.md#a-scratchs-mappings)), so without a check a user's global mapping of a key would lose in a scratch alone. So `init.lua` records each key's global Normal-mode mapping once its own keys are mapped and before `init_user.lua` runs, and a new scratch skips a key whose global mapping, read in that scratch before it holds a mapping of its own, differs from the one recorded.

The preview keeps its own [running counts](../specs/preview-navigation.md#the-running-counts), not those of a window that edits in place, which exist only for a window `wolf_set_in_place` lists and whose `<C-d>` moves the cursor by a held view. A preview's half and page steps are counted as steps, which its page turns into cells as it runs them, so no key waits on a view.

`gg` and `G` raise `follow` even when the cursor stays, since a move to where the cursor stands fires no `CursorMoved`, and `1gg` must still take the page to its top and `G` to its end. The moves Wolf makes raise none: a follow of the view's drag would scroll the page for a move its own scroll made, `H`, `M` and `L` pick a line in view, and an alignment places the cursor's place itself.

`H`, `M` and `L` add a jump, as Neovim's own do, so `<C-o>` returns from one. They act in Normal mode alone, so each can run `normal! m'` before it moves, which the expression mappings of a window that edits in place cannot, since those must also act as motions after an operator and in Visual mode.

### The view's drag

`wolf_set_pager_view` drags the cursor in Neovim, against the cursor as Neovim holds it when the view lands, so a move made after core last read the cursor is never undone by a stale one. It drags at each view a front-end forwards, the frames of an animated scroll included, and not once a scroll settles ([A wheel's scroll](preview-navigation-measurements-scroll.md#a-wheels-scroll)).

A settle would need a timer in each front-end, and a key typed before it fired would search from a cursor out of view. Each front-end's `ViewAsks` keeps one ask of a page out, so a scroll sends a stream of views that the page's answers bound.

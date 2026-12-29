# Preview navigation measurements: search

Last verified at commit `219c49a55567905241e5c079e585db84f7dc5554`.

It holds what search in a preview, as [Preview navigation](../specs/preview-navigation.md#search) specifies it, rests on. Each command runs from the repository root on the macOS worker, through `nix develop --command`, with Neovim as `tools/nvim-probe.sh` resolves it. `$p` is a scratch directory made with `mktemp -d "${TMPDIR:-/tmp}/x.XXXXXX"`, holding the files of [The Lua files](#the-lua-files).

Every command ran on 2026-12-28 at `d17ef4fe`, whose `init.lua` sends no `wolf_pager` report while a line is open. On the macOS worker on 2026-12-28, at the commit above, the two `--wolf` commands of [The reports around a search line](#the-reports-around-a-search-line) were run again, and that section quotes both runs.

## The cursor while a pattern is typed

The cursor and `@/` at each key, in plain Neovim with a UI attached:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x10 --only '' --lua "$p/m1.lua" --ex 'let @/ = "beta"' --keys '/' --keys 'f' --keys 'o' --keys 'o' --eval 'g:rec' --eval 'g:moved' --keys '<Esc>' --eval '[line("."), col("."), g:moved, getreg("/")]' --keys '/foo<CR>' --eval 'g:rec' --eval '[line("."), col("."), g:moved, getreg("/")]'
```

It printed:

```
[["f",3,8,[3,7],"beta"],["fo",3,9,[3,8],"beta"],["foo",3,10,[3,9],"beta"]]
1
[1,1,1,"beta"]
[["f",3,8,[3,7],"beta"],["fo",3,9,[3,8],"beta"],["foo",3,10,[3,9],"beta"],["f",1,1,[1,0],"beta"],["fo",1,1,[1,0],"beta"],["foo",1,1,[1,0],"beta"]]
[3,7,2,"foo"]
```

At a `CmdlineChanged` of a key that came alone, `nvim_win_get_cursor` reads the byte past the match the line would land on, `foo` being bytes 6 to 8 of line 3, and `@/` still reads the pattern before. `<Esc>` puts the cursor back with no `CursorMoved`. In `/foo<CR>` sent at once no key moved the cursor, and the landing fired one `CursorMoved`.

The same command without `--ui` read `[1,0]` at the `f` and `fo` keys, for a reason not measured, so every search premise here is measured with `--ui`, as core attaches one.

A match that ends its line, and `SafeState` in Command-line mode:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x10 --only '' --lua "$p/m4.lua" --keys '/' --keys 'f' --keys 'o' --keys 'o' --keys '<C-g>' --eval 'g:rec' --eval 'nvim_win_get_cursor(0)' --keys '<Esc>' --eval 'g:rec[-1:]' --eval 'nvim_win_get_cursor(0)'
```

It printed `[["safe","",[1,0]],["safe","",[1,0]],["changed","f",[2,9]],["safe","f",[2,9]],["safe","f",[2,9]],["changed","fo",[2,10]],["safe","fo",[2,10]],["safe","fo",[2,10]],["changed","foo",[2,11]],["safe","foo",[2,11]],["safe","foo",[2,11]],["safe","foo",[3,8]],["safe","foo",[3,8]]]`, `[3,8]`, `[["leave","foo",[3,8]]]` and `[1,0]`.

So `SafeState` runs as a line opens and after each key's `CmdlineChanged`, with the cursor that key left. `foo` ending the 11-byte line `epsilon foo` leaves the cursor at column 11, past the line's last byte. `<C-g>` moves it with no `CmdlineChanged`, and `CmdlineLeave` still reads the line's cursor.

`'incsearch'` off:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x10 --only '' --lua "$p/m1.lua" --ex 'set noincsearch' --keys '/' --keys 'f' --keys 'o' --keys 'o' --eval 'g:rec' --keys '<CR>' --eval '[line("."), col(".")]'
```

It printed `[["f",1,1,[1,0],""],["fo",1,1,[1,0],""],["foo",1,1,[1,0],""]]` and `[3,7]`: nothing moves until `<CR>`.

## A window that is not current

Two windows on one buffer, in plain Neovim, with `Search`, `IncSearch` and `CurSearch` given colours apart:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x20 --hl --only hl_group_set,grid_line,win_pos --lua "$p/m6.lua" --ex 'hi CurSearch guibg=#ff0000' --ex 'hi IncSearch guibg=#00ff00' --ex 'hi Search guibg=#0000ff' --keys '/' --keys 'l' --keys 'i' --keys 'n' --keys 'e' --eval '"after line"' --eval '[line("w0", 1000), line("w0", 1001), line("."), win_getid(), nvim_win_get_cursor(1000)]'
```

Among its lines it printed `win_pos [4,1001,0,0,40,9]`, `win_pos [2,1000,10,0,40,9]`, `hl_group_set ["CurSearch",59]`, `hl_group_set ["IncSearch",60]` and `hl_group_set ["Search",61]`. The last `grid_line` of rows 0 and 1 at column 3 before `"after line"` were `grid_line 4 0 3 [["e",61]]`, `grid_line 4 1 3 [["e",60]]`, `grid_line 2 0 3 [["e",59]]` and `grid_line 2 1 3 [["e",61]]`, and then it printed `[1,1,2,1001,[1,0]]`.

So in window 1000, which is not current, the landing match on line 2 is drawn in `Search` and the match under that window's own cursor, on line 1, in `CurSearch`. Neither window's view moved.

## The reports around a search line

`init.lua`'s reports around a line in a preview's window, through `--wolf`:

```sh
nix develop --command tools/nvim-probe.sh --wolf --ui 40x10 --only wolf_pager,wolf_search_matches --lua "$p/m2.lua" --keys 'j' --eval '[line("."), col("."), g:moved]' --keys '/' --keys 'f' --keys 'o' --keys 'o' --eval '[mode(), line("."), col(".")]' --keys '<Esc>' --eval '[mode(), line("."), col("."), g:moved]' --keys '/foo<CR>' --eval '[line("."), col("."), g:moved]' --keys '/zzz<CR>' --eval '[line("."), col("."), g:moved, v:errmsg]'
```

At `d17ef4fe` it printed:

```
wolf_pager [1000,3,1,0,1,0,0,0,0,0,0,""]
[2,3,1000]
wolf_pager [1000,3,1,0,5,0,0,0,0,0,0,""]
wolf_pager [1000,3,1,0,5,0,1,1,0,0,0,""]
[1,1,1]
["c",3,10]
["n",1,1,1]
wolf_pager [1000,3,3,6,5,1,1,1,0,0,0,""]
[3,7,2]
[3,7,2,"E486: Pattern not found: zzz"]
```

So `<Esc>` fires no `CursorMoved`, `/foo<CR>` sent at once sends one report with `follow` raised, and `/zzz<CR>`, which finds nothing, fires no `CursorMoved`. At the commit above it printed:

```
wolf_pager [1000,3,1,0,1,0,0,0,0,0,0,"",false,false,0,false]
[2,3,1000]
wolf_pager [1000,3,1,0,5,0,0,0,0,0,0,"",false,false,0,false]
wolf_search_matches [3,2,[]]
wolf_pager [1000,3,1,0,5,0,1,1,0,0,0,"",false,false,0,false]
[1,1,1]
wolf_pager [1000,3,1,0,5,0,1,1,0,0,0,"",true,true,0,false]
wolf_search_matches [3,2,[3,6,1,5,8,1]]
wolf_pager [1000,3,3,7,5,0,1,1,0,0,0,"",true,false,0,false]
wolf_search_matches [3,2,[3,6,2,5,8,2]]
wolf_pager [1000,3,3,8,5,0,1,1,0,0,0,"",true,false,0,false]
wolf_search_matches [3,2,[3,6,3,5,8,3]]
wolf_pager [1000,3,3,9,5,0,1,1,0,0,0,"",true,false,0,false]
["c",3,10]
wolf_search_matches [3,2,[]]
wolf_pager [1000,3,1,0,5,0,1,1,0,0,0,"",false,false,1,true]
["n",1,1,1]
wolf_search_matches [3,2,[3,6,1,5,8,1]]
wolf_search_matches [3,2,[3,6,2,5,8,2]]
wolf_search_matches [3,2,[3,6,3,5,8,3]]
wolf_pager [1000,3,3,6,5,1,1,1,0,0,0,"",false,false,2,false]
[3,7,2]
wolf_search_matches [3,2,[]]
wolf_search_matches [3,2,[]]
wolf_search_matches [3,2,[]]
wolf_pager [1000,3,3,6,5,1,1,1,0,0,0,"",false,false,3,true]
[3,7,2,"E486: Pattern not found: zzz"]
```

The scratch, buffer 3, takes the typed pattern's list at each key. The line reports `search` and `back` as it opens and at each key, and `<Esc>` lands it with `land_back` set and `follow` as it stood. `/foo<CR>` lands with `land_back` clear and `follow` raised, and `/zzz<CR>` with `land_back` set.

A landing on its own start, and a key that matches nothing, through `--wolf`:

```sh
nix develop --command tools/nvim-probe.sh --wolf --ui 40x10 --only wolf_pager --lua "$p/m2.lua" --ex 'call cursor(2, 1)' --eval '[line("."), col("."), g:moved]' --keys '/alpha<CR>' --eval '[line("."), col("."), g:moved, v:errmsg]' --keys 'n' --eval '[line("."), col("."), g:moved]' --keys '/' --keys 'f' --keys 'o' --keys 'o' --eval '[mode(), line("."), col("."), g:moved]' --keys '<CR>' --eval '[mode(), line("."), col("."), g:moved]' --keys '/' --keys 'f' --keys 'o' --keys 'o' --keys 'x' --eval '[mode(), line("."), col("."), g:moved]' --keys '<BS>' --eval '[mode(), line("."), col("."), g:moved]' --keys '<Esc>' --eval '[mode(), line("."), col("."), g:moved]'
```

At `d17ef4fe`, after the setup's three reports, it printed `[2,1,2]`, `[2,1,2,""]`, `[2,1,2]`, `["c",3,10,2]`, `wolf_pager [1000,3,3,6,5,2,0,0,0,0,0,""]`, `["n",3,7,3]`, `["c",3,7,3]`, `["c",5,11,3]` and `["n",3,7,3]`. So `/alpha<CR>` on the only `alpha`, from its start, and `n` there, move nothing and fire no `CursorMoved`. `<CR>` after keys typed alone fires one `CursorMoved`, `foox` puts the cursor back where the line opened, and `<Esc>` fires no `CursorMoved`.

At the commit above, after the same setup reports, it printed:

```
[2,1,2]
wolf_pager [1000,3,2,0,5,1,0,0,0,0,0,"",false,false,1,true]
[2,1,2,""]
[2,1,2]
wolf_pager [1000,3,2,0,5,1,0,0,0,0,0,"",true,true,1,true]
wolf_pager [1000,3,3,7,5,1,0,0,0,0,0,"",true,false,1,true]
wolf_pager [1000,3,3,8,5,1,0,0,0,0,0,"",true,false,1,true]
wolf_pager [1000,3,3,9,5,1,0,0,0,0,0,"",true,false,1,true]
["c",3,10,2]
wolf_pager [1000,3,3,6,5,2,0,0,0,0,0,"",false,false,2,false]
["n",3,7,3]
wolf_pager [1000,3,3,6,5,2,0,0,0,0,0,"",true,true,2,false]
wolf_pager [1000,3,5,9,5,2,0,0,0,0,0,"",true,false,2,false]
wolf_pager [1000,3,5,10,5,2,0,0,0,0,0,"",true,false,2,false]
wolf_pager [1000,3,5,11,5,2,0,0,0,0,0,"",true,false,2,false]
wolf_pager [1000,3,5,10,5,2,0,0,0,0,0,"",true,false,2,false]
wolf_pager [1000,3,3,6,5,2,0,0,0,0,0,"",true,true,2,false]
["c",3,7,3]
wolf_pager [1000,3,5,11,5,2,0,0,0,0,0,"",true,false,2,false]
wolf_pager [1000,3,5,10,5,2,0,0,0,0,0,"",true,false,2,false]
["c",5,11,3]
wolf_pager [1000,3,3,6,5,2,0,0,0,0,0,"",false,false,3,true]
["n",3,7,3]
```

`/alpha<CR>` from its own start lands with `land_back` set, `n` there sends nothing, and `<CR>` after keys typed alone lands with `land_back` clear. `foox` reports `back` set at the cursor where the line opened, and `<Esc>` lands with `land_back` set. A key can send more than one report: `x` sent `[5,10]` before `[3,6]`, and `<BS>` `[5,11]` and then `[5,10]`, the last byte of the line whose end `foo` matches, for a reason not measured.

`SafeState` after a request, in plain Neovim:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x10 --only '' --lua "$p/m5a.lua" --eval 'g:safe' --eval 'g:safe' --lua "$p/m5b.lua" --eval 'g:safe' --eval 'g:safe'
```

It printed `2`, `4`, `6`, `8` and `10`. `SafeState` runs after each request, an edit made by one included, so core's write of a scratch, a request, is followed by the `SafeState` that sends the scratch's list at its new tick.

## The Lua files

Each is written with a quoted heredoc:

```lua
-- m1.lua
vim.api.nvim_buf_set_lines(0, 0, -1, false, { "alpha one", "beta two", "gamma foo here", "delta", "epsilon foo" })
vim.g.rec = {}
vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function()
  local r = vim.g.rec
  r[#r + 1] = { vim.fn.getcmdline(), vim.fn.line("."), vim.fn.col("."), vim.api.nvim_win_get_cursor(0), vim.fn.getreg("/") }
  vim.g.rec = r
end })
vim.g.moved = 0
vim.api.nvim_create_autocmd("CursorMoved", { callback = function() vim.g.moved = vim.g.moved + 1 end })
-- m2.lua
local file = vim.fn.tempname() .. ".md"
vim.fn.writefile({ "# Doc", "", "alpha one", "", "gamma foo here", "", "delta", "", "epsilon foo" }, file)
vim.cmd.edit(file)
local source = vim.api.nvim_get_current_buf()
local scratch = _G.wolf_open_preview()
_G.wolf_set_preview_text(source, 0, 0, 0, -1, { "Doc", "alpha one", "gamma foo here", "delta", "epsilon foo" })
vim.g.moved = 0
vim.api.nvim_create_autocmd("CursorMoved", { callback = function() vim.g.moved = vim.g.moved + 1 end })
return { source, scratch, vim.api.nvim_get_current_win() }
-- m4.lua
vim.api.nvim_buf_set_lines(0, 0, -1, false, { "alpha one", "epsilon foo", "zeta fooé", "x" })
vim.g.rec = {}
local function rec(name)
  local r = vim.g.rec
  r[#r + 1] = { name, vim.fn.getcmdline(), vim.api.nvim_win_get_cursor(0) }
  vim.g.rec = r
end
vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function() rec("changed") end })
vim.api.nvim_create_autocmd("SafeState", { callback = function() if vim.fn.mode() == "c" then rec("safe") end end })
vim.api.nvim_create_autocmd("CmdlineLeave", { callback = function() rec("leave") end })
-- m5a.lua
vim.g.safe = 0
vim.api.nvim_create_autocmd("SafeState", { callback = function() vim.g.safe = vim.g.safe + 1 end })
-- m5b.lua
vim.api.nvim_buf_set_lines(0, 0, -1, false, { "x" })
return vim.g.safe
-- m6.lua
local lines = {}
for n = 1, 40 do lines[n] = "line " .. n .. " text" end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.cmd("split")
return { vim.api.nvim_get_current_win(), vim.fn.win_getid(2) }
```

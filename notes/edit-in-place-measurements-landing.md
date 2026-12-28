# The landing range of a search line

Last verified at commit `955cc18e62e307ae34d3779c5394054c53b3020a`.

It holds the measurements behind [the landing range](../specs/page-search.md#the-landing-range) of a `/` or `?` line: where Neovim leaves the cursor and the view at a key, when a frame reaches the UI against the rows of its key, the grid cursor while a line is open, a search back from the cursor, a key typed with others pending, and where Neovim's view puts a block and a page puts the range.

Each ran on macOS through `tools/nvim-probe.sh`, against the pinned Neovim 0.12.6, as the opening of [Edit in place measurements](edit-in-place-measurements.md) says of that note's, but the page's, which ran through `tools/webview-probe.sh` in WebKit on macOS and WebKitGTK on Linux.

Each ran from the repository root, over a scratch directory that holds the scripts its command names, given under [The scripts](#the-scripts) or in its own section:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
```

## The scripts

`plain.lua` holds two hundred `row k` lines, a code block at lines 141 to 160, `zeta` on lines 150 and 170, and `next line` on line 171, and records at each `CmdlineChanged` the line, `@/`, the cursor and the window's first and last lines:

```lua
local lines = {}
for i = 1, 200 do lines[i] = "row " .. i end
for i = 141, 160 do lines[i] = "  code line " .. i end
lines[150] = "  code line 150 zeta one"
lines[170] = "row 170 zeta two"
lines[171] = "next line"
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch, vim.o.scrolloff = true, true, 0
vim.fn.setreg("/", "oldpat")
_G.ev = {}
vim.api.nvim_create_autocmd("CmdlineChanged", {
  callback = function()
    _G.ev[#_G.ev + 1] = string.format("%s @/=%s cur=%d:%d w0=%d w$=%d", vim.fn.getcmdline(), vim.fn.getreg("/"),
      vim.fn.line("."), vim.fn.col("."), vim.fn.line("w0"), vim.fn.line("w$"))
  end,
})
```

`note.lua` notifies `probe_changed` with the line, `line("w0")` and `line(".")` at each `CmdlineChanged`, and flushes nothing:

```lua
local g = vim.api.nvim_create_augroup("ProbeNote", { clear = true })
vim.api.nvim_create_autocmd("CmdlineChanged", { group = g, callback = function()
  vim.rpcnotify(0, "probe_changed", vim.fn.getcmdline(), vim.fn.line("w0"), vim.fn.line("."))
end })
```

`vend.lua` records at each `CmdlineChanged` the mode, `line("v")`, the cursor and a search back for `zeta`:

```lua
_G.vend = {}
local g = vim.api.nvim_create_augroup("ProbeVend", { clear = true })
vim.api.nvim_create_autocmd("CmdlineChanged", { group = g, callback = function()
  local back = vim.fn.searchpos("zeta", "bnW")
  _G.vend[#_G.vend + 1] = string.format("%s mode=%s v=%d cur=%d:%d back=%d:%d", vim.fn.getcmdline(),
    vim.api.nvim_get_mode().mode, vim.fn.line("v"), vim.fn.line("."), vim.fn.col("."), back[1], back[2])
end })
```

`evs.lua` notifies `probe_ev` with each event's name, `mode(1)`, `line("w0")` and the cursor:

```lua
local g = vim.api.nvim_create_augroup("ProbeEvs", { clear = true })
for _, name in ipairs({ "CmdlineChanged", "CursorMoved", "WinScrolled", "SafeState", "CursorMovedC" }) do
  pcall(vim.api.nvim_create_autocmd, name, { group = g, callback = function()
    vim.rpcnotify(0, "probe_ev", name, vim.fn.mode(1), vim.fn.line("w0"), vim.fn.line("."), vim.fn.col("."))
  end })
end
```

`zeta.lua` holds the text of `zeta_text` in [`common/mod.rs`](../crates/wolf-core/tests/common/mod.rs), `# Search`, a blank line, then `para k` at line `2k + 1` with a blank line after each but the last and `para 25 zeta` at line 51, and puts the cursor on line 5. It records the line, the cursor and `state()` at each `CmdlineChanged`:

```lua
local lines = { "# Search", "" }
for k = 1, 30 do
  lines[#lines + 1] = k == 25 and "para 25 zeta" or ("para " .. k)
  if k < 30 then lines[#lines + 1] = "" end
end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch, vim.o.scrolloff = true, true, 0
vim.fn.cursor(5, 1)
_G.at = {}
vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function()
  _G.at[#_G.at + 1] = vim.fn.getcmdline() .. "=" .. vim.fn.line(".") .. ":" .. vim.fn.col(".") .. ":" .. vim.fn.state()
end })
```

## The cursor and the view at a key

```sh
r='luaeval("_G.ev[#_G.ev]")'
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/plain.lua" --keys 5G --keys '/zeta' \
  --eval "$r" --keys '<Esc>' --eval '[line("."), line("w0"), getreg("/")]'
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/plain.lua" --keys 145G --keys '/zeta' --eval "$r" --keys '<Esc>'
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/plain.lua" --keys 5G --keys '/two\nnext' --eval "$r" --keys '<Esc>'
```

They printed, in order:

```text
"zeta @/=oldpat cur=150:21 w0=144 w$=156"
[5,1,"oldpat"]
"zeta @/=oldpat cur=150:21 w0=139 w$=151"
"two\\nnext @/=oldpat cur=171:5 w0=164 w$=176"
```

`zeta` stands at columns 17 to 20 of line 150, so once Neovim has searched for the typed text, the cursor reads the end of the match the search would land on, not its start, and on its last line for `two\nnext`, which runs from line 170 into 171. Neovim centres a match outside the window, as the first command's, and scrolls nothing for one the window already shows, as the second's. After `<Esc>` the cursor and the view are back where the line opened, and `@/` holds the search before.

The same holds with an offset or a `;` chain typed after the pattern, and for a `?` line and a count, and with no match the cursor stands where the line opened:

```sh
r='luaeval("_G.ev[#_G.ev]")'
for k in '/zeta/' '/zeta/e' '/zeta/;/two' '/zeta\|' '?zeta' '/zzz' '3/row 1'; do
  nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/plain.lua" --keys 5G --keys "$k" \
    --eval "$r" --keys '<Esc>' --eval '[line("."), line("w0")]'
done
```

It printed these, in order, each followed by `[5,1]`:

```text
"zeta/ @/=oldpat cur=150:21 w0=144 w$=156"
"zeta/e @/=oldpat cur=150:21 w0=144 w$=156"
"zeta/;/two @/=oldpat cur=170:17 w0=164 w$=176"
"zeta\\| @/=oldpat cur=5:2 w0=1 w$=13"
"zeta @/=oldpat cur=170:13 w0=164 w$=176"
"zzz @/=oldpat cur=5:1 w0=1 w$=13"
"row 1 @/=oldpat cur=12:6 w0=1 w$=13"
```

In a line entered from Visual mode, `line("v")` reads the selection's other end, and otherwise the cursor's line, with `mode()` reading `c` in every case:

```sh
r='luaeval("table.concat(_G.vend, \" | \")")'
for k in 'v/zeta' 'Vj/zeta' 'd/zeta' '/zeta'; do
  nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/plain.lua" --lua "$p/vend.lua" --keys 5G \
    --keys "$k" --eval "$r" --keys '<Esc>' --eval '[line("."), line("v"), mode(1), getreg("/"), histnr("/")]'
done
```

For `v/zeta` it printed `"… zeta mode=c v=5 cur=150:21 back=150:17"` and `[5,5,"v","oldpat",1]`. For `Vj/zeta` it printed `v=5` with the cursor at `6:1` before the search and `150:21` after, and `[6,5,"V","oldpat",1]`. For `d/zeta` it printed `"… zeta mode=c v=150 cur=150:21 back=150:17"` and `[5,5,"n","oldpat",1]`, and so for `/zeta`. At the pending keys `z`, `ze` and `zet` it printed `back=0:0` with the cursor at `5:1`.

On `zeta.lua`, with each `--keys` one input, and `r='luaeval("table.concat(_G.at, \" \")")'`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x20 --only '' --lua "$p/zeta.lua" --keys '/' --keys 'p' --keys 'a' \
  --keys 'ra 2' --keys '5' --eval "$r" --keys '<Esc>'
nix develop --command tools/nvim-probe.sh --ui 40x20 --only '' --lua "$p/zeta.lua" --keys '/' --keys '2' --eval "$r" \
  --eval '[line("w0")]' --keys '<Esc>'
nix develop --command tools/nvim-probe.sh --ui 40x20 --only '' --lua "$p/zeta.lua" --keys '/zeta\n\npara 26' --eval "$r" \
  --eval '[line("w0"), line("w$")]' --keys '<Esc>'
nix develop --command tools/nvim-probe.sh --ui 40x20 --only '' --lua "$p/zeta.lua" --keys '/para' --keys '<C-g>' \
  --eval '[line("."), col("."), line("w0")]' --keys '<C-t>' --eval '[line("."), col(".")]' --keys '<Esc>'
nix develop --command tools/nvim-probe.sh --ui 40x20 --only '' --lua "$p/zeta.lua" --keys 'd/zeta' --eval "$r" \
  --keys '<CR>' --eval '[line("."), col("."), getline(5), getline(6), line("$")]'
```

The first printed this record, and the second the record `"2=5:7:xS"`:

```text
"p=7:2:xS pa=7:3:xS par=7:3:mxS para=7:3:mxS para =7:3:mxS para 2=41:7:xS para 25=51:8:xS"
```

The third printed each pending key at `5:1`, then `zeta\\n\\npara 26=53:8:xS`, and `[42,60]`. The fourth printed `[9,5,1]` and `[7,5]`, and the fifth `"z=5:1:moxS ze=5:1:moxS zet=5:1:moxS zeta=51:13:oxS"` and `[5,1,"zeta","",15]`. So `state()` holds `o` in a `d/` line, and `d/zeta<CR>` leaves the cursor where the line opened.

## A frame and the rows of a key

A notification from `CmdlineChanged` of a `/` line reaches the UI before the rows Neovim draws for that key, in the flush that carries them:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only probe_changed,grid_line,win_viewport,flush \
  --lua "$p/plain.lua" --lua "$p/note.lua" --keys 5G --eval '"typed"' --keys '/' --keys 'z' --keys 'eta' \
  --eval '"esc"' --keys '<Esc>'
```

After `"typed"` it printed `flush` three times. The `z` printed `probe_changed ["z",144,150]`, then `grid_line 2 0 0 "  code line 144"` through `grid_line 2 12 0 "  code line 156"`, row 6 `"  code line 150 zeta one"`, then `grid_line 1 13 22 "150,17         76%"`, `win_viewport [2,1000,143,157,149,17,200,143]` and `flush`. The `eta`, one input, printed `probe_changed ["ze",144,150]`, `probe_changed ["zet",144,150]`, `flush`, `probe_changed ["zeta",144,150]`, `grid_line 2 6 17 "eta"`, `win_viewport [2,1000,143,157,149,20,200,0]` and `flush`.

A `?` line keeps that order:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only probe_changed,grid_line,win_viewport,flush \
  --lua "$p/plain.lua" --lua "$p/note.lua" --keys 5G --eval '"typed"' --keys '?' --keys 'z' --keys 'eta' \
  --eval '"esc"' --keys '<Esc>'
```

After `"typed"` it printed `flush` three times. The `z` printed `probe_changed ["z",164,170]`, then `grid_line 2 0 5 "64"` through `grid_line 2 12 5 "76"`, row 6 `grid_line 2 6 4 "170 zeta two"`, then `grid_line 1 13 22 "170,9          87%"`, `win_viewport [2,1000,163,177,169,9,200,163]` and `flush`. The `eta` printed `probe_changed ["ze",164,170]`, `probe_changed ["zet",164,170]`, `flush`, `probe_changed ["zeta",164,170]`, `grid_line 2 6 9 "eta"`, `win_viewport [2,1000,163,177,169,12,200,0]` and `flush`.

`<C-g>` and `<C-t>` fire no `CmdlineChanged`, and a `SafeState` in Command-line mode follows each, before the rows of the move:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only probe_ev,grid_line,flush,win_viewport --lua "$p/plain.lua" \
  --lua "$p/evs.lua" --keys 5G --eval '"typed"' --keys '/zeta' --eval '"cg"' --keys '<C-g>' --eval '"ct"' \
  --keys '<C-t>' --eval '"esc"' --keys '<Esc>'
```

The `/zeta` step printed `CmdlineChanged ["c",144,150,21]` and `CursorMovedC`, then `SafeState ["c",144,150,21]`, all before its rows and `flush`. After `"cg"` it printed `probe_ev ["SafeState","c",144,150,21]` twice and `flush`, then `probe_ev ["SafeState","c",164,170,13]` before `grid_line 2 6 0 "row 170 zeta two        "`, `grid_line 1 13 23 "70,9          87"`, `win_viewport [2,1000,163,177,169,12,200,20]` and `flush`. `<C-t>` printed the same back at `144,150,21`, and no `CmdlineChanged` came after either key.

A `SafeState` also fires in Command-line mode right after `/` alone opens the line, and a `flush` follows it:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only probe_ev,flush --lua "$p/plain.lua" --lua "$p/evs.lua" \
  --keys 5G --eval '"open"' --keys '/' --eval '"done"' --keys '<Esc>'
```

After `"open"` it printed `probe_ev ["SafeState","n",1,5,1]` twice, then `flush`, `probe_ev ["SafeState","c",1,5,1]`, `flush` and `probe_ev ["SafeState","c",1,5,1]` before `"done"`.

## The grid cursor while a line is open

Under the attach core makes, with `ext_messages` and so `ext_cmdline`, Neovim sends no `grid_cursor_goto` while a `/` line is open:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only grid_cursor_goto,cmdline_show,cmdline_pos,flush,probe_changed \
  --lua "$p/plain.lua" --lua "$p/note.lua" --keys 5G --eval '"typed"' --keys '/' --keys 'z' --keys 'zzz' \
  --eval '"esc"' --keys '<Esc>'
```

After `"typed"` it printed only these, then `flush` after `"esc"`:

```text
flush
cmdline_show [[[0,"",0]],0,"/","",0,1,0]
flush
cmdline_show [[[0,"z",0]],1,"/","",0,1,0]
flush
probe_changed ["z",144,150]
cmdline_show …
flush
probe_changed ["zz",144,150]
probe_changed ["zzz",144,150]
cmdline_show [[[0,"zzzz",0]],4,"/","",0,1,0]
flush
probe_changed ["zzzz",1,5]
cmdline_show …
flush
```

## A search back from the cursor

A `searchpos()` inside `CmdlineChanged` changes nothing Neovim draws or lands on:

```sh
for with in no yes; do
  extra=(); [ $with = yes ] && extra=(--lua "$p/vend.lua")
  nix develop --command tools/nvim-probe.sh --ui 40x14 --hl --only grid_line --lua "$p/plain.lua" "${extra[@]}" \
    --keys 5G --eval '"typed"' --keys '/zeta' --eval '"cg"' --keys '<C-g>' --eval '"cr"' --keys '<CR>' \
    --eval '[line("."), col("."), getreg("/"), line("w0")]'
done
```

Both printed row 6 as `[["  code line 150 ",0],["zeta",19],[" one",0]]` after `"typed"` and `[["row 170 ",0],["zeta",19],[" two        ",0]]` after `"cg"`, and `[170,9,"zeta",164]`. `@/` held `oldpat` through the lines of `vend.lua`'s run above.

`searchpos()` applies `'smartcase'`, as Neovim's search does:

```sh
nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["x Zeta", "x zeta", "end"])' \
  --ex 'set ignorecase smartcase' --ex 'call cursor(3, 1)' \
  --eval '[searchpos("Zeta", "bnW"), searchpos("zeta", "bnW"), getreg("/")]'
```

It printed `[[1,3],[2,3],""]`.

## A key typed with others pending

At a key that comes with others pending, `state()` holds `m` and Neovim searches at none. `pend.lua` writes thirty `filler row k` lines, `that one` at line 2, `the middle` at 22 and `that two` at 26, and records at each `CmdlineChanged` the line, the cursor, `state()` and a search back for the line's text:

```lua
local lines = {}
for i = 1, 30 do lines[i] = "filler row " .. i end
lines[2] = "that one"
lines[22] = "the middle"
lines[26] = "that two"
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch = true, true
_G.at = {}
vim.api.nvim_create_autocmd("CmdlineChanged", {
  callback = function()
    local text = vim.fn.getcmdline()
    local back = vim.fn.searchpos(text, "bnW")
    _G.at[#_G.at + 1] = string.format("%s=cur %d:%d state %s back %d:%d", text, vim.fn.line("."), vim.fn.col("."),
      vim.fn.state(), back[1], back[2])
  end,
})
```

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/pend.lua" --keys 20G --keys '/' --keys 't' --keys 'h' \
  --keys 'at' --eval 'luaeval("table.concat(_G.at, \" | \")")' --keys '<Esc>'
```

It printed:

```text
"t=cur 22:2 state xS back 22:1 | th=cur 22:3 state xS back 22:1 | tha=cur 22:3 state mxS back 2:1 | that=cur 26:5 state xS back 26:1"
```

At `tha`, which came with `t` pending, the cursor stood at the end of `th`'s match on line 22, and a search back from it for `tha` found line 2, though Neovim goes on to line 26.

`pendmd.lua` writes the same words as one-line paragraphs under `# Search`, `that one` at line 5, `the middle` at 23 and `that two` at 27, opens on line 21, and reads `state("m")`:

```lua
local lines = { "# Search", "" }
local words = { [2] = "that one", [11] = "the middle", [13] = "that two" }
for k = 1, 30 do
  lines[#lines + 1] = words[k] or ("filler " .. k)
  if k < 30 then lines[#lines + 1] = "" end
end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch, vim.o.scrolloff = true, true, 0
vim.fn.cursor(21, 1)
_G.at = {}
vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function()
  local text = vim.fn.getcmdline()
  local back = vim.fn.searchpos(text, "bnW")
  _G.at[#_G.at + 1] = string.format("%s=%d:%d:[%s]:back %d", text, vim.fn.line("."), vim.fn.col("."), vim.fn.state("m"), back[1])
end })
```

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/pendmd.lua" --keys '/' --keys 't' --keys 'h' \
  --keys 'at' --eval 'luaeval("table.concat(_G.at, \" | \")")' --eval '[line("w0"), line(".")]' --keys '<Esc>' --eval '[line("."), line("w0")]'
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/pendmd.lua" --keys '/that<CR>' \
  --eval 'luaeval("table.concat(_G.at, \" | \")")' --eval '[line("."), col(".")]'
```

The first printed `"t=23:2:[]:back 23 | th=23:3:[]:back 23 | tha=23:3:[m]:back 5 | that=27:5:[]:back 27"`, `[15,27]` and `[21,15]`. The second printed `"t=21:1:[m]:back 5 | th=21:1:[m]:back 5 | tha=21:1:[m]:back 5 | that=21:1:[m]:back 5"` and `[27,1]`. So `state("m")` reads `m` exactly at a key Neovim did not search at, and before any key it searched at the cursor stands where the line opened. A refit at `tha` that read its range from the search back would name lines 5 to 24.

Through `init.lua`, `pdoc.lua` writes that text in a buffer that edits in place, and `ptable.lua` gives it a unit per paragraph:

```lua
-- pdoc.lua: "# Search", then 30 one-line paragraphs: "that one" at line 5, "the middle" at 23, "that two" at 27.
local lines = { "# Search", "" }
local words = { [2] = "that one", [11] = "the middle", [13] = "that two" }
for k = 1, 30 do
  lines[#lines + 1] = words[k] or ("filler " .. k)
  if k < 30 then lines[#lines + 1] = "" end
end
vim.cmd("edit doc.md")
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
wolf_set_in_place({ vim.api.nvim_get_current_win() })
```

```lua
-- ptable.lua
local units = { { 1, 2 } }
for k = 1, 30 do local f = 2 * k + 1; units[#units + 1] = { f, k < 30 and f + 1 or f } end
return wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, units)
```

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --wolf --only wolf_refit --lua "$p/pdoc.lua" --lua "$p/ptable.lua" --keys 21G \
  --eval '"open"' --keys '/' --eval '"t"' --keys 't' --eval '"h"' --keys 'h' --eval '"at"' --keys 'at' --eval '"esc"' --keys '<Esc>'
```

After `"open"` it printed `wolf_refit [1000,2,3,21,22,21,22,2,21,0,0,1,0,0,0,"",0,0,false,false,0,-1,true,-1]`. After `"t"` it printed `wolf_refit [1000,2,3,23,24,23,24,2,21,0,-2,2,0,0,0,"",0,0,false,false,0,-1,true,2]`, and after `"h"` the same. After `"at"`, one input, it printed only `wolf_refit [1000,2,3,27,28,27,28,2,21,0,-6,3,0,0,0,"",0,0,false,false,0,-1,true,6]`, and after `"esc"` `wolf_refit [1000,2,3,21,22,21,22,2,21,0,0,3,0,0,0,"",0,0,false,false,1,-1,false,-1]`.

So Neovim moves neither cursor nor view at a key typed with others pending, and the refit sends nothing then, since the line's window stands as its last refit left it.

Two lines typed in one input, on 2026-12-27 on the macOS worker, over the same scripts:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --wolf --only wolf_refit --lua "$p/pdoc.lua" --lua "$p/ptable.lua" \
  --keys 21G --eval '"go"' --keys '/that<CR>/the' --eval '"esc"' --keys '<Esc>'
```

```text
wolf_refit [1000,2,3,1,2,1,2,2,1,0,0,0,0,0,0,"",0,0,false,false,0,-1,false,-1]
true
wolf_refit [1000,2,3,21,22,21,22,2,21,0,0,1,0,0,0,"",0,0,false,false,0,-1,false,-1]
"go"
wolf_refit [1000,2,3,21,22,21,22,2,21,0,0,1,0,0,0,"",0,0,false,false,0,-1,true,-1]
wolf_refit [1000,2,3,27,28,27,28,2,27,0,0,2,0,0,0,"",0,0,false,false,1,6,false,-1]
wolf_refit [1000,2,3,27,28,27,28,2,27,0,0,2,0,0,0,"",0,0,false,false,1,6,true,-1]
wolf_refit [1000,2,3,23,24,23,24,2,23,0,0,3,0,0,0,"",0,0,false,false,1,6,true,0]
"esc"
wolf_refit [1000,2,3,27,28,27,28,2,27,0,0,3,0,0,0,"",0,0,false,false,2,-1,false,-1]
```

The first line opens with its search set, lands on line 27 with `land` 1 and row 6 and its search unset, and the second opens from there and types `the`, to line 23. So the first line's landing frame comes between the two lines, and a front-end that presents every frame draws that landing before the second line records its position. Only a presentation the front-end skipped leaves the page holding the first line's record as the second line opens, which is why a search frame that lands records anew ([Page rules](../specs/edit-in-place-page.md#page-rules)).

## Neovim's placement in a page

Neovim's window does not always hold a whole block. `para.lua` writes eight paragraphs, `A` to `H`, each followed by a blank line, with `that` in `A` and `than` in `E`. With `g:probe_case` as `H<k>` each paragraph is twenty lines and `than` ends line `k` of `E`, and with `S<k>` each is one line of 150 words and `than` is word `k` of `E`. It records at each `CmdlineChanged` the cursor, the window's lines and the screen rows of `E`'s first and last lines:

```lua
local case = vim.g.probe_case
local lines, first, last = {}, {}, {}
local function add(l) lines[#lines + 1] = l end
for _, name in ipairs({ "A", "B", "C", "D", "E", "F", "G", "H" }) do
  first[name] = #lines + 1
  if case:sub(1, 1) == "S" then
    local words = {}
    for i = 1, 150 do words[i] = "lorem" end
    if name == "A" then words[75] = "that" end
    if name == "E" then words[tonumber(case:sub(2))] = "than" end
    add(table.concat(words, " "))
  else
    for i = 1, 20 do
      local l = "lorem ipsum dolor sit amet consectetur " .. name .. i
      if name == "A" and i == 10 then l = l .. " that" end
      if name == "E" and i == tonumber(case:sub(2)) then l = l .. " than" end
      add(l)
    end
  end
  last[name] = #lines
  add("")
end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch, vim.o.wrap, vim.o.linebreak = true, true, true, true
vim.fn.cursor(1, 1)
_G.ev = {}
local function rows(name)
  local a = vim.fn.screenpos(0, first[name], 1).row
  local b = vim.fn.screenpos(0, last[name], #lines[last[name]]).row
  return string.format("%s lines %d-%d screen rows %d-%d", name, first[name], last[name], a, b)
end
vim.api.nvim_create_autocmd("CmdlineChanged", {
  callback = function()
    _G.ev[#_G.ev + 1] = string.format("[%s] cursor %d:%d, window lines %d-%d; %s", vim.fn.getcmdline(),
      vim.fn.line("."), vim.fn.col("."), vim.fn.line("w0"), vim.fn.line("w$"), rows("E"))
  end,
})
```

```sh
for c in H2 H10 H19 S10 S140; do nix develop --command tools/nvim-probe.sh --ui 80x32 --only '' --ex "let g:probe_case='$c'" \
  --lua "$p/para.lua" --keys '/tha' --keys 'n' --eval 'luaeval("_G.ev[#_G.ev]")' --keys '<Esc>'; done
```

It printed, in order:

- `"[than] cursor 86:47, window lines 71-101; E lines 85-104 screen rows 15-0"`
- `"[than] cursor 94:48, window lines 79-109; E lines 85-104 screen rows 7-26"`
- `"[than] cursor 103:48, window lines 88-118; E lines 85-104 screen rows 0-17"`
- `"[than] cursor 9:59, window lines 7-10; E lines 9-9 screen rows 14-25"`
- `"[than] cursor 9:839, window lines 7-10; E lines 9-9 screen rows 14-25"`

A screen row of `0` is a line the window does not show. In the 31-row window, with twenty-line paragraphs and `E` at lines 85 to 104:

| The match's line | The window's lines | Lines of the block the window lacks |
| ---------------- | ------------------ | ----------------------------------- |
| 86               | 71 to 101          | 102 to 104                          |
| 94               | 79 to 109          | none                                |
| 103              | 88 to 118          | 85 to 87                            |

With each paragraph one long line of twelve rows, the window held the whole paragraph wherever the match was.

In a page, `place.js` presents frames whose `search` is set, with rows the window lacks above or below the window, an `anchor` below `0`, and a range near the document's start and its end. It scrolls to Neovim's placement itself, so what it reads does not rest on the page's own rules for such a frame, and reads where the window's rows and the lacked rows stand against the viewport's top. `doc.md` is `for k in $(seq 1 80); do printf 'Paragraph %02d holds plain words.\n\n' "$k"; done > "$p/doc.md"`, and `place.js` is:

```js
const L = window.__wolfInPlace;
let m = L.metrics();
for (let i = 0; m === null && i < 50; i++) {
  await document.fonts.ready;
  await new Promise((r) => setTimeout(r, 100));
  m = L.metrics();
}
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const out = { metrics: m, innerHeight, cases: [] };
const cases = [
  { name: "top-lack", first: 59, last: 60, rows: 20, anchor: 3, lines: 17 },
  { name: "bottom-lack", first: 59, last: 60, rows: 60, anchor: 10, lines: m.rows },
  { name: "below-0", first: 59, last: 60, rows: 2, anchor: -5, lines: 7 },
  { name: "start-clamp", first: 3, last: 4, rows: 2, anchor: -12, lines: 14 },
  { name: "end-clamp", first: 159, last: 159, rows: 20, anchor: 3, lines: 17 },
];
for (const c of cases) {
  const lines = [];
  for (let k = 0; k < c.lines; k++) lines.push(c.anchor + k < 0 ? [] : [run("row " + k)]);
  const p = { frame: { version: 1, first: c.first, last: c.last, rows: c.rows, anchor: c.anchor, act: 1, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false, land: { seq: 0, row: null }, search: true }, lines, cursor: null, focused: true };
  L.present(p);
  const slot = L.slot();
  const max = document.documentElement.scrollHeight - innerHeight;
  const placement = Math.round(slot.top + c.anchor * m.height);
  const target = Math.min(Math.max(placement, 0), Math.max(0, max));
  window.scrollTo(0, target);
  const first = Math.max(0, -c.anchor);
  const tops = [first, c.lines - 1].map((k) => {
    const b = L.cell(k, 0);
    return b && [k, b.top];
  });
  out.cases.push({
    name: c.name,
    slotTop: slot.top,
    slotHeight: slot.height,
    max,
    placement,
    scrollY,
    tops,
    lackAbove: c.anchor > 0 ? [slot.top - scrollY, slot.top + c.anchor * m.height - scrollY] : null,
    lackBelow: c.anchor + c.lines < c.rows ? [slot.top + (c.anchor + c.lines) * m.height - scrollY, slot.top + c.rows * m.height - scrollY] : null,
  });
}
return out;
```

`nix develop --command tools/webview-probe.sh --markdown "$p/doc.md" --js-file "$p/place.js"`, at 800x600 in Traditional, printed in WebKit:

```text
{"metrics":{"width":8.40000732421875,"height":24,"columns":95,"rows":29},"innerHeight":600,"cases":[{"name":"top-lack","slotTop":696,"slotHeight":480,"max":1776,"placement":768,"scrollY":768,"tops":[[0,0],[16,384]],"lackAbove":[-72,0],"lackBelow":null},{"name":"bottom-lack","slotTop":696,"slotHeight":1440,"max":2736,"placement":936,"scrollY":936,"tops":[[0,0],[28,672]],"lackAbove":[-240,0],"lackBelow":[696,1200]},{"name":"below-0","slotTop":696,"slotHeight":48,"max":1344,"placement":576,"scrollY":576,"tops":[[5,120],[6,144]],"lackAbove":null,"lackBelow":null},{"name":"start-clamp","slotTop":24,"slotHeight":48,"max":1344,"placement":-264,"scrollY":0,"tops":[[12,24],[13,48]],"lackAbove":null,"lackBelow":null},{"name":"end-clamp","slotTop":1896,"slotHeight":480,"max":1776,"placement":1968,"scrollY":1776,"tops":[[0,192],[16,576]],"lackAbove":[120,192],"lackBelow":null}]}
```

The same command in WebKitGTK on Linux printed the same, but for the cell's width, `8.39996337890625`.

Unclamped, window row `k` stands `k` cells below the viewport's top, and every row the window lacks lies outside the viewport, above it or below 600 px, but where these findings show:

- The grid holds `ceil(600 / 24) + OVERSCAN_ROWS` = 29 rows for 25 rows of viewport, so window rows 25 to 28 lie below it, and Neovim puts a match just below its view on the window's last row ([A match just below the view](edit-in-place-measurements-search.md#a-match-just-below-the-view)). At Neovim's placement such a row is out of view.
- At the clamp at the document's end, rows the window lacks stand in the viewport, `"lackAbove":[120,192]`, so they show with no scroll by the user.

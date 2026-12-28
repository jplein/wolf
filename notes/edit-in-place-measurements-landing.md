# The landing range of a search line

Last verified at commit `57c71fe852900eea1f951f68ac7136aa60eb2342`.

It holds the measurements behind [the landing range](../specs/page-search.md#the-landing-range) of a `/` or `?` line: where Neovim leaves the cursor and the view at a key, when a frame reaches the UI against the rows of its key, the grid cursor while a line is open, and a search back from the cursor. Each ran on macOS through `tools/nvim-probe.sh`, against the pinned Neovim 0.12.6, as the opening of [Edit in place measurements](edit-in-place-measurements.md) says of that note's.

Each ran from the repository root, over a scratch directory that holds [the scripts](#the-scripts) its command names:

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

`zeta.lua` holds the text of `zeta_text` in [`edit_in_place_incsearch.rs`](../crates/wolf-core/tests/edit_in_place_incsearch.rs), `# Search`, a blank line, then `para k` at line `2k + 1` with a blank line after each but the last and `para 25 zeta` at line 51, and puts the cursor on line 5. It records the line, the cursor and `state()` at each `CmdlineChanged`:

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

## Neovim's placement in a page

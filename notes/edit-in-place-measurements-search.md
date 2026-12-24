# Search on an edit-in-place page

Last verified at commit `447a157ccc4865b7be0375f573ff1bdb7a3239a0`.

It holds the measurements behind the search matches an edit-in-place page paints and its tentative match: which events follow each search command, what a send of the matches and a window's match string cost, what `matchbufline()` finds, a write's tick, and the view while a search pattern is typed. Each ran as the opening of [Edit in place measurements](edit-in-place-measurements.md) says of that note's.

## Search matches

On a 6,000-line buffer `matchbufline()` returned 6,000 matches of a literal word in 5.4 ms, and 12,000 matches of a very-magic alternation in 36 ms.

The probes below ran from the repository root, on macOS unless a line says otherwise. Each script is written with a quoted heredoc into one scratch directory:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
```

### Which event follows each command

`events.lua` records the events that fire, and `SafeState` with `v:hlsearch` and `@/`:

```sh
cat > "$p/events.lua" <<'EOF'
_G.seen = {}
local g = vim.api.nvim_create_augroup("Probe", { clear = true })
for _, name in ipairs({ "SafeState", "CursorMoved", "CmdlineLeave", "OptionSet", "TextChanged", "TextChangedI" }) do
  vim.api.nvim_create_autocmd(name, { group = g, callback = function()
    _G.seen[#_G.seen + 1] = name == "SafeState" and ("SafeState(" .. vim.v.hlsearch .. "," .. vim.fn.getreg("/") .. ")") or name
  end })
end
vim.api.nvim_buf_set_lines(0, 0, -1, false, { "alpha one", "beta two", "alpha beta", "gamma" })
EOF
steps=()
for k in '/alpha<CR>' '?beta<CR>' '*' '#' ':nohlsearch<CR>' 'n' ':let @/ = "gamma"<CR>' ':set ignorecase<CR>' 'ggAx'; do
  steps+=(--ex 'lua _G.seen = {}' --keys "$k" --eval 'luaeval("table.concat(_G.seen, \" \")")')
done
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --lua "$p/events.lua" "${steps[@]}"
```

It printed one line per command. `SafeState(1,alpha)` follows `/alpha<CR>`, `SafeState(1,beta)` follows `?beta<CR>`, and `SafeState(1,\<beta\>)` follows `*` and `#`. `:nohlsearch` gives `SafeState(0,…)` with only `CmdlineLeave` before it, and `n` gives `SafeState(1,…)`.

`:let @/ = "gamma"` gives `SafeState(1,gamma)`, `:set ignorecase` gives `OptionSet` then `SafeState`, and `ggAx` gives `CursorMovedI TextChangedI SafeState`. An earlier probe showed one `SafeState` after each Insert-mode key of `Aab`.

### What one send costs

`cost.lua` times one unbounded `matchbufline()` of 20,000 literal matches, one per line, with the flatten and the `rpcnotify`:

```sh
cat > "$p/cost.lua" <<'EOF'
local lines = {}
for i = 1, 20000 do lines[i] = "alpha line " .. i .. " of the document" end
local buf = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
vim.bo[buf].filetype = "markdown"
local out = {}
for run = 1, 7 do
  local t0 = vim.uv.hrtime()
  local ms = vim.fn.matchbufline(buf, "alpha", 1, "$")
  local t1 = vim.uv.hrtime()
  local flat = {}
  for _, m in ipairs(ms) do
    flat[#flat + 1] = m.lnum
    flat[#flat + 1] = m.byteidx
    flat[#flat + 1] = #m.text
  end
  local t2 = vim.uv.hrtime()
  vim.rpcnotify(0, "wolf_probe_matches", buf, vim.api.nvim_buf_get_changedtick(buf), flat)
  local t3 = vim.uv.hrtime()
  out[#out + 1] = string.format("n=%d match=%.2fms flatten=%.2fms notify=%.2fms total=%.2fms", #ms, (t1 - t0) / 1e6, (t2 - t1) / 1e6, (t3 - t2) / 1e6, (t3 - t0) / 1e6)
end
return out
EOF
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/cost.lua"
```

On Linux it ran through `regina on linux -- sh -c` with the same heredoc. Totals were 6.13–7.51 ms on macOS, the match 4.8–6.1 ms and the notify 1.14–1.29 ms, and 10.02–12.24 ms on Linux.

`bound2.lua` times the bounded scan of `find_matches` in `runtime/nvim/init.lua`, with rounds of 256 lines and the limit read from `g:probe_limit`, at its default of 10,000 without the `--ex`. Over 20,000 lines it times seven runs of each case with the `rpcnotify` and prints the best and the worst:

```sh
cat > "$p/bound2.lua" <<'EOF'
local LIMIT = tonumber(vim.g.probe_limit) or 10000
local ROUND = 256
local buf = vim.api.nvim_get_current_buf()
local function fill(text)
  local lines = {}
  for i = 1, 20000 do lines[i] = string.format(text, i) end
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
end
-- The matches nearest `line`, at most LIMIT counted with empty ones, as flat triples.
local function nearest(pattern, line)
  local last = vim.api.nvim_buf_line_count(buf)
  local found = {}
  local lo, hi = line, line - 1
  while #found < LIMIT and (lo > 1 or hi < last) do
    local round = {}
    local nlo, nhi = math.max(1, lo - ROUND), math.min(last, hi + ROUND)
    if nhi > hi then vim.list_extend(round, vim.fn.matchbufline(buf, pattern, hi + 1, nhi)) end
    if nlo < lo then vim.list_extend(round, vim.fn.matchbufline(buf, pattern, nlo, lo - 1)) end
    lo, hi = nlo, nhi
    local need = LIMIT - #found
    if #round > need then
      table.sort(round, function(a, b) return math.abs(a.lnum - line) < math.abs(b.lnum - line) end)
      for i = #round, need + 1, -1 do round[i] = nil end
    end
    vim.list_extend(found, round)
  end
  local flat = {}
  for _, m in ipairs(found) do
    local len = #m.text
    if len > 0 then
      flat[#flat + 1] = m.lnum
      flat[#flat + 1] = m.byteidx
      flat[#flat + 1] = len
    end
  end
  return flat
end
local out = {}
local cases = {
  { "alpha line %d of the document", "alpha", 1 },
  { "alpha line %d of the document", "alpha", 10000 },
  { "alpha line %d of the alpha document", "alpha", 10000 },
  { "alpha line %d of the document", "\\v(alpha|line)", 10000 },
  { "alpha line %d of the document", "\\zs", 10000 },
  { "alpha line %d of the document", "zzz", 10000 },
}
for _, case in ipairs(cases) do
  fill(case[1])
  local best, worst = math.huge, 0
  local n = 0
  for run = 1, 7 do
    local t0 = vim.uv.hrtime()
    local flat = nearest(case[2], case[3])
    vim.rpcnotify(0, "wolf_probe_matches", buf, 1, flat)
    local t = (vim.uv.hrtime() - t0) / 1e6
    n = #flat / 3
    best = math.min(best, t)
    worst = math.max(worst, t)
  end
  out[#out + 1] = string.format("%s / %s @%d: sent=%d best=%.2fms worst=%.2fms", case[1], case[2], case[3], n, best, worst)
end
return out
EOF
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --ex 'let g:probe_limit = 5000' --lua "$p/bound2.lua"
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/bound2.lua"
```

On Linux it ran through `regina on linux -- sh -c` with the same heredoc. At 5,000 the worst totals, macOS then Linux, were:

| Case                                    | macOS   | Linux   |
| --------------------------------------- | ------- | ------- |
| `alpha`, one per line, from line 1      | 2.75 ms | 3.42 ms |
| `alpha`, one per line, from line 10000  | 2.37 ms | 3.98 ms |
| `alpha`, two per line                   | 3.06 ms | 4.19 ms |
| `\v(alpha\|line)` from line 10000       | 6.60 ms | 7.18 ms |
| `\zs` from line 10000, sending no match | 2.61 ms | 2.95 ms |
| `zzz` from line 10000, no match         | 0.43 ms | 0.47 ms |

At 10,000 the alternation reached 12.60 ms on macOS.

### What `search_paint` costs

`crates/wolf-core/examples/search_paint_cost.rs` times one `search_paint` call, on one snapshot of a core over a real Neovim, for a window whose buffer's matches are cut at `MATCH_LIMIT`. Each run printed one line. On macOS, three runs of:

```sh
nix develop --command bazel run -c opt //crates/wolf-core:search_paint_cost
```

```text
search_paint: 5000 matches, a string of 78958 bytes: n=200 min=311us median=327us p90=337us max=364us
search_paint: 5000 matches, a string of 78958 bytes: n=200 min=307us median=322us p90=331us max=336us
search_paint: 5000 matches, a string of 78958 bytes: n=200 min=300us median=316us p90=326us max=349us
```

On Linux:

```sh
regina on linux -- sh -c 'for i in 1 2 3; do cargo run --release --locked -p wolf-core --example search_paint_cost 2>/dev/null; echo "exit=$?"; done'
```

```text
search_paint: 5000 matches, a string of 78958 bytes: n=200 min=316us median=321us p90=326us max=409us
search_paint: 5000 matches, a string of 78958 bytes: n=200 min=325us median=329us p90=333us max=385us
search_paint: 5000 matches, a string of 78958 bytes: n=200 min=316us median=322us p90=329us max=575us
```

Every run exited 0. A memo of each window's last string is warranted only once the lowest of the three medians passes 1,000 µs on either worker. They are 316 µs on macOS and 321 µs on Linux, so `search_paint` holds no memo and builds its string at each call.

### What `matchbufline()` finds

```sh
cat > "$p/facts.lua" <<'EOF'
local buf = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_lines(buf, 0, -1, false, { "foo bar", "baz foo", "Alpha alpha a.c abc" })
local function n(pat, first, last)
  local ok, found = pcall(vim.fn.matchbufline, buf, pat, first or 1, last or "$")
  if not ok then return tostring(found) end
  local out = {}
  for _, m in ipairs(found) do out[#out + 1] = m.lnum .. ":" .. m.byteidx .. ":" .. m.text end
  return table.concat(out, " ")
end
vim.o.ignorecase, vim.o.smartcase = true, true
local facts = {
  ["foo\\nbar"] = n("foo\\nbar"),
  ["\\zs"] = n("\\zs"),
  ["\\("] = n("\\("),
  ["Alpha (ic, scs)"] = n("Alpha"),
  ["\\CAlpha"] = n("\\CAlpha"),
  ["\\CAlpha\\c"] = n("\\CAlpha\\c"),
}
vim.o.magic = false
facts["a.c (nomagic)"] = n("a.c")
vim.o.magic = true
vim.o.ignorecase, vim.o.smartcase = false, false
facts.errmsg = vim.v.errmsg
return facts
EOF
nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --only msg_show --lua "$p/facts.lua"
```

It printed no `msg_show` line, and:

- `foo\nbar` finds nothing, so a match never spans lines;
- `\zs` gives `1:0: 2:0: 3:0:`, one empty match per line;
- `\(` gives `Vim:E54: Unmatched \(` under `pcall`, and `v:errmsg` stays `""`;
- `Alpha`, with `ignorecase` and `smartcase` set, gives `3:0:Alpha 3:6:alpha`, so `smartcase` is ignored;
- `\CAlpha` gives `3:0:Alpha`, and `\CAlpha\c` gives both;
- `a.c` with `nomagic` gives `3:12:a.c 3:16:abc`, so the pattern is read with `'magic'` on.

### Neovim's own error and `v:hlsearch`

With `v:hlsearch` 1, a pattern that does not compile shows no error as Neovim highlights it:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --only msg_show,msg_clear \
  --ex 'call setline(1, ["alpha (", "beta"])' --keys '/alpha<CR>' --eval 'v:hlsearch' \
  --keys ':let @/ = "\\("<CR>' --eval '[v:hlsearch, getreg("/"), v:errmsg]' --keys 'j' --keys 'k' --eval 'v:errmsg'
```

`j` and `k` printed no `msg_show`, and `v:errmsg` stayed `""`, so a test can assert that no error reaches the toast.

`:let @/` after `:nohlsearch` leaves `v:hlsearch` at 0, so only `n` or a new search turns the highlight on again. This printed `1`, `0`, `0`, `1`:

```sh
nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["alpha", "beta"])' \
  --keys '/alpha<CR>' --eval 'v:hlsearch' --keys ':nohlsearch<CR>' --eval 'v:hlsearch' \
  --keys ':let @/ = "beta"<CR>' --eval 'v:hlsearch' --keys 'n' --eval 'v:hlsearch'
```

### `*` and `CurSearch`

```sh
nix develop --command tools/nvim-probe.sh --ui 30x3 --wolf --hl --only grid_line \
  --ex 'call setline(1, ["Alpha alpha"])' --ex 'set ignorecase smartcase' \
  --keys '/Alpha<CR>' --eval '"after /Alpha"' --keys '0*' --eval '"after *"'
```

After `/Alpha` it printed `[["Alpha",19]]`, `smartcase` leaving `alpha` plain. After `*` it printed `[["Alpha",36],[" ",0],["alpha",19]]`: Neovim's highlight drops `smartcase` after `*`, and id 19 marks the cursor's match.

Run with `--only '' --eval "[synIDattr(synIDtrans(hlID('Search')),'bg#'), synIDattr(synIDtrans(hlID('CurSearch')),'bg#')]"`, it printed `["#6b5300","#fce094"]` under the checkout's runtime. The cursor's match draws in `CurSearch`, so a test of the `Search` background reads a second match in the active unit, and reads both colours live.

### A write's tick

`:w` raises `changedtick` only when it resets `'modified'`. Over a file written as `printf 'alpha one\n\nbeta two\n' >"$p/doc.md"`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --only '' --ex "e $p/doc.md" --keys '/alpha<CR>' --eval 'b:changedtick' --keys ':w<CR>' --eval 'b:changedtick' --eval '&modified' --keys '/beta<CR>' --eval 'b:changedtick' --keys ':w<CR>' --eval 'b:changedtick'
```

It printed `2`, `2`, `0`, `2` and `2`: a write of a buffer that is not modified leaves its tick. These are the keys of `edit_in_place_search.rs`'s SM12, over the same file:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --only '' --keys ":e $p/doc.md<CR>" --keys '/alpha<CR>' --eval '[b:changedtick, &modified]' --keys ':set modified<CR>' --eval '[b:changedtick, &modified]' --keys ':w<CR>' --eval '[b:changedtick, &modified]' --keys '/beta<CR>' --eval '[b:changedtick, &modified]'
```

It printed `[2,0]`, `[2,1]`, `[3,0]` and `[3,0]`. `:set modified` leaves the tick, `:w` raises it by one with no change to the text, and `/beta<CR>` leaves it.

## The view during incremental search

A three-row float showed lines 100 to 102 of a 2,000-line buffer, and the typed pattern matched only on line 900.

| Setting       | While the pattern is typed                                | After `<Esc>`                | After `<CR>`                       |
| ------------- | --------------------------------------------------------- | ---------------------------- | ---------------------------------- |
| `incsearch`   | the window's top line moves to 899, with no `CursorMoved` | the view returns to line 100 | cursor on 900, `CursorMoved` fires |
| `noincsearch` | no frame is sent                                          | unchanged                    | cursor on 900, `CursorMoved` fires |

### The probes of the tentative match

These ran through `tools/nvim-probe.sh` on macOS, from the repository root, against Wolf's runtime of commit `5396b912cc3fcb5785b17918fa2641c577062316`, which holds neither option. A later runtime holds both itself for a window listed in place, so there the first command below prints the held behaviour, and `hold.lua`, holding after `init.lua`, leaves `'incsearch'` off once the line closes. The scripts, given in full under [The probe scripts](#the-probe-scripts), are written into one scratch directory:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
```

`doc.lua` opens `doc.md`, 40 lines of 20 two-line units in which `zeta` stands only on line 31, and lists the window in place. `table.lua` gives it its unit table in a later step, since the window scan that `wolf_set_unit_table` needs runs between steps. `hold.lua` stands in for the hold of [The held options](../specs/edit-in-place.md#the-held-options): it sets `noincsearch` in `CmdlineEnter` and gives the value back in `CmdlineLeave`.

#### `'incsearch'` on, Wolf's default

`nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --eval '[&incsearch, &inccommand, &hlsearch, &wrapscan]'` printed `[1,"nosplit",1,1]`.

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf \
  --only wolf_refit,wolf_search_matches,grid_scroll,win_viewport,cmdline_show,cmdline_hide,flush \
  --lua "$p/doc.lua" --lua "$p/table.lua" --keys 5G --eval '"/zeta"' --keys '/zeta' \
  --eval '[line("."), &incsearch]' --eval '"esc"' --keys '<Esc>' --eval 'line(".")'
```

After `"/zeta"` it printed `win_viewport [2,1000,27,36,30,10,40,23]` with no `wolf_refit`, then `[31,1]`, and after `<Esc>` `win_viewport [2,1000,4,13,4,0,40,-23]` and `5`. So with `'incsearch'` on, the window's view moves to the match while the pattern is typed, `line('.')` reads the match's line, and no refit runs.

#### A hold set as the line opens

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf \
  --only wolf_refit,wolf_search_matches,grid_scroll,win_viewport,cmdline_show,cmdline_hide,flush \
  --lua "$p/doc.lua" --lua "$p/table.lua" --lua "$p/hold.lua" --keys 5G --eval '"/zeta"' --keys '/zeta' \
  --eval '[line("."), &incsearch]' --eval '"esc"' --keys '<Esc>' \
  --eval '[line("."), &incsearch, luaeval("table.concat(_G.seen, \" \")")]' \
  --ex 'lua _G.seen = {}' --eval '"cr"' --keys '/zeta<CR>' \
  --eval '[line("."), &incsearch, luaeval("table.concat(_G.seen, \" \")")]'
```

While `/zeta` was typed it printed only `cmdline_show` and `flush`, then `[5,0]`. After `<Esc>` it printed `[5,1,"enter:/:1 changed:/:z:5 changed:/:ze:5 changed:/:zet:5 changed:/:zeta:5 leave:/:true:zeta"]`. After `/zeta<CR>` it printed `wolf_refit [1000,2,3,31,32,31,32,2,31,0,0,2,0,0,0,""]`, `wolf_search_matches [2,3,[31,6,4]]` and `[31,1,"… leave:/:false:zeta"]`.

So a hold set in `CmdlineEnter` takes effect for that line. `CmdlineChanged` fires for each character with `getcmdline()` the line so far, the cursor stays and no refit runs. `v:event.abort` is `true` for `<Esc>` and `false` for `<CR>`, and `<CR>` retargets.

#### A `:` line

```sh
for opts in 'set inccommand= incsearch' 'set inccommand=nosplit noincsearch'; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf \
    --only wolf_refit,grid_scroll,grid_line,win_viewport,cmdline_hide,flush \
    --lua "$p/doc.lua" --lua "$p/table.lua" --ex "$opts" --keys 5G \
    --eval '"s/a/b"' --keys ':s/a/b' --eval '[line("."), b:changedtick]' --keys '<Esc>' \
    --eval '"%s/zeta/X"' --keys ':%s/zeta/X' --eval '[line("."), b:changedtick]' \
    --eval '"esc2"' --keys '<Esc>' --eval '[line("."), b:changedtick]'
done
```

With `'incsearch'` alone, `:s/a/b` redrew `grid_line 2 0 1 "ara"` and kept the view, and `:%s/zeta/X` sent `win_viewport [2,1000,27,36,4,0,40,23]` with rows 0 to 7 showing lines 28 to 35. With `'inccommand'` alone, `:s/a/b` drew `grid_line 2 0 0 "pbra"`, and `:%s/zeta/X` drew rows 0 to 7 as lines 28 to 35 with `grid_line 2 3 0 "alpha X para 16"` and no `win_viewport`. Neither sent a `wolf_refit`.

With both on, Wolf's default, the same command with no `--ex` drew `"pbra"` for `:s/a/b`, and for `:%s/zeta/X` rows 0 to 7 as lines 28 to 35 with `"alpha X para 16"` and no `win_viewport`. With both off, premise P5 of [`edit_in_place_incsearch.rs`](../crates/wolf-core/tests/edit_in_place_incsearch.rs) measures that `:%s/zeta/X` redraws no row.

#### The view in Command-line mode

`tall.lua` makes one unit of lines 1 to 31 and a paragraph on line 32, and `talltable.lua` gives it its table:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf \
  --only wolf_refit,grid_line,win_viewport,cmdline_hide,flush \
  --lua "$p/tall.lua" --lua "$p/talltable.lua" --lua "$p/hold.lua" --keys 1G \
  --eval '"typed"' --keys '/row 20' --eval '"view"' --lua "$p/view.lua" \
  --eval '[line("w0"), line("."), mode(1)]' --eval '"gj"' --lua "$p/gj.lua" \
  --eval '[line("w0"), line("."), mode(1), getcmdline()]' \
  --eval '"esc"' --keys '<Esc>' --eval '[line("w0"), line("."), mode(1)]'
```

After `winrestview({topline = 18})` and `nvim__redraw` it printed `win_viewport [2,1000,0,9,0,0,32,0]` and `[1,1,"c"]`: a view away from the cursor does not stand in Command-line mode. `:normal! 3gj` printed `wolf_refit [1000,2,3,1,31,1,31,31,1,0,0,1,0,0,0,""]`, an act of 1 where the frame before held 0, and `[true,"",4,"c"]`, and after `<Esc>` it printed `[1,4,"n"]`.

The same command with `--lua "$p/events2.lua" --ex 'lua _G.ev = {}'` before `--lua "$p/gj.lua"`, and `--eval 'luaeval("table.concat(_G.ev, \" \")")'` after the `gj` step's `--eval`, printed `"ModeChanged(c:n)"`, which fired that act. From Insert mode:

```sh
nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["a", "b", "c", "d"])' \
  --lua "$p/insgj.lua" --keys 'i' --ex 'lua _G.ev = {}' --ex 'normal! 2gj' \
  --eval '[mode(1), line("."), luaeval("table.concat(_G.ev, \" \")")]' \
  --ex 'lua _G.ev = {}' --ex 'noautocmd normal! gk' \
  --eval '[mode(1), line("."), luaeval("table.concat(_G.ev, \" \")")]'
```

It printed `["i",3,"i:n"]` and `["i",2,""]`, so a `:normal!` in Insert mode fires `ModeChanged` too, and under `:noautocmd` none.

#### `OptionSet` and `:noautocmd`

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --lua "$p/events2.lua" \
  --ex 'lua _G.ev = {}; vim.o.incsearch = false' --eval 'luaeval("table.concat(_G.ev, \" \")")' \
  --ex 'lua _G.ev = {}; vim.cmd("noautocmd set incsearch")' \
  --eval '[&incsearch, luaeval("table.concat(_G.ev, \" \")")]'
```

It printed `"OptionSet(incsearch)"` and `[1,""]`.

#### Where `/` searches from

`restore.lua` sets the cursor to line 1, column 0, in `CmdlineLeave` of a `/` line, before the line runs:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' \
  --lua "$p/doc.lua" --lua "$p/table.lua" --lua "$p/restore.lua" \
  --keys 31G --keys '/alpha<CR>' --eval 'line(".")'
```

It printed `11`: the search ran from line 1, column 0, and so skipped the `alpha` under that cursor.

#### A window-local match

`chg.lua` adds `matchaddpos("CurSearch", …)` on line 5 in `CmdlineChanged`, and flushes with `nvim__redraw` while `g:probe_redraw` is 1:

```sh
for r in 0 1; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --hl --only grid_line,cmdline_show,flush \
    --lua "$p/doc.lua" --lua "$p/table.lua" --lua "$p/hold.lua" --lua "$p/chg.lua" \
    --ex "let g:probe_redraw = $r" --keys 5G --eval '"typed"' --keys '/pa' --eval '"after"'
done
```

With 0 the keys' flush carried `cmdline_show` alone, and `grid_line 2 0 0 [["pa",59]]` came only in the flush the probe asks for after the step. With 1 each key's flush carried its `grid_line`. A `matchdelete` in a later step redraws the row, in id 38:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --hl --only grid_line,flush \
  --lua "$p/doc.lua" --lua "$p/table.lua" --keys 5G --lua "$p/hl.lua" --lua "$p/redraw.lua" \
  --eval '"del"' --ex 'lua vim.fn.matchdelete(_G.mid)' --eval '"after"'
```

After `"del"` it printed `grid_line 2 0 0 [["para",38]]` and `flush`.

#### The pattern Neovim searches for

```sh
nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["x", "ab", "a?b", "a/b", "a[/]b", "zz"])' \
  --keys 'G' --keys '?a\?b<CR>' --eval '[line("."), getreg("/")]' \
  --keys 'gg' --keys '/a[/]b<CR>' --eval '[line("."), getreg("/")]' \
  --keys 'gg' --keys '/a\/b/e<CR>' --eval '[line("."), col("."), getreg("/")]'
```

It printed `[3,"a?b"]`, `[4,"a[/]b"]` and `[4,3,"a\\/b"]`: in a `?` line `\?` stands for `?`, a terminator inside `[]` does not end the pattern, and `/e` is an offset.

#### Which matches Neovim highlights

```sh
for setup in 'nohlsearch' 'set nohlsearch'; do
  nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --hl --only grid_line \
    --ex 'call setline(1, ["alpha one", "beta", "alpha two", "alpha three"])' \
    --keys '/beta<CR>' --ex "$setup" --keys 'gg' --eval '"typed"' --keys '/alp' \
    --eval '"esc"' --keys '<Esc>'
done
```

After `:nohlsearch`, `/alp` drew rows 0, 2 and 3 as `[["alp",59]]`, `[["alp",19]]` and `[["alp",36]]`, the current match on row 2 in its own id. With `nohlsearch` it drew row 2 alone, as `[["alp",19]]`. So Neovim's own incremental search highlights every match while `'hlsearch'` is on, whatever `v:hlsearch` reads.

#### Overlapping matches

These ran under a runtime that holds both options. `line.lua` lists one unit, the line `g:line`, in place, and `linetable.lua` gives it its table. Each case ran from one end of the line:

```sh
for line in aaa aaaa; do for c in 1 ${#line}; do for d in / '?'; do echo "== $line col $((c-1)) ${d}aa"; nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --only wolf_search_matches \
  --ex "let g:line = \"$line\"" --lua "$p/line.lua" --lua "$p/linetable.lua" --ex "call cursor(1, $c)" \
  --keys "${d}aa" --eval '"typed"' --keys '<CR>' --eval '[line("."), col(".") - 1]'; done; done; done
```

Each case's reading is the `current` of the last `wolf_search_matches` before `"typed"`, as a line, a byte and a length, beside the cursor after `<CR>`, as a line and a 0-based byte:

| Case                    | Current   | After `<CR>` |
| ----------------------- | --------- | ------------ |
| `aaa`, column 0, `/aa`  | `[1,0,2]` | `[1,0]`      |
| `aaa`, column 0, `?aa`  | `[1,0,2]` | `[1,0]`      |
| `aaa`, column 2, `/aa`  | `[1,0,2]` | `[1,0]`      |
| `aaa`, column 2, `?aa`  | `[1,0,2]` | `[1,0]`      |
| `aaaa`, column 0, `/aa` | `[1,2,2]` | `[1,2]`      |
| `aaaa`, column 0, `?aa` | `[1,2,2]` | `[1,2]`      |
| `aaaa`, column 3, `/aa` | `[1,0,2]` | `[1,0]`      |
| `aaaa`, column 3, `?aa` | `[1,2,2]` | `[1,2]`      |

So under Wolf's runtime the current match is where `<CR>` lands in each case. `--eval '&cpoptions'` under `--wolf` printed `"aABceFs_"`: while `'cpoptions'` holds `c`, Neovim's own search goes on past a match at the cursor from that match's end, and so skips overlapping matches as `matchbufline()` does.

The same command with `--ex 'set cpoptions-=c'` before its `--ex "let g:line …"` read every current match as above, and the cursor after `<CR>`, in the table's order, as `[1,1]`, `[1,1]`, `[1,0]`, `[1,1]`, `[1,1]`, `[1,2]`, `[1,0]` and `[1,2]`. So without `c` four cases differ: `aaa` from column 0 for both directions, `aaa` from column 2 for `?aa`, and `aaaa` from column 0 for `/aa`.

#### A nested line

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --lua "$p/doc.lua" --lua "$p/hold.lua" \
  --keys '/a<C-r>=1+1<CR>b' --eval '"nested"' --keys '<C-c>' \
  --eval '[&incsearch, luaeval("table.concat(_G.seen, \" \")")]'
```

It printed `[0,"enter:/:1 changed:/:a:1 enter:=:2 changed:=:1:1 changed:=:1+:1 changed:=:1+1:1 leave:=:false:1+1 changed:/:a2:1 changed:/:a2b:1 leave:/:true:a2b"]`. The stand-in holds at any level, so the nested `=` line's enter overwrote what it held and `'incsearch'` ended off, which is why the hold keys on `v:event.cmdlevel`.

#### A typed `:set`

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --lua "$p/doc.lua" --lua "$p/hold.lua" \
  --keys ':set noincsearch<CR>' --eval '[&incsearch, luaeval("table.concat(_G.seen, \" \")")]'
```

It printed `[0,"enter:::1 … leave:::false:set noincsearch"]`: the line runs after `CmdlineLeave`, so a `:set` typed in it outlasts the restore.

#### What a keystroke costs

Each change of the line searches at once, with no deferral. By [What one send costs](#what-one-send-costs), a bounded send stays under half a 60 Hz frame on both workers, and Neovim runs `CmdlineChanged` for each change in order, so no stale search queues ahead of a newer pattern. The scan for the current match is the second part of a tentative send, and its worst case, a whole buffer with no match, is the `zzz` case there. The whole send was not timed.

#### The probe scripts

```sh
cat > "$p/doc.lua" <<'EOF'
-- 20 units of a paragraph and a blank line; "zeta" only on line 31, "alpha" on lines 1, 11, 21, 31.
local lines = {}
for i = 1, 20 do
  local n = 2 * i - 1
  lines[n] = (i % 5 == 1) and ("alpha para " .. i) or ("para " .. i)
  if i == 16 then lines[n] = "alpha zeta para 16" end
  lines[n + 1] = ""
end
vim.cmd("edit doc.md")
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
wolf_set_in_place({ vim.api.nvim_get_current_win() })
EOF
cat > "$p/table.lua" <<'EOF'
local units = {}
for i = 1, 20 do units[i] = { 2 * i - 1, 2 * i } end
return wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, units)
EOF
cat > "$p/hold.lua" <<'EOF'
_G.seen = {}
local g = vim.api.nvim_create_augroup("ProbeHold", { clear = true })
vim.api.nvim_create_autocmd("CmdlineEnter", { group = g, callback = function()
  _G.seen[#_G.seen + 1] = "enter:" .. vim.v.event.cmdtype .. ":" .. vim.v.event.cmdlevel
  _G.held = vim.o.incsearch
  vim.o.incsearch = false
end })
vim.api.nvim_create_autocmd("CmdlineChanged", { group = g, callback = function()
  _G.seen[#_G.seen + 1] = "changed:" .. vim.fn.getcmdtype() .. ":" .. vim.fn.getcmdline() .. ":" .. vim.fn.line(".")
end })
vim.api.nvim_create_autocmd("CmdlineLeave", { group = g, callback = function()
  _G.seen[#_G.seen + 1] = "leave:" .. vim.v.event.cmdtype .. ":" .. tostring(vim.v.event.abort) .. ":" .. vim.fn.getcmdline()
  vim.o.incsearch = _G.held
end })
EOF
cat > "$p/tall.lua" <<'EOF'
-- One unit of 30 lines, then a paragraph.
local lines = {}
for i = 1, 30 do lines[i] = "row " .. i end
lines[31] = ""
lines[32] = "after"
vim.cmd("edit tall.md")
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
wolf_set_in_place({ vim.api.nvim_get_current_win() })
EOF
cat > "$p/talltable.lua" <<'EOF'
return wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, { { 1, 31 }, { 32, 32 } })
EOF
cat > "$p/view.lua" <<'EOF'
local win = vim.api.nvim_get_current_win()
vim.api.nvim_win_call(win, function() vim.fn.winrestview({ topline = 18, skipcol = 0 }) end)
vim.api.nvim__redraw({ win = win, valid = true, flush = true })
return { vim.fn.line("w0"), vim.fn.line("."), vim.fn.mode(1) }
EOF
cat > "$p/gj.lua" <<'EOF'
local ok, err = pcall(vim.cmd, "normal! 3gj")
return { ok, tostring(err), vim.fn.line("."), vim.fn.mode(1) }
EOF
cat > "$p/events2.lua" <<'EOF'
_G.ev = {}
local g = vim.api.nvim_create_augroup("ProbeEv", { clear = true })
for _, name in ipairs({ "CursorMoved", "ModeChanged", "WinScrolled", "CmdlineEnter", "CmdlineLeave", "OptionSet" }) do
  vim.api.nvim_create_autocmd(name, { group = g, callback = function(a)
    _G.ev[#_G.ev + 1] = name .. (name == "ModeChanged" and ("(" .. a.match .. ")") or "") .. (name == "OptionSet" and ("(" .. a.match .. ")") or "")
  end })
end
EOF
cat > "$p/insgj.lua" <<'EOF'
_G.ev = {}
vim.api.nvim_create_autocmd("ModeChanged", { callback = function(a) _G.ev[#_G.ev + 1] = a.match end })
EOF
cat > "$p/restore.lua" <<'EOF'
local g = vim.api.nvim_create_augroup("ProbeRestore", { clear = true })
vim.api.nvim_create_autocmd("CmdlineLeave", { group = g, callback = function()
  if vim.v.event.cmdtype == "/" then vim.api.nvim_win_set_cursor(0, { 1, 0 }) end
end })
EOF
cat > "$p/chg.lua" <<'EOF'
local g = vim.api.nvim_create_augroup("ProbeChg", { clear = true })
vim.api.nvim_create_autocmd("CmdlineChanged", { group = g, callback = function()
  if _G.mid then pcall(vim.fn.matchdelete, _G.mid) end
  _G.mid = vim.fn.matchaddpos("CurSearch", { { 5, 1, #vim.fn.getcmdline() } }, 10, -1, { window = vim.api.nvim_get_current_win() })
  if vim.g.probe_redraw == 1 then
    vim.api.nvim__redraw({ win = vim.api.nvim_get_current_win(), valid = true, flush = true })
  end
end })
EOF
cat > "$p/line.lua" <<'EOF'
-- One unit, the line `g:line`, listed in place.
vim.cmd("edit doc.md")
vim.api.nvim_buf_set_lines(0, 0, -1, false, { vim.g.line })
wolf_set_in_place({ vim.api.nvim_get_current_win() })
EOF
cat > "$p/linetable.lua" <<'EOF'
return wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, { { 1, 1 } })
EOF
```

The `matchdelete` run used these:

```sh
cat > "$p/hl.lua" <<'EOF'
local win = vim.api.nvim_get_current_win()
_G.mid = vim.fn.matchaddpos("CurSearch", { { 5, 1, 4 } }, 10, -1, { window = win })
return { _G.mid, vim.fn.mode(1) }
EOF
cat > "$p/redraw.lua" <<'EOF'
vim.api.nvim__redraw({ win = vim.api.nvim_get_current_win(), valid = true, flush = true })
return "redrawn"
EOF
```

# Search on an edit-in-place page

Last verified at commit `8d3e512d993baf3476e9dd46094378220946342e`.

It holds the measurements behind the search matches an edit-in-place page paints and what a command line from its window shows: which events follow each search command, what a send of the matches and a window's match string cost, what `matchbufline()` finds, a write's tick, a search line and a `:` line shown whole, and the view while a search pattern is typed. Each ran as the opening of [Edit in place measurements](edit-in-place-measurements.md) says of that note's.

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

## A search line shown whole

These ran through `tools/nvim-probe.sh` on macOS, from the repository root, over a scratch directory `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")` holding the scripts under [The scripts of a line shown whole](#the-scripts-of-a-line-shown-whole), and `doc.lua` and `table.lua` from [The probe scripts](#the-probe-scripts).

Those under [Wolf's runtime](#wolfs-runtime) ran against the runtime of commit `749c28041a8e40493006220dd9f0cedab47d4120`, which shows a window whole for a `/` line, and the others with `--wolf` against the one before it, which held both options for a `/` line too, as `unhold.lua` undoes.

What the turn to the window shown whole costs the page is in [The turn to a window shown whole](edit-in-place-measurements-whole-page.md).

### A view set as the line opens

In plain Neovim, `'incsearch'` on, the view's top and the cursor on line 5, `setview.lua` sets the view's top to line 2 in `CmdlineEnter` of a `/` line:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua" --lua "$p/setview.lua" \
  --keys '/' --eval '[line("w0"), line(".")]' --keys 'l' --eval '[line("w0"), line(".")]' \
  --keys '<Esc>' --eval '[line("w0"), line("."), luaeval("table.concat(_G.ev, \" \")")]'
```

It printed `[2,5]`, `[5,6]` and `[5,5,"enter:w0=2 changed:l:w0=5:.6"]`: the first typed key put back the view the line opened with, though its match, line 6, lay inside the view set. With `--keys 'zeta'` for `--keys 'l'`, a match far outside it, the second read was `[28,31]`. So a view set in `CmdlineEnter` does not stand.

In the runtime of commit `749c28041a8e40493006220dd9f0cedab47d4120`, the refit that opens the line pinned the window's top back to the range's first line, so a view set in `CmdlineEnter` before that refit was undone by it, and one set after it reached no grid until a key redrew. Each of these edits of its `open_whole` left the window shown whole on the range's first line:

```diff
-	if not refit_and_flush({ win }) then
+	if not refit_and_flush({ win }) or vim.fn.winrestview({ topline = 1 }) ~= 0 then
```

```diff
-	if not refit_and_flush({ win }) then
+	if vim.fn.winrestview({ topline = 1 }) ~= 0 or not refit_and_flush({ win }) then
```

With each in place on the Linux worker, `cargo test -p wolf-core --test edit_in_place_incsearch -- --exact a_search_line_opens_its_window_whole_in_the_view_it_had`, which reads the whole frame's `top_line` and its presentation's first line, printed `test result: ok. 1 passed`: the frame's `top_line` 5 and line 0 `para 2`.

### The events around a line's close

`close.lua` records each event around a command line with `mode(1)`, `line("w0")` and the cursor:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua" --lua "$p/close.lua" \
  --keys '/' --keys 'zeta' --ex 'lua _G.ev = {}' --keys '<CR>' --eval 'luaeval("table.concat(_G.ev, \" \")")'
```

It printed `SafeState:c:w0=28:.31,13 … CmdlineLeave(false):c:w0=28:.31,13 ModeChanged(c:n):n:w0=5:.5,1 CursorMoved:n:w0=28:.31,9 WinScrolled:n:w0=28:.31,9 SafeState:n:…`, and with `<Esc>` for `<CR>` `CmdlineLeave(true):c:w0=28:.31,13 ModeChanged(c:n):n:w0=5:.5,1 SafeState:n:w0=5:.5,1`. So Neovim itself puts the cursor and the view back where the line opened before the line runs, `ModeChanged` fires then, and the `CursorMoved` after the search sees Neovim's own view.

With `--keys '/nomatch<CR>'`, `'/line 5<CR>'`, which lands on its own start, and `'/line<Esc>'` it printed no `CursorMoved`, and a `SafeState:n` after `ModeChanged(c:n)`, the first with `v:errmsg` `E486: Pattern not found: nomatch`: `E486` leaves `SafeState` running. `--keys 'v/zeta<CR>'` printed `ModeChanged(c:v)`, then `CursorMoved:v`, and `--keys 'd/line 7<CR>'` printed `ModeChanged(c:no) ModeChanged(no:n) CursorMoved TextChanged SafeState`. With the keys in separate steps, `SafeState:c` fires between keys while the line is open.

### The row the hold reads

`row2.lua` records, at each `CmdlineChanged` and at `CursorMoved`, `winsaveview().topline` and the cursor's window row by `nvim_win_text_height` from the view's top to the cursor's `virtcol(".", 1)`. In `plain2.lua` line 31 wraps into three rows and ends in `zeta`:

```sh
for k in zeta word 'line 3'; do for d in / '?'; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain2.lua" --lua "$p/row2.lua" \
    --keys "$d" --keys "$k" --keys '<CR>' --eval 'luaeval("table.concat(_G.rows, \" | \")")'
done; done
```

For each of the six it printed the same row at the last typed key and at `CursorMoved`: `/zeta` `top=29 line=31 row=4`, `/word` row 2, `?word` row 4, `/line 3` row 2 at top 28 and `?line 3` row 2 at top 1. So the cursor's row in Neovim's view after the search is the match's row in the window shown whole at the last key.

### A frame from `CmdlineEnter`

`unhold.lua` gives `'incsearch'` back as a `/` or `?` line opens, after a runtime that holds it, and `open.lua` notifies `probe_open` and calls `nvim__redraw({win, valid = true, flush = true})` in `CmdlineEnter`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only probe_open,flush,cmdline_show,win_viewport,wolf_refit \
  --lua "$p/doc.lua" --lua "$p/table.lua" --lua "$p/unhold.lua" --lua "$p/open.lua" --keys 5G --keys '/'
```

It printed `probe_open [5,1]`, `win_viewport …`, `cmdline_show …` and `flush`: a frame sent as the line opens reaches a flush.

### A match just below the view

```sh
nix develop --command tools/nvim-probe.sh --ui 40x12 --only '' --lua "$p/plain.lua" --lua "$p/row2.lua" \
  --keys '/' --keys 'line 17' --eval '[line("w0"), line("w$")]'
```

It printed `[7,17]`, and `row2.lua` recorded `typed:line 17 top=7 line=17 row=10`, the window's last row. A window's grid holds `OVERSCAN_ROWS` rows below the page's viewport, so such a match lies below the viewport while the line is open.

### Wolf's runtime

`--eval "[synIDattr(synIDtrans(hlID('IncSearch')),'bg#'), synIDattr(synIDtrans(hlID('Search')),'bg#')]"` printed `["#fce094","#6b5300"]`, so a run in `IncSearch`'s colour is the typed pattern's match.

The first command of [`'incsearch'` on, Wolf's default](#incsearch-on-wolfs-default) printed, after `"/zeta"`, `wolf_refit [1000,2,3,5,6,5,6,8,5,0,0,1,0,0,0,"",0,0,false,true,0,-1]`, the window's height of 8 as `rows` and `whole` set, then the view's moves with no `wolf_refit`, and after `<Esc>` `wolf_refit [1000,2,3,5,6,5,6,2,5,0,0,1,0,0,0,"",0,0,false,false,1,-1]`. With `'/zeta<CR>'` for the `<Esc>`, one `wolf_refit [1000,2,3,31,32,31,32,2,31,0,0,2,…,false,false,1,3]` came after the `<CR>`, with `&incsearch` `1` and `&inccommand` `nosplit` while `zeta` was typed.

From line 5, `/nomatch<CR>` and `/para 3<CR>` landed back, `?alpha<CR>` landed on line 1 with row `0`, `v/zeta<CR>` sent one frame of `5-32` with row `3`, and `d/para 4<CR>` landed back with table lines `7-8`. A nested `<C-r>=` sent nothing until `<Esc>`, and with `noincsearch` no whole frame came. Without the suppression of every refit but the opening and the ending one, a table taken mid-line framed `31-32`, and without the `ModeChanged` skip `v/zeta<CR>` sent a frame of the range the line opened from before the selection's.

After `--ui 40x12`, the slice of [The slice helper](runtime-nvim-decisions-edit-in-place.md#the-slice-helper) as `wolf_show_slice(1000, tick, 3, 45, 11, 13, 20)`, a `/` sent a whole frame with `top_line` 13 and `skipcol` 40.

### The scripts of a line shown whole

```sh
cat > "$p/plain.lua" <<'EOF'
-- 40 lines "line N", "zeta" only on line 31; the cursor on line 5 at the window's top.
local lines = {}
for i = 1, 40 do lines[i] = (i == 31) and "line 31 zeta" or ("line " .. i) end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.fn.cursor(5, 1)
vim.fn.winrestview({ topline = 5 })
EOF
cat > "$p/plain2.lua" <<'EOF'
-- 40 lines "line N"; line 31 wraps into three rows of a 40-column window and ends in "zeta".
local lines = {}
for i = 1, 40 do lines[i] = "line " .. i end
lines[31] = "line 31 " .. string.rep("word ", 18) .. "zeta"
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.fn.cursor(5, 1)
vim.fn.winrestview({ topline = 5 })
EOF
cat > "$p/setview.lua" <<'EOF'
-- Sets the view in CmdlineEnter of a / line so the cursor's row is 3.
_G.ev = {}
local g = vim.api.nvim_create_augroup("ProbeSetView", { clear = true })
vim.api.nvim_create_autocmd("CmdlineEnter", { group = g, callback = function()
  if vim.v.event.cmdtype == "/" then
    vim.fn.winrestview({ topline = vim.fn.line(".") - 3, skipcol = 0 })
    _G.ev[#_G.ev + 1] = "enter:w0=" .. vim.fn.line("w0")
  end
end })
vim.api.nvim_create_autocmd("CmdlineChanged", { group = g, callback = function()
  _G.ev[#_G.ev + 1] = "changed:" .. vim.fn.getcmdline() .. ":w0=" .. vim.fn.line("w0") .. ":." .. vim.fn.line(".")
end })
EOF
cat > "$p/close.lua" <<'EOF'
-- Records each event around a command line, with the mode, line("w0") and line(".") it reads.
_G.ev = {}
local g = vim.api.nvim_create_augroup("ProbeClose", { clear = true })
for _, name in ipairs({ "CmdlineEnter", "CmdlineLeave", "ModeChanged", "CursorMoved", "WinScrolled", "SafeState", "TextChanged" }) do
  vim.api.nvim_create_autocmd(name, { group = g, callback = function(a)
    local extra = name == "ModeChanged" and ("(" .. a.match .. ")") or ""
    if name == "CmdlineLeave" then extra = "(" .. tostring(vim.v.event.abort) .. ")" end
    _G.ev[#_G.ev + 1] = name .. extra .. ":" .. vim.fn.mode(1) .. ":w0=" .. vim.fn.line("w0") .. ":." .. vim.fn.line(".") .. "," .. vim.fn.col(".")
  end })
end
EOF
cat > "$p/row2.lua" <<'EOF'
-- Records the view and the cursor's window row at each change of the line and at CursorMoved.
_G.rows = {}
local g = vim.api.nvim_create_augroup("ProbeRow2", { clear = true })
local function note(tag)
  local win = vim.api.nvim_get_current_win()
  local view = vim.fn.winsaveview()
  local line = vim.fn.line(".")
  local span = { start_row = view.topline - 1, start_vcol = view.skipcol, end_row = line - 1, end_vcol = vim.fn.virtcol(".", 1)[1] }
  _G.rows[#_G.rows + 1] = string.format("%s top=%d line=%d row=%d", tag, view.topline, line, vim.api.nvim_win_text_height(win, span).all - 1)
end
vim.api.nvim_create_autocmd("CmdlineChanged", { group = g, callback = function() note("typed:" .. vim.fn.getcmdline()) end })
vim.api.nvim_create_autocmd("CursorMoved", { group = g, callback = function() note("moved") end })
EOF
cat > "$p/unhold.lua" <<'EOF'
-- Gives 'incsearch' back as a / or ? line opens, after the hold of a runtime that holds it.
local g = vim.api.nvim_create_augroup("ProbeUnhold", { clear = true })
vim.api.nvim_create_autocmd("CmdlineEnter", { group = g, callback = function()
  if vim.v.event.cmdtype == "/" or vim.v.event.cmdtype == "?" then
    vim.cmd("noautocmd set incsearch inccommand=nosplit")
  end
end })
EOF
cat > "$p/open.lua" <<'EOF'
-- Notifies and flushes in CmdlineEnter of a / line, as a refit that opens the window whole would.
local g = vim.api.nvim_create_augroup("ProbeOpen", { clear = true })
vim.api.nvim_create_autocmd("CmdlineEnter", { group = g, callback = function()
  if vim.v.event.cmdtype == "/" then
    vim.rpcnotify(0, "probe_open", vim.fn.line("w0"), vim.v.event.cmdlevel)
    vim.api.nvim__redraw({ win = vim.api.nvim_get_current_win(), valid = true, flush = true })
  end
end })
EOF
```

## A colon line shown whole

The measurements of a `:` line entered from a window that shows its page, which [A colon line](../specs/edit-in-place.md#a-colon-line) and [A preview's rows](../specs/edit-in-place.md#a-previews-rows) rest on, are in [A colon line on an edit-in-place page](edit-in-place-measurements-colon.md). Its probes ran over the scripts below, beside those this note gives.

### The scripts of a colon line

```sh
cat > "$p/order.lua" <<'EOF'
-- Notifies probe_changed with the line and line("w0"), and flushes, at each CmdlineChanged.
local g = vim.api.nvim_create_augroup("ProbeOrder", { clear = true })
vim.api.nvim_create_autocmd("CmdlineChanged", { group = g, callback = function()
  vim.rpcnotify(0, "probe_changed", vim.fn.getcmdline(), vim.fn.line("w0"))
  vim.api.nvim__redraw({ win = vim.api.nvim_get_current_win(), valid = true, flush = true })
end })
EOF
cat > "$p/unholdc.lua" <<'EOF'
-- Gives a : line the options in _G.want as it opens, after the hold of a runtime that holds them.
local g = vim.api.nvim_create_augroup("ProbeUnholdC", { clear = true })
vim.api.nvim_create_autocmd("CmdlineEnter", { group = g, callback = function()
  if vim.v.event.cmdtype == ":" and _G.want then
    vim.cmd("noautocmd set " .. _G.want)
  end
end })
EOF
cat > "$p/close2.lua" <<'EOF'
-- Records each event around a command line: the mode, winsaveview().topline read first, then
-- line("w0"), and the cursor.
_G.ev = {}
local g = vim.api.nvim_create_augroup("ProbeClose2", { clear = true })
for _, name in ipairs({ "CmdlineEnter", "CmdlineChanged", "CmdlineLeave", "ModeChanged", "CursorMoved", "TextChanged", "WinScrolled", "SafeState" }) do
  vim.api.nvim_create_autocmd(name, { group = g, callback = function(a)
    local extra = name == "ModeChanged" and ("(" .. a.match .. ")") or ""
    if name == "CmdlineLeave" then extra = "(" .. tostring(vim.v.event.abort) .. ")" end
    if name == "CmdlineChanged" then extra = "(" .. vim.fn.getcmdline() .. ")" end
    local top = vim.fn.winsaveview().topline
    _G.ev[#_G.ev + 1] = name .. extra .. ":" .. vim.fn.mode(1) .. ":top=" .. top .. ":w0=" .. vim.fn.line("w0") .. ":." .. vim.fn.line(".") .. "," .. vim.fn.col(".")
  end })
end
EOF
cat > "$p/parse.lua" <<'EOF'
-- nvim_parse_cmd on partial : lines over 40 lines, the cursor on line 5, '< and '> on 3 and 12.
local lines = {}
for i = 1, 40 do lines[i] = "line " .. i end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.fn.setpos("'<", { 0, 3, 1, 0 })
vim.fn.setpos("'>", { 0, 12, 1, 0 })
vim.fn.cursor(5, 1)
vim.api.nvim_create_user_command("Pv", function() end, { range = true, preview = function() return 0 end })
vim.api.nvim_create_user_command("Pa", function() end, { range = "%", preview = function() return 0 end })
vim.api.nvim_create_user_command("Pn", function() end, { preview = function() return 0 end })
vim.api.nvim_create_user_command("Pc", function() end, { count = 3, preview = function() return 0 end })
local out = {}
for _, l in ipairs({ "", "%", "%s", "%so", "%s/", "%s/zeta", "%s/zeta/X", "s/a/b", "s", "su", "sno", "sm", "sor", "%sor", "g", "g/zeta/", "g!/x/", "v/x/", "vim /x/ %", "lvimgrepa /x/ %", "5,30s#a#b", "s/a/b/ 3", "'<,'>s/a", "'<,'>", "w", "e name", "set list", "10", "%d", ".,+3s/a", "Pv", "3,9Pv x", "Pa", "Pn", "Pc", "&&", "%&&", "~", "1,", "/line 9/s/a", "sil %s/a", "keepp %s/a", "s/a\\/b", "S", "%s x" }) do
  local ok, r = pcall(vim.api.nvim_parse_cmd, l, {})
  if ok then
    out[#out + 1] = string.format("%q => %s %s range=%s count=%s bang=%s args=%s addr=%s", l, r.cmd, r.nextcmd ~= "" and ("next=" .. r.nextcmd) or "", vim.inspect(r.range), tostring(r.count), tostring(r.bang), vim.inspect(r.args), tostring(r.addr))
  else
    out[#out + 1] = string.format("%q => ERR %s", l, tostring(r))
  end
end
local cmds = vim.api.nvim_get_commands({})
for _, n in ipairs({ "Pv", "Pa", "Pn", "Pc" }) do
  out[#out + 1] = n .. " preview=" .. tostring(cmds[n].preview) .. " range=" .. vim.inspect(cmds[n].range) .. " count=" .. vim.inspect(cmds[n].count)
end
out[#out + 1] = "cursor " .. vim.inspect(vim.api.nvim_win_get_cursor(0))
return table.concat(out, "\n")
EOF
cat > "$p/user.lua" <<'EOF'
-- Two user commands with a preview, which sets each line of their range to "P": Pv takes the
-- cursor's line by default and Pa the whole buffer.
local function preview(o)
  vim.api.nvim_buf_set_lines(0, o.line1 - 1, o.line2, false, vim.fn["repeat"]({ "P" }, o.line2 - o.line1 + 1))
  return 1
end
vim.api.nvim_create_user_command("Pv", function() end, { range = true, preview = preview })
vim.api.nvim_create_user_command("Pa", function() end, { range = "%", preview = preview })
EOF
cat > "$p/wrap.lua" <<'EOF'
-- doc.lua's 20 units, but line 5 wraps into two rows of a 40-column window.
local lines = {}
for i = 1, 20 do
  local n = 2 * i - 1
  lines[n] = (i % 5 == 1) and ("alpha para " .. i) or ("para " .. i)
  if i == 16 then lines[n] = "alpha zeta para 16" end
  lines[n + 1] = ""
end
lines[5] = "para 3 " .. string.rep("long ", 8) .. "end"
vim.cmd("edit doc.md")
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
wolf_set_in_place({ vim.api.nvim_get_current_win() })
EOF
cat > "$p/seen.lua" <<'EOF'
-- Notifies probe_seen with the rows lines 5 to 6 take, and line 5, at each CmdlineChanged and
-- at each on_win of a decoration provider.
local ns = vim.api.nvim_create_namespace("probe_seen")
local function rows(tag, win)
  local h = vim.api.nvim_win_text_height(win, { start_row = 4, end_row = 5 }).all
  vim.rpcnotify(0, "probe_seen", tag, h, vim.api.nvim_buf_get_lines(vim.api.nvim_win_get_buf(win), 4, 5, false)[1])
end
vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function() rows("changed", vim.api.nvim_get_current_win()) end })
vim.api.nvim_set_decoration_provider(ns, { on_win = function(_, win) if vim.fn.mode() == "c" then rows("on_win", win) end end })
EOF
cat > "$p/zeta.lua" <<'EOF'
-- wolf-core's zeta_text: "# Search", then 30 one-line paragraphs, the 25th, line 51, holding "zeta".
local lines = { "# Search", "" }
for k = 1, 30 do
  lines[#lines + 1] = k == 25 and "para 25 zeta" or ("para " .. k)
  if k < 30 then lines[#lines + 1] = "" end
end
vim.cmd("edit doc.md")
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
wolf_set_in_place({ vim.api.nvim_get_current_win() })
EOF
cat > "$p/zetatable.lua" <<'EOF'
local units = { { 1, 2 } }
for k = 1, 30 do local f = 2 * k + 1; units[#units + 1] = { f, k < 30 and f + 1 or f } end
return wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, units)
EOF
cat > "$p/zetawrap.lua" <<'EOF'
-- zeta.lua's document, but "para 2", line 5, goes on with sixteen "long", so it wraps at 80 columns.
local lines = { "# Search", "" }
for k = 1, 30 do
  lines[#lines + 1] = k == 25 and "para 25 zeta" or ("para " .. k)
  if k < 30 then lines[#lines + 1] = "" end
end
lines[5] = "para 2 " .. string.rep("long ", 16)
vim.cmd("edit doc.md")
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
wolf_set_in_place({ vim.api.nvim_get_current_win() })
EOF
```

## The view during incremental search

A three-row float showed lines 100 to 102 of a 2,000-line buffer, and the typed pattern matched only on line 900.

| Setting       | While the pattern is typed                                | After `<Esc>`                | After `<CR>`                       |
| ------------- | --------------------------------------------------------- | ---------------------------- | ---------------------------------- |
| `incsearch`   | the window's top line moves to 899, with no `CursorMoved` | the view returns to line 100 | cursor on 900, `CursorMoved` fires |
| `noincsearch` | no frame is sent                                          | unchanged                    | cursor on 900, `CursorMoved` fires |

### The probes of a command line

These ran through `tools/nvim-probe.sh` on macOS, from the repository root, against Wolf's runtime of commit `5396b912cc3fcb5785b17918fa2641c577062316`, which, as Wolf's runtime does, holds neither option. Wolf's runtime prints the same view for the first command below, beside the frames of a window shown whole ([Wolf's runtime](#wolfs-runtime)). The scripts, given in full under [The probe scripts](#the-probe-scripts), are written into one scratch directory:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
```

`doc.lua` opens `doc.md`, 40 lines of 20 two-line units in which `zeta` stands only on line 31, and lists the window in place. `table.lua` gives it its unit table in a later step, since the window scan that `wolf_set_unit_table` needs runs between steps. `hold.lua` stands in for a hold of `'incsearch'` that Wolf's runtime does not make: it sets `noincsearch` in `CmdlineEnter` and gives the value back in `CmdlineLeave`.

#### `'incsearch'` on, Wolf's default

`nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --eval '[&incsearch, &inccommand, &hlsearch, &wrapscan]'` printed `[1,"nosplit",1,1]`.

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf \
  --only wolf_refit,wolf_search_matches,grid_scroll,win_viewport,cmdline_show,cmdline_hide,flush \
  --lua "$p/doc.lua" --lua "$p/table.lua" --keys 5G --eval '"/zeta"' --keys '/zeta' \
  --eval '[line("."), &incsearch]' --eval '"esc"' --keys '<Esc>' --eval 'line(".")'
```

After `"/zeta"` it printed `win_viewport [2,1000,27,36,30,10,40,23]` with no `wolf_refit`, then `[31,1]`, and after `<Esc>` `win_viewport [2,1000,4,13,4,0,40,-23]` and `5`. So with `'incsearch'` on, the window's view moves to the match while the pattern is typed, `line('.')` reads the match's line, and no refit runs.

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

#### Where `/` searches from

`restore.lua` sets the cursor to line 1, column 0, in `CmdlineLeave` of a `/` line, before the line runs:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' \
  --lua "$p/doc.lua" --lua "$p/table.lua" --lua "$p/restore.lua" \
  --keys 31G --keys '/alpha<CR>' --eval 'line(".")'
```

It printed `11`: the search ran from line 1, column 0, and so skipped the `alpha` under that cursor.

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

#### A nested line

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --lua "$p/doc.lua" --lua "$p/hold.lua" \
  --keys '/a<C-r>=1+1<CR>b' --eval '"nested"' --keys '<C-c>' \
  --eval '[&incsearch, luaeval("table.concat(_G.seen, \" \")")]'
```

It printed `[0,"enter:/:1 changed:/:a:1 enter:=:2 changed:=:1:1 changed:=:1+:1 changed:=:1+1:1 leave:=:false:1+1 changed:/:a2:1 changed:/:a2b:1 leave:/:true:a2b"]`. The stand-in holds at any level, so the nested `=` line's enter overwrote what it held and `'incsearch'` ended off, which is why the whole state and the cursor return key on `v:event.cmdlevel`.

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
```

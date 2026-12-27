# Typed search on an edit-in-place page

Last verified at commit `f47bf5bcb8ebdc6873cbfa447da3216ca59d838a`.

It holds the measurements behind the list of a typed search pattern's matches that `init.lua` sends for each buffer a window that edits in place shows ([A typed pattern](../specs/edit-in-place.md#a-typed-pattern)): what a line holds while it is typed, which pattern Neovim highlights for a line, the reader in `runtime/nvim/init.lua` against Neovim, the events of a line's close, the cursor while keys are pending, a match of no text, and what one key costs. Each ran as the opening of [Edit in place measurements](edit-in-place-measurements.md) says of that note's.

Each ran from the repository root, over a scratch directory that holds the scripts its command names:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
```

## What a line holds while it is typed

`plain.lua` records, at each `CmdlineChanged`, the line, `@/`, the cursor and the window's first and last lines:

```sh
cat > "$p/plain.lua" <<'LUA'
local lines = {}
for i = 1, 200 do lines[i] = "row " .. i end
lines[150] = "  code line 150 zeta one"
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
LUA
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/plain.lua" --keys 5G --keys '/zeta' \
  --eval 'luaeval("table.concat(_G.ev, \" | \")")' --keys '<Esc>' --eval '[line("."), line("w0"), getreg("/")]'
```

It printed `"z @/=oldpat cur=5:1 w0=1 w$=13 | ze @/=oldpat cur=5:1 w0=1 w$=13 | zet @/=oldpat cur=5:1 w0=1 w$=13 | zeta @/=oldpat cur=150:21 w0=144 w$=156"` and `[5,1,"oldpat"]`. So `@/` holds the last search's pattern at every `CmdlineChanged` of the line, and Neovim offers no list of the typed pattern's matches. The four keys came in one input, so Neovim searched only at the last, which moved the cursor to the match.

## Which pattern Neovim highlights

A decoration provider's `on_start` runs at the start of each redraw. In `read.lua` it records `@/` and `v:hlsearch` in Command-line mode, and `CmdlineChanged`, which runs after the redraw Neovim's incremental search makes, takes the last record with the line and the cursor's line:

```sh
cat > "$p/read.lua" <<'LUA'
local lines = {}
for i = 1, 40 do lines[i] = "row " .. i end
lines[10] = "alp one"
lines[12] = "a/b two"
lines[14] = "a?b three"
lines[16] = "x/y four"
lines[18] = "alpha five"
lines[20] = "[a/b six"
lines[22] = "a[b seven"
lines[24] = "lit\\V[ eight"
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch, vim.o.scrolloff = true, true, 0
vim.fn.setreg("/", "oldpat")
_G.seen, _G.last = {}, nil
local ns = vim.api.nvim_create_namespace("probe_read")
vim.api.nvim_set_decoration_provider(ns, {
  on_start = function()
    if vim.fn.mode() == "c" then
      _G.last = string.format("@/=%s hls=%d", vim.fn.getreg("/"), vim.v.hlsearch)
    end
  end,
})
vim.api.nvim_create_autocmd("CmdlineChanged", {
  callback = function()
    _G.seen[#_G.seen + 1] = string.format("%s%s => %s line=%d", vim.fn.getcmdtype(), vim.fn.getcmdline(), _G.last, vim.fn.line("."))
  end,
})
LUA
set --
for row in '/alp' '/alp/e' '/alp/s+1' '/a\/b' '?a\?b' '?a?b' '/x[/]y' '/[a/b' '/\V[/]' '/a\[/b' '/alp/;/two' \
  '/alp/e;?four' '/alp/;/' '/zzz/;/two' '//' '//e' '/alpha\|' '/alp\|/e' '/\v' '/\valpha|' '/\(' '?alp?b-1'; do
  set -- "$@" --keys "$row" --keys '<Esc>'
done
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/read.lua" --keys 5G "$@" \
  --eval 'luaeval("table.concat(_G.seen, \" | \")")'
```

Each line came in one input, so Neovim searched at its last key alone, and the records of its other keys read `@/=oldpat`, or none before the first redraw in Command-line mode. The record of each line's last key read:

| Keys           | `@/`        | `v:hlsearch` | Cursor's line |
| -------------- | ----------- | ------------ | ------------- |
| `/alp`         | `alp`       | 1            | 10            |
| `/alp/e`       | `alp`       | 1            | 10            |
| `/alp/s+1`     | `alp`       | 1            | 10            |
| `/a\/b`        | `a\/b`      | 1            | 12            |
| `?a\?b`        | `a?b`       | 1            | 14            |
| `?a?b`         | `a`         | 1            | 22            |
| `/x[/]y`       | `x[/]y`     | 1            | 16            |
| `/[a/b`        | `[a/b`      | 1            | 20            |
| `/\V[/]`       | `\V[`       | 1            | 20            |
| `/a\[/b`       | `a\[`       | 1            | 22            |
| `/alp/;/two`   | `two`       | 1            | 12            |
| `/alp/e;?four` | `four`      | 1            | 16            |
| `/alp/;/`      | `alp`       | 1            | 18            |
| `/zzz/;/two`   | `zzz`       | 1            | 5             |
| `//`           | `oldpat`    | 1            | 5             |
| `//e`          | `oldpat`    | 1            | 5             |
| `/alpha\|`     | `alpha\|`   | 0            | 5             |
| `/alp\|/e`     | `alp\|`     | 1            | 5             |
| `/\v`          | `\v`        | 0            | 5             |
| `/\valpha\|`   | `\valpha\|` | 0            | 5             |
| `/\(`          | `\(`        | 1            | 5             |
| `?alp?b-1`     | `alp`       | 1            | 18            |

So the pattern ends at the first terminator outside a collection that no backslash escapes, an unclosed collection runs to the line's end, after `\V` a `[` opens none, a `?` line reads `\?` as `?`, and a `;` after an offset chains a search whose pattern is highlighted, but for one whose earlier search finds nothing. An empty pattern is `@/`, and a line that ends in `\|`, or in `|` after `\v`, highlights nothing, though the same line with an offset after it does.

## The reader against Neovim

`reader.lua` is the reader of `runtime/nvim/init.lua`, with `typed_pattern` made global, and `diff.lua` records, as each `/` or `?` line closes, what `typed_pattern` read at its last `CmdlineChanged` beside what `read.lua`'s provider read, an empty pattern standing for a `v:hlsearch` of 0:

```sh
awk '/^local RANGE_ESCAPES/ { on = 1 } on { print } on && /^local function typed_pattern/ { last = 1 } last && /^end$/ { exit }' \
  runtime/nvim/init.lua > "$p/reader.lua"
echo '_G.typed_pattern = typed_pattern' >> "$p/reader.lua"
cat > "$p/diff.lua" <<'LUA'
local lines = {}
local pool = { "a/b?c[d]e-f^g|h:i=j.k\\l", "ab", "a", "b", "e", "abab", "a?b", "a/b", "[a", "a]b", "x", "abe", "1a", "a;b", "zzz", "v", "n", "=", ";", "^", "|", "1", "?" }
for i = 1, 60 do lines[i] = pool[(i % #pool) + 1] .. " " .. i end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch, vim.o.scrolloff = true, true, 0
vim.fn.setreg("/", "ab")
_G.final, _G.cur, _G.last = {}, nil, nil
local ns = vim.api.nvim_create_namespace("probe_diff")
vim.api.nvim_set_decoration_provider(ns, {
  on_start = function()
    if vim.fn.mode() == "c" then
      _G.last = { vim.fn.getreg("/"), vim.v.hlsearch }
    end
  end,
})
vim.api.nvim_create_autocmd("CmdlineChanged", {
  callback = function()
    local line, kind = vim.fn.getcmdline(), vim.fn.getcmdtype()
    _G.cur = { kind .. line, _G.typed_pattern(line, kind), _G.last }
    _G.last = nil
  end,
})
vim.api.nvim_create_autocmd("CmdlineLeave", {
  callback = function()
    if vim.v.event.cmdtype == "/" or vim.v.event.cmdtype == "?" then
      _G.final[#_G.final + 1] = _G.cur or { "?", nil, nil }
      _G.cur = nil
    end
  end,
})
function _G.report(rows)
  local out, agree = {}, 0
  for i, row in ipairs(rows) do
    local r = _G.final[i]
    if r == nil or r[1] ~= row then
      out[#out + 1] = "MISSING " .. row .. " got " .. vim.inspect(r and r[1])
    elseif r[3] == nil then
      out[#out + 1] = "NODRAW " .. row
    else
      local nv = r[3][2] == 0 and "" or r[3][1]
      if r[2] == nv then agree = agree + 1 else out[#out + 1] = string.format("DIFF %s reader=%s nvim=%s hls=%d", row, vim.inspect(r[2]), r[3][1], r[3][2]) end
    end
  end
  return string.format("agree=%d of %d; %s", agree, #rows, table.concat(out, " | "))
end
LUA
```

The lines it types are the rows of the table above, then `/a[[:alpha:]/]b`, `/a[[=a=]/]b`, `/a[\]/]b`, `/a[^/]b`, `/a[]/]b`, `/a[-/]b`, `/\v[/]x`, `/\v(a|b)`, `/\va|`, `/a\\|`, `/a\|\v`, `/a\|\c`, `/a/+/b`, `?a\/b?e` and `/a/;?b\?c` in `hand.txt`, then those this generates, each once:

```sh
awk 'BEGIN{
  n=split("a|b|e|/|?|\\|[|]|^|-|;|+|1|:|=|.|v|V|n|\\v|\\V|\\M|\\m|[:alpha:]|[=a=]|[.a.]|\\/|\\?|\\[|\\\\||\\||s|x|\\n|\\]|\\-|[^|[]|[-|ab|ab", T, "|");
  T[n+1]="\\|"; T[n+2]="|"; T[n+3]="\\|"; n=n+3;
  seed=12345;
  for(r=0;r<320;r++){
    seed=(seed*1103515245+12345)%2147483648; kind=(seed%3==0)?"?":"/";
    seed=(seed*1103515245+12345)%2147483648; len=1+seed%6; s="";
    for(k=0;k<len;k++){ seed=(seed*1103515245+12345)%2147483648; t=T[1+seed%n]; if(t=="") t="a"; s=s t }
    print kind s
  }
}' > "$p/rows.txt"
cat "$p/hand.txt" "$p/rows.txt" | awk '!seen[$0]++' > "$p/all.txt"
set --
while IFS= read -r row; do set -- "$@" --keys "$row" --keys '<Esc>'; done < "$p/all.txt"
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/reader.lua" --lua "$p/diff.lua" --keys 5G "$@" \
  --eval "luaeval('_G.report(vim.fn.readfile(\"$p/all.txt\"))')"
```

It printed `"agree=287 of 289; DIFF /alp/;/two reader=\"two\" nvim=alp hls=1 | DIFF /alp/e;?four reader=\"four\" nvim=alp hls=1"`. No line of `diff.lua`'s buffer holds `alp`, so the first search of each chain found nothing, which ends the chain, and the reader read its last pattern.

## The empty line, the options and the ways out

`events.lua` records `CmdlineEnter`, `CmdlineChanged` with the provider's last record, `CmdlineLeave` with `v:event.abort`, and `SafeState` with the mode, the cursor's line and `v:hlsearch`, each with the line's type and `cmdlevel`:

```sh
cat > "$p/events.lua" <<'LUA'
local lines = {}
for i = 1, 40 do lines[i] = "row " .. i end
lines[10] = "alp one"
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.o.incsearch, vim.o.hlsearch, vim.o.scrolloff = true, true, 0
vim.fn.setreg("/", "oldpat")
_G.ev, _G.last = {}, nil
local ns = vim.api.nvim_create_namespace("probe_ev")
vim.api.nvim_set_decoration_provider(ns, {
  on_start = function()
    if vim.fn.mode() == "c" then
      _G.last = string.format("@/=%s hls=%d", vim.fn.getreg("/"), vim.v.hlsearch)
    end
  end,
})
local function add(s) _G.ev[#_G.ev + 1] = s end
vim.api.nvim_create_autocmd("CmdlineEnter", { callback = function() add("enter" .. vim.v.event.cmdtype .. vim.v.event.cmdlevel) end })
vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function() add(string.format("changed%s%d[%s] %s", vim.v.event.cmdtype, vim.v.event.cmdlevel, vim.fn.getcmdline(), _G.last)) end })
vim.api.nvim_create_autocmd("CmdlineLeave", { callback = function() add(string.format("leave%s%d(%s)", vim.v.event.cmdtype, vim.v.event.cmdlevel, tostring(vim.v.event.abort))) end })
vim.api.nvim_create_autocmd("SafeState", { callback = function() add("safe:" .. vim.fn.mode() .. ":" .. vim.fn.line(".") .. ":hls=" .. vim.v.hlsearch) end })
LUA
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/events.lua" --keys 5G --ex 'nohlsearch' \
  --ex 'lua _G.ev = {}' --keys '/' --keys 'a' --keys 'l' --keys '<BS>' --keys '<BS>' --keys 'a' --keys '<Esc>' \
  --eval 'luaeval("table.concat(_G.ev, \" | \")")' \
  --ex 'lua _G.ev = {}' --keys '/alp' --keys '<C-c>' --eval '1' --eval 'luaeval("table.concat(_G.ev, \" | \")")' \
  --ex 'lua _G.ev = {}' --keys '/a' --keys '<BS>' --keys '<BS>' --eval 'luaeval("table.concat(_G.ev, \" | \")")' \
  --ex 'lua _G.ev = {}' --keys '/a' --keys '<C-\><C-n>' --eval 'luaeval("table.concat(_G.ev, \" | \")")' \
  --ex 'lua _G.ev = {}' --keys '/a' --keys '<C-r>=' --keys '"lp"' --keys '<CR>' --keys '<Esc>' \
  --eval 'luaeval("table.concat(_G.ev, \" | \")")'
```

After `:nohlsearch` each typed key's record read `hls=1`, as `changed/1[a] @/=a hls=1`, and the line emptied by `<BS>` read `changed/1[] @/=oldpat hls=0`. `<Esc>`, `<C-c>` and `<C-\><C-n>` each printed `leave/1(true)` then `safe:n:5:hls=0`, and the `<BS>` of the empty line `leave/1(false)` then `safe:n:5:hls=0`.

The nested line printed `enter=2`, its keys' `changed=2[…]`, `leave=2(false)`, then `changed/1[al] @/=oldpat hls=0` and `changed/1[alp] @/=alp hls=1` for the text it put in the outer line. So Neovim highlights the typed pattern whatever `v:hlsearch` is, highlights nothing on an emptied line, and a `SafeState` follows every way out.

With `v:hlsearch` at 1, and with each option off:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/events.lua" --keys 5G \
  --ex 'let @/ = "row"' --keys 'n' --keys 'N' --eval 'v:hlsearch' --ex 'lua _G.ev = {}' --keys '/' --keys 'a' \
  --keys '<BS>' --eval 'luaeval("table.concat(_G.ev, \" | \")")' --keys '<BS>' \
  --eval '[line("."), getreg("/"), v:hlsearch, mode()]' --ex 'set noincsearch' --ex 'lua _G.ev = {}' --keys '/' \
  --keys 'a' --eval 'luaeval("table.concat(_G.ev, \" | \")")' --keys '<Esc>' --ex 'set incsearch nohlsearch' \
  --ex 'lua _G.ev = {}' --keys '/' --keys 'a' --eval 'luaeval("table.concat(_G.ev, \" | \")")' --keys '<Esc>'
```

It printed `1`, then `changed/1[] @/=row hls=0` for the emptied line, so Neovim highlights nothing there whatever `v:hlsearch` was, and `[5,"row",1,"n"]` after its `<BS>` closed it. With `'incsearch'` off `/a` printed `changed/1[a] @/=row hls=1`, the last search's pattern, and with `'hlsearch'` off `changed/1[a] @/=row hls=0`.

## The cursor while keys are pending

On a buffer of a heading, a blank line and 6,000 lines `alpha N`, a `CmdlineChanged` autocommand records the line and the cursor's line at each key, from line 3002:

```sh
nix develop --command tools/nvim-probe.sh --ui 80x24 --only '' \
  --ex 'call setline(1, ["# Search", ""] + map(range(1, 6000), {_, n -> "alpha " .. n}))' \
  --ex 'set incsearch hlsearch' --ex 'call cursor(3002, 1)' \
  --ex 'autocmd CmdlineChanged * let g:seen = get(g:, "seen", []) + [getcmdline() .. ":" .. line(".")]' \
  --keys '/alpha<CR>' --eval '[g:seen, line(".")]' --ex 'let g:seen = []' --ex 'call cursor(3002, 1)' \
  --keys '/alpha' --eval 'g:seen' --keys '<CR>' --eval 'line(".")' --ex 'let g:seen = []' \
  --ex 'call cursor(3002, 1)' --keys '/al' --keys 'pha<CR>' --eval '[g:seen, line(".")]'
```

It printed `[["a:3002","al:3002","alp:3002","alph:3002","alpha:3002"],3003]`, `["a:3002","al:3002","alp:3002","alph:3002","alpha:3003"]`, `3003` and `[["a:3002","al:3003","alp:3003","alph:3003","alpha:3003"],3003]`. So Neovim's incremental search moves the cursor at a key that comes with no other pending, as the last key of `/alpha` and the `l` of `/al` do, and leaves it where it stood at a key that comes with others, so at every key of `/alpha<CR>` sent at once it stands where the line opened.

`close.lua` opens such a buffer in a window that edits in place, with the cursor on line 3002, and records each `wolf_search_matches` that `init.lua` sends with the mode and line, the count of matches, their lowest and highest lines and the cursor's line:

```sh
cat > "$p/close.lua" <<'LUA'
local lines = { "# Search", "" }
for n = 1, 6000 do lines[#lines + 1] = "alpha " .. n end
local file = vim.fn.tempname() .. ".md"
vim.fn.writefile(lines, file)
vim.cmd.edit(file)
vim.fn.cursor(3002, 1)
_G.wolf_set_in_place({ vim.api.nvim_get_current_win() })
_G.sent = {}
local send = vim.rpcnotify
vim.rpcnotify = function(chan, name, ...)
  if name == "wolf_search_matches" then
    local flat, lo, hi = select(3, ...), math.huge, 0
    for i = 1, #flat, 3 do lo, hi = math.min(lo, flat[i]), math.max(hi, flat[i]) end
    _G.sent[#_G.sent + 1] = string.format("%s%s n=%d lines %d-%d cursor %d", vim.fn.mode(),
      vim.fn.getcmdline(), #flat / 3, #flat > 0 and lo or 0, hi, vim.fn.line("."))
  end
  return send(chan, name, ...)
end
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/close.lua" --keys '/alpha<CR>' \
  --eval '[luaeval("table.concat(_G.sent, \" | \")"), line(".")]'
```

It printed `["n n=0 lines 0-0 cursor 3002 | ca n=5000 lines 1752-4251 cursor 3002 | cal n=5000 lines 502-5501 cursor 3002 | calp n=5000 lines 502-5501 cursor 3002 | calph n=5000 lines 502-5501 cursor 3002 | calpha n=5000 lines 502-5501 cursor 3002 | n n=5000 lines 503-5502 cursor 3003",3003]`. Every typed list is cut around line 3002, and the close sends `alpha`'s again, cut around line 3003, where the search landed.

## A match of no text

```sh
nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["two two", "a two", "two", "x two"])' \
  --eval 'map(matchbufline(bufnr(), "two\\|", 1, "$"), {_, m -> [m.lnum, m.byteidx, len(m.text)]})' \
  --eval 'map(matchbufline(bufnr(), "two", 1, "$"), {_, m -> [m.lnum, m.byteidx, len(m.text)]})'
```

It printed `[[1,0,3],[1,3,0],[2,0,0],[3,0,3],[4,0,0]]` and `[[1,0,3],[1,4,3],[2,2,3],[3,0,3],[4,2,3]]`. So `matchbufline()` ends a line's matches at its first match of no text: `two\|` finds a `two` only at a line's first byte, and not the second `two` of line 1.

Neovim's own highlight reads on. With the text of `edit_in_place_typed_search.rs`'s cases, `screenattr()` reads the attribute of a cell of line 3, `alpha one and alpha two`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' \
  --ex 'call setline(1, ["# Typed", "", "alpha one and alpha two", "", "a/b and a?b and ab here", "", "x/y and x[ here", "", "beta nine and two", "", "alph bravo"])' \
  --ex 'set hlsearch' --keys 'gg/alpha<CR>' \
  --eval '[line("w0"), v:hlsearch, screenattr(3,1), screenattr(3,8), screenattr(3,15), screenattr(3,21)]' \
  --keys 'gg/alpha\|<CR>' \
  --eval '[line("w0"), v:hlsearch, screenattr(3,1), screenattr(3,8), screenattr(3,15), screenattr(3,21), screenattr(1,1)]' \
  --ex 'nohlsearch' --eval '[screenattr(3,1), screenattr(3,8)]'
```

It printed `[1,1,19,0,36,0]`, `[1,1,36,36,36,36,36]` and `[0,0]`. For `alpha` Neovim draws the match under the cursor in one attribute, the other `alpha` in another and the rest in none; for `alpha\|` it draws every cell, line 1's included, in the second, a match of no text as one cell, where `matchbufline()` finds line 3's first `alpha` alone.

## What one key costs

`keycost.lua` opens a buffer of 20,000 lines, each `alpha line N of the document` as in [What one send costs](edit-in-place-measurements-search.md#what-one-send-costs), with the cursor on its middle line, lists the window in place, and times each call of `init.lua`'s own `CmdlineChanged` handler, the sends it makes included:

```sh
cat > "$p/keycost.lua" <<'LUA'
local lines = { "# Cost", "" }
for i = 1, 20000 do lines[#lines + 1] = "alpha line " .. i .. " of the document" end
local file = vim.fn.tempname() .. ".md"
vim.fn.writefile(lines, file)
vim.cmd.edit(file)
vim.fn.cursor(10002, 1)
_G.wolf_set_in_place({ vim.api.nvim_get_current_win() })
_G.cost = {}
for _, au in ipairs(vim.api.nvim_get_autocmds({ group = "WolfPreview", event = "CmdlineChanged" })) do
  local handler = au.callback
  vim.api.nvim_del_autocmd(au.id)
  vim.api.nvim_create_autocmd("CmdlineChanged", {
    group = "WolfPreview",
    callback = function(ev)
      local sends, send = 0, vim.rpcnotify
      vim.rpcnotify = function(...) sends = sends + 1; return send(...) end
      local t0 = vim.uv.hrtime()
      handler(ev)
      local ms = (vim.uv.hrtime() - t0) / 1e6
      vim.rpcnotify = send
      _G.cost[#_G.cost + 1] = string.format("%s%s sends=%d %.2fms", vim.fn.getcmdtype(), vim.fn.getcmdline(), sends, ms)
    end,
  })
end
LUA
for run in 1 2 3; do
  nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/keycost.lua" --keys / --keys a \
    --keys l --keys p --keys h --keys a --keys '\' --keys v --keys '(' --keys a --keys l --keys p --keys h --keys a \
    --keys '|' --keys l --keys i --keys n --keys e --keys ')' --keys '<C-u>' --keys z --keys z --keys z \
    --eval 'luaeval("table.concat(_G.cost, \" | \")")' --keys '<Esc>'
done
```

On Linux it ran through `regina on linux -- sh -c`, with the same script passed as an argument and written by `printf`. Each key sent one list. Over the three runs, macOS then Linux:

| Keys                                            | macOS        | Linux        |
| ----------------------------------------------- | ------------ | ------------ |
| `a`, 5,000 matches of one byte                  | 3.27–3.48 ms | 3.82–4.42 ms |
| `al` to `alpha`, 5,000 matches                  | 1.64–2.32 ms | 2.01–3.04 ms |
| `alpha\v(alpha\|line)`, 5,000 matches           | 3.63–3.81 ms | 2.83–3.18 ms |
| `zzz`, no match                                 | 0.29–0.32 ms | 0.31–0.35 ms |
| `alpha\v(` to `alpha\v(alpha\|line`, no compile | 0.00–0.08 ms | 0.01–0.05 ms |

The handler finds a list for each buffer a window that edits in place shows, so each such buffer adds its own scan to a key.

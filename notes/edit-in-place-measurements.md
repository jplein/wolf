# Edit in place measurements

Last verified at commit `dae0bb7162fed44d393ce670187f33c305ec945a`.

It holds the measurements behind the design of [the edit in place plan](edit-in-place-plan.md): what each probe ran against, its command where one exists, and what it printed.

All of these but [the commands typed in a float](#commands-typed-in-a-focused-float), [Visual mode across two units](#visual-mode-across-two-units) and the two sections after it ran against Neovim 0.12.6, the version `bazel/nvim` pins, started with `--clean --embed --headless` and driven through a msgpack-rpc client attached as an `ext_multigrid` and `ext_linegrid` UI. That is stock Neovim with its bundled parsers and queries, not Wolf's runtime with its vendored nvim-treesitter.

The host of all but [Three candidate windows](#three-candidate-windows), [Visual mode across two units](#visual-mode-across-two-units) and the two sections after it was a shared Linux container, so the absolute times are indicative and the ratios are the finding.

## A grid taller than the editor

With the UI attached at 80 by 24 and a 3,000-line buffer of plain text:

- `nvim_ui_try_resize_grid` accepted 500, 2,000 and 20,000 rows, and Neovim drew into every row.
- `nvim_open_win` with `height = 500` returned a window 500 rows tall.
- One `j` in a 500-row grid redrew 3 rows, 5 with `cursorline`, and 503 with `relativenumber`.

## A tall window against a capped one

The buffer held 200 lines of prose around one block of N rows, with `filetype=markdown`, `nowrap` and treesitter started. `vim.g._ts_force_sync_parsing` was set, so each figure is the total work for one edit and not the latency a user would feel with asynchronous parsing. The figure is the median of three runs of typing one character mid-block and redrawing.

| Block      | Rows  | 50-row window | Window as tall as the block        |
| ---------- | ----- | ------------- | ---------------------------------- |
| Table      | 100   | 52 ms         | 131 ms                             |
| Table      | 500   | 71 ms         | 2,774 ms                           |
| Table      | 2,000 | 146 ms        | not finished after several minutes |
| Fenced Lua | 100   | 27 ms         | 42 ms                              |
| Fenced Lua | 500   | 74 ms         | 318 ms                             |
| Fenced Lua | 2,000 | 218 ms        | 4,221 ms                           |
| List       | 100   | 34 ms         | 45 ms                              |
| List       | 500   | 42 ms         | 363 ms                             |
| List       | 2,000 | 88 ms         | 4,591 ms                           |

Opening and deleting a line cost about the same as typing in every case. `j` stayed under 3 ms everywhere. The first paint of a tall window grew the same way: 2.1 s for the 500-row table and about 4.2 s for the 2,000-row list.

Going from 500 to 2,000 rows multiplied the cost by about 13 for code and lists. The cause was not isolated. Plain text in a 2,000-row window redrew in about 8 ms, which points at treesitter and not at grid drawing.

A separate finding applies to Wolf as it stands: in a 50-row window, an edit inside a 2,000-row block cost between 90 and 220 ms of parsing.

## Refitting a float in the same flush

A float 60 columns wide was sized to a three-line unit with `wrap` and `linebreak` on. The unit was tracked by an extmark whose end has right gravity, and the refit ran from `CursorMoved`, `CursorMovedI`, `TextChanged` and `TextChangedI`.

| Action                            | What arrived, in order                                         |
| --------------------------------- | -------------------------------------------------------------- |
| `o` on the unit's last line       | notification of 6 rows, grid resize to 6, changed lines, flush |
| Typing 70 characters, which wraps | notification of 7 rows, resize to 7, lines, flush              |
| `<CR>` in insert mode             | notification of 8 rows, resize to 8, lines, flush              |
| `dd`, then `u`                    | notification, resize, lines, flush for each                    |

In every case the `win_viewport` top line stayed on the unit's first line. Neovim sent no frame with the old height or a scrolled view.

`nvim_win_text_height` over wrapped lines took 4.6 ms for 2,000 lines and 40 ms for 20,000.

## Three candidate windows

The probe ran on macOS on Apple silicon, against the `nvim-macos-arm64` release `bazel/nvim` pins.

The window was 60 columns wide, the viewport 40 rows and the document 326 lines of Markdown, and the client cut the redraw events into frames at each `flush`. Units were tracked by one extmark each, whose end has right gravity, and the refit ran from `CursorMoved`, `CursorMovedI`, `TextChanged` and `TextChangedI`.

The candidates were A, a focused float sized to the range; B, the pane's own window with its grid resized to the range's rows by the client through `nvim_ui_try_resize_grid`; and C, the pane's own window at 40 rows with its top line pinned.

|                                       | A                                          | B                                | C                        |
| ------------------------------------- | ------------------------------------------ | -------------------------------- | ------------------------ |
| Refit in one flush                    | yes                                        | no, two flushes, the first wrong | yes                      |
| Retarget in one flush                 | yes                                        | no, two flushes, the first wrong | yes                      |
| Wrong flushes over both               | 0                                          | 22                               | 0                        |
| `:q`, `:edit`, `:split`, `:bnext` act | on the float, and `:split` on another pane | on the pane's window             | on the pane's window     |
| Rows sent that nobody paints          | the pane's grid, when it shows the buffer  | none                             | the rows below the range |
| `winheight()` and `line('w$')` report | the range                                  | the range                        | the viewport's 40 rows   |

A flush counts as wrong when a front-end painting it would show the wrong thing: a grid whose height differs from the notified row count, or a top line that is not the range's first line.

- In A and C the notification, the new geometry and the changed rows arrive in one flush. In B the resize cannot ride the flush: `nvim_ui_try_resize_grid` is absent from `vim.api`, so only the client can send it, and Neovim has sent the flush by the time it acts on the request.
- C costs Neovim about what the float costs: 4.3 ms against 3.4 ms for a typed character in a 7-row range, and the same within the spread for `o`, `dd`, `j` and `k`, with synchronous parsing forced. It sends 31 to 35 rows below the range on each retarget or change of line count, which nobody paints. What core spends folding them is unmeasured.
- With the range taller than the window the three candidates gave identical rows. Neovim keeps the cursor in the window, so the view moves with the cursor, and the notification carries the top line and `skipcol`. `win_viewport` carries no `skipcol`, so a frame's anchor needs the notification.
- `scrolloff=3` leaves the top line 3 above a range's first line after a jump.
- `<C-e>` on a unit's second line scrolls the view and fires no `CursorMoved`. With `WinScrolled` among the refit's events the pin is back inside the same flush.
- When a view starts inside a wrapped line, the first 3 cells of its first row are `<<<`, and a last line that does not fit ends in `@@@`.
- With the cursor on the first cell of a view that starts inside a wrapped line, Neovim drops `skipcol` to 0 and the view jumps to the line's start.
- With a window's grid resized to 500 rows, `winheight()` reported 500 and `nvim_win_get_height` the layout's 40.

Not measured here: Wolf's own runtime with its vendored queries and `ext_messages`, folds, a second pane on the same buffer, and any front-end. [Visual mode across two units](#visual-mode-across-two-units) and [A selection of 20,000 lines](#a-selection-of-20000-lines) measure the first with the probe's UI mode, in a selection across several units.

## Visual mode across two units

This ran through `tools/nvim-probe.sh` on macOS. The probe started Neovim with Wolf's runtime as core starts it, and attached a UI with core's options. Its one window, listed through `wolf_set_in_place`, showed a Markdown buffer whose unit table holds lines 1 to 3 and lines 4 to 5, and the cursor went to line 3, the first unit's last line, before `v` and `j`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --hl \
  --only wolf_refit,wolf_markdown_cursor,grid_scroll,grid_line,win_viewport,mode_change,flush \
  --ex 'edit units.md' \
  --ex 'call setline(1, ["First unit,", "two lines.", "", "Second unit,", "its end."])' \
  --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' \
  --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 3}, {4, 5}})")' \
  --keys 3G --eval '"v"' --keys v --eval '"j"' --keys j
```

From the `true` that `wolf_set_unit_table` answered on, it printed:

```text
true
wolf_markdown_cursor [2,3,0,1000]
wolf_refit [1000,2,4,1,3,1,3,3,1,0,0,1,0,0,0,""]
win_viewport [2,1000,0,6,2,0,5,0]
flush
"v"
wolf_refit [1000,2,4,1,3,1,3,3,1,0,0,1,0,0,0,""]
win_viewport [2,1000,0,6,2,0,5,0]
mode_change ["visual",1]
flush
"j"
wolf_markdown_cursor [2,4,0,1000]
wolf_refit [1000,2,4,1,5,1,5,5,1,0,0,2,0,0,0,""]
grid_line 2 2 0 [[" ",44],["",0]]
win_viewport [2,1000,0,6,3,0,5,0]
flush
```

- `v` sends one refit, from `ModeChanged`, in the flush that carries the mode change. Its range is still the first unit, lines 1 to 3, since the cursor stays on line 3, the selection's other end.
- `j` sends one flush that carries the cursor, one refit and the changed row. The refit names lines 1 to 5, both units, with `act` 2, and the view's top line stays on line 1.
- The selected blank line 3 draws one cell in highlight 44, the selection's, and the rows of both units stay in view.

## A selection of 20,000 lines

This times the refit under `ggVG` and then held `k`, through `tools/nvim-probe.sh` with Wolf's runtime, on 5,000 three-line paragraphs, each line wrapping into two rows at 40 columns. Each figure runs from the key, through `vim.on_key`, to a `CursorMoved` autocommand made after the refit's, and the command prints `[count, median, max]` in ms for 60 presses of `k`:

```sh
ks=(); for i in $(seq 60); do ks+=(--keys k); done
nix develop --command tools/nvim-probe.sh --ui 40x40 --wolf --only '' \
  --ex 'edit big.md' \
  --ex 'call setline(1, flatten(map(range(1, 5000), {_, n -> map(range(1, 3), {_, k -> printf("Paragraph %d, line %d, of prose long enough to wrap at forty columns.", n, k)}) + [""]})))' \
  --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' \
  --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, vim.tbl_map(function(n) return { 4 * n - 3, 4 * n } end, vim.fn.range(1, 5000)))")' \
  --keys ggVG \
  --ex 'lua _G.ms = {}; vim.on_key(function() _G.t0 = vim.uv.hrtime() end); vim.api.nvim_create_autocmd("CursorMoved", { callback = function() table.insert(_G.ms, (vim.uv.hrtime() - _G.t0) / 1e6) end })' \
  "${ks[@]}" \
  --eval 'luaeval("(function() table.sort(_G.ms) return { #_G.ms, _G.ms[math.floor(#_G.ms / 2) + 1], _G.ms[#_G.ms] } end)()")'
```

It ran twice on each worker, with the [held rows](runtime/nvim/init.lua.md#held-range-rows) and with them reset on every refit, so that the range was measured whole each time:

| Rows           | macOS                                                  | Linux worker                                           |
| -------------- | ------------------------------------------------------ | ------------------------------------------------------ |
| Held           | `[60,2.417208,3.3165]`, `[60,2.725458,3.557333]`       | `[60,3.746382,5.395873]`, `[60,3.593224,5.022641]`     |
| Measured whole | `[60,16.682959,18.212166]`, `[60,16.153833,17.472916]` | `[60,17.950072,19.456453]`, `[60,18.419284,20.167721]` |

Measured whole, the median refit took 16 to 19 ms, and with the held rows no refit took over 6 ms. Timed alone on macOS, one `wolf_units_at` over 5,000 marks took about 2 ms and one `nvim_win_text_height` over the 20,000 lines about 6 ms, and a selection's refit makes two lookups. Far retargets with the held rows, `G`, `gg`, `10000G` and `3G`, took 1.5 ms each.

## Presenting a screenful

`present()` of a viewport's rows was timed with `tools/webview-probe.sh` from the repository root, on `present-cost.md`, made by `{ printf '# Cost\n\n```text\n'; seq -f 'line %03g of the tall block' 400; printf '```\n'; } > present-cost.md`. The step, `cost.js`, presents a 402-row range, then times 40 calls of `present()`, each moving the slice by 3 rows so every row's runs are new:

```js
const L = window.__wolfInPlace,
  m = L.metrics(),
  t = [],
  c = ["#d4d4d4", "#e06c75", "#98c379", "#61afef"];
const line = (n) => {
  let col = 0;
  return ("line " + String(n).padStart(3, "0") + " of the tall block").split(" ").map((w, i) => {
    const text = (i ? " " : "") + w;
    const run = { col, cells: text.length, text, fg: c[i % 4], bg: null, sp: null, bold: i === 1, italic: false, underline: false, undercurl: false, strikethrough: false };
    col += text.length;
    return run;
  });
};
const p = (anchor) => ({ frame: { version: 1, first: 3, last: 404, rows: 402, anchor, act: 0, scroll: { seq: 0, cells: 0, align: 0, to: null } }, lines: Array.from({ length: m.rows }, (_, k) => line(anchor + k)), cursor: null, focused: true });
L.present(p(0));
for (let i = 1; i <= 40; i++) {
  const q = p(3 * i),
    s = performance.now();
  L.present(q);
  t.push(performance.now() - s);
}
t.sort((a, b) => a - b);
return { rows: m.rows, median: t[20], max: t[39] };
```

`nix develop --command tools/webview-probe.sh --size 1000x1400 --markdown present-cost.md --js-file cost.js`, run three times, answered 63 rows with a median of 3 ms and maxima of 4 to 5 ms in `WKWebView` on macOS, and a median of 5 ms and a maximum of 8 ms in WebKitGTK on the Linux worker. At `--size 1200x2400`, 104 rows, `WKWebView`'s median was 4 ms and its maximum 6 ms. Half a 60 Hz frame is 8.3 ms.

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

## The view during incremental search

A three-row float showed lines 100 to 102 of a 2,000-line buffer, and the typed pattern matched only on line 900.

| Setting       | While the pattern is typed                                | After `<Esc>`                | After `<CR>`                       |
| ------------- | --------------------------------------------------------- | ---------------------------- | ---------------------------------- |
| `incsearch`   | the window's top line moves to 899, with no `CursorMoved` | the view returns to line 100 | cursor on 900, `CursorMoved` fires |
| `noincsearch` | no frame is sent                                          | unchanged                    | cursor on 900, `CursorMoved` fires |

## Commands typed in a focused float

This ran against Neovim 0.12.7 with `--clean --headless` and no UI attached. Two windows sat side by side on one file, and a focused float over one of them showed the same file. The results were the same with the float over either window.

| Typed in the float | Result                                                             |
| ------------------ | ------------------------------------------------------------------ |
| `:split`           | splits the last window that is not a float, and never the float    |
| `:edit other.md`   | the float shows `other.md`, and the window under it keeps its file |
| `:q`               | closes the float, and the window under it stays open               |

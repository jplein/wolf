# A colon line on an edit-in-place page

Last verified at commit `375742729494c5acb15c3d7d98710550af943839`.

It holds the measurements behind [A colon line shown whole](edit-in-place-measurements-search.md#a-colon-line-shown-whole): the order of a key's preview and `CmdlineChanged`, what reads a typed `:` line, which commands move the view, a range taller than the window, a line's close, the runtime that turns a `:` line, and a preview's rows.

These ran through `tools/nvim-probe.sh` on macOS, from the repository root, over a scratch directory `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")` holding the scripts under [The scripts of a colon line](edit-in-place-measurements-search.md#the-scripts-of-a-colon-line), `plain.lua` from [The scripts of a line shown whole](edit-in-place-measurements-search.md#the-scripts-of-a-line-shown-whole), and `doc.lua`, `table.lua`, `tall.lua` and `talltable.lua` from [The probe scripts](edit-in-place-measurements-search.md#the-probe-scripts).

"The base runtime" is that of commit `749c28041a8e40493006220dd9f0cedab47d4120`, which sets `'incsearch'` and `'inccommand'` off for a `:` line as it opens, as `unholdc.lua` undoes with the options in `_G.want`. "The turning runtime" is that of commit `375742729494c5acb15c3d7d98710550af943839`, which holds neither option and turns a `:` line to the window shown whole.

## The order of a key's preview and `CmdlineChanged`

In plain Neovim, `order.lua` notifies `probe_changed` with the line and `line("w0")` at each `CmdlineChanged`, and flushes:

```sh
for opts in 'set inccommand=nosplit incsearch' 'set inccommand= incsearch'; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --only probe_changed,grid_line,win_viewport,flush \
    --lua "$p/plain.lua" --ex "$opts" --lua "$p/order.lua" --eval '"typed"' --keys ':%s/' --keys 'z' \
    --eval '"esc"' --keys '<Esc>'
done
```

With `'inccommand'` set, after `"typed"` and three changes each followed by `win_viewport [2,1000,4,12,4,0,40,0]` and `flush`, it printed `flush`, `probe_changed ["%s/z",5]`, `grid_line 2 0 5 "28"` to `grid_line 2 6 5 "34"` with row 3 `"31 zeta"`, and `flush`. With `'incsearch'` alone it printed the same three changes and `flush` twice, then `probe_changed ["%s/z",28]`, the same rows, `grid_line 1 7 22 "31,9           81"`, `grid_line 2 3 8 "z"`, `win_viewport [2,1000,27,35,30,9,40,23]` and `flush`.

So Neovim draws a key's preview, or moves the view to the match, before `CmdlineChanged` runs, as the handler's `line("w0")` of 28 shows, and the handler's own flush is the first to carry those rows.

## What reads a typed line

`parse.lua` runs `nvim_parse_cmd` on partial `:` lines over 40 lines, with the cursor on line 5 and `'<` and `'>` on lines 3 and 12, and reads four user commands with a preview from `nvim_get_commands`:

```sh
nix develop --command tools/nvim-probe.sh --lua "$p/parse.lua"
```

It printed one string, these among its lines:

```text
"" => ERR Parsing command-line
"%" =>   range={ 1, 40 } count=nil bang=false args={} addr=line
"%s" => substitute  range={ 1, 40 } count=nil bang=false args={} addr=line
"%so" => source  range={ 1, 40 } count=nil bang=false args={} addr=line
"%s/" => substitute  range={ 1, 40 } count=nil bang=false args={ "/" } addr=line
"s/a/b" => substitute  range=nil count=nil bang=false args={ "/a/b" } addr=line
"su" => substitute  range=nil count=nil bang=false args={} addr=line
"sno" => snomagic  range=nil count=nil bang=false args={} addr=line
"sm" => smagic  range=nil count=nil bang=false args={} addr=line
"sor" => sort  range=nil count=nil bang=false args={} addr=line
"g!/x/" => global  range=nil count=nil bang=true args={ "/x/" } addr=line
"v/x/" => vglobal  range=nil count=nil bang=false args={ "/x/" } addr=line
"vim /x/ %" => vimgrep  range=nil count=nil bang=false args={ "/x/", "%" } addr=?
"5,30s#a#b" => substitute  range={ 5, 30 } count=nil bang=false args={ "#a#b" } addr=line
"s/a/b/ 3" => substitute  range=nil count=nil bang=false args={ "/a/b/", "3" } addr=line
"'<,'>s/a" => substitute  range={ 3, 12 } count=nil bang=false args={ "/a" } addr=line
".,+3s/a" => substitute  range={ 5, 8 } count=nil bang=false args={ "/a" } addr=line
"/line 9/s/a" => substitute  range={ 9 } count=nil bang=false args={ "/a" } addr=line
"sil %s/a" => substitute  range={ 1, 40 } count=nil bang=false args={ "/a" } addr=line
"w" => write  range=nil count=nil bang=false args={} addr=line
"10" =>   range={ 10 } count=nil bang=false args={} addr=line
"%d" => delete  range={ 1, 40 } count=40 bang=false args={} addr=line
Pv preview=function: 0x0105281020 range="." count=nil
Pa preview=function: 0x0105281100 range="%" count=nil
Pn preview=function: 0x01052811e0 range=nil count=nil
```

So `cmd` is the full name for any abbreviation, `range` holds the lines that `%`, the marks, `.`, an offset or a pattern resolve to and is absent when no range is typed, and `args` stays empty until something follows the name. A substitute's trailing count is an argument, and a user command that defaults to the cursor's line reads `range` `"."`.

Parsing a pattern range leaves the last search, the search history and the cursor alone:

```sh
nix develop --command tools/nvim-probe.sh --ex 'call setline(1, map(range(1, 20), {i, v -> "line " .. v}))' \
  --ex 'let @/ = "alpha"' --ex 'call histadd("/", "alpha")' --ex 'lua _G.r = vim.api.nvim_parse_cmd("/line 9/s/a", {})' \
  --eval '[getreg("/"), histget("/", -1), line("."), luaeval("_G.r.range")]'
```

It printed `["alpha","alpha",1,[9]]`.

## Which commands move the view

On the base runtime, from line 5 of `doc.lua`, this counts the rows that drew lines 28 to 35 while each line was typed:

```sh
for opts in 'inccommand= incsearch' 'inccommand=nosplit noincsearch'; do
  for c in '%s/zeta' 'sm/zeta' '%sm/zeta' '%sno/zeta' 'g/zeta' 'v/zeta' 'g!/zeta' 'sor /zeta' 'vim /zeta/ %' 'lvimgrepa /zeta/ %'; do
    printf '%s :%s ' "$opts" "$c"
    nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only probe_changed,grid_line \
      --lua "$p/doc.lua" --lua "$p/table.lua" --lua "$p/order.lua" --lua "$p/unholdc.lua" \
      --ex "lua _G.want = '$opts'" --ex "set $opts" \
      --keys 5G --eval '"typed"' --keys ":$c" --eval '"w0"' --keys '<Esc>' 2>&1 \
      | sed -n '/"typed"/,/"w0"/p' | grep -c -E 'para 1[5-8]'
  done
done
```

With `'incsearch'` alone each line but `:sm/zeta` drew 4 such rows, and `:sm/zeta`, with no range, 0. With `'inccommand'` alone `:%s/zeta`, `:%sm/zeta` and `:%sno/zeta` drew 4 and the others 0, so `:g` and the rest move nothing there.

A built-in previews nothing before its argument, and Neovim previews a user command on its name. On the base runtime, after a substitute run and undone so that one could be repeated:

```sh
for c in '%s' '%&&' '%~' 'Pv'; do
  echo ":$c"
  nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only probe_changed,grid_line \
    --lua "$p/doc.lua" --lua "$p/table.lua" --lua "$p/order.lua" --lua "$p/unholdc.lua" \
    --ex "lua _G.want = 'inccommand=nosplit noincsearch'" --ex 'set inccommand=nosplit noincsearch' \
    --ex 'lua vim.api.nvim_create_user_command("Pv", function() end, { range = true, preview = function(o, ns) vim.api.nvim_buf_set_lines(0, o.line1 - 1, o.line1, false, {"PREVIEW " .. o.line1 .. "-" .. o.line2}) return 1 end })' \
    --keys 5G --keys ':s/para/P/<CR>' --keys 'u' --eval '"typed"' --keys ":$c" --eval '"w0"' --keys '<Esc>' 2>&1 \
    | sed -n '/"typed"/,/"w0"/p'
done
```

Between `"typed"` and `"w0"`, `:%s`, `:%&&` and `:%~` printed only their `probe_changed` lines, and `:Pv` printed `grid_line 2 0 0 "PREVIEW 5-5"`.

## A range taller than the window

On the base runtime, in the one unit `1-31` of `tall.lua`:

```sh
for o in 'inccommand=nosplit incsearch' 'inccommand= incsearch'; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only grid_line,win_viewport \
    --lua "$p/tall.lua" --lua "$p/talltable.lua" --lua "$p/unholdc.lua" --ex "lua _G.want = '$o'" \
    --keys 1G --eval '"go"' --keys ':1,31s/row 20/X' --eval '"esc"'
done
```

Each drew rows 0 to 7 as `row 17` to `row 24`, row 3 reading `X` with `'inccommand'` and `row 20` with `'incsearch'` alone, then `win_viewport [2,1000,16,25,0,0,32,16]`: Neovim moves the view inside the range to lines the window did not show.

## A colon line's close

In plain Neovim, `close2.lua` records each event around a command line:

```sh
for opts in 'set inccommand=nosplit incsearch' 'set inccommand= incsearch'; do for k in '<CR>' '<Esc>'; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua" --ex "$opts" --lua "$p/close2.lua" \
    --keys ':' --keys '%s/zeta/X' --ex 'lua _G.ev = {}' --keys "$k" \
    --eval 'luaeval("table.concat(_G.ev, \" \")")' --eval '[line("."), col("."), line("w0"), v:errmsg]'
done; done
```

After `<CR>` both printed `… CmdlineLeave(false) … ModeChanged(c:n):n:top=5:w0=5:.5,1 CursorMoved:n:top=28:w0=28:.31,1 TextChanged:n:top=28:w0=28:.31,1 WinScrolled:n:top=28:w0=28:.31,1 SafeState:n:…` and `[31,1,28,""]`. After `<Esc>` both printed `CmdlineLeave(true) … ModeChanged(c:n):n:top=5:w0=5:.5,1`, then `SafeState:n:top=5`, with `'inccommand'` a `CursorMoved:n:top=5:w0=5:.5,1` between, and `[5,1,5,""]`.

With `--keys '%s/nomatch/X'` and `<CR>` both printed `CmdlineLeave(false)`, then `ModeChanged(c:n):n:top=5:w0=5:.5,1 SafeState:n:top=5:w0=5:.5,1` with no `CursorMoved`, and `[5,1,5,"E486: Pattern not found: nomatch"]`.

A substitute on the cursor's line draws in the cursor's row and keeps the view:

```sh
for o in 'set inccommand=nosplit incsearch' 'set inccommand= incsearch'; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --only grid_line,win_viewport --lua "$p/plain.lua" --ex "$o" \
    --eval '"typed"' --keys ':s/line/LINE' --eval '"esc"' --keys '<Esc>'
done
```

It printed `grid_line 2 0 0 "LINE"` with `'inccommand'`, and `grid_line 2 0 0 "line"` and `win_viewport [2,1000,4,12,4,0,40,0]` with `'incsearch'` alone.

## The runtime that turns a colon line

On the turning runtime:

```sh
for c in ':w' ':set list' ':10' ':%d' ':e name' ':s/para/X' ':5,6s/para/X' ':%s' ':%so' ':%sort' \
  ':5,7s/a/b' ':%s/' ':g/zeta/' ':v/para/' ':sor /x/' ':vim /zeta/ %'; do
  nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only wolf_refit --lua "$p/doc.lua" --lua "$p/table.lua" \
    --keys 5G --eval '"go"' --keys "$c" --eval '"esc"' --keys '<Esc>'
done
```

After `"go"` the first ten printed no `wolf_refit`. Each of the others printed `wolf_refit [1000,2,3,5,6,5,6,8,5,0,0,1,0,0,0,"",0,0,false,true,0,-1]`, the window's 8 rows and `whole` set, then after `<Esc>` `wolf_refit [1000,2,3,5,6,5,6,2,5,0,0,1,0,0,0,"",0,0,false,false,1,-1]`. With each key of `:%s/zeta/X` in a step of its own, the whole frame came at the fourth key, `/`, before the preview's rows.

With `--ex "set $o"` before `--keys 5G`, `:%s/zeta/X` and `:g/zeta/` turned under `inccommand= incsearch`, `:%s/zeta/X` alone under `inccommand=nosplit noincsearch`, and neither under `inccommand= noincsearch`. With `--lua "$p/user.lua"` after `table.lua`, `:%Pv` and `:Pa` turned, and `:Pv` and `:5Pa` did not.

Where a substitute lands:

```sh
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only wolf_refit,grid_line --lua "$p/zeta.lua" --lua "$p/zetatable.lua" \
  --keys 5G --eval '"go"' --keys ':%s/zeta/X' --eval '"cr"' --keys '<CR>' --eval '[line("."), line("w0")]'
```

It sent the whole frame `wolf_refit [1000,2,3,5,6,5,6,24,5,0,0,1,0,0,0,"",0,0,false,true,0,-1]` and drew `grid_line 2 13 0 "para 25 X"` while the line was open, then after `"cr"` one `wolf_refit [1000,2,3,51,52,51,52,2,51,0,0,2,0,0,0,"",0,0,false,false,1,13]`, and printed `[51,51]`. At `--ui 80x40` the landing's `land_row` was 39. With `--ex 'set inccommand= incsearch'` the frames were the same, and the open rows read `para 25 zeta`.

The same command with `:%s/nomatch/X` landed back, `…,false,false,1,-1]`, with the cursor on line 5. With `--keys 'vl' --keys ':s/a/b'` it sent the Visual mode's refits and no whole frame, and with `vjj` the selection's frame of `5-8`, one of `5-6` as the line opened, then a whole one of `5-6`, and after `<Esc>` landed back. `:%s/zeta`, then `<C-u>` and `w`, stayed whole until `<Esc>`, which landed back.

A line whose range and pattern arrive in one change turns as well. With `'incsearch'` on and `'inccommand'` empty, `:<Up>` recalling `51s/zeta/X`, on the runtime of commit `789cfe14183f3949c7ec23fe23dd0acae1eff99b`, on macOS and on the Linux worker on 2026-12-24, Neovim v0.12.6 on both:

```sh
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only wolf_refit,win_viewport --lua "$p/zeta.lua" --lua "$p/zetatable.lua" --ex 'set inccommand= incsearch' --ex 'call histadd(":", "51s/zeta/X")' --keys 5G --eval '"go"' --keys ':<Up>' --eval '"esc"' --keys '<Esc>'
```

Between `"go"` and `"esc"` both printed `wolf_refit [1000,2,3,5,6,5,6,24,1,0,0,1,0,0,0,"",0,0,false,true,0,-1]`, the window shown whole, and `win_viewport [2,1000,0,25,4,0,61,-4]`. With `grid_line` added to `--only`, both drew the window's rows of lines 38 to 61, `grid_line 2 13 0 "para 25 zeta"` among them, then those of lines 1 to 24, before `"esc"`. So the window turned whole and drew the match's row, and the view it reported last before `"esc"` stood at the buffer's top.

## A preview's rows

`seen.lua` notifies `probe_seen` with the rows lines 5 and 6 take, and line 5, at each `CmdlineChanged` and at each `on_win` of a decoration provider:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only probe_seen,grid_line,flush,wolf_refit \
  --lua "$p/wrap.lua" --lua "$p/table.lua" --lua "$p/seen.lua" --lua "$p/unholdc.lua" \
  --ex "lua _G.want = 'inccommand=nosplit incsearch'" --keys 5G --eval '"taller"' --keys ':s/end/' --keys 'X' \
  --eval '"shorter"' --keys '<C-u>s/long //g' --eval '"esc"' --keys '<Esc>'
```

On the base runtime every `probe_seen ["changed",3,"para 3 long long long long long long long long end"]` held the buffer's own text. For the shorter preview it printed `probe_seen ["on_win",2,"para 3 end"]`, and its rows drew row 2 as `para 4`, the next unit's first line, which a slot of 3 rows would show. On the turning runtime it printed the same, `on_win` reading `"para 3 long long long long long long long long X"` at the `X`, and a `wolf_refit [1000,2,3,5,6,5,6,2,5,0,0,1,0,0,0,"",0,0,false,false,0,-1]` came before that `on_win` of 2 rows.

On the turning runtime, where `5-6` takes 3 rows and `9-10` 2:

```sh
w() { nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only wolf_refit --lua "$p/wrap.lua" --lua "$p/table.lua" "$@"; }
w --keys 5G --eval '"go"' --keys ':s/long //g' --eval '"esc"' --keys '<Esc>'
w --keys 9G --eval '"go"' --keys ':s/5/five and many more words that wrap the line' --eval '"cr"' --keys '<CR>'
w --keys 5G --eval '"go"' --keys ':s/para/a\rb' --eval '"esc"' --keys '<Esc>'
```

After `"go"` the first sent `wolf_refit [1000,2,3,5,6,5,6,2,5,0,0,1,0,0,0,"",0,0,false,false,0,-1]`, and after `<Esc>` the same with 3 rows. The second sent `…,9,10,9,10,3,…`, and after `<CR>` the refit's own `…,9,10,9,10,3,…`. The third sent `…,5,6,5,7,4,…`, its last line one further for the line the preview adds, and after `<Esc>` `…,5,6,5,6,3,…`.

At 80 columns, `zetawrap.lua`'s line 5 wraps once and line 7 does not:

```sh
z() { nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only wolf_refit --lua "$p/zetawrap.lua" --lua "$p/zetatable.lua" "$@"; }
z --keys 5G --eval '"go"' --keys ':s/long //g' --eval '"esc"' --keys '<Esc>'
z --keys 7G --eval '"go"' --keys ":s/3/$(printf 'w%.0s' $(seq 80))" --eval '"esc"' --keys '<Esc>'
```

After `"go"` the first sent a frame of `5-6` with 2 rows, and after `<Esc>` one with 3; the second one of `7-8` with 3, and after `<Esc>` one with 2.

A substitute run moves the unit marks: `w --keys 5G --eval '"go"' --keys ':s/para/X<CR>'` sent `wolf_refit [1000,2,3,3,6,3,6,5,3,0,0,2,0,0,0,"",0,0,false,false,0,-1]`, the range `3-6` where it stood at `5-6`.

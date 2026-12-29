# Preview navigation measurements: scrolling

Last verified at commit `9dd1894869378b620dcacea8f321ec80da7d8c7e`.

It holds what the scroll of a preview's page, as [Preview navigation](../specs/preview-navigation.md) specifies it, rests on. Each command runs from the repository root on the macOS worker, through `nix develop --command`, with Neovim as `tools/nvim-probe.sh` resolves it, unless it names the Linux worker.

On the macOS worker on 2026-12-28, at the commit above, these were run again and printed the same: the first two commands of [Neovim's scroll rule](#neovims-scroll-rule), its both-sides loop with `rows` 13 alone, the probe of [A line feed's box](#a-line-feeds-box) and both of [A scratch's mappings](#a-scratchs-mappings).

## Neovim's scroll rule

A cursor that leaves Neovim's window above it, moved there with `{count}G` from a window whose top `zt` put at line 100, at height 13 (`winheight(0)` printed `13` for `--ui 40x14`):

```sh
E='[line("."), line("w0"), line("w$")]'; args=(); for n in 1 2 3 4 5 6 7; do args+=(--keys 100Gzt --keys "$((100-n))G" --eval "$E"); done; nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --ex 'call setline(1, map(range(1,200), {_,n -> "line " . n}))' --ex 'set scrolloff=0' "${args[@]}"
```

It printed `[99,99,111]`, `[98,98,110]`, `[97,97,109]`, `[96,96,108]`, `[95,89,101]`, `[94,88,100]` and `[93,87,99]`. For one to four lines above, the window's top moved to the cursor. From five, `floor(13 / 2) - 1`, it centred the cursor.

Below the window, at the same height, `k` lines past its last line, 112:

```sh
E='[line("."), line("w0"), line("w$")]'; for ks in "1 2 13 14 15 16" "3 4 5 6 7 8 9 10 11 12"; do args=(); for k in $ks; do args+=(--keys 100Gzt --keys "$((112+k))G" --eval "$E"); done; nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --ex 'call setline(1, map(range(1,200), {_,n -> "line " . n}))' --ex 'set scrolloff=0' "${args[@]}" | tr '\n' ' '; echo; done
```

It printed `[113,101,113] [114,102,114] [125,119,131] [126,120,132] [127,121,133] [128,122,134]`, then `[115,103,115] [116,104,116] [117,105,117] [118,106,118] [119,107,119] [120,114,126] [121,115,127] [122,116,128] [123,117,129] [124,118,130]`. A cursor one to seven lines below, `ceil(13 / 2)`, landed on the window's last row. From eight it was centred.

Both sides at other heights. The second value of each pair is the rows between the cursor and the window's top, above, or its bottom, below: `0` is the least scroll, and more is centring.

```sh
for rows in 9 13 21; do h=$((rows-1)); args=(); for d in $(seq 1 $((h+2))); do args+=(--keys 100Gzt --keys "$((100-d))G" --eval "[$d, line('.') - line('w0')]"); done; for d in $(seq 1 $((h+2))); do args+=(--keys 100Gzt --keys "$((99+h+d))G" --eval "[$d, line('w\$') - line('.')]"); done; echo "rows=$rows"; nix develop --command tools/nvim-probe.sh --ui 40x$rows --only '' --ex 'call setline(1, map(range(1,300), {_,n -> "line " . n}))' --ex 'set scrolloff=0' --eval 'winheight(0)' "${args[@]}" 2>&1 | tr '\n' ' '; echo; done
```

After each height it printed:

- `8`, above `[1,0] [2,0] [3,3]` … `[10,3]`, below `[1,0]` … `[4,0] [5,3]` … `[9,3] [10,4]`
- `12`, above `[1,0]` … `[4,0] [5,5]` … `[14,5]`, below `[1,0]` … `[6,0] [7,5]` … `[13,5] [14,6]`
- `20`, above `[1,0]` … `[8,0] [9,9]` … `[22,9]`, below `[1,0]` … `[10,0] [11,9]` … `[21,9] [22,10]`

The same loop over `rows` in `4 5 6 7` printed heights `3` to `6`: above, `[1,0]` and then centring from `[2,…]` at each height; below, the least scroll up to `d` of `2`, `2`, `3` and `3`, then centring.

So, at every height measured, 3, 4, 5, 6, 8, 12, 13 and 20, with `h` the window's height: a cursor `d` lines above takes the least scroll while `d < max(floor(h / 2) - 1, 2)`, and one `d` lines below while `d <= ceil(h / 2)`. Any other is centred.

In cells of the viewport, `n = max(1, floor(innerHeight / cell))` of them, that is the page's rule: a place whose top lies less than `max(floor(n / 2) - 1, 2)` cells above the viewport, or whose bottom lies at most `ceil(n / 2)` cells below it, takes the least scroll, and any other is centred. The cells are counted rounded up, as Neovim counts whole lines.

## A wheel's scroll

Under `cage`, WebKitGTK scrolls a page through many positions over several frames for three wheel detents. GNOME's scroll report posts at most once per animation frame ([The page's view](crates-wolf-gnome-src-preview-decisions.md#the-pages-view)), so the pane forwards several views during one wheel, and `wolf_set_pager_view` drags the cursor at each view whose first lies past it. The frames, and so the lines the cursor passes, differ from run to run. Every run ends with the cursor on the first paragraph wholly in view, with no `scrollTo` of the page logic's.

`preview_pager_wheel_moves_the_cursor_under_cage` in [`preview_pager.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_pager.rs) wheels three detents over a preview of 120 one-line paragraphs, from the cursor on line 1 to `scrollY` 198, where paragraph 9 is the first wholly in view. Run on the Linux worker with the other smokes of its module and of `preview_click.rs`:

```sh
regina on linux -- sh -c 'cargo build -p wolf-core --bin wolf && TMPDIR=$(mktemp -d /tmp/w.XXXXXX) cargo test -p wolf-gnome --test smoke_headless -- preview_pager:: preview_click::'
```

Between its markers it logged each view the pane forwarded and each presentation it handed, the cursor lines `[2, 3, 5, 6, 8, 9]`:

```text
PW_M1_BEFORE_WHEEL
wolf-page-view: win=1000 view={"first":[1,2,0],"last":[43,44,46]}
wolf-page-view: win=1000 view={"first":[3,4,0],"last":[43,44,46]}
wolf-pager: win=1000 line=2 col=0 pager={"follow":0,"place":[3,4,0,1],"edge":null,"scroll":{"seq":0,"cells":0,"halves":0,"pages":0,"align":0,"to":null}}
wolf-page-view: win=1000 view={"first":[5,6,0],"last":[45,46,46]}
wolf-pager: win=1000 line=3 col=0 pager={"follow":0,"place":[5,6,0,1],"edge":null,"scroll":{"seq":0,"cells":0,"halves":0,"pages":0,"align":0,"to":null}}
wolf-page-view: win=1000 view={"first":[5,6,0],"last":[47,48,46]}
wolf-page-view: win=1000 view={"first":[9,10,0],"last":[49,50,46]}
wolf-pager: win=1000 line=5 col=0 pager={"follow":0,"place":[9,10,0,1],"edge":null,"scroll":{"seq":0,"cells":0,"halves":0,"pages":0,"align":0,"to":null}}
wolf-page-view: win=1000 view={"first":[11,12,0],"last":[51,52,46]}
wolf-pager: win=1000 line=6 col=0 pager={"follow":0,"place":[11,12,0,1],"edge":null,"scroll":{"seq":0,"cells":0,"halves":0,"pages":0,"align":0,"to":null}}
wolf-page-view: win=1000 view={"first":[11,12,0],"last":[53,54,46]}
wolf-page-view: win=1000 view={"first":[15,16,0],"last":[55,56,46]}
wolf-pager: win=1000 line=8 col=0 pager={"follow":0,"place":[15,16,0,1],"edge":null,"scroll":{"seq":0,"cells":0,"halves":0,"pages":0,"align":0,"to":null}}
wolf-page-view: win=1000 view={"first":[15,16,0],"last":[57,58,46]}
wolf-page-view: win=1000 view={"first":[17,18,0],"last":[57,58,46]}
wolf-pager: win=1000 line=9 col=0 pager={"follow":0,"place":[17,18,0,1],"edge":null,"scroll":{"seq":0,"cells":0,"halves":0,"pages":0,"align":0,"to":null}}
PW_M2_BEFORE_NOTCH
```

Those lines are of the commit the header names. A preview's forwarded view logs as `wolf-pager-view:` from `219c49a5`, and a presentation carries `search` and `land` after `scroll`.

Run alone, as `regina on linux -- sh -c 'cargo build -p wolf-core --bin wolf && TMPDIR=$(mktemp -d /tmp/w.XXXXXX) cargo test -p wolf-gnome --test smoke_headless -- --exact preview_pager::preview_pager_wheel_moves_the_cursor_under_cage'`, it logged one `wolf-pager:` line for each cursor line from 2 to 9 in every run recorded. The runs made with `--nocapture` added printed these readings, the same line for line in each:

```text
preview_pager_wheel_moves_the_cursor_under_cage readings: window 1000: W0 {scrollY 0, innerHeight 537, scrollHeight 2920, cell 24, n 22, 120 places, calls None}
preview_pager_wheel_moves_the_cursor_under_cage readings: window 1000: W1 {scrollY 198, innerHeight 537, scrollHeight 2920, cell 24, n 22, 120 places, calls Some([])}
preview_pager_wheel_moves_the_cursor_under_cage readings: window 1000: W2 {scrollY 132, innerHeight 537, scrollHeight 2920, cell 24, n 22, 120 places, calls Some([])}
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 0: line 1
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 2
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 3
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 4
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 5
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 6
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 7
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 8
preview_pager_wheel_moves_the_cursor_under_cage readings: a pager line of window 1000 after marker 1: line 9
```

`calls Some([])` lists the page logic's `scrollTo` calls after the wheel, none. In a run with `wolf_set_pager_view` made to move the cursor at every view, the firsts of the views forwarded during the wheel named the units at lines 3, 5, 5, 7, 9, 11, 11, 13, 15 and 17 of the source, so whether a run skips a line depends on the positions its frames land on.

## A line feed's box

A line of a code block has a place on the page even when it is empty. In both engines:

````sh
p=$(mktemp -d "${TMPDIR:-/tmp}/x.XXXXXX"); printf '%s\n' 'Intro.' '' '```' 'alpha' '' 'gamma' '```' '' 'Outro.' > "$p/code.md"; cat > "$p/rect.js" <<'JS'
const code = document.querySelector('pre code');
const out = [];
const walker = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
const nodes = [];
for (let n = walker.nextNode(); n; n = walker.nextNode()) nodes.push(n);
for (const n of nodes) {
  for (let i = 0; i < n.data.length; i++) {
    const r = document.createRange();
    r.setStart(n, i); r.setEnd(n, i + 1);
    const rects = Array.from(r.getClientRects()).map((q) => [Math.round(q.left), Math.round(q.top), Math.round(q.width), Math.round(q.height)]);
    out.push([JSON.stringify(n.data[i]), rects]);
  }
}
return out;
JS
nix develop --command tools/webview-probe.sh --size 480x360 --markdown "$p/code.md" --js-file "$p/rect.js"
````

It printed `[["\"a\"",[[24,75,9,18]]],["\"l\"",[[32,75,9,18]]],["\"p\"",[[40,75,10,18]]],["\"h\"",[[49,75,9,18]]],["\"a\"",[[57,75,9,18]]],["\"\\n\"",[[66,75,0,18]]],["\"\\n\"",[[24,99,0,18]]],["\"g\"",[[24,123,9,18]]],["\"a\"",[[32,123,9,18]]],["\"m\"",[[40,123,10,18]]],["\"m\"",[[49,123,9,18]]],["\"a\"",[[57,123,9,18]]],["\"\\n\"",[[66,123,0,18]]]]`. On the Linux worker the same files, written inside `regina on linux -- sh -c '…'` under `mktemp -d /tmp/p.XXXXXX`, and `tools/webview-probe.sh` with the same arguments printed the same array.

Each line feed has a box no wide and a line tall at its line's end, and the empty line's feed stands on its own line, top `99`. So an empty line of code has a place, its line feed's box, and the page's [view](../specs/preview-navigation.md#the-view) counts a character whose box is no wide.

## A scratch's mappings

A buffer-local mapping beats a global one, and `maparg()` answers a Lua callback that compares equal to the function mapped. In plain Neovim:

```sh
nix develop --command tools/nvim-probe.sh \
 --ex 'lua _G.f = function() vim.g.hit = "wolf" end; vim.keymap.set("n", "Q", _G.f)' \
 --eval 'luaeval("vim.fn.maparg(\"Q\", \"n\", false, true).callback == _G.f")' \
 --ex 'lua vim.keymap.set("n", "Q", function() vim.g.hit = "user" end)' \
 --eval 'luaeval("vim.fn.maparg(\"Q\", \"n\", false, true).callback == _G.f")' \
 --ex 'lua vim.keymap.set("n", "Q", function() vim.g.hit = "buffer" end, { buffer = 0 })' \
 --keys Q --eval 'g:hit' \
 --eval 'luaeval("vim.fn.maparg(\"Q\", \"n\", false, true).buffer")'
```

It printed `true`, `false`, `"buffer"` and `1`: a user's global mapping of a key reads as another callback than the one recorded, and a buffer-local one wins and reads with `buffer` `1`.

The same under Wolf's `init.lua`, in a scratch buffer that no preview made:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf --only '' \
 --ex 'lua _G.s = vim.api.nvim_create_buf(false, true); vim.api.nvim_win_set_buf(0, _G.s); vim.api.nvim_buf_set_lines(_G.s, 0, -1, false, {"one", "two", "three"})' \
 --eval 'luaeval("(function() local m = vim.fn.maparg(\"<C-e>\", \"n\", false, true); return {m.buffer, type(m.callback), m.lhs} end)()")' \
 --eval 'luaeval("(function() local m = vim.fn.maparg(\"j\", \"n\", false, true); return vim.tbl_isempty(m) end)()")' \
 --ex 'lua vim.keymap.set("n", "<C-e>", function() vim.g.hit = "scratch" end, { buffer = _G.s })' \
 --keys '<C-e>' --eval 'g:hit' \
 --ex 'lua vim.keymap.set("n", "gg", function() vim.g.hit = "gg" end, { buffer = _G.s })' \
 --keys 'G' --keys 'gk' --eval '[line("."), g:hit]' --keys 'gg' --eval '[line("."), g:hit]'
```

It printed `[0,"function","<C-E>"]`, `true`, `"scratch"`, `[2,"scratch"]` and `[2,"gg"]`:

- `maparg()` answers Wolf's own global `<C-e>`, a Lua callback, and `j` has no global Normal-mode mapping.
- The scratch's own `<C-e>` wins over Wolf's global one.
- With `gg` mapped in the scratch, `gk` is still Neovim's.

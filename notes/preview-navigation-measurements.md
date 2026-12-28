# Preview navigation: measurements

Last verified at commit `9fef55f0f14413298fa0bccc88220fc83741b1c7`.

It holds what the scratch [Preview navigation](../specs/preview-navigation.md) specifies, and core's writes of it, were measured to do. Each ran on the macOS worker on 2026-12-28, from the repository root through `nix develop --command`, with Neovim as `tools/nvim-probe.sh` resolves it, over a scratch directory that holds the scripts its command names:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
```

`--wolf` loads [`runtime/nvim/init.lua`](../runtime/nvim/README.md), which defines `wolf_ensure_preview_buf` and `wolf_set_preview_text`, so no script defines either.

## A scratch write

`write.lua` writes ten lines whole into a scratch that two windows show, with their cursors at `[3,2]` and `[8,1]`, then writes runs between, above and on those cursors, each under the pair the last write answered:

```sh
cat > "$p/write.lua" <<'LUA'
local home = vim.api.nvim_get_current_win()
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
local lines = {}
for i = 1, 10 do lines[i] = "line " .. i end
local held = _G.wolf_set_preview_text(src, 0, 0, 0, -1, lines)
vim.cmd("vsplit")
local w1 = vim.api.nvim_get_current_win()
vim.api.nvim_win_set_buf(w1, s)
vim.cmd("split")
local w2 = vim.api.nvim_get_current_win()
vim.api.nvim_win_set_buf(w2, s)
vim.api.nvim_win_set_cursor(w1, { 3, 2 })
vim.api.nvim_win_set_cursor(w2, { 8, 1 })
vim.api.nvim_set_current_win(home)
local out = { whole = held }
local function step(name, first, last, new)
	held = _G.wolf_set_preview_text(src, held[1], held[2], first, last, new)
	out[name] = { held, vim.api.nvim_win_get_cursor(w1), vim.api.nvim_win_get_cursor(w2) }
end
step("between", 4, 5, { "line 5a", "line 5b" })
step("above", 0, 2, { "top" })
step("on", 7, 8, { "replaced" })
out.stale = _G.wolf_set_preview_text(src, held[1], held[2] - 1, 0, 1, { "x" })
vim.bo[s].modifiable = true
vim.api.nvim_buf_set_lines(s, 0, 1, false, { "foreign" })
vim.bo[s].modifiable = false
out.foreign = _G.wolf_set_preview_text(src, held[1], held[2], 0, 1, { "x" })
out.none = _G.wolf_set_preview_text(src + 100, 0, 0, 0, -1, { "x" })
out.state = { vim.bo[s].modified, vim.bo[s].modifiable, vim.bo[s].buflisted, vim.fn.undotree(s).seq_last, vim.fn.swapname(s) }
return out
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/write.lua"
```

It printed `{"on":[[3,5],[2,2],[8,1]],"whole":[3,2],"none":[0,0],"between":[[3,3],[3,2],[9,1]],"above":[[3,4],[2,2],[8,1]],"state":[false,false,false,0,""],"stale":[0,0],"foreign":[0,0]}`. A line added between the cursors left `[3,2]` and moved `[8,1]` to `[9,1]`, two lines made one above both gave `[2,2]` and `[8,1]`, and the second cursor's own line replaced in place kept it. After the writes the scratch was not modified, modifiable or listed, its `undotree().seq_last` was `0` and its `swapname()` empty.

`onlines.lua` records what `on_lines` reports for a run of one line replaced, one inserted and a whole write:

```sh
cat > "$p/onlines.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
local held = _G.wolf_set_preview_text(src, 0, 0, 0, -1, { "one", "two", "three", "four" })
local calls = {}
vim.api.nvim_buf_attach(s, false, {
	on_lines = function(_, _, _, first, last, new_last)
		calls[#calls + 1] = { first, last, new_last }
	end,
})
held = _G.wolf_set_preview_text(src, held[1], held[2], 1, 2, { "TWO" })
held = _G.wolf_set_preview_text(src, held[1], held[2], 2, 2, { "inserted" })
held = _G.wolf_set_preview_text(src, held[1], held[2], 0, -1, { "whole" })
return calls
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/onlines.lua"
```

It printed `[[1,2,2],[2,2,3],[0,5,1]]`. Both scripts printed the same again on 2026-12-28 against the helper `init.lua` holds.

`premises.lua` makes each setting the helper avoids by hand, each on a fresh scratch of its own source:

```sh
cat > "$p/premises.lua" <<'LUA'
local function scratch(name)
	local src = vim.api.nvim_create_buf(true, false)
	vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/" .. name .. ".md")
	vim.bo[src].filetype = "markdown"
	return _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/" .. name .. ".md")
end
local function write(s, before)
	before(s)
	vim.bo[s].modifiable = true
	vim.api.nvim_buf_set_lines(s, 0, -1, false, { "a", "b" })
	vim.bo[s].modifiable = false
end
local out = { global_undolevels = vim.o.undolevels, unsaved_before = _G.wolf_has_unsaved() }
local s = scratch("undo")
write(s, function() end)
out.default_undolevels_seq_last = vim.fn.undotree(s).seq_last
s = scratch("swap")
write(s, function(b) vim.bo[b].undolevels = -1; vim.bo[b].swapfile = true end)
out.swapfile_swapname = vim.fn.swapname(s) ~= ""
s = scratch("listed")
write(s, function(b) vim.bo[b].undolevels = -1; vim.bo[b].buflisted = true end)
out.listed_in_getbufinfo = vim.tbl_contains(vim.tbl_map(function(i) return i.bufnr end, vim.fn.getbufinfo({ buflisted = 1 })), s)
s = scratch("flag")
write(s, function(b) vim.bo[b].undolevels = -1 end)
vim.bo[s].modified = true
out.modified_set_on_nofile = vim.bo[s].modified
s = scratch("buftype")
write(s, function(b) vim.bo[b].undolevels = -1; vim.bo[b].buftype = "" end)
out.buftype_cleared_modified = vim.bo[s].modified
out.unsaved_after = _G.wolf_has_unsaved()
return out
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/premises.lua"
```

It printed `{"buftype_cleared_modified":true,"unsaved_after":true,"listed_in_getbufinfo":true,"swapfile_swapname":true,"global_undolevels":1000,"unsaved_before":false,"modified_set_on_nofile":false,"default_undolevels_seq_last":1}`. So under the scratch's default undo levels a write leaves an undo entry, and setting `modified` on the `nofile` scratch does not take. A scratch whose `buftype` is cleared comes out modified and makes `wolf_has_unsaved` answer true, and a listed one is in the buffer picker's `getbufinfo({buflisted = 1})`.

## What a write sends

`setup2.lua` puts the source on the left and its scratch on the right, current, as a preview pane; `w_keep.lua` writes it whole and `w_reset.lua` writes one line and resets `modified`:

```sh
cat > "$p/setup2.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.api.nvim_buf_set_lines(src, 0, -1, false, {"# Title", "", "para one", "", "para two"})
vim.bo[src].filetype = "markdown"
vim.bo[src].modified = false
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
_G.S, _G.SRC = s, src
_G.W = function(first, last, lines, keep)
  vim.bo[s].modifiable = true
  vim.bo[s].undolevels = -1
  vim.api.nvim_buf_set_lines(s, first, last, false, lines)
  vim.bo[s].modifiable = false
  if not keep then vim.bo[s].modified = false end
end
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, s)
return {s = s, src = src, win = vim.api.nvim_get_current_win()}
LUA
printf '%s\n' '_G.W(0, -1, {"Title", "para one", "para two"}, true)' 'return {modified = vim.bo[_G.S].modified}' > "$p/w_keep.lua"
printf '%s\n' '_G.W(1, 2, {"para one!"}, false)' 'return {modified = vim.bo[_G.S].modified}' > "$p/w_reset.lua"
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only 'wolf_active_win,wolf_command,wolf_current_file,wolf_cwd,wolf_end_session,wolf_layout,wolf_markdown_cursor,wolf_markdown_dirty,wolf_open_files,wolf_refit,wolf_scroll_rows,wolf_search_matches,wolf_tab_cwd,wolf_terminal_split,wolf_theme,wolf_windows,wolf_wait_ended,wolf_barrier,wolf_wait_live' \
  --lua "$p/setup2.lua" --ex 'sleep 300m' --eval '"settled"' --lua "$p/w_keep.lua" --ex 'sleep 300m' --eval '"after keep"' \
  --lua "$p/w_reset.lua" --ex 'sleep 300m' --eval '"after reset"' --eval 'getbufvar(luaeval("_G.S"), "&modified")'
```

After `"settled"` it printed `{"modified":false}`, `wolf_scroll_rows [[[1002,3,0,24],[1000,5,0,24]]]`, `"after keep"`, `{"modified":false}`, `"after reset"` and `0`. So a write sends only `wolf_scroll_rows`, and only when the rows change. During the setup, with the scratch current, `wolf_open_files` sent `["",[".../doc.md"]]`, the source alone.

`dirty_setup.lua` shows the scratch beside its source and goes back to the source, where one typed edit is made:

```sh
cat > "$p/dirty_setup.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.api.nvim_buf_set_lines(src, 0, -1, false, { "one", "", "two", "", "three" })
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, s)
vim.cmd("wincmd p")
return { cur = vim.api.nvim_get_current_buf(), s = s }
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only 'wolf_markdown_dirty,wolf_markdown_cursor,wolf_windows,wolf_search_matches,wolf_refit,wolf_scroll_rows' \
  --lua "$p/dirty_setup.lua" --ex 'sleep 300m' --eval '"settled"' \
  --keys ':lua vim.api.nvim_buf_set_text(0, 2, 3, 2, 3, {"!"})<CR>' --ex 'sleep 300m' --eval '"after edit"'
```

It printed `"settled"`, `wolf_markdown_dirty [1,4]` and `"after edit"`: one typed edit, one dirty notification.

## Redraw traffic

The scratch fills an 80×24 window, and no front-end paints its grid. `full.lua` writes 400 lines of 76 bytes, and the scripts after it change one word of line 5, make line 5 two lines, and change line 301, below the view:

```sh
cat > "$p/full.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
_G.S = s
_G.W = function(first, last, lines)
  vim.bo[s].modifiable = true
  vim.bo[s].undolevels = -1
  vim.api.nvim_buf_set_lines(s, first, last, false, lines)
  vim.bo[s].modifiable = false
end
local lines = {}
for i = 1, 400 do
  lines[i] = string.format("%03d The quick brown fox jumps over the lazy dog, again and again and again.", i)
end
_G.W(0, -1, lines)
vim.api.nvim_win_set_buf(0, s)
return {lines = vim.api.nvim_buf_line_count(s), width = vim.api.nvim_win_get_width(0), height = vim.api.nvim_win_get_height(0)}
LUA
printf '%s\n' '_G.W(4, 5, {"005 The quick brown fox jumps over the lazy cat, again and again and again."})' 'return "wrote"' > "$p/one.lua"
printf '%s\n' '_G.W(4, 5, {"005 The quick brown fox jumps", "005b over the lazy cat, again and again and again."})' 'return "wrote two"' > "$p/two.lua"
printf '%s\n' '_G.W(300, 301, {"301 changed far below the view"})' 'return "wrote below"' > "$p/below.lua"
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --hide 'wolf_theme,wolf_cwd,wolf_tab_cwd,hl_attr_define,hl_group_set,default_colors_set,mode_info_set,option_set' \
  --lua "$p/full.lua" --ex 'sleep 300m' --eval '"settled"' --lua "$p/one.lua" --ex 'sleep 300m' --eval '"after one"' \
  --lua "$p/two.lua" --ex 'sleep 300m' --eval '"after two"' --lua "$p/below.lua" --ex 'sleep 300m' --eval '"after below"' \
  --keys j --eval '"after j"' --keys 10j --eval '"after 10j"' --keys '<C-d>' --eval '"after C-d"'
```

| Change                   | What Neovim sent                                                                                                    |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| one word                 | `grid_line 2 4 44 "cat"`, `win_viewport`, `flush`                                                                   |
| one line made two        | `grid_scroll [2,5,24,0,80,-1,0]`, two `grid_line`s, `win_viewport`, `flush`, `wolf_scroll_rows [[[1000,401,0,24]]]` |
| line 301, below the view | `win_viewport`, `flush`                                                                                             |
| `j`, and `10j`           | `win_viewport`, `grid_cursor_goto`, `flush`                                                                         |
| `<C-d>`                  | `wolf_scroll_rows`, `grid_scroll [2,0,24,0,80,12,0]`, 12 `grid_line`s, `win_viewport`, `flush`                      |

`wrap.lua` writes 400 lines of 574 bytes, 8 rows each; `wrap_one.lua` changes one word of line 2, and `wrap_grow.lua` grows line 1 by 80 bytes:

```sh
cat > "$p/wrap.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
_G.S = s
_G.W = function(first, last, lines)
  vim.bo[s].modifiable = true
  vim.bo[s].undolevels = -1
  vim.api.nvim_buf_set_lines(s, first, last, false, lines)
  vim.bo[s].modifiable = false
end
local word = "the quick brown fox jumps over the lazy dog "
_G.LONG = string.rep(word, 13)
local lines = {}
for i = 1, 400 do lines[i] = i .. " " .. _G.LONG end
_G.W(0, -1, lines)
vim.api.nvim_win_set_buf(0, s)
return { bytes = #lines[1], wrap = vim.wo.wrap, rows_of_line1 = vim.api.nvim_win_text_height(0, { start_row = 0, end_row = 0 }).all }
LUA
printf '%s\n' '_G.W(1, 2, { "2 " .. _G.LONG:gsub("lazy", "busy", 1) })' 'return "wrote one word"' > "$p/wrap_one.lua"
printf '%s\n' '_G.W(0, 1, { "1 " .. _G.LONG .. string.rep("x", 80) })' 'return "wrote a longer line"' > "$p/wrap_grow.lua"
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only 'grid_line,grid_scroll,grid_cursor_goto,win_viewport,flush,wolf_scroll_rows' \
  --lua "$p/wrap.lua" --ex 'sleep 300m' --eval '"settled"' --lua "$p/wrap_one.lua" --ex 'sleep 300m' --eval '"after one word"' \
  --lua "$p/wrap_grow.lua" --ex 'sleep 300m' --eval '"after grow"' --keys j --eval '"after j"'
```

| Change                | What Neovim sent                                                                                                                              |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| one word              | 8 `grid_line`s of 1 to 3 cells, `win_viewport`, `flush`                                                                                       |
| line 1 grown by a row | `grid_scroll [2,8,24,0,80,-1,0]`, 8 `grid_line`s, `grid_line 2 23 77 "@@@"`, `win_viewport`, `flush`, `wolf_scroll_rows [[[1000,3201,0,24]]]` |
| `j`                   | `win_viewport`, `grid_cursor_goto [2,9,0]`, `flush`                                                                                           |

## The write's cost

`time.lua` writes a 2,300-line scratch of 528-byte lines whole into the current window, then times 200 writes of one line, Neovim's side alone:

```sh
cat > "$p/time.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
local function write(first, last, lines)
  vim.bo[s].modifiable = true
  vim.bo[s].undolevels = -1
  vim.api.nvim_buf_set_lines(s, first, last, false, lines)
  vim.bo[s].modifiable = false
end
local word = "the quick brown fox jumps over the lazy dog "
local line = string.rep(word, 12)
local lines = {}
for i = 1, 2300 do lines[i] = i .. " " .. line end
vim.api.nvim_win_set_buf(0, s)
local t0 = vim.uv.hrtime()
write(0, -1, lines)
local whole = (vim.uv.hrtime() - t0) / 1e6
local times = {}
for k = 1, 200 do
  local at = 1000 + (k % 50)
  local t = vim.uv.hrtime()
  write(at, at + 1, { at .. " " .. line .. k })
  times[#times + 1] = (vim.uv.hrtime() - t) / 1e3
end
table.sort(times)
return { lines = vim.api.nvim_buf_line_count(s), bytes = #line, whole_ms = whole, one_line_us_median = times[100], one_line_us_p95 = times[190], one_line_us_max = times[200] }
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/time.lua"
```

| Run | Whole text | One line, median | One line, p95 | One line, max |
| --- | ---------- | ---------------- | ------------- | ------------- |
| 1   | 0.541 ms   | 10.458 µs        | 23.333 µs     | 38.208 µs     |
| 2   | 0.563 ms   | 10.625 µs        | 23.791 µs     | 38.292 µs     |
| 3   | 0.504 ms   | 10.625 µs        | 24.583 µs     | 43 µs         |

Through core, `a_typed_character_in_the_long_document_rewrites_one_line` in [`preview_text.rs`](../crates/wolf-core/tests/preview_text.rs) types one character into a paragraph of `long_document::generate(DEFAULT_LINES)` and prints the time from the source's change to the scratch's write and the helper's own duration. Each run made one helper call, whose one `on_lines` spanned one line:

| Worker | Command                                                                                                                                                                                        | Change to write | Helper's own duration |
| ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- | --------------------- |
| macOS  | `nix develop --command bazel test //crates/wolf-core:preview_text`, the whole target                                                                                                           | 219.606 ms      | 53.541 µs             |
| macOS  | the same with `--test_output=all --test_arg=--nocapture --test_arg=--exact --test_arg=a_typed_character_in_the_long_document_rewrites_one_line`                                                | 341.429 ms      | 48.75 µs              |
| Linux  | `cargo test --locked -p wolf-core --test preview_text --test markdown_projection --test session_protocol --test lua_contract --test preview_push --test markdown_cursor --test split_commands` | 385.433 ms      | 76.394 µs             |

The time from the change to the write holds the coalescer's wait, which `PREVIEW_TRAILING_DELAY` and `PREVIEW_MAX_STALENESS` bound, and the long document's render, not the write alone.

## Writes Neovim takes

`pum_setup.lua` shows the scratch beside a source whose second line is empty, and `pum_write.lua` writes the scratch from inside a completion menu and then from the command-line window:

```sh
cat > "$p/pum_setup.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.api.nvim_buf_set_lines(src, 0, -1, false, { "alpha alphabet alpine", "" })
vim.bo[src].filetype = "markdown"
_G.S = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, _G.S)
vim.cmd("wincmd p")
vim.api.nvim_win_set_cursor(0, { 2, 0 })
return true
LUA
cat > "$p/pum_write.lua" <<'LUA'
local s = _G.S
local out = { mode = vim.api.nvim_get_mode().mode, pum = vim.fn.pumvisible() }
vim.bo[s].modifiable = true
vim.bo[s].undolevels = -1
local ok, err = pcall(vim.api.nvim_buf_set_lines, s, 0, -1, false, { "written in a pum" })
vim.bo[s].modifiable = false
out.ok, out.err = ok, err and tostring(err) or nil
out.lines = vim.api.nvim_buf_get_lines(s, 0, -1, false)
return out
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/pum_setup.lua" --keys 'ial<C-n>' --mode --lua "$p/pum_write.lua" --mode
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/pum_setup.lua" --keys 'q:' --eval 'getcmdwintype()' --lua "$p/pum_write.lua" --eval 'getcmdwintype()'
```

The first printed `"ic"`, `{"pum":1,"ok":true,"lines":["written in a pum"],"mode":"ic"}` and `"ic"`, the second `":"`, `{"mode":"n","ok":true,"pum":0,"lines":["written in a pum"]}` and `":"`. A write takes with the completion menu open and in the command-line window, and leaves each open.

## The helper's guard

In [A scratch write](#a-scratch-write)'s run, a write under a tick one short of the last answer, a write after a foreign edit of the scratch, and a write for a source with no scratch each answered `[0,0]`.

`reuse.lua` reads the numbers Neovim gives buffers made after a wipe:

```sh
cat > "$p/reuse.lua" <<'LUA'
local a = vim.api.nvim_create_buf(false, true)
vim.api.nvim_buf_delete(a, { force = true })
local b = vim.api.nvim_create_buf(false, true)
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
local s1 = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
vim.api.nvim_buf_delete(s1, { force = true })
local s2 = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
return { wiped = a, next = b, scratch = s1, scratch_again = s2 }
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/reuse.lua"
```

It printed `{"next":3,"scratch_again":6,"wiped":2,"scratch":5}`: Neovim gives a wiped buffer's number to no later buffer, a scratch made again after a wipe included.

## A deleted or reloaded scratch

`bdelete.lua` writes a scratch, shows it in a window and deletes it with `:bdelete`:

```sh
cat > "$p/bdelete.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
_G.wolf_set_preview_text(src, 0, 0, 0, -1, { "one", "two" })
local function state(b)
  return { loaded = vim.api.nvim_buf_is_loaded(b), bt = vim.bo[b].buftype, bh = vim.bo[b].bufhidden, ma = vim.bo[b].modifiable, swf = vim.bo[b].swapfile, srcnr = vim.b[b].wolf_preview_source_bufnr or false, name = vim.fn.fnamemodify(vim.api.nvim_buf_get_name(b), ":t") }
end
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, s)
local before = state(s)
vim.cmd("bdelete " .. s)
return { before = before, valid = vim.api.nvim_buf_is_valid(s), after = state(s) }
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/bdelete.lua"
```

It printed `{"after":{"ma":true,"loaded":false,"swf":true,"bt":"","name":"Preview: doc.md","srcnr":false,"bh":""},"valid":true,"before":{"ma":false,"loaded":true,"swf":false,"bt":"nofile","name":"Preview: doc.md","srcnr":1,"bh":"hide"}}`: after `:bdelete` the scratch is still a buffer, unloaded, with Neovim's default `buftype`, `bufhidden`, `modifiable` and `swapfile`, no `b:wolf_preview_source_bufnr`, and its name.

`reload.lua` writes a scratch and shows it, reloads it with `:edit` and then `:edit!`, unloads it with `:bunload` and shows it again with `:buffer`:

```sh
cat > "$p/reload.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
_G.wolf_set_preview_text(src, 0, 0, 0, -1, { "one", "two" })
local function state(b)
  return { valid = vim.api.nvim_buf_is_valid(b), loaded = vim.api.nvim_buf_is_loaded(b), bt = vim.bo[b].buftype, ma = vim.bo[b].modifiable, srcnr = vim.b[b].wolf_preview_source_bufnr, lines = vim.api.nvim_buf_is_loaded(b) and vim.api.nvim_buf_get_lines(b, 0, -1, false) or "unloaded", tick = vim.api.nvim_buf_get_changedtick(b), wins = #vim.fn.win_findbuf(b) }
end
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, s)
local out = { before = state(s) }
out.e_ok, out.e_err = pcall(vim.cmd, "edit")
out.after_e = state(s)
out.ebang_ok, out.ebang_err = pcall(vim.cmd, "edit!")
out.after_ebang = state(s)
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, s)
out.bun_ok, out.bun_err = pcall(vim.cmd, "bunload " .. s)
out.after_bunload = state(s)
vim.cmd("vsplit")
out.b_ok, out.b_err = pcall(vim.cmd, "buffer " .. s)
out.after_b = state(s)
return out
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/reload.lua"
```

It printed:

```text
{"b_ok":true,"b_err":"","after_b":{"tick":8,"bt":"nofile","wins":1,"valid":true,"ma":false,"loaded":true,"lines":[""],"srcnr":1},"ebang_ok":true,"ebang_err":"","after_ebang":{"tick":6,"bt":"nofile","wins":1,"valid":true,"ma":false,"loaded":true,"lines":[""],"srcnr":1},"e_ok":true,"e_err":"","after_e":{"tick":4,"bt":"nofile","wins":1,"valid":true,"ma":false,"loaded":true,"lines":[""],"srcnr":1},"before":{"tick":2,"bt":"nofile","wins":1,"valid":true,"ma":false,"loaded":true,"lines":["one","two"],"srcnr":1},"bun_ok":true,"bun_err":"","after_bunload":{"tick":7,"bt":"nofile","wins":0,"valid":true,"ma":false,"loaded":false,"lines":"unloaded","srcnr":1}}
```

`:edit` and `:edit!` each leave the scratch one empty line in the window that shows it, and `:bunload` closes that window and leaves it unloaded, so `:buffer` shows it as one empty line. It stays a `nofile`, `nomodifiable` scratch with its variables, and its `changedtick` moves each time.

`bd_setup.lua` writes a scratch and shows it in a window of its own, `:bd` is typed there, and `bd_again.lua` asks `wolf_ensure_preview_buf` for the source's scratch again, shows it and writes it whole:

```sh
cat > "$p/bd_setup.lua" <<'LUA'
local src = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_name(src, vim.fn.getcwd() .. "/doc.md")
vim.bo[src].filetype = "markdown"
local s = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
_G.wolf_set_preview_text(src, 0, 0, 0, -1, { "one", "two" })
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, s)
_G.T = { src = src, s = s }
return { s = s, wins = #vim.api.nvim_tabpage_list_wins(0) }
LUA
cat > "$p/bd_again.lua" <<'LUA'
local src, s = _G.T.src, _G.T.s
local after = { valid = vim.api.nvim_buf_is_valid(s), loaded = vim.api.nvim_buf_is_loaded(s), wins = #vim.api.nvim_tabpage_list_wins(0), cur = vim.api.nvim_get_current_buf() }
local again = _G.wolf_ensure_preview_buf(src, vim.fn.getcwd() .. "/doc.md")
vim.cmd("vsplit")
vim.api.nvim_win_set_buf(0, again)
local b = again
local shown = { same = again == s, old_valid = vim.api.nvim_buf_is_valid(s), bt = vim.bo[b].buftype, bh = vim.bo[b].bufhidden, ma = vim.bo[b].modifiable, swf = vim.bo[b].swapfile, bl = vim.bo[b].buflisted, srcnr = vim.b[b].wolf_preview_source_bufnr, name = vim.fn.fnamemodify(vim.api.nvim_buf_get_name(b), ":t"), lines = vim.api.nvim_buf_get_lines(b, 0, -1, false) }
shown.held = _G.wolf_set_preview_text(src, 0, 0, 0, -1, { "one", "two" })
shown.written = vim.api.nvim_buf_get_lines(b, 0, -1, false)
return { after_bd = after, again = again, shown = shown }
LUA
nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/bd_setup.lua" --keys ':bd<CR>' --lua "$p/bd_again.lua"
```

It printed `{"wins":2,"s":3}` and `{"again":4,"shown":{"lines":[""],"swf":false,"srcnr":1,"written":["one","two"],"held":[4,2],"bt":"nofile","bl":false,"same":false,"name":"Preview: doc.md","old_valid":false,"bh":"hide","ma":false},"after_bd":{"cur":1,"loaded":false,"wins":1,"valid":true}}`: the typed `:bd` closed the scratch's window and left the scratch valid and unloaded, and the helper wiped it and made buffer 4, an unlisted `nofile` scratch that is `nomodifiable`, has no swap file and keeps the name, which held one empty line until the write.

## A unit's rendered text on the page

`units.js` reads each keyed unit's element, its lines and its rendered text as [A unit's rendered text](../specs/edit-in-place-page.md#a-units-rendered-text) defines it:

```sh
cat > "$p/units.js" <<'JS'
const key = document.querySelector('[data-wolf-key]').getAttribute('data-wolf-key');
const out = [];
const skip = (n) => {
  for (let p = n.parentElement; p; p = p.parentElement) { if (p.localName === 'math') return true; }
  return ['table', 'thead', 'tbody', 'tfoot', 'tr'].includes(n.parentElement.localName);
};
for (const el of document.querySelectorAll('[data-wolf-unit]')) {
  const [unit, k] = el.getAttribute('data-wolf-unit').split(' ');
  if (k !== key) continue;
  let text = '';
  if (el.localName === 'span') {
    const w = document.createTreeWalker(el.parentElement, NodeFilter.SHOW_ALL);
    w.currentNode = el;
    let n;
    while ((n = w.nextNode())) {
      if (n.nodeType === 1 && n.getAttribute('data-wolf-unit-end') === unit + ' ' + key) break;
      if (n.nodeType === 3 && !skip(n)) text += n.data;
    }
  } else {
    const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let n;
    while ((n = w.nextNode())) if (!skip(n)) text += n.data;
  }
  out.push([el.localName, unit, text]);
}
return out;
JS
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/preview-text/blocks.markdown --js-file "$p/units.js"
nix develop --command tools/webview-probe.sh --markdown crates/wolf-core/tests/testdata/preview-text/toml-front-matter.markdown --js-file "$p/units.js"
```

For `blocks.markdown` it printed:

```json
[
  ["pre", "1-5", "---\ntitle: Front\ntags: [a, b]\n---\n"],
  ["h1", "6-7", "Heading one"],
  ["p", "8-9", "click this link and more"],
  ["p", "10-11", "press x now"],
  ["p", "12-14", "soft\nbreak here"],
  ["p", "15-18", "hard\nbreak\ntwice"],
  ["p", "19-20", "quoted para"],
  ["span", "21-21", "item one"],
  ["span", "22-22", "item two"],
  ["span", "23-23", "nested"],
  ["span", "24-25", "\ntask item"],
  ["span", "26-26", "first"],
  ["span", "27-28", "second"],
  ["table", "29-33", "abcdf"],
  ["pre", "34-39", "fn main() {\n\n}\n"],
  ["p", "40-41", "Text with a note1 and & entity."],
  ["p", "42-43", "The footnote text."],
  ["p", "46-47", ""],
  ["p", "50-51", "an inline  comment"],
  ["p", "52-53", "Math  inline."],
  ["hr", "54-54", ""]
]
```

So `press <kbd>x</kbd> now` reads `press x now` on the page, an HTML comment and math leave their text nodes' spaces, and `<div>foxtrot</div>`, `<!-- comment -->` and the image's alt text are no unit's text.

For `toml-front-matter.markdown` it printed `[["pre","1-4","+++\ntitle = \"Front\"\n+++\n"],["p","5-5","Body."]]`.

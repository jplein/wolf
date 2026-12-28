//! Integration tests of the command lines entered from a window that shows its edit-in-place
//! page, against a real, hermetic Neovim. A `/` or `?` line holds the window, by
//! `specs/edit-in-place.md#the-landing-range`: each frame while it is open says `search` and not
//! `whole`, the first naming the range the line opened from in the view it had, and each after
//! naming the units of the match its search would land on where Neovim's own view shows them, with
//! Neovim's incremental match in the presented rows; no slice moves the window while it is open;
//! and the first refit after it ran lands back on the range it opened from or on the match with
//! the row the window drew it on. A `:` line shows the window whole from the change at which it
//! previews or moves the view beyond the active range, until it closes, by
//! `specs/edit-in-place.md#a-colon-line`, and otherwise Neovim's preview draws in the range's
//! rows, which reach the frame by `specs/edit-in-place.md#a-previews-rows`. No line from the page
//! sets `'incsearch'` or `'inccommand'`. `<CR>` moves the cursor to the match, after which the
//! buffer's own matches are sent only when what they are found from changed, by
//! `specs/edit-in-place.md#search-matches`.
//!
//! Every case writes the edit-in-place setting before it starts its core, so it holds
//! [`hold_setting`]'s lock for its whole run, and every read is of the case's own buffer, since
//! the first pane's window shows the startup buffer in place before the case's `:e`. A count that
//! must stay at zero, and a frame that must not change, is read after [`sync_settle`] for
//! [`NEGATIVE_SETTLE`].
//!
//! A command line is open while a case reads Neovim, and [`probe_values`] types a `:` line of its
//! own, so a case reads Neovim during the line through the autocommands [`watch_lines`] defines,
//! which record each change of the line and write the last once Neovim waits for a key, or
//! through a Neovim timer, and reads core through the snapshot. Every case runs in process alone:
//! what it asserts is what Neovim sends, holds and draws.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim from the repository root. P3 and P9 first set
//! [`DOC_TEXT`]'s lines with `--ex "$doc"`, after `doc='call setline(1, ["# Search", "", "alpha
//! one and alpha two", "", "The second unit holds alpha.", "", "alpha three", "", "beta nine",
//! "", "a/b and a?b stand here.", "", "alph bravo"])'`. P12 to P14 ran over a scratch directory
//! `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")` holding the scripts their commands name, each
//! given in full under "A search line shown whole" in `notes/edit-in-place-measurements-search.md`
//! but the `zl.lua` P14 gives itself. P15 to P20 ran over the same directory, with the scripts
//! their commands name that it does not give there given in full under "The scripts of a colon
//! line" in the same note.
//!
//! - P1: Wolf's runtime starts with `'incsearch'` on, `'inccommand'` `nosplit`, and `'hlsearch'`
//!   and `'wrapscan'` on (the matches IS5 waits for, IS13 for the defaults its settings are not,
//!   IS14's incremental search and IS26's preview). `nix develop --command
//!   tools/nvim-probe.sh --ui 40x8 --wolf --only '' --eval '[&incsearch, &inccommand,
//!   &hlsearch, &wrapscan]'` printed `[1,"nosplit",1,1]`.
//! - P2: `CmdlineChanged` fires for each typed character with `getcmdline()` the line so far, and
//!   for the outer line once a nested `<C-r>=` line closes ([`line_read`], IS24, IS29). `nix
//!   develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'let g:seen = []' --ex
//!   'autocmd CmdlineChanged * call add(g:seen, getcmdtype() .. getcmdline())' --keys
//!   '/a<C-r>=1<CR>b' --keys '<Esc>' --eval 'g:seen'` printed `["/a","=1","/a1","/a1b"]`.
//! - P3: with `'incsearch'` on, `line('.')` in `CmdlineChanged` reads the line of a match of the
//!   pattern by its third character, so the cursor of a `/` line that holds the window stands on
//!   the match's line while the pattern is typed (IS21). `nix develop --command
//!   tools/nvim-probe.sh --ui 80x24 --wolf --only '' --ex "$doc" --ex 'call cursor(3, 15)' --ex
//!   'let g:seen = []' --ex 'autocmd CmdlineChanged * call add(g:seen, getcmdline() .. ":" ..
//!   line(".") .. ":" .. col(".") .. ":" .. &incsearch)' --keys '/alp' --keys '<Esc>' --eval
//!   'g:seen'` printed
//!   `["a:3:15:1","al:3:15:1","alp:5:26:1"]`.
//! - P5: with Wolf's runtime, `:%s/zeta/X` typed and not run over a buffer whose `zeta` lies far
//!   below the window redraws the window's rows while either `'incsearch'` or `'inccommand'` is
//!   on, and redraws none while both are off (IS27). `for opts in 'set inccommand=nosplit
//!   incsearch' 'set inccommand= incsearch' 'set inccommand=nosplit noincsearch' 'set inccommand=
//!   noincsearch'; do nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only
//!   grid_line,win_viewport --ex 'call setline(1, map(range(1, 60), {i, v -> v == 51 ? "para 26
//!   zeta" : "para " .. v}))' --ex "$opts" --keys 5G --eval '"typed"' --keys ':%s/zeta/X' --eval
//!   '"esc"' --keys '<Esc>'; done` printed, after `"typed"`, rows 0 to 7 as lines 48 to 55 for
//!   each of the first three, row 3 reading `26 X` with `'inccommand'` on, and nothing for the
//!   last.
//! - P7: a Markdown window of Wolf's runtime holds no match of its own, so IS15 reads `[]` from
//!   `getmatches()` while its line is open unless something added one. `nix develop --command
//!   tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'edit doc.md' --ex 'call setline(1, ["#
//!   Search", "", "alpha one"])' --eval 'getmatches()'` printed `[]`.
//! - P8: Neovim drops the keys typed after a `<C-c>` closes a `/` or `?` line, those of a later
//!   `nvim_input` too, until a request such as an `nvim_eval` reaches it, so IS13 makes one
//!   through `list_buffers` before it reads the options. `nix develop --command
//!   tools/nvim-probe.sh --ex 'call setline(1, ["alpha", "beta"])' --keys '/alp<C-c>' --keys ':let
//!   g:a = 1<CR>' --eval 'len(getbufinfo({"buflisted": 1}))' --keys ':let g:b = 1<CR>' --eval
//!   '[get(g:, "a", 0), get(g:, "b", 0)]'` printed `1` and `[0,1]`, and so it did with
//!   `?alp<C-c>` for `/alp<C-c>`; with `/alp<Esc>` or `?alp<Esc>` for it, it printed `1` and
//!   `[1,1]`.
//! - P9: `/alp<CR>` typed twice from line 6 lands on line 7, column 1, both times, and leaves what
//!   the matches are found from as the first left it, so IS5's second search is followed by no
//!   send. `nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --ex "$doc" --ex
//!   'call cursor(6, 1)' --keys '/alp<CR>' --eval '[line("."), col("."), getreg("/"), v:hlsearch,
//!   &ignorecase, &smartcase, b:changedtick]' --ex 'call cursor(6, 1)' --keys '/alp<CR>' --eval
//!   '[line("."), col("."), getreg("/"), v:hlsearch, &ignorecase, &smartcase, b:changedtick]'`
//!   printed `[7,1,"alp",1,0,0,4]` twice.
//! - P11: under Wolf's runtime `IncSearch`, the highlight Neovim draws an incremental match in,
//!   and `Search`, the one `'hlsearch'` draws, have different backgrounds, so a run in the first
//!   tells the typed pattern's match from a highlight of the last search (IS15). `nix develop
//!   --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --eval
//!   "[synIDattr(synIDtrans(hlID('IncSearch')),'bg#'), synIDattr(synIDtrans(hlID('Search')),'bg#')]"`
//!   printed `["#fce094","#6b5300"]`.
//! - P12: a view set in `CmdlineEnter` of a `/` line does not stand: the first typed key puts back
//!   the view the line opened with, though its match lies inside the view set, so a `/` line's
//!   first frame names the view the window had, the active range's first line at its top (IS14).
//!   `nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua" --lua
//!   "$p/setview.lua" --keys '/' --eval '[line("w0"), line(".")]' --keys 'l' --eval '[line("w0"),
//!   line(".")]' --keys '<Esc>' --eval '[line("w0"), line("."), luaeval("table.concat(_G.ev, \"
//!   \")")]'` printed `[2,5]`, `[5,6]` and `[5,5,"enter:w0=2 changed:l:w0=5:.6"]`.
//! - P13: as a `/` line closes, Neovim puts the cursor and the view back where the line opened and
//!   fires `ModeChanged` before the line runs; after `<CR>` to a match `CursorMoved` follows in
//!   Neovim's own view, and after `<Esc>`, a search that finds nothing or one that lands on its
//!   own start no `CursorMoved` follows, but a `SafeState` does, `E486` included (IS16 to IS18,
//!   IS20). `nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua"
//!   --lua "$p/close.lua" --keys '/' --keys 'zeta' --ex 'lua _G.ev = {}' --keys '<CR>' --eval
//!   'luaeval("table.concat(_G.ev, \" \")")'` printed `SafeState:c:w0=28:.31,13 …
//!   CmdlineLeave(false):c:w0=28:.31,13 ModeChanged(c:n):n:w0=5:.5,1 CursorMoved:n:w0=28:.31,9
//!   WinScrolled:n:w0=28:.31,9 SafeState:n:…`, and with `<Esc>` for `<CR>`
//!   `CmdlineLeave(true):c:w0=28:.31,13 ModeChanged(c:n):n:w0=5:.5,1 SafeState:n:w0=5:.5,1`; the
//!   same with `--keys '/nomatch<CR>'`, `'/line 5<CR>'` and `'/line<Esc>'` printed no
//!   `CursorMoved` and a `SafeState:n` after `ModeChanged(c:n)`, the first with `v:errmsg`
//!   `E486: Pattern not found: nomatch`.
//! - P14: the cursor's row in Neovim's own view after a search is the row the match stood on in
//!   the window at the last typed key, forward and backward, and so for a backward search that
//!   wraps past the buffer's start (IS17, IS19, IS20). `for k in zeta word 'line 3'; do for d in /
//!   '?'; do nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain2.lua"
//!   --lua "$p/row2.lua" --keys "$d" --keys "$k" --keys '<CR>' --eval
//!   'luaeval("table.concat(_G.rows, \" | \")")'; done; done` printed, for each of the six, the
//!   same row at the last typed key and at `CursorMoved`: `/zeta` `top=29 line=31
//!   row=4`, `/word` row 2, `?word` row 4, `/line 3` row 2 at top 28 and `?line 3` row 2 at top 1.
//!   With `$p/zl.lua` writing [`zeta_text`]'s lines and recording at each `CmdlineChanged` the
//!   line, the cursor, `line("w0")` and `line("w$")`:
//!
//!   ```lua
//!   local lines = { "# Search", "" }
//!   for k = 1, 30 do
//!     lines[#lines + 1] = k == 25 and "para 25 zeta" or ("para " .. k)
//!     if k < 30 then lines[#lines + 1] = "" end
//!   end
//!   vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
//!   _G.at = {}
//!   vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function()
//!     _G.at[#_G.at + 1] = vim.fn.getcmdline() .. "=" .. vim.fn.line(".") .. ":" .. vim.fn.col(".") .. ":w0=" .. vim.fn.line("w0") .. ":w$=" .. vim.fn.line("w$")
//!   end })
//!   ```
//!
//!   `r='luaeval("table.concat(_G.at, \" \")")'; nix develop --command tools/nvim-probe.sh --ui
//!   80x24 --wolf --only '' --lua "$p/zl.lua" --ex 'call cursor(3, 1)' --ex 'call
//!   winrestview({"topline": 3})' --eval '[winheight(0), line("w0"), line(".")]' --keys '?' --keys
//!   'zeta' --eval "$r" --keys '<CR>' --eval '[line("w0"), line("."), col("."), winline(),
//!   v:errmsg]'` printed `[24,3,3]`, `"z=3:1:w0=3:w$=26 ze=3:1:w0=3:w$=26 zet=3:1:w0=3:w$=26
//!   zeta=51:13:w0=38:w$=61"` and `[38,51,9,14,""]`: `?zeta` from line 3 wraps to line 51 and
//!   draws it on window row 13, top line 38, and after `<CR>` the cursor stands on that row,
//!   `winline()` counting from 1.
//! - P15: Neovim previews a typed key of a `:` line with `'inccommand'` set, and moves the view
//!   for it with `'incsearch'` alone, before `CmdlineChanged` runs, but flushes the rows they draw
//!   only after it, so a frame the handler sends and flushes is published before them (IS30, and
//!   W35 of `edit_in_place_frames.rs`). `for opts in 'set inccommand=nosplit incsearch' 'set
//!   inccommand= incsearch'; do nix develop --command tools/nvim-probe.sh --ui 40x8 --only
//!   probe_changed,grid_line,win_viewport,flush --lua "$p/plain.lua" --ex "$opts" --lua
//!   "$p/order.lua" --eval '"typed"' --keys ':%s/' --keys 'z' --eval '"esc"' --keys '<Esc>';
//!   done` printed, at the `z`, with `'inccommand'` set `flush`, `probe_changed ["%s/z",5]`,
//!   `grid_line 2 0 5 "28"` to `grid_line 2 6 5 "34"` with row 3 `"31 zeta"`, and `flush`; with
//!   `'incsearch'` alone `flush`, `probe_changed ["%s/z",28]`, the same rows, `grid_line 2 3 8
//!   "z"`, `win_viewport [2,1000,27,35,30,9,40,23]` and `flush`.
//! - P16: `nvim_parse_cmd` reads a partial `:` line as its command's full name, abbreviated or
//!   not, with `range` the lines `%` and the Visual marks resolve to and none when no range is
//!   typed, and `args` empty until something follows the name (IS25 to IS28). `nix develop
//!   --command tools/nvim-probe.sh --lua "$p/parse.lua"` printed, among its lines, `"%s" =>
//!   substitute  range={ 1, 40 } count=nil bang=false args={} addr=line`, `"%s/" => substitute
//!   range={ 1, 40 } count=nil bang=false args={ "/" } addr=line`, `"s/a/b" => substitute
//!   range=nil count=nil bang=false args={ "/a/b" } addr=line`, `"'<,'>s/a" => substitute
//!   range={ 3, 12 } count=nil bang=false args={ "/a" } addr=line`, `"g/zeta/" => global
//!   range=nil count=nil bang=false args={ "/zeta/" } addr=line`, `"w" => write  range=nil
//!   count=nil bang=false args={} addr=line`, `"set list" => set  range=nil count=nil bang=false
//!   args={ "list" } addr=none`, `"10" =>   range={ 10 } count=nil bang=false args={} addr=line`
//!   and `"%d" => delete  range={ 1, 40 } count=40 bang=false args={} addr=line`.
//! - P17: a substitute on the cursor's line draws its preview with `'inccommand'` set, and its
//!   incremental match with `'incsearch'` alone, in the cursor's own row, and keeps the view
//!   (IS26). `for o in 'set inccommand=nosplit incsearch' 'set inccommand= incsearch'; do nix
//!   develop --command tools/nvim-probe.sh --ui 40x8 --only grid_line,win_viewport --lua
//!   "$p/plain.lua" --ex "$o" --eval '"typed"' --keys ':s/line/LINE' --eval '"esc"' --keys
//!   '<Esc>'; done` printed `grid_line 2 0 0 "LINE"` for the first, and `grid_line 2 0 0 "line"`
//!   and `win_viewport [2,1000,4,12,4,0,40,0]` for the second.
//! - P18: with Wolf's runtime, the row the cursor stands on in Neovim's own view after `:%s/a/b`
//!   and `<CR>` is the row the window shown whole drew the last changed line on (IS30). `nix
//!   develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only wolf_refit,grid_line --lua
//!   "$p/zeta.lua" --lua "$p/zetatable.lua" --keys 5G --eval '"go"' --keys ':%s/zeta/X' --eval
//!   '"cr"' --keys '<CR>' --eval '[line("."), line("w0")]'` drew `grid_line 2 13 0 "para 25 X"`
//!   while the line was open, then sent one `wolf_refit [1000,2,3,51,52,51,52,2,51,0,0,2,0,0,0,
//!   "",0,0,false,false,1,13]`, and printed `[51,51]`.
//! - P19: as a substitute that finds nothing closes by `<CR>`, Neovim puts the cursor and view
//!   back where the line opened, moves no cursor after and leaves `E486` (IS31). `for opts in 'set
//!   inccommand=nosplit incsearch' 'set inccommand= incsearch'; do nix develop --command
//!   tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua" --ex "$opts" --lua
//!   "$p/close2.lua" --keys ':' --keys '%s/nomatch/X' --ex 'lua _G.ev = {}' --keys '<CR>' --eval
//!   'luaeval("table.concat(_G.ev, \" \")")' --eval '[line("."), col("."), line("w0"),
//!   v:errmsg]'; done` printed for each `CmdlineLeave(false)`, then `ModeChanged(c:n):n:top=5:
//!   w0=5:.5,1 SafeState:n:top=5:w0=5:.5,1` with no `CursorMoved`, and `[5,1,5,"E486: Pattern
//!   not found: nomatch"]`.
//! - P20: a `:` line's preview text stands only while Neovim redraws: `CmdlineChanged` reads the
//!   buffer's own text, and a decoration provider's `on_win` the preview's, whose rows
//!   `nvim_win_text_height` measures (IS32, IS33). `nix develop --command tools/nvim-probe.sh --ui
//!   40x8 --wolf --only probe_seen,grid_line,flush,wolf_refit --lua "$p/wrap.lua" --lua
//!   "$p/table.lua" --lua "$p/seen.lua" --lua "$p/unholdc.lua" --ex "lua _G.want =
//!   'inccommand=nosplit incsearch'" --keys 5G --eval '"taller"' --keys ':s/end/' --keys 'X'
//!   --eval '"shorter"' --keys '<C-u>s/long //g' --eval '"esc"' --keys '<Esc>'` printed every
//!   `probe_seen ["changed",3,"para 3 long long long long long long long long end"]`, and after
//!   `"shorter"` `probe_seen ["on_win",2,"para 3 end"]`, with row 2 then drawn as `para 4`.
//! - P21: `SafeState` fires in Command-line mode only after the keys typed so far are used up,
//!   and not at all for a line those keys also close, so [`watch_lines`] writes a line's record
//!   once Neovim waits with the line open and never for a line typed with its `<CR>`. `nix
//!   develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'let g:seen = []' --ex
//!   'autocmd CmdlineChanged * call add(g:seen, getcmdtype() .. getcmdline())' --ex 'autocmd
//!   SafeState * call add(g:seen, mode())' --keys '/ze' --eval 'g:seen' --keys '<Esc>' --ex 'let
//!   g:seen = []' --keys ':mes<CR>' --eval 'g:seen'` printed `["n","n","/z","/ze","c","c"]` and
//!   `["n","n",":m",":me",":mes","n","n"]`.
//! - P22: an autocommand defined after another for the same event runs after it, so the
//!   `CmdlineChanged` record [`watch_lines`] defines after `init.lua`'s handler holds the counts
//!   of what that handler sent at the same change (IS15). `nix develop --command
//!   tools/nvim-probe.sh --ex 'augroup First | autocmd CmdlineChanged * let g:o = get(g:, "o", "")
//!   .. "1" | augroup END' --ex 'autocmd CmdlineChanged * let g:o = g:o .. "2"' --keys '/a' --eval
//!   'g:o'` printed `"12"`.
//!
//! | ID | Test |
//! | --- | --- |
//! | IS5 | [`return_moves_the_cursor_and_the_frame_to_the_match_and_sends_the_own_matches`] |
//! | IS13 | [`every_line_from_the_page_reads_the_users_options`] |
//! | IS14 | [`a_search_line_opens_on_the_range_it_opened_from`] |
//! | IS15 | [`a_typed_pattern_frames_the_units_of_its_match`] |
//! | IS16 | [`escape_lands_back_on_the_range_the_line_opened_from`] |
//! | IS17 | [`return_lands_on_the_matchs_unit_with_the_row_the_window_drew_it_on`] |
//! | IS18 | [`a_pattern_with_no_match_lands_back`] |
//! | IS19 | [`a_backward_search_frames_its_match_and_lands_with_its_row`] |
//! | IS20 | [`a_visual_search_lands_once_on_the_selections_range`] |
//! | IS21 | [`a_held_window_takes_no_slice_and_a_table_frames_its_match`] |
//! | IS22 | [`with_incsearch_off_a_search_line_changes_nothing`] |
//! | IS24 | [`a_nested_line_neither_ends_nor_starts_the_state`] |
//! | IS25 | [`a_colon_line_that_previews_nothing_never_turns`] |
//! | IS26 | [`a_substitute_on_the_cursors_line_previews_in_the_ranges_rows`] |
//! | IS27 | [`with_neither_option_a_colon_line_turns_nothing`] |
//! | IS28 | [`a_visual_substitute_turns_only_past_the_active_range`] |
//! | IS29 | [`a_turned_line_stays_whole_until_it_closes`] |
//! | IS30 | [`return_lands_a_substitute_on_its_last_changed_line_with_its_row`] |
//! | IS31 | [`a_substitute_with_no_match_lands_back`] |
//! | IS32 | [`a_preview_that_wraps_a_line_grows_the_frames_rows`] |
//! | IS33 | [`a_preview_that_unwraps_a_line_shrinks_the_frames_rows`] |

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{
    count_notifications, ctrl, ex_command, feed, flip, hold_setting, key, notification_count,
    pane_window, poll_layout, poll_synced, poll_until, probe_values, set_setting, start_panes,
    sync_settle, FlushWaiter, Panes, DEFAULT_COLS,
};
use wolf_core::markdown::presentation::{build, Presentation};
use wolf_core::{CoreApi, EditMode, InPlaceFrame, Key};

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file every case's start writes into its cwd.
const DOC: &str = "doc.md";

/// The file [`watch_lines`]' autocommands write into the case's cwd.
const LINE_FILE: &str = "line.txt";

/// IS5's and IS13's text: one-line plain paragraphs, each with a blank line after it but the
/// last, so its units are `1-2`, `3-4` and so on to `11-12`, then `13-13`. No line wraps at the
/// default width.
const DOC_TEXT: &str = "# Search\n\nalpha one and alpha two\n\nThe second unit holds alpha.\n\n\
                        alpha three\n\nbeta nine\n\na/b and a?b stand here.\n\nalph bravo\n";

/// The text of the heading every case's document opens with, which a body rendered from it holds.
const HEADING: &str = "Search";

/// Every `alp` of [`DOC_TEXT`], in buffer order, as `(line, start, end)`.
const ALPS: [(u32, u32, u32); 5] = [(3, 0, 3), (3, 14, 17), (5, 22, 25), (7, 0, 3), (13, 0, 3)];

/// How many paragraphs [`zeta_text`] writes.
const ZETA_PARAGRAPHS: u32 = 30;

/// The paragraph of [`zeta_text`] that holds the only `zeta`.
const ZETA_PARAGRAPH: u32 = 25;

/// The line of [`zeta_text`] that holds the only `zeta`, far below the default window's rows.
const ZETA_LINE: u32 = 2 * ZETA_PARAGRAPH + 1;

/// The unit of [`ZETA_LINE`] in [`zeta_text`].
const ZETA_UNIT: (u32, u32) = (ZETA_LINE, ZETA_LINE + 1);

/// The line most [`zeta_text`] cases put the cursor on before a line opens: `para 2`.
const OPEN_LINE: u32 = 5;

/// The unit of [`OPEN_LINE`] in [`zeta_text`].
const OPEN_UNIT: (u32, u32) = (OPEN_LINE, OPEN_LINE + 1);

/// The text of [`OPEN_LINE`].
const OPEN_TEXT: &str = "para 2";

/// What the cases type after `/` or `?` to reach the only match of [`zeta_text`].
const ZETA: &str = "zeta";

/// [`HEADING`], then [`ZETA_PARAGRAPHS`] one-line paragraphs, `para 1` on, each but the last with
/// a blank line after it, so paragraph `k` is line `2k + 1` and its unit `(2k + 1)-(2k + 2)`;
/// paragraph [`ZETA_PARAGRAPH`] alone holds [`ZETA`].
fn zeta_text() -> String {
    let paragraphs: Vec<String> = (1..=ZETA_PARAGRAPHS)
        .map(|k| {
            if k == ZETA_PARAGRAPH {
                format!("para {k} {ZETA}")
            } else {
                format!("para {k}")
            }
        })
        .collect();
    format!("# {HEADING}\n\n{}\n", paragraphs.join("\n\n"))
}

/// A started case: its core, its waiter, its cwd holding [`DOC`] and its first pane's window.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    cwd: PathBuf,
    win: i64,
}

/// Writes the setting `on`, starts a core from `start`, writes `text` into its cwd as [`DOC`]
/// and waits for the first pane's mode, which must be the setting's. The caller holds
/// [`hold_setting`]'s lock.
fn start_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>, text: &str) -> Case<C> {
    set_setting(on);
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(DOC), text).expect("failed to write doc.md");
    let pane = layout
        .active
        .expect("the starter returned only with an active first pane");
    let win = pane_window(&layout, pane);
    let layout = poll_layout(&core, &waiter, "the first pane to have a mode", |l| {
        l.pane(pane).and_then(|p| p.edit_mode).is_some()
    });
    let mode = layout.pane(pane).and_then(|p| p.edit_mode);
    let expected = if on {
        EditMode::InPlace
    } else {
        EditMode::Plain
    };
    assert_eq!(
        mode,
        Some(expected),
        "premise: the setting {on} gives the first pane {expected:?}"
    );
    Case {
        core,
        waiter,
        cwd,
        win,
    }
}

/// Edits [`DOC`] in window `win`, the current one, and waits for the window's frame of it, whose
/// body holds [`HEADING`]. Returns the buffer number.
fn open_framed<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64) -> i64 {
    ex_command(core, &format!("e {DOC}"));
    let b = poll_until(
        waiter,
        &format!("premise: window {win} to show {DOC}"),
        || {
            core.read_snapshot()
                .win_buffers
                .get(&win)
                .filter(|b| b.path.as_ref().is_some_and(|p| p.ends_with(DOC)))
                .map(|b| b.bufnr)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the window showed the document");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win}'s frame of buffer {b}, its body holding {HEADING:?}"),
        |c| {
            c.read_snapshot()
                .in_place_frame(win)
                .filter(|(frame, _)| frame.source_bufnr == b)
                .map(|(frame, body)| (frame.body_version, body.body.contains(HEADING)))
        },
        |read| read.is_some_and(|(_, heading)| heading),
    );
    b
}

/// Buffer `bufnr`'s published matches as `(line, start, end)` triples, `None` for none.
fn published<C: CoreApi>(core: &C, bufnr: i64) -> Option<Vec<(u32, u32, u32)>> {
    core.read_snapshot()
        .search_matches
        .get(&bufnr)
        .map(|m| m.ranges.iter().map(|r| (r.line, r.start, r.end)).collect())
}

/// Polls until buffer `bufnr`'s published matches are `want`, `step` naming the step.
fn wait_own<C: CoreApi>(case: &Case<C>, bufnr: i64, want: &[(u32, u32, u32)], step: &str) {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "buffer {bufnr}'s matches to be exactly {want:?} {step}; the last observation is the \
             matches as triples"
        ),
        |c| published(c, bufnr),
        |read| read.as_deref() == Some(want),
    );
}

/// Defines the autocommands that record, at each change of a `/` or `?` command line, or of a `:`
/// line that is not a `call` nor typing one, as [`probe_values`]' lines are, the line's type and
/// text, `line('.')`, `col('.')`, `&incsearch`, `&inccommand`, `getmatches()` as JSON, and the
/// counts of `wolf_refit` and `wolf_search_matches` since the last [`count_notifications`], `0`
/// before any, and that write the last record, one value a line, to the case's [`LINE_FILE`] once
/// Neovim waits for a key with the line open, at a `SafeState` in Command-line mode (premise P21).
///
/// A line Neovim closes before it waits writes nothing, so a `:lua` or `:set` line a case types
/// through [`ex_command`] costs no file write when it reaches Neovim in one input batch, and a
/// batch split mid-line writes only that part's record, which [`line_read`]'s text match skips.
/// A write at each change would put one behind every key of those lines, so that a file system
/// stalling any of them would hold each wait after them. The autocommand that ends a closed
/// line's record is defined first, and the one that records last, so no line typed here leaves a
/// record.
fn watch_lines<C: CoreApi>(case: &Case<C>) {
    ex_command(&case.core, "autocmd CmdlineLeave * unlet! g:wolf_test_line");
    ex_command(
        &case.core,
        &format!(
            "autocmd SafeState * if mode() ==# 'c' && exists('g:wolf_test_line') | \
             call writefile(g:wolf_test_line, '{}') | unlet g:wolf_test_line | endif",
            case.cwd.join(LINE_FILE).display()
        ),
    );
    ex_command(
        &case.core,
        "autocmd CmdlineChanged * if getcmdtype() =~# '[/?]' || (getcmdtype() ==# ':' && \
         getcmdline() !~# '^c\\%[all]$' && getcmdline() !~# '^call ') | \
         let g:wolf_test_line = [getcmdtype() .. getcmdline(), line('.'), col('.'), &incsearch, \
         &inccommand, json_encode(getmatches()), \
         luaeval(\"(_G.wolf_test_counts or {})['wolf_refit'] or 0\"), \
         luaeval(\"(_G.wolf_test_counts or {})['wolf_search_matches'] or 0\")] | endif",
    );
}

/// What [`watch_lines`] recorded at one change.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LineRead {
    /// The line's type and text, as `/alp`.
    line: String,
    /// `line('.')` and `col('.')`.
    cursor: (String, String),
    /// `&incsearch`.
    incsearch: String,
    /// `&inccommand`.
    inccommand: String,
    /// `getmatches()` as JSON.
    matches: String,
    /// The count of `wolf_refit` notifications.
    refits: String,
    /// The count of `wolf_search_matches` notifications.
    sends: String,
}

/// Removes the case's [`LINE_FILE`], so a read waits for a change after it.
fn forget_line<C: CoreApi>(case: &Case<C>) {
    let _ = std::fs::remove_file(case.cwd.join(LINE_FILE));
}

/// Polls the case's [`LINE_FILE`] until it holds what [`watch_lines`] recorded at the change that
/// made the line read `line`, and answers that record.
fn line_read<C: CoreApi>(case: &Case<C>, line: &str) -> LineRead {
    let path = case.cwd.join(LINE_FILE);
    let read = poll_until(
        &case.waiter,
        &format!(
            "the autocommands to write {} with the record of the change that made the command \
             line read {line:?}; the last observation is the file's lines",
            path.display()
        ),
        || {
            std::fs::read_to_string(&path)
                .map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
                .unwrap_or_default()
        },
        |lines| lines.len() == 8 && lines[0] == line,
    );
    LineRead {
        line: read[0].clone(),
        cursor: (read[1].clone(), read[2].clone()),
        incsearch: read[3].clone(),
        inccommand: read[4].clone(),
        matches: read[5].clone(),
        refits: read[6].clone(),
        sends: read[7].clone(),
    }
}

/// Window `win`'s presentation in `core`'s snapshot, focused. Panics when `build` answers none.
fn presented<C: CoreApi>(core: &C, win: i64) -> Presentation {
    let snap = core.read_snapshot();
    let json = build(&snap, win, true)
        .unwrap_or_else(|| panic!("build answered no presentation for window {win}"));
    serde_json::from_str(&json)
        .unwrap_or_else(|e| panic!("build's presentation does not parse: {e}\n{json}"))
}

/// Each line of `p`, its runs' text joined and trimmed at the end.
fn line_texts(p: &Presentation) -> Vec<String> {
    p.lines
        .iter()
        .map(|runs| {
            runs.iter()
                .map(|run| run.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// Window `win`'s frame of buffer `bufnr`, `None` without one.
fn buf_frame<C: CoreApi>(core: &C, win: i64, bufnr: i64) -> Option<InPlaceFrame> {
    core.read_snapshot()
        .in_place_frames
        .get(&win)
        .copied()
        .filter(|f| f.source_bufnr == bufnr)
}

/// Window `win`'s frame of buffer `bufnr` as its table lines, `None` without one.
fn frame_lines<C: CoreApi>(core: &C, win: i64, bufnr: i64) -> Option<(u32, u32)> {
    buf_frame(core, win, bufnr).map(|f| (f.table_first, f.table_last))
}

/// Polls until window `win`'s frame of buffer `bufnr` names the table lines `want`.
fn wait_frame_lines<C: CoreApi>(case: &Case<C>, bufnr: i64, want: (u32, u32), step: &str) {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {bufnr} to name the table lines {want:?} {step}; the \
             last observation is its table lines",
            case.win
        ),
        |c| frame_lines(c, case.win, bufnr),
        |lines| *lines == Some(want),
    );
}

/// Polls until the case window's frame of buffer `bufnr` satisfies `done`, `step` naming what it
/// waits for, and answers that frame.
fn wait_frame<C: CoreApi>(
    case: &Case<C>,
    bufnr: i64,
    step: &str,
    done: impl Fn(&InPlaceFrame) -> bool,
) -> InPlaceFrame {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {bufnr} {step}; the last observation is that frame",
            case.win
        ),
        |c| buf_frame(c, case.win, bufnr),
        |frame| frame.as_ref().is_some_and(&done),
    )
    .expect("poll_synced returned only once a frame satisfied the wait")
}

/// Polls until the case window's frame of buffer `bufnr` says the window is shown whole, `step`
/// naming what opened the line, and answers that frame.
fn wait_whole<C: CoreApi>(case: &Case<C>, bufnr: i64, step: &str) -> InPlaceFrame {
    wait_frame(
        case,
        bufnr,
        &format!("to say it is shown whole {step}"),
        |f| f.whole,
    )
}

/// Polls until the case window's frame of buffer `bufnr` says a `/` or `?` line holds the window,
/// `step` naming what opened the line, and answers that frame.
fn wait_search<C: CoreApi>(case: &Case<C>, bufnr: i64, step: &str) -> InPlaceFrame {
    wait_frame(
        case,
        bufnr,
        &format!("to say a search line holds the window {step}"),
        |f| f.search,
    )
}

/// Polls until the case window's frame of buffer `bufnr` carries a `land.seq` above `seq`, `step`
/// naming what closed the line, and answers that frame.
fn wait_landing<C: CoreApi>(case: &Case<C>, bufnr: i64, seq: u64, step: &str) -> InPlaceFrame {
    wait_frame(
        case,
        bufnr,
        &format!("to carry a land.seq above {seq} {step}"),
        |f| f.land.seq > seq,
    )
}

/// The backgrounds Neovim draws `IncSearch` and `Search` in, read through [`probe_values`].
/// Asserts premise P11, that the two differ and the first is a colour.
fn match_colours<C: CoreApi>(case: &Case<C>) -> (String, String) {
    let read = probe_values(
        &case.core,
        &[
            "synIDattr(synIDtrans(hlID('IncSearch')),'bg#')",
            "synIDattr(synIDtrans(hlID('Search')),'bg#')",
        ],
        &case.cwd.join("colours.txt"),
    );
    let (inc, search) = (read[0].to_lowercase(), read[1].to_lowercase());
    assert!(
        inc.starts_with('#') && inc != search,
        "premise P11: IncSearch's background is a colour other than Search's; IncSearch's reads \
         {inc:?} and Search's {search:?}"
    );
    (inc, search)
}

/// The index of the first line of `p` that holds a run whose text contains [`ZETA`] and whose
/// background is `colour`, or with no `colour` whose runs' text does, `None` for none.
fn zeta_row(p: &Presentation, colour: Option<&str>) -> Option<usize> {
    p.lines.iter().position(|runs| match colour {
        Some(colour) => runs.iter().any(|run| {
            run.text.contains(ZETA)
                && run
                    .bg
                    .as_deref()
                    .is_some_and(|bg| bg.eq_ignore_ascii_case(colour))
        }),
        None => runs
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>()
            .contains(ZETA),
    })
}

/// Polls until the case window's frame of buffer `bufnr` says a `/` or `?` line holds the window
/// and its presentation holds [`ZETA`] in a run of `colour`, or in a line's runs with no `colour`,
/// `step` naming what was typed. Answers that frame, that presentation and the index of the line.
fn wait_zeta<C: CoreApi>(
    case: &Case<C>,
    bufnr: i64,
    colour: Option<&str>,
    step: &str,
) -> (InPlaceFrame, Presentation, usize) {
    let background = colour.unwrap_or("any");
    let read = poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {bufnr} to say a search line holds the window and its \
             presentation to hold {ZETA:?} in a run of the background {background} {step}; the \
             last observation is the frame, and the presentation's lines with each run as (text, \
             background)",
            case.win
        ),
        |c| {
            let frame = buf_frame(c, case.win, bufnr)?;
            let snap = c.read_snapshot();
            let p: Presentation = serde_json::from_str(&build(&snap, case.win, true)?).ok()?;
            Some((frame, p))
        },
        |read| {
            read.as_ref()
                .is_some_and(|(frame, p)| frame.search && zeta_row(p, colour).is_some())
        },
    )
    .expect("poll_synced returned only once a presentation held the match");
    let (frame, p) = read;
    let row = zeta_row(&p, colour).expect("the poll returned only once a line held the match");
    (frame, p, row)
}

/// Starts a case on [`zeta_text`], defines [`watch_lines`]' autocommands, puts the cursor on
/// [`OPEN_LINE`] and waits for its pinned frame. Returns the case and the document's buffer.
fn start_zeta() -> (Case<wolf_core::WolfCore>, i64) {
    let case = start_case(true, start_panes, &zeta_text());
    let b = open_framed(&case.core, &case.waiter, case.win);
    watch_lines(&case);
    ex_command(&case.core, &format!("call cursor({OPEN_LINE}, 1)"));
    wait_frame(
        &case,
        b,
        &format!("to name {OPEN_UNIT:?} pinned, with the cursor on line {OPEN_LINE}"),
        |f| (f.table_first, f.table_last) == OPEN_UNIT && f.anchor == 0 && !f.whole,
    );
    (case, b)
}

/// The `:lua` line [`record_refits`] types. The first run wraps `vim.rpcnotify`, keeping the
/// original as `_G.wolf_test_refit_send`; every run empties `_G.wolf_test_refits`.
const RECORD_REFITS_LUA: &str = "lua if not _G.wolf_test_refit_send then \
     _G.wolf_test_refit_send = vim.rpcnotify; \
     vim.rpcnotify = function(chan, name, ...) \
     if name == 'wolf_refit' then local f = { ... }; \
     table.insert(_G.wolf_test_refits, f[4] .. '-' .. f[5] .. ' ' .. tostring(f[20]) .. ' ' .. \
     f[21] .. ' ' .. f[22] .. ' ' .. tostring(f[23])) end; \
     return _G.wolf_test_refit_send(chan, name, ...) end end; \
     _G.wolf_test_refits = {}";

/// Starts recording, in order, every `wolf_refit` Neovim sends from here on, each as
/// `"<table_first>-<table_last> <whole> <land.seq> <land.row> <search>"` with `-1` for no
/// `land.row`.
///
/// It types a `:lua` line through [`ex_command`], so the record starts after every key sent
/// before it, as [`count_notifications`]'s count does and on the same reliance on every emitter
/// looking `vim.rpcnotify` up when it sends. A second call empties the record.
/// [`recorded_refits`] reads it.
fn record_refits<C: CoreApi>(case: &Case<C>) {
    ex_command(&case.core, RECORD_REFITS_LUA);
}

/// The `wolf_refit` records since the last [`record_refits`], oldest first, read through a probe
/// file in the case's cwd, so after every key sent before it.
fn recorded_refits<C: CoreApi>(case: &Case<C>) -> Vec<String> {
    let read = probe_values(
        &case.core,
        &["luaeval(\"table.concat(_G.wolf_test_refits, ';')\")"],
        &case.cwd.join("refits.txt"),
    );
    read[0]
        .split(';')
        .filter(|record| !record.is_empty())
        .map(String::from)
        .collect()
}

/// IS5: from the blank line 6, `/alp<CR>` lands on line 7's `alp`, frames its unit and publishes
/// every `alp`; from line 6 again, `/alp<CR>` lands there again and frames that unit, and from its
/// `/` on Neovim sends one `wolf_search_matches` for each of the typed `a`, `al` and `alp`, and
/// none as `<CR>` closes the line, since what its own matches are then found from is what the
/// typed `alp`'s were (premise P9), a list far short of `init.lua`'s `MATCH_LIMIT`.
#[test]
fn return_moves_the_cursor_and_the_frame_to_the_match_and_sends_the_own_matches() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        win,
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    let probe = cwd.join("cursor.txt");

    ex_command(core, "call cursor(6, 1)");
    feed(core, "/alp<CR>");
    wait_own(&case, b, &ALPS, "after the first /alp<CR> from line 6");
    wait_frame_lines(&case, b, (7, 8), "after the first /alp<CR> from line 6");

    ex_command(core, "call cursor(6, 1)");
    wait_frame_lines(&case, b, (5, 6), "after the cursor's move back to line 6");
    count_notifications(core);
    feed(core, "/alp<CR>");
    let cursor = probe_values(core, &["line('.')", "col('.')"], &probe);
    assert_eq!(
        cursor,
        ["7", "1"],
        "/alp<CR> from line 6 must move the cursor to the first alp after it, line 7, column 1; \
         left is line('.') and col('.'). Line 3 means the search ran from another position than \
         where the line opened"
    );
    wait_frame_lines(&case, b, (7, 8), "after the second /alp<CR> from line 6");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let sends = notification_count(core, "wolf_search_matches", &cwd.join("count.txt"));
    assert_eq!(
        sends, 3,
        "from the second / on, Neovim must send one wolf_search_matches for each of the typed a, \
         al and alp, and none as <CR> closes the line, since the pattern, the case options and \
         the changedtick are then those of the typed alp's send (premise P9); left is how many it \
         sent. Four is a send as <CR> closes the line, and none is no typed list"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// Reads `&incsearch` through [`probe_values`], so after every key sent before it.
fn incsearch<C: CoreApi>(case: &Case<C>) -> String {
    probe_values(&case.core, &["&incsearch"], &case.cwd.join("incsearch.txt"))
        .pop()
        .expect("probe_values returns one value per expression")
}

/// IS13: under each of two settings of `'incsearch'` and `'inccommand'`, neither Wolf's default
/// (premise P1), the two read the user's values at the first change of a `/a`, a `?a` and a `:%`
/// line from the page and after its `<CR>`, `<Esc>` or `<C-c>`; a `:set noincsearch` typed from
/// the page stands through a `/` line; and a `/` line from a plain pane on the same core reads
/// `'incsearch'` on and sends no refit.
#[test]
fn every_line_from_the_page_reads_the_users_options() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    open_framed(core, waiter, win);
    watch_lines(&case);

    for (setting, values) in [
        ("set incsearch inccommand=split", ["1", "split"]),
        ("set noincsearch inccommand=", ["0", ""]),
    ] {
        ex_command(core, setting);
        for line in ["/a", "?a", ":%"] {
            for (close, name) in [
                (key(Key::Enter), "<CR>"),
                (key(Key::Esc), "<Esc>"),
                (ctrl(Key::Char('c')), "<C-c>"),
            ] {
                ex_command(core, "call cursor(6, 1)");
                forget_line(&case);
                feed(core, line);
                let during = line_read(&case, line);
                core.send_input(close);
                // Neovim drops keys typed after a <C-c> until a request reaches it (P8), and a
                // query takes its turn after the key, so the probe's keys run.
                let _ = core.list_buffers();
                let mut read = vec![during.incsearch, during.inccommand];
                read.extend(probe_values(
                    core,
                    &["&incsearch", "&inccommand"],
                    &case.cwd.join("options.txt"),
                ));
                let want = [values[0], values[1], values[0], values[1]];
                assert_eq!(
                    read, want,
                    "after :{setting}, 'incsearch' and 'inccommand' must read the user's values at \
                     the first change of {line} typed from line 6 of the page and once {name} \
                     closes the line; left is each at that change, then each after {name}. A 0 \
                     and an empty value at the change where the setting reads others are options \
                     held off for the line; Wolf's 1 and nosplit after {name} are a reset to the \
                     defaults"
                );
            }
        }
    }

    ex_command(core, "set incsearch inccommand=nosplit");
    ex_command(core, "set noincsearch");
    let set = incsearch(&case);
    forget_line(&case);
    feed(core, "/alp");
    line_read(&case, "/alp");
    feed(core, "<Esc>");
    let kept = incsearch(&case);
    assert_eq!(
        (set.as_str(), kept.as_str()),
        ("0", "0"),
        ":set noincsearch typed from the page must set the user's value, which a /alp line and \
         its <Esc> leave off; left is it after the :set and after the line. A 1 after the :set is \
         a value given back as the : line closed over the one the line set"
    );

    ex_command(core, "set incsearch");
    flip(core, "to plain");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win} to leave the snapshot's in_place after the flip"),
        |c| c.read_snapshot().in_place.contains_key(&win),
        |listed| !*listed,
    );
    count_notifications(core);
    forget_line(&case);
    feed(core, "/alp");
    let plain = line_read(&case, "/alp");
    feed(core, "<Esc>");
    assert_eq!(
        (plain.incsearch.as_str(), plain.refits.as_str()),
        ("1", "0"),
        "a /alp line from the window once its pane shows the plain grid must leave 'incsearch' on \
         and send no wolf_refit; left is 'incsearch' and the count of wolf_refit since before the \
         /, at the last change"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS14: on [`zeta_text`] with the cursor on line 5, `/` sends a frame that says a search line
/// holds the window and not that it is shown whole, naming the range the line opened from, `5-6`,
/// with anchor `0`, the view's top at line 5 and the range's 2 rows as its `rows` (premise P12);
/// its presentation holds the range's two lines, the first `para 2`.
#[test]
fn a_search_line_opens_on_the_range_it_opened_from() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);

    feed(core, "/");
    let frame = wait_search(&case, b, "after / from line 5");
    assert_eq!(
        (
            (frame.table_first, frame.table_last),
            frame.whole,
            i64::from(frame.anchor),
            frame.top_line,
            frame.rows,
        ),
        (OPEN_UNIT, false, 0, OPEN_LINE, 2),
        "the frame / sends from line 5 must name the range the line opened from, {OPEN_UNIT:?}, \
         not whole, with anchor 0, the view's top line {OPEN_LINE}, as the line opened, and the \
         range's 2 rows; left is its table lines, whole, anchor, top line and rows. The frame is \
         {frame:?}. A whole of true with the window's rows is the window shown whole"
    );

    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let texts = line_texts(&presented(core, win));
    assert_eq!(
        (texts.len(), texts.first().map(String::as_str)),
        (2, Some(OPEN_TEXT)),
        "the presentation of the frame / sends from line 5 must hold the range's 2 lines, the \
         first {OPEN_TEXT:?}, line {OPEN_LINE}, where the view stood as the line opened; left is \
         how many lines it holds and its first. Its lines are {texts:?}. More lines are the \
         window's rows shown whole; another first line a view off the range's first line"
    );
    feed(core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS15: on [`zeta_text`] with the cursor on line 5, `/zeta` sends a frame that names the match's
/// unit `51-52`, says a search line holds the window and not that it is shown whole, and counts
/// one act above the frame before the `/`, since its range's lines are not the last frame's; its
/// presentation holds a run of `zeta` in the background Neovim draws an incremental match in
/// (premise P11) on row `-anchor`, where the range's first row stands. At the change reading
/// `/zeta` Neovim has sent one `wolf_search_matches` for each of `/z`, `/ze`, `/zet` and `/zeta`,
/// of the typed pattern's matches, that change's included (premise P22), and holds no match in
/// the window (premise P7).
#[test]
fn a_typed_pattern_frames_the_units_of_its_match() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (inc, search) = match_colours(&case);
    let before = buf_frame(&case.core, case.win, b).expect("start_zeta waited for the frame");
    count_notifications(&case.core);
    forget_line(&case);

    feed(&case.core, &format!("/{ZETA}"));
    let (frame, p, row) = wait_zeta(&case, b, Some(&inc), "after /zeta from line 5");
    assert_eq!(
        (
            (frame.table_first, frame.table_last),
            frame.whole,
            frame.act,
            i64::try_from(row).ok(),
        ),
        (
            ZETA_UNIT,
            false,
            before.act + 1,
            Some(-i64::from(frame.anchor))
        ),
        "while /zeta is open the frame must name the match's unit {ZETA_UNIT:?}, not whole, with \
         one act above the {} of the frame before the /, and its presentation must hold the \
         match in IncSearch's background on row -anchor, the range's first; left is the frame's \
         table lines, whole and act and the match's row. The frame is {frame:?}, and the \
         presentation's lines are {:?}; Search's background is {search}",
        before.act,
        line_texts(&p)
    );
    let read = line_read(&case, &format!("/{ZETA}"));
    assert_eq!(
        (read.sends.as_str(), read.matches.as_str()),
        ("4", "[]"),
        "at the change reading /zeta Neovim must have sent one wolf_search_matches for each of \
         /z, /ze, /zet and /zeta, and hold no match in the window; left is the count of \
         wolf_search_matches since before the /, and getmatches() as JSON. A match is one Wolf \
         added (premise P7)"
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The `land.seq` a [`recorded_refits`] record carries, `None` when it holds none.
fn record_land_seq(record: &str) -> Option<u64> {
    record.split(' ').nth(2)?.parse().ok()
}

/// Whether a [`recorded_refits`] record says a search line holds the window and not that it is
/// shown whole.
fn record_held(record: &str) -> bool {
    let fields: Vec<&str> = record.split(' ').collect();
    fields.len() == 5 && fields[1] == "false" && fields[4] == "true"
}

/// IS16: on [`zeta_text`] with the cursor on line 5, every `wolf_refit` Neovim sends from before
/// the `/` of `/zeta` to after its `<Esc>` but the last says a search line holds the window and
/// not that it is shown whole, one of them naming the match's unit `51-52`; the last is the
/// landing, back on `5-6` pinned at line 5, its `land.seq` one above the frame's before the `/`
/// and its `land.row` none, with no search line holding the window (premise P13).
#[test]
fn escape_lands_back_on_the_range_the_line_opened_from() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let seq = buf_frame(&case.core, case.win, b)
        .expect("start_zeta waited for the frame")
        .land
        .seq;
    record_refits(&case);
    forget_line(&case);
    feed(&case.core, &format!("/{ZETA}"));
    line_read(&case, &format!("/{ZETA}"));

    feed(&case.core, "<Esc>");
    let landed = wait_landing(&case, b, seq, "after /zeta<Esc>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            i64::from(landed.anchor),
            landed.top_line,
            landed.search,
            landed.land.seq,
            landed.land.row,
        ),
        (OPEN_UNIT, 0, OPEN_LINE, false, seq + 1, None),
        "after /zeta<Esc> from line 5 the frame must name {OPEN_UNIT:?} pinned, anchor 0 at top \
         line {OPEN_LINE}, with no search line holding the window, a land.seq one above the {seq} \
         of the frame before the / and no land.row, which says back; left is its table lines, \
         anchor, top line, search, land.seq and land.row. The frame is {landed:?}. A row is a \
         landing that took the cursor for moved"
    );
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = recorded_refits(&case);
    let landing = format!("{}-{} false {} -1 false", OPEN_UNIT.0, OPEN_UNIT.1, seq + 1);
    let zeta = format!("{}-{} ", ZETA_UNIT.0, ZETA_UNIT.1);
    let held = refits
        .split_last()
        .map(|(_, held)| held)
        .unwrap_or_default();
    assert!(
        refits.last() == Some(&landing)
            && held.iter().all(|r| record_held(r))
            && held.iter().any(|r| r.starts_with(&zeta)),
        "from before the / of /zeta to after its <Esc>, every wolf_refit but the last must say \
         whole false and search true, one of them naming {ZETA_UNIT:?}, and the last must be the \
         landing, {landing:?}; the records, each table lines, whole, land.seq, land.row and \
         search, are {refits:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS17: on [`zeta_text`] with the cursor on line 5, `/zeta` sends a frame of the match's unit
/// `51-52` whose anchor `a` is below `0`, the view's top line less 51, as Neovim's own view puts
/// line 51 below the window's first row; `<CR>` lands on `51-52` pinned at line 51 with no search
/// line and `land.row` `-a`, the row the window drew the match on (premise P14); the cursor stands
/// on line 51; and no `wolf_refit` Neovim sends from the first of `51-52` on names `5-6`, the
/// range the line opened from.
#[test]
fn return_lands_on_the_matchs_unit_with_the_row_the_window_drew_it_on() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    record_refits(&case);
    feed(&case.core, &format!("/{ZETA}"));
    let held = wait_frame(
        &case,
        b,
        &format!("to name {ZETA_UNIT:?} with a search line holding the window after /zeta"),
        |f| f.search && (f.table_first, f.table_last) == ZETA_UNIT,
    );
    let a = i64::from(held.anchor);
    assert!(
        a < 0 && a == i64::from(held.top_line) - i64::from(ZETA_LINE),
        "the frame of {ZETA_UNIT:?} that /zeta sends from line 5 must have an anchor below 0, the \
         view's top line {} less {ZETA_LINE}; its anchor is {a}. The frame is {held:?}",
        held.top_line
    );

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, held.land.seq, "after /zeta<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            i64::from(landed.anchor),
            landed.top_line,
            landed.whole,
            landed.search,
            landed.land.row,
        ),
        (
            ZETA_UNIT,
            0,
            ZETA_LINE,
            false,
            false,
            u32::try_from(-a).ok()
        ),
        "the frame that lands /zeta<CR> from line 5 must name the match's unit {ZETA_UNIT:?} \
         pinned, anchor 0 at top line {ZETA_LINE}, with neither whole nor search set and land.row \
         {}, the row -anchor the window drew the match on; left is its table lines, anchor, top \
         line, whole, search and land.row. The frame is {landed:?}. No row is a landing taken for \
         back; row 0 a row read after the pin",
        -a
    );
    let cursor = probe_values(&case.core, &["line('.')"], &case.cwd.join("cursor.txt"));
    assert_eq!(
        cursor,
        [ZETA_LINE.to_string()],
        "/zeta<CR> must leave the cursor on the match's line {ZETA_LINE}; left is line('.')"
    );
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = recorded_refits(&case);
    let zeta = format!("{}-{} ", ZETA_UNIT.0, ZETA_UNIT.1);
    let opened = format!("{}-{} ", OPEN_UNIT.0, OPEN_UNIT.1);
    let first = refits.iter().position(|r| r.starts_with(&zeta));
    assert!(
        first.is_some_and(|k| !refits[k..].iter().any(|r| r.starts_with(&opened))),
        "from the first wolf_refit of {ZETA_UNIT:?} on, none must name {OPEN_UNIT:?}, the range \
         /zeta opened from; the first of {ZETA_UNIT:?} is record {first:?} of {refits:?}, each \
         table lines, whole, land.seq, land.row and search. A record of {OPEN_UNIT:?} after it is \
         a frame between the <CR> and the landing"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS18: on [`zeta_text`] with the cursor on line 5, `/nomatchword`, which finds nothing, sends a
/// frame that says a search line holds the window, naming `5-6`, where the cursor stood as the
/// line opened; its `<CR>` lands back: its landing frame names `5-6` at line 5 with no `land.row`
/// and no search line, and the cursor stays on line 5 (premise P13).
#[test]
fn a_pattern_with_no_match_lands_back() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    forget_line(&case);
    feed(&case.core, "/nomatchword");
    wait_search(&case, b, "after /nomatchword from line 5");
    line_read(&case, "/nomatchword");
    let held = settled_frame(&case, b, "while /nomatchword is open");
    assert_eq!(
        ((held.table_first, held.table_last), held.whole, held.search),
        (OPEN_UNIT, false, true),
        "while /nomatchword, which finds nothing, is open from line 5, the frame must name \
         {OPEN_UNIT:?}, the range the line opened from, not whole, with a search line holding the \
         window; left is its table lines, whole and search. The frame is {held:?}"
    );

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, held.land.seq, "after /nomatchword<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.top_line,
            landed.whole,
            landed.search,
            landed.land.row,
        ),
        (OPEN_UNIT, OPEN_LINE, false, false, None),
        "the frame that lands /nomatchword<CR> from line 5, which finds nothing, must name \
         {OPEN_UNIT:?} at top line {OPEN_LINE}, with neither whole nor search set and no \
         land.row, which says back; left is its table lines, top line, whole, search and \
         land.row. The frame is {landed:?}"
    );
    let cursor = probe_values(&case.core, &["line('.')"], &case.cwd.join("cursor.txt"));
    assert_eq!(
        cursor,
        [OPEN_LINE.to_string()],
        "/nomatchword<CR> must leave the cursor on line {OPEN_LINE}; left is line('.')"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS19: on [`zeta_text`] with the cursor on line 3, `?` sends a frame that says a search line
/// holds the window, naming `3-4`, the range the line opened from; `?zeta`, a backward search that
/// wraps past the buffer's start to line 51, sends a frame of the match's unit `51-52` whose anchor
/// `a` is below `0`, the view's top line less 51, as Neovim's own view puts line 51 below the
/// window's first row; and `<CR>` lands on `51-52` with no search line and `land.row` `-a`, the
/// row the window drew the match on (premise P14).
#[test]
fn a_backward_search_frames_its_match_and_lands_with_its_row() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let above = (3, 4);
    ex_command(&case.core, &format!("call cursor({}, 1)", above.0));
    wait_frame(
        &case,
        b,
        &format!(
            "to name {above:?}, neither held nor whole, with the cursor on line {}",
            above.0
        ),
        |f| (f.table_first, f.table_last) == above && !f.search && !f.whole,
    );

    feed(&case.core, "?");
    let opened = wait_search(&case, b, "after ? from line 3");
    assert_eq!(
        ((opened.table_first, opened.table_last), opened.whole),
        (above, false),
        "the frame ? sends from line {} must name the range the line opened from, {above:?}, not \
         whole; left is its table lines and whole. The frame is {opened:?}",
        above.0
    );

    feed(&case.core, ZETA);
    let held = wait_frame(
        &case,
        b,
        &format!("to name {ZETA_UNIT:?} with a search line holding the window after ?zeta"),
        |f| f.search && (f.table_first, f.table_last) == ZETA_UNIT,
    );
    let a = i64::from(held.anchor);
    assert!(
        a < 0 && a == i64::from(held.top_line) - i64::from(ZETA_LINE),
        "the frame of {ZETA_UNIT:?} that ?zeta sends from line {} must have an anchor below 0, the \
         view's top line {} less {ZETA_LINE}; its anchor is {a}. The frame is {held:?}",
        above.0,
        held.top_line
    );

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, held.land.seq, "after ?zeta<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.whole,
            landed.search,
            landed.land.row,
        ),
        (ZETA_UNIT, false, false, u32::try_from(-a).ok()),
        "the frame that lands ?zeta<CR> from line {} must name the match's unit {ZETA_UNIT:?}, \
         with neither whole nor search set and land.row {}, the row -anchor the window drew the \
         match on; left is its table lines, whole, search and land.row. The frame is {landed:?}",
        above.0,
        -a
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS20: on [`zeta_text`] with the cursor on line 5, `v/zeta` sends a frame that says a search
/// line holds the window, naming the selection's range to the match, `5-52`, whose presentation
/// holds `zeta`'s line on a row `r`; `<CR>` lands once, on `5-52` with no search line and
/// `land.row` `r` (premise P14); and no `wolf_refit` Neovim sends between the first of `5-52` and
/// the landing names `5-6`, the range the line opened from.
#[test]
fn a_visual_search_lands_once_on_the_selections_range() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let seq = buf_frame(&case.core, case.win, b)
        .expect("start_zeta waited for the frame")
        .land
        .seq;
    record_refits(&case);
    feed(&case.core, &format!("v/{ZETA}"));
    // The selection's highlight covers the match and splits its runs; only its line holds zeta.
    let (held, _, row) = wait_zeta(&case, b, None, "after v/zeta from line 5");
    let range = (OPEN_LINE, ZETA_UNIT.1);
    assert_eq!(
        (held.table_first, held.table_last),
        range,
        "the frame whose presentation holds zeta while v/zeta is open from line 5 must name the \
         selection's range {range:?}; left is its table lines. The frame is {held:?}"
    );

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, seq, "after v/zeta<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.whole,
            landed.search,
            landed.land.row,
        ),
        (range, false, false, u32::try_from(row).ok()),
        "the frame that lands v/zeta<CR> from line 5 must name the selection's range {range:?}, \
         with neither whole nor search set and land.row {row}, the row the presentation drew the \
         match on while the line was open; left is its table lines, whole, search and land.row. \
         The frame is {landed:?}"
    );
    // A : line typed in Visual mode runs on the selection's lines, so the record is read after the
    // <Esc>, whose collapse of the selection sends a refit of its own.
    feed(&case.core, "<Esc>");
    wait_frame(&case, b, "to name the match's unit after the <Esc>", |f| {
        (f.table_first, f.table_last) == ZETA_UNIT
    });
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = recorded_refits(&case);
    let selection = format!("{}-{} ", range.0, range.1);
    let opened = format!("{}-{} ", OPEN_UNIT.0, OPEN_UNIT.1);
    let first = refits.iter().position(|r| r.starts_with(&selection));
    let landing = refits
        .iter()
        .position(|r| record_land_seq(r).is_some_and(|s| s > seq));
    let landing_record = format!("{}-{} false {} {row} false", range.0, range.1, seq + 1);
    let between = first
        .zip(landing)
        .filter(|(f, l)| f < l)
        .map(|(f, l)| refits[f..l].iter().any(|r| r.starts_with(&opened)));
    assert!(
        between == Some(false)
            && landing.is_some_and(|l| refits[l] == landing_record)
            && refits.iter().all(|r| record_land_seq(r) <= Some(seq + 1)),
        "from before v/zeta<CR><Esc>, the first wolf_refit of {range:?} must come before the \
         landing, {landing_record:?}, with none between them naming {OPEN_UNIT:?}, and no record \
         may carry a land.seq above {}; the first of {range:?} is record {first:?}, the first \
         with a land.seq above {seq} record {landing:?}, of {refits:?}, each table lines, whole, \
         land.seq, land.row and search",
        seq + 1
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The file IS21's timer writes into the case's cwd.
const TIMER_FILE: &str = "timer.txt";

/// IS21: on [`zeta_text`] with the cursor on line 5, while `/zeta` holds the window, a Neovim
/// timer calls `wolf_show_slice` for the cursor's unit, which leaves the window's top line, and
/// `wolf_set_unit_table` with the buffer's own units, which sends one `wolf_refit`, a frame of the
/// match's unit `51-52` that says a search line holds the window and not that it is shown whole.
#[test]
fn a_held_window_takes_no_slice_and_a_table_frames_its_match() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    count_notifications(&case.core);
    record_refits(&case);
    let path = case.cwd.join(TIMER_FILE);
    let _ = std::fs::remove_file(&path);
    // Runs while the line is open, where a typed : line would close it; writes topline, the refit
    // count, topline after the slice, the count after the table, the cursor's line, the last refit.
    ex_command(
        &case.core,
        &format!(
            "lua local t; t = vim.fn.timer_start(20, function() \
             if vim.fn.mode() ~= 'c' or vim.fn.getcmdline() ~= '{ZETA}' then return end; \
             vim.fn.timer_stop(t); \
             local win, buf = vim.api.nvim_get_current_win(), vim.api.nvim_get_current_buf(); \
             local count = function() return (_G.wolf_test_counts or {{}})['wolf_refit'] or 0 end; \
             local line = vim.fn.line('.'); \
             local top, refits = vim.fn.winsaveview().topline, count(); \
             local u = wolf_units_at(buf, line)[1]; \
             wolf_show_slice(win, u.tick, u.table_first, u.table_last, 0, 0, 0); \
             local sliced = vim.fn.winsaveview().topline; \
             local units = {{ {{1, 2}} }}; \
             for k = 1, {ZETA_PARAGRAPHS} do local f = 2 * k + 1; \
             units[#units + 1] = {{ f, k < {ZETA_PARAGRAPHS} and f + 1 or f }} end; \
             wolf_set_unit_table(buf, vim.b[buf].changedtick, units); \
             local rec = _G.wolf_test_refits or {{}}; \
             vim.fn.writefile({{ tostring(top), tostring(refits), tostring(sliced), \
             tostring(count()), tostring(line), tostring(rec[#rec]) }}, '{}') end, \
             {{ ['repeat'] = -1 }})",
            path.display()
        ),
    );

    feed(&case.core, &format!("/{ZETA}"));
    wait_search(&case, b, "after /zeta from line 5");
    let read = poll_until(
        &case.waiter,
        &format!(
            "the timer to write {} while /zeta is open; the last observation is the file's lines",
            path.display()
        ),
        || {
            std::fs::read_to_string(&path)
                .map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
                .unwrap_or_default()
        },
        |lines| lines.len() == 6,
    );
    assert_eq!(
        read[4],
        ZETA_LINE.to_string(),
        "premise P3: while /zeta is open the cursor stands on the match's line {ZETA_LINE}, so the \
         slice names the active range the cursor gives; left is line('.') in the timer"
    );
    let sent = read[3]
        .parse::<u64>()
        .ok()
        .zip(read[1].parse::<u64>().ok())
        .and_then(|(after, before)| after.checked_sub(before));
    let fields: Vec<&str> = read[5].split(' ').collect();
    let zeta = format!("{}-{}", ZETA_UNIT.0, ZETA_UNIT.1);
    assert_eq!(
        (
            &read[2],
            sent,
            fields.first().copied(),
            fields.get(1),
            fields.get(4)
        ),
        (
            &read[0],
            Some(1),
            Some(zeta.as_str()),
            Some(&"false"),
            Some(&"true")
        ),
        "while /zeta is open, wolf_show_slice for the cursor's unit must leave the window's top \
         line {}, and wolf_set_unit_table must send one wolf_refit, of {ZETA_UNIT:?} with whole \
         false and search true; left is the top line after the slice, the refits the table sent \
         and the last record's table lines, whole and search. The last record is {:?}, each table \
         lines, whole, land.seq, land.row and search",
        read[0],
        read[5]
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS22: on [`zeta_text`] with the cursor on line 5 and `'incsearch'` off, `/zeta` sends no
/// `wolf_refit` and no frame that says whole or that a search line holds the window, and `<CR>`
/// retargets onto the match's unit with the `land.seq` of the frame before the `/`.
#[test]
fn with_incsearch_off_a_search_line_changes_nothing() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    ex_command(&case.core, "set noincsearch");
    let before = buf_frame(&case.core, case.win, b).expect("start_zeta waited for the frame");
    count_notifications(&case.core);
    forget_line(&case);

    feed(&case.core, &format!("/{ZETA}"));
    let read = line_read(&case, &format!("/{ZETA}"));
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let typed = buf_frame(&case.core, case.win, b);
    assert_eq!(
        (read.refits.as_str(), typed.map(|f| (f.whole, f.search))),
        ("0", Some((false, false))),
        "with 'incsearch' off, /zeta from the page must send no wolf_refit and leave the frame \
         neither whole nor held by a search line; left is the count of wolf_refit at the change \
         reading /zeta and the frame's whole and search after a settle. The frame is {typed:?}"
    );

    feed(&case.core, "<CR>");
    wait_frame_lines(&case, b, ZETA_UNIT, "after /zeta<CR> with 'incsearch' off");
    let landed = buf_frame(&case.core, case.win, b);
    assert_eq!(
        landed.map(|f| (f.whole, f.land.seq)),
        Some((false, before.land.seq)),
        "with 'incsearch' off, /zeta<CR> must retarget onto {ZETA_UNIT:?} with the land.seq of the \
         frame before the /, {}, since no search line held the window; left is the frame's whole \
         and land.seq. The frame is {landed:?}",
        before.land.seq
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS24: on [`zeta_text`] with the cursor on line 5, a `/a` line into which `<C-r>=1<CR>` inserts
/// still holds the window once the nested `=` line closes: after the change reading `/a1b`
/// (premise P2) its frame says a search line holds the window, with the `land.seq` of the frame
/// before the `/`; and of the `wolf_refit` Neovim sends from before the `/` to after its `<Esc>`,
/// one carries a `land.seq` above that one, the last, back on `5-6` with no `land.row`.
#[test]
fn a_nested_line_neither_ends_nor_starts_the_state() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let seq = buf_frame(&case.core, case.win, b)
        .expect("start_zeta waited for the frame")
        .land
        .seq;
    record_refits(&case);
    forget_line(&case);

    feed(&case.core, "/a");
    wait_search(&case, b, "after /a from line 5");
    case.core.send_input(ctrl(Key::Char('r')));
    feed(&case.core, "=1<CR>b");
    line_read(&case, "/a1b");
    let during = settled_frame(&case, b, "once the line reads /a1b");
    assert_eq!(
        (during.search, during.land.seq),
        (true, seq),
        "a /a line into which <C-r>=1<CR> inserts must still hold the window once the nested = \
         line closes, with the land.seq {seq} of the frame before the /; left is the frame's \
         search and land.seq after the change reading /a1b. The frame is {during:?}. A search \
         of false or a land.seq above {seq} is the nested close landing the outer line"
    );

    feed(&case.core, "<Esc>");
    wait_landing(&case, b, seq, "after /a1b<Esc>");
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = recorded_refits(&case);
    let landing = format!("{}-{} false {} -1 false", OPEN_UNIT.0, OPEN_UNIT.1, seq + 1);
    let landed: Vec<&String> = refits
        .iter()
        .filter(|r| record_land_seq(r).is_some_and(|s| s > seq))
        .collect();
    assert!(
        landed == [&landing] && refits.last() == Some(&landing),
        "of the wolf_refit Neovim sends from before the / of /a1b to after its <Esc>, one must \
         carry a land.seq above {seq}, the last, the landing {landing:?}; those above it are \
         {landed:?}, of {refits:?}, each table lines, whole, land.seq, land.row and search"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The case window's frame of buffer `bufnr` after a [`sync_settle`] for [`NEGATIVE_SETTLE`],
/// `step` naming what came before. Panics when it has none.
fn settled_frame<C: CoreApi>(case: &Case<C>, bufnr: i64, step: &str) -> InPlaceFrame {
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    buf_frame(&case.core, case.win, bufnr).unwrap_or_else(|| {
        panic!(
            "window {}'s frame of buffer {bufnr} must stand {step}",
            case.win
        )
    })
}

/// Polls until the case window's frame of buffer `bufnr` and the presentation built from the same
/// snapshot satisfy `done`, `step` naming what it waits for, and answers both.
fn wait_presented<C: CoreApi>(
    case: &Case<C>,
    bufnr: i64,
    step: &str,
    done: impl Fn(&InPlaceFrame, &Presentation) -> bool,
) -> (InPlaceFrame, Presentation) {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {bufnr} {step}; the last observation is that frame and \
             the presentation built with it",
            case.win
        ),
        |c| {
            let snap = c.read_snapshot();
            let frame = snap
                .in_place_frames
                .get(&case.win)
                .copied()
                .filter(|f| f.source_bufnr == bufnr)?;
            let p: Presentation = serde_json::from_str(&build(&snap, case.win, true)?).ok()?;
            Some((frame, p))
        },
        |read| read.as_ref().is_some_and(|(frame, p)| done(frame, p)),
    )
    .expect("poll_synced returned only once a frame satisfied the wait")
}

/// Window `win`'s grid columns in `core`'s snapshot. Panics when it has no grid.
fn grid_cols<C: CoreApi>(core: &C, win: i64) -> usize {
    let snap = core.read_snapshot();
    snap.grid_for_win(win)
        .and_then(|id| snap.grid(id))
        .unwrap_or_else(|| panic!("premise: window {win} has a grid in the snapshot"))
        .cols
}

/// IS25: on [`zeta_text`] with the cursor on line 5, each of `:w`, `:set list`, `:10` and `:%d`,
/// none of which Neovim previews or follows with the view (premise P16), leaves the frame not
/// whole at its last change and after its `<Esc>`, with the `land.seq` of the frame before the
/// first: a line shown whole ends only by a landing, so no frame said whole at any key.
#[test]
fn a_colon_line_that_previews_nothing_never_turns() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let seq = buf_frame(&case.core, case.win, b)
        .expect("start_zeta waited for the frame")
        .land
        .seq;

    for line in [":w", ":set list", ":10", ":%d"] {
        forget_line(&case);
        feed(&case.core, line);
        line_read(&case, line);
        let typed = settled_frame(&case, b, &format!("while {line} is typed"));
        assert!(
            !typed.whole,
            "while {line} is typed from line {OPEN_LINE}, a command Neovim neither previews nor \
             follows with the view, the frame must not say whole; it is {typed:?}"
        );
        feed(&case.core, "<Esc>");
        let closed = settled_frame(&case, b, &format!("after {line}<Esc>"));
        assert_eq!(
            (closed.whole, closed.land.seq),
            (false, seq),
            "after {line}<Esc> the frame must not say whole and must carry the land.seq of the \
             frame before the first line, {seq}; left is its whole and land.seq. A land.seq above \
             {seq} is a line shown whole at some key and landed. The frame is {closed:?}"
        );
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS26: on [`zeta_text`] with the cursor on line 5, `:s/para/PARA`, a substitute on the cursor's
/// line, leaves the frame not whole on `5-6`, and the presentation's lines are the range's rows
/// as Neovim's preview draws them, `PARA 2` and a blank (premises P1 and P17); after `<Esc>` the
/// lines read `para 2` again and the `land.seq` is the one before.
#[test]
fn a_substitute_on_the_cursors_line_previews_in_the_ranges_rows() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (core, win) = (&case.core, case.win);
    let seq = buf_frame(core, win, b)
        .expect("start_zeta waited for the frame")
        .land
        .seq;

    forget_line(&case);
    feed(core, ":s/para/PARA");
    line_read(&case, ":s/para/PARA");
    let typed = settled_frame(&case, b, "while :s/para/PARA is typed");
    let lines = line_texts(&presented(core, win));
    assert_eq!(
        ((typed.table_first, typed.table_last), typed.whole, lines),
        (OPEN_UNIT, false, vec!["PARA 2".to_owned(), String::new()]),
        "while :s/para/PARA is typed on line {OPEN_LINE}, the frame must name {OPEN_UNIT:?}, not \
         whole, and the presentation's lines must be the range's rows with Neovim's preview, \
         PARA 2 and a blank; left is the frame's table lines, its whole and the lines. Lines \
         reading para 2 are rows drawn with no preview; more lines a frame shown whole. The frame \
         is {typed:?}"
    );

    feed(core, "<Esc>");
    let closed = settled_frame(&case, b, "after :s/para/PARA<Esc>");
    let lines = line_texts(&presented(core, win));
    assert_eq!(
        (closed.whole, closed.land.seq, lines),
        (false, seq, vec![OPEN_TEXT.to_owned(), String::new()]),
        "after :s/para/PARA<Esc> the frame must not say whole, carry the land.seq before the \
         line, {seq}, and the presentation's lines must read {OPEN_TEXT:?} and a blank again; \
         left is its whole, land.seq and the lines. The frame is {closed:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS27: on [`zeta_text`] with the cursor on line 5, with `'incsearch'` off and `'inccommand'`
/// empty, `:%s/zeta/X`, and with `'incsearch'` off and `'inccommand'` `nosplit`, `:g/zeta/`,
/// which Neovim then neither previews nor follows with the view (premise P5), each leave the
/// frame not whole and the presentation's lines as they were while typed, and after its `<Esc>`
/// the `land.seq` before it.
#[test]
fn with_neither_option_a_colon_line_turns_nothing() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (core, win) = (&case.core, case.win);

    for (setting, line) in [
        ("set noincsearch inccommand=", ":%s/zeta/X"),
        ("set noincsearch inccommand=nosplit", ":g/zeta/"),
    ] {
        ex_command(core, setting);
        let before = settled_frame(&case, b, &format!("after :{setting}"));
        let lines = line_texts(&presented(core, win));
        forget_line(&case);
        feed(core, line);
        line_read(&case, line);
        let typed = settled_frame(&case, b, &format!("while {line} is typed"));
        let typed_lines = line_texts(&presented(core, win));
        assert_eq!(
            (typed.whole, &typed_lines),
            (false, &lines),
            "after :{setting}, while {line} is typed from line {OPEN_LINE}, the frame must not say \
             whole and the presentation's lines must be those before the line; left is its whole \
             and the lines, right the lines before. Other lines are rows Neovim redrew for the \
             line. The frame is {typed:?}"
        );
        feed(core, "<Esc>");
        let closed = settled_frame(&case, b, &format!("after {line}<Esc>"));
        assert_eq!(
            (closed.whole, closed.land.seq),
            (false, before.land.seq),
            "after :{setting} and {line}<Esc> the frame must not say whole and must carry the \
             land.seq before the line, {}; left is its whole and land.seq. A land.seq above it is \
             a line shown whole at some key. The frame is {closed:?}",
            before.land.seq
        );
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS28: on [`zeta_text`] with the cursor on line 5, `vl:s/para/PARA`, whose `'<,'>` lies inside
/// the active range `5-6` (premise P16), leaves the frame not whole, and its `<Esc>` the
/// `land.seq` before it; `vjj:s/para/PARA`, whose `'<,'>` reaches line 7, past it, shows the
/// window whole from the range the line opened from, `5-6`, and its `<Esc>` lands back.
#[test]
fn a_visual_substitute_turns_only_past_the_active_range() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let core = &case.core;
    let seq = buf_frame(core, case.win, b)
        .expect("start_zeta waited for the frame")
        .land
        .seq;
    let line = ":'<,'>s/para/PARA";

    forget_line(&case);
    feed(core, "vl:s/para/PARA");
    line_read(&case, line);
    let typed = settled_frame(&case, b, "while vl:s/para/PARA is typed");
    assert!(
        !typed.whole,
        "while {line} is typed after vl on line {OPEN_LINE}, a range inside the active range \
         {OPEN_UNIT:?}, the frame must not say whole; it is {typed:?}"
    );
    feed(core, "<Esc>");
    let closed = settled_frame(&case, b, "after vl:s/para/PARA<Esc>");
    assert_eq!(
        (closed.whole, closed.land.seq),
        (false, seq),
        "after vl:s/para/PARA<Esc> the frame must not say whole and must carry the land.seq \
         before the line, {seq}; left is its whole and land.seq. The frame is {closed:?}"
    );

    ex_command(core, &format!("call cursor({OPEN_LINE}, 1)"));
    wait_frame(
        &case,
        b,
        &format!("to name {OPEN_UNIT:?}, not whole, with the cursor on line {OPEN_LINE}"),
        |f| (f.table_first, f.table_last) == OPEN_UNIT && !f.whole,
    );
    feed(core, "vjj:s/para/PARA");
    let whole = wait_whole(&case, b, "after vjj:s/para/PARA from line 5");
    assert_eq!(
        (whole.table_first, whole.table_last),
        OPEN_UNIT,
        "the frame that shows the window whole for {line} after vjj from line {OPEN_LINE} must \
         name the range the line opened from, {OPEN_UNIT:?}; left is its table lines. The frame \
         is {whole:?}"
    );
    feed(core, "<Esc>");
    let landed = wait_landing(&case, b, whole.land.seq, "after vjj:s/para/PARA<Esc>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.whole,
            landed.land.row
        ),
        (OPEN_UNIT, false, None),
        "after vjj:s/para/PARA<Esc> the frame must land back on {OPEN_UNIT:?}, not whole, with no \
         land.row; left is its table lines, whole and land.row. The frame is {landed:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS29: on [`zeta_text`] with the cursor on line 5, `:%s/zeta` shows the window whole; it stays
/// whole with the same `land.seq` once a nested `<C-r>=1<CR>` line and an `x` make it read
/// `%s/zeta1x` (premise P2), and once `<C-u>` deletes it back to `:`, and its `<Esc>` lands back
/// with a `land.seq` one above.
#[test]
fn a_turned_line_stays_whole_until_it_closes() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let core = &case.core;

    feed(core, ":%s/zeta");
    let whole = wait_whole(&case, b, "after :%s/zeta from line 5");
    forget_line(&case);
    core.send_input(ctrl(Key::Char('r')));
    feed(core, "=1<CR>x");
    line_read(&case, ":%s/zeta1x");
    let nested = settled_frame(&case, b, "once the line reads %s/zeta1x");
    forget_line(&case);
    core.send_input(ctrl(Key::Char('u')));
    line_read(&case, ":");
    let emptied = settled_frame(&case, b, "once <C-u> empties the line");
    assert_eq!(
        [nested, emptied].map(|f| (f.whole, f.land.seq)),
        [(true, whole.land.seq); 2],
        "a :%s/zeta line shown whole must stay whole with the land.seq {} once a nested line and \
         x make it read %s/zeta1x, and once <C-u> empties it; left is the frame's whole and \
         land.seq at each. A false is a turn undone by what was typed; a land.seq above {} a \
         landing before the line closed. The frames are {nested:?} and {emptied:?}",
        whole.land.seq,
        whole.land.seq
    );

    feed(core, "<Esc>");
    let landed = wait_landing(&case, b, whole.land.seq, "after the emptied line's <Esc>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.whole,
            landed.land.seq,
            landed.land.row,
        ),
        (OPEN_UNIT, false, whole.land.seq + 1, None),
        "the <Esc> of the emptied line must land back on {OPEN_UNIT:?}, not whole, with a \
         land.seq one above {} and no land.row; left is its table lines, whole, land.seq and \
         land.row. The frame is {landed:?}",
        whole.land.seq
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// What IS30's substitute makes of [`ZETA_LINE`].
const ZETA_SUBSTITUTED: &str = "para 25 X";

/// IS30: on [`zeta_text`] with the cursor on line 5, `:%s/zeta/X` shows the window whole and its
/// presentation holds a line reading `para 25 X` on a row `r`; `<CR>` lands on `51-52` pinned at
/// line 51 with `land.row` `r` (premise P18), the cursor on line 51, and the first two
/// `wolf_refit` Neovim sent from before the `:` are the one that showed the window whole and the
/// landing, so none came between the `<CR>` and the landing. The later ones are left unread:
/// each unit table core offers once the substitute has edited the buffer refits again.
#[test]
fn return_lands_a_substitute_on_its_last_changed_line_with_its_row() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    record_refits(&case);
    feed(&case.core, &format!(":%s/{ZETA}/X"));
    let substituted = |p: &Presentation| {
        line_texts(p)
            .iter()
            .position(|line| line == ZETA_SUBSTITUTED)
    };
    let (whole, p) = wait_presented(
        &case,
        b,
        &format!(
            "to say it is shown whole with a presentation line reading {ZETA_SUBSTITUTED:?}, \
             Neovim's preview, after :%s/zeta/X from line 5"
        ),
        |f, p| f.whole && substituted(p).is_some(),
    );
    let row = substituted(&p).expect("the wait returned only once a line read the substitute");
    assert!(
        row > 0,
        "premise: the window shown whole draws {ZETA_SUBSTITUTED:?} below its first row, so a \
         landing that holds row 0 tells from one that holds its row; it draws it on row {row}"
    );

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, whole.land.seq, "after :%s/zeta/X<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.anchor,
            landed.top_line,
            landed.whole,
            landed.land.row,
        ),
        (ZETA_UNIT, 0, ZETA_LINE, false, u32::try_from(row).ok()),
        "the frame that lands :%s/zeta/X<CR> from line 5 must name the changed line's unit \
         {ZETA_UNIT:?} pinned, anchor 0 at top line {ZETA_LINE}, no longer whole, with land.row \
         {row}, the row the window shown whole drew {ZETA_SUBSTITUTED:?} on; left is its table \
         lines, anchor, top line, whole and land.row. The frame is {landed:?}. No row is a \
         landing taken for back; row 0 a row read after the pin"
    );
    let cursor = probe_values(&case.core, &["line('.')"], &case.cwd.join("cursor.txt"));
    assert_eq!(
        cursor,
        [ZETA_LINE.to_string()],
        ":%s/zeta/X<CR> must leave the cursor on the changed line {ZETA_LINE}; left is line('.')"
    );
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = recorded_refits(&case);
    let land_row = |row: Option<u32>| row.map_or(-1, i64::from);
    let shown_whole = format!(
        "{}-{} true {} {} false",
        OPEN_UNIT.0,
        OPEN_UNIT.1,
        whole.land.seq,
        land_row(whole.land.row)
    );
    let landing = format!(
        "{}-{} false {} {row} false",
        ZETA_UNIT.0,
        ZETA_UNIT.1,
        whole.land.seq + 1
    );
    assert_eq!(
        refits.iter().take(2).collect::<Vec<_>>(),
        [&shown_whole, &landing],
        "from before the : of :%s/zeta/X, the first two wolf_refit Neovim sends must be the one \
         that shows the window whole, {shown_whole:?}, then the landing, {landing:?}; left is the \
         first two of its records, each table lines, whole, land.seq, land.row and search. A \
         frame sent before the whole one, or between it and the landing, fails it. Every \
         record: {refits:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS31: on [`zeta_text`] with the cursor on line 5, `:%s/nomatchword/X` shows the window whole,
/// and its `<CR>`, a substitute that finds nothing, lands back: its landing frame names `5-6` at
/// line 5, not whole, with no `land.row`, and the cursor stays on line 5 (premise P19).
#[test]
fn a_substitute_with_no_match_lands_back() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    forget_line(&case);
    feed(&case.core, ":%s/nomatchword/X");
    let whole = wait_whole(&case, b, "after :%s/nomatchword/X from line 5");
    line_read(&case, ":%s/nomatchword/X");

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, whole.land.seq, "after :%s/nomatchword/X<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.top_line,
            landed.whole,
            landed.land.row,
        ),
        (OPEN_UNIT, OPEN_LINE, false, None),
        "the frame that lands :%s/nomatchword/X<CR> from line 5, which finds nothing, must name \
         {OPEN_UNIT:?} at top line {OPEN_LINE}, no longer whole, with no land.row, which says \
         back; left is its table lines, top line, whole and land.row. The frame is {landed:?}"
    );
    let cursor = probe_values(&case.core, &["line('.')"], &case.cwd.join("cursor.txt"));
    assert_eq!(
        cursor,
        [OPEN_LINE.to_string()],
        ":%s/nomatchword/X<CR> must leave the cursor on line {OPEN_LINE}; left is line('.')"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The unit of `para 3` in [`zeta_text`], which IS32's preview wraps.
const PARA_3_UNIT: (u32, u32) = (7, 8);

/// IS32: on [`zeta_text`] with the cursor on line 7, `para 3`, whose unit takes 2 rows, `:s/3/`
/// and as many `w` as the window's grid has columns, a preview that wraps the line onto a second
/// row (premise P20), has the frame of `7-8` say 3 rows, not whole, while its presentation holds
/// 3 lines, the second the wrapped part; after `<Esc>` the frame says 2 rows again with the
/// `land.seq` before the line.
#[test]
fn a_preview_that_wraps_a_line_grows_the_frames_rows() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (core, win) = (&case.core, case.win);
    ex_command(core, &format!("call cursor({}, 1)", PARA_3_UNIT.0));
    let before = wait_frame(
        &case,
        b,
        &format!("to name {PARA_3_UNIT:?}, not whole, with the cursor on its first line"),
        |f| (f.table_first, f.table_last) == PARA_3_UNIT && !f.whole,
    );
    assert_eq!(
        before.rows, 2,
        "premise: the unit {PARA_3_UNIT:?}, a one-line paragraph and a blank, takes 2 rows; its \
         frame is {before:?}"
    );
    let cols = grid_cols(core, win);

    feed(core, &format!(":s/3/{}", "w".repeat(cols)));
    let (grown, p) = wait_presented(
        &case,
        b,
        &format!("to name {PARA_3_UNIT:?}, not whole, with 3 rows while :s/3/ and {cols} w wrap"),
        |f, _| (f.table_first, f.table_last) == PARA_3_UNIT && !f.whole && f.rows == 3,
    );
    let lines = line_texts(&p);
    assert!(
        lines.len() == 3 && !lines[1].is_empty(),
        "while :s/3/ and {cols} w is typed, the presentation of the frame of 3 rows must hold 3 \
         lines, the second the preview's wrapped part; its lines are {lines:?}. Two lines are the \
         rows from before the preview. The frame is {grown:?}"
    );

    feed(core, "<Esc>");
    let back = wait_frame(
        &case,
        b,
        &format!("to say 2 rows for {PARA_3_UNIT:?} again after the preview's <Esc>"),
        |f| (f.table_first, f.table_last) == PARA_3_UNIT && f.rows == 2,
    );
    assert_eq!(
        (back.whole, back.land.seq),
        (false, before.land.seq),
        "after the preview's <Esc> the frame of 2 rows must not say whole and must carry the \
         land.seq before the line, {}; left is its whole and land.seq. The frame is {back:?}",
        before.land.seq
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// [`zeta_text`] with [`OPEN_LINE`] reading `para 2 ` and `long ` repeated past the default
/// grid's width, so it wraps once there and its unit takes 3 rows.
fn wrap_text() -> String {
    let mut lines: Vec<String> = zeta_text().lines().map(str::to_owned).collect();
    let long = "long ".repeat(usize::from(DEFAULT_COLS) / 5 + 1);
    lines[OPEN_LINE as usize - 1] = format!("{OPEN_TEXT} {long}");
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// IS33: on [`wrap_text`] with the cursor on line 5, whose unit takes 3 rows, `:s/long //g`, a
/// preview that unwraps the line onto one row (premise P20), has the frame of `5-6` say 2 rows,
/// not whole, while its presentation's lines are `para 2` and a blank, with no `para 3`; after
/// `<Esc>` the frame says 3 rows again.
#[test]
fn a_preview_that_unwraps_a_line_shrinks_the_frames_rows() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, &wrap_text());
    let b = open_framed(&case.core, &case.waiter, case.win);
    watch_lines(&case);
    ex_command(&case.core, &format!("call cursor({OPEN_LINE}, 1)"));
    let before = wait_frame(
        &case,
        b,
        &format!("to name {OPEN_UNIT:?}, not whole, with the cursor on line {OPEN_LINE}"),
        |f| (f.table_first, f.table_last) == OPEN_UNIT && !f.whole,
    );
    assert_eq!(
        before.rows, 3,
        "premise: line {OPEN_LINE} of wrap_text wraps once at the grid's width, so its unit takes \
         3 rows; its frame is {before:?}"
    );

    feed(&case.core, ":s/long //g");
    let (shrunk, p) = wait_presented(
        &case,
        b,
        &format!("to name {OPEN_UNIT:?}, not whole, with 2 rows while :s/long //g is typed"),
        |f, _| (f.table_first, f.table_last) == OPEN_UNIT && !f.whole && f.rows == 2,
    );
    let lines = line_texts(&p);
    assert_eq!(
        lines,
        [OPEN_TEXT, ""],
        "while :s/long //g is typed, the presentation of the frame of 2 rows must hold the \
         preview's {OPEN_TEXT:?} and a blank; left is its lines. A third line reading para 3 is \
         the next unit's first line in a slot of the rows before the preview. The frame is \
         {shrunk:?}"
    );

    feed(&case.core, "<Esc>");
    let back = wait_frame(
        &case,
        b,
        &format!("to say 3 rows for {OPEN_UNIT:?} again after the preview's <Esc>"),
        |f| (f.table_first, f.table_last) == OPEN_UNIT && f.rows == 3,
    );
    assert!(
        !back.whole,
        "after the preview's <Esc> the frame of 3 rows must not say whole; it is {back:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

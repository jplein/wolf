//! Integration tests of the landing range of a `/` or `?` line entered from a window that shows its
//! edit-in-place page, against a real, hermetic Neovim, by
//! `specs/edit-in-place.md#the-landing-range`: at each key the window's frame names every unit that
//! covers a line of the match the search would land on, says `search` and not `whole`, and counts
//! an act only when its range's lines change, for a match in the block the line opened from, one
//! across two blocks, one an operator waits on and the ones `<C-g>` and `<C-t>` move to; and the
//! presentation of such a frame, by `specs/edit-in-place-page.md#the-presentation`, holds only the
//! window's rows of its range, rows above a range that starts below the window's first row empty.
//!
//! Every case writes the edit-in-place setting before it starts its core, so it holds
//! [`hold_setting`]'s lock for its whole run, and every read is of the case's own buffer, since the
//! first pane's window shows the startup buffer in place before the case's `:e`. A command line is
//! open while a case reads Neovim, so a case reads Neovim during the line through the autocommands
//! [`watch_lines`] defines, and core through the snapshot. A frame read after a change that may
//! leave it as it was is read after [`sync_settle`] for [`SETTLE`]. Every case runs in process
//! alone: what it asserts is what Neovim sends and draws, and a function of one snapshot.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim 0.12.6 from the repository root, over a scratch directory
//! `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")` holding the scripts the commands name, each but
//! M0's `zl.lua` given in full in `notes/edit-in-place-measurements-landing.md`: `plain.lua`, two
//! hundred `row k` lines
//! with a code block at 141 to 160, `zeta` on lines 150 and 170, and `'incsearch'`, `'hlsearch'`
//! and `'scrolloff'` 0 set; `note.lua`, `vend.lua` and `evs.lua`, which record what their names
//! say; and `zeta.lua`, [`zeta_text`]'s lines with the cursor on line 5 and a record of the line,
//! the cursor and `state()` at each `CmdlineChanged`.
//!
//! - M0: Neovim's incremental search scrolls nothing for a match its window shows and centres one
//!   outside it, so on [`zeta_text`] from line 5 `/zeta` and `v/zeta` both put line 51 on window
//!   row 13 under top line 38, below the first row of `51-52` and of `5-52` alike (LR6, LR7).
//!   `r='luaeval("_G.ev[#_G.ev]")'; nix develop --command tools/nvim-probe.sh --ui 40x14 --only ''
//!   --lua "$p/plain.lua" --keys 5G --keys '/zeta' --eval "$r" --keys '<Esc>'` printed `"zeta
//!   @/=oldpat cur=150:21 w0=144 w$=156"`, and with `--keys 145G` for `5G` `"zeta @/=oldpat
//!   cur=150:21 w0=139 w$=151"`. With `zl.lua` as P14 of
//!   `crates/wolf-core/tests/edit_in_place_incsearch.rs` gives it,
//!   `r='luaeval("table.concat(_G.at, \" \")")'; for k in '/' 'v/'; do nix develop --command
//!   tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua "$p/zl.lua" --ex 'call cursor(5, 1)'
//!   --ex 'call winrestview({"topline": 5})' --eval '[winheight(0), line("w0"), line(".")]' --keys
//!   "$k" --keys 'zeta' --eval "$r" --eval '[line("v"), mode(1)]' --keys '<Esc>'; done` printed,
//!   for each, `[24,5,5]` and `"z=5:1:w0=5:w$=28 ze=5:1:w0=5:w$=28 zet=5:1:w0=5:w$=28
//!   zeta=51:13:w0=38:w$=61"`, then `[51,"c"]` for `/` and `[5,"c"]` for `v/`.
//! - M1: a notification from `CmdlineChanged` of a `/` line reaches the UI before the rows Neovim
//!   draws for that key, in the flush that carries them, so a snapshot that holds a key's rows
//!   holds its frame (LR2, LR6, LR7). `nix develop --command tools/nvim-probe.sh --ui 40x14 --only
//!   probe_changed,grid_line,win_viewport,flush --lua "$p/plain.lua" --lua "$p/note.lua" --keys 5G
//!   --eval '"typed"' --keys '/' --keys 'z' --keys 'eta' --eval '"esc"' --keys '<Esc>'` printed,
//!   after `"typed"`, `flush` three times; at the `z`, `probe_changed ["z",144,150]`, then
//!   `grid_line 2 0 0 "  code line 144"` through `grid_line 2 12 0 "  code line 156"`, `grid_line 1
//!   13 22 "150,17         76%"`, `win_viewport [2,1000,143,157,149,17,200,143]` and `flush`; and
//!   at the `eta`, one input, `probe_changed ["ze",144,150]`, `probe_changed ["zet",144,150]`,
//!   `flush`, `probe_changed ["zeta",144,150]`, `grid_line 2 6 17 "eta"`, `win_viewport
//!   [2,1000,143,157,149,20,200,0]` and `flush`.
//! - M2: at a `CmdlineChanged` Neovim searched at, the cursor stands at the end of the match, on
//!   its last line, and with no match where the line opened, for an offset, a `;` chain, a `?` line
//!   and a count too (LR1, LR3). `r='luaeval("_G.ev[#_G.ev]")'; for k in '/zeta/' '/zeta/e'
//!   '/zeta/;/two' '/zeta\|' '?zeta' '/zzz' '3/row 1'; do nix develop --command tools/nvim-probe.sh
//!   --ui 40x14 --only '' --lua "$p/plain.lua" --keys 5G --keys "$k" --eval "$r" --keys '<Esc>'
//!   --eval '[line("."), line("w0")]'; done` printed, in order, `"zeta/ @/=oldpat cur=150:21 w0=144
//!   w$=156"`, `"zeta/e @/=oldpat cur=150:21 w0=144 w$=156"`, `"zeta/;/two @/=oldpat cur=170:17
//!   w0=164 w$=176"`, `"zeta\\| @/=oldpat cur=5:2 w0=1 w$=13"`, `"zeta @/=oldpat cur=170:13 w0=164
//!   w$=176"`, `"zzz @/=oldpat cur=5:1 w0=1 w$=13"` and `"row 1 @/=oldpat cur=12:6 w0=1 w$=13"`,
//!   each followed by `[5,1]`.
//! - M3: Neovim sends no `grid_cursor_goto` while a `/` line is open under core's attach, so the
//!   snapshot's cursor stands where it stood as the line opened (LR6). `nix develop --command
//!   tools/nvim-probe.sh --ui 40x14 --only
//!   grid_cursor_goto,cmdline_show,cmdline_pos,flush,probe_changed --lua "$p/plain.lua" --lua
//!   "$p/note.lua" --keys 5G --eval '"typed"' --keys '/' --keys 'z' --keys 'zzz' --eval '"esc"'
//!   --keys '<Esc>'` printed after `"typed"` only `flush`, `cmdline_show
//!   [[[0,"",0]],0,"/","",0,1,0]`, `flush`, `cmdline_show [[[0,"z",0]],1,"/","",0,1,0]`, `flush`,
//!   `probe_changed ["z",144,150]`, `cmdline_show …`, `flush`, `probe_changed ["zz",144,150]`,
//!   `probe_changed ["zzz",144,150]`, `cmdline_show [[[0,"zzzz",0]],4,"/","",0,1,0]`, `flush`,
//!   `probe_changed ["zzzz",1,5]`, `cmdline_show …`, `flush`, and after `"esc"` `flush`: no
//!   `grid_cursor_goto` at all.
//! - M4: in a `/` line entered from Visual mode, `line("v")` reads the selection's other end, and
//!   otherwise the cursor's line, `mode()` reading `c` in every case (LR4, LR7).
//!   `r='luaeval("table.concat(_G.vend, \" | \")")'; for k in 'v/zeta' 'Vj/zeta' 'd/zeta' '/zeta';
//!   do nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/plain.lua" --lua
//!   "$p/vend.lua" --keys 5G --keys "$k" --eval "$r" --keys '<Esc>' --eval '[line("."), line("v"),
//!   mode(1), getreg("/"), histnr("/")]'; done` printed `"… zeta mode=c v=5 cur=150:21
//!   back=150:17"` and `[5,5,"v","oldpat",1]` for `v/zeta`, `v=5` with the cursor at `150:21` and
//!   `[6,5,"V","oldpat",1]` for `Vj/zeta`, and `"… zeta mode=c v=150 cur=150:21 back=150:17"` and
//!   `[5,5,"n","oldpat",1]` for `d/zeta` and so for `/zeta`.
//! - M5: a `searchpos()` inside `CmdlineChanged` changes nothing Neovim draws or lands on (LR2).
//!   `for with in no yes; do extra=(); [ $with = yes ] && extra=(--lua "$p/vend.lua"); nix develop
//!   --command tools/nvim-probe.sh --ui 40x14 --hl --only grid_line --lua "$p/plain.lua"
//!   "${extra[@]}" --keys 5G --eval '"typed"' --keys '/zeta' --eval '"cg"' --keys '<C-g>' --eval
//!   '"cr"' --keys '<CR>' --eval '[line("."), col("."), getreg("/"), line("w0")]'; done` printed
//!   for both row 6 as `[["  code line 150 ",0],["zeta",19],[" one",0]]` after `"typed"` and
//!   `[["row 170 ",0],["zeta",19],[" two        ",0]]` after `"cg"`, and `[170,9,"zeta",164]`.
//! - M6: `<C-g>` and `<C-t>` fire no `CmdlineChanged`, and a `SafeState` in Command-line mode
//!   follows each, before the rows of the move (LR5). `nix develop --command tools/nvim-probe.sh
//!   --ui 40x14 --only probe_ev,grid_line,flush,win_viewport --lua "$p/plain.lua" --lua
//!   "$p/evs.lua" --keys 5G --eval '"typed"' --keys '/zeta' --eval '"cg"' --keys '<C-g>' --eval
//!   '"ct"' --keys '<C-t>' --eval '"esc"' --keys '<Esc>'` printed after `"cg"` `probe_ev
//!   ["SafeState","c",144,150,21]` twice and `flush`, then `probe_ev ["SafeState","c",164,170,13]`
//!   before `grid_line 2 6 0 "row 170 zeta two        "`, `grid_line 1 13 23 "70,9          87"`,
//!   `win_viewport [2,1000,163,177,169,12,200,20]` and `flush`; `<C-t>` printed the same back at
//!   `144,150,21`, and no `CmdlineChanged` came after either key.
//! - M7: `searchpos()` applies `'smartcase'`, as Neovim's search does. `nix develop --command
//!   tools/nvim-probe.sh --ex 'call setline(1, ["x Zeta", "x zeta", "end"])' --ex 'set ignorecase
//!   smartcase' --ex 'call cursor(3, 1)' --eval '[searchpos("Zeta", "bnW"), searchpos("zeta",
//!   "bnW"), getreg("/")]'` printed `[[1,3],[2,3],""]`.
//! - M8: on [`zeta_text`], with each `--keys` one input, the cursor lands where the cases expect.
//!   With `r='luaeval("table.concat(_G.at, \" \")")'`, `nix develop --command tools/nvim-probe.sh
//!   --ui 40x20 --only '' --lua "$p/zeta.lua" --keys '/' --keys 'p' --keys 'a' --keys 'ra 2' --keys
//!   '5' --eval "$r" --keys '<Esc>'` printed `"p=7:2:xS pa=7:3:xS par=7:3:mxS para=7:3:mxS para
//!   =7:3:mxS para 2=41:7:xS para 25=51:8:xS"` (LR1); the same with `--keys '/' --keys '2'` printed
//!   `"2=5:7:xS"` (LR2); with `--keys '/zeta\n\npara 26' --eval "$r" --eval '[line("w0"),
//!   line("w$")]'` each pending key at `5:1`, then `zeta\\n\\npara 26=53:8:xS`, and `[42,60]`
//!   (LR3); with `--keys '/para' --keys '<C-g>' --eval '[line("."), col("."), line("w0")]' --keys
//!   '<C-t>' --eval '[line("."), col(".")]'` `[9,5,1]` and `[7,5]` (LR5); and with `--keys 'd/zeta'
//!   --eval "$r" --keys '<CR>' --eval '[line("."), col("."), getline(5), getline(6), line("$")]'`
//!   `"z=5:1:moxS ze=5:1:moxS zet=5:1:moxS zeta=51:13:oxS"` and `[5,1,"zeta","",15]`, so
//!   `d/zeta<CR>` leaves the cursor where the line opened (LR4).
//! - M10: a `SafeState` fires in Command-line mode right after `/` alone opens the line, and a
//!   `flush` follows it, so the line's first frame needs no typed key (LR1). `nix develop --command
//!   tools/nvim-probe.sh --ui 40x14 --only probe_ev,flush --lua "$p/plain.lua" --lua "$p/evs.lua"
//!   --keys 5G --eval '"open"' --keys '/' --eval '"done"' --keys '<Esc>'` printed after `"open"`
//!   `probe_ev ["SafeState","n",1,5,1]` twice, then `flush`, `probe_ev ["SafeState","c",1,5,1]`,
//!   `flush` and `probe_ev ["SafeState","c",1,5,1]` before `"done"`.
//!
//! | ID | Test |
//! | --- | --- |
//! | LR1 | [`each_key_frames_the_units_of_its_landing_match`] |
//! | LR2 | [`a_match_in_the_block_the_line_opened_from_keeps_its_range`] |
//! | LR3 | [`a_match_across_two_blocks_frames_both`] |
//! | LR4 | [`an_operator_pending_line_frames_its_match_and_lands_on_the_edit`] |
//! | LR5 | [`ctrl_g_and_ctrl_t_frame_the_match_they_move_to`] |
//! | LR6 | [`a_range_that_starts_below_the_windows_first_row_presents_its_rows_there`] |
//! | LR7 | [`a_range_that_starts_above_the_windows_first_row_presents_the_rows_the_window_holds`] |

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{
    ctrl, ex_command, feed, hold_setting, pane_window, poll_layout, poll_synced, poll_until,
    probe_values, set_setting, start_panes, sync_settle, FlushWaiter,
};
use wolf_core::markdown::presentation::{build, Presentation};
use wolf_core::{EditMode, InPlaceFrame, Key, WolfCore};

/// How long a frame that may be in flight is given to arrive before it is read.
const SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file every case's start writes into its cwd.
const DOC: &str = "doc.md";

/// The file [`watch_lines`]' autocommands write into the case's cwd.
const LINE_FILE: &str = "line.txt";

/// The text of the heading [`zeta_text`] opens with, which a body rendered from it holds.
const HEADING: &str = "Search";

/// How many paragraphs [`zeta_text`] writes.
const ZETA_PARAGRAPHS: u32 = 30;

/// The paragraph of [`zeta_text`] that holds the only `zeta`.
const ZETA_PARAGRAPH: u32 = 25;

/// The line of [`zeta_text`] that holds the only `zeta`, far below the default window's rows.
const ZETA_LINE: u32 = 2 * ZETA_PARAGRAPH + 1;

/// The unit of [`ZETA_LINE`] in [`zeta_text`].
const ZETA_UNIT: (u32, u32) = (ZETA_LINE, ZETA_LINE + 1);

/// The line every case puts the cursor on before a line opens: `para 2`.
const OPEN_LINE: u32 = 5;

/// The unit of [`OPEN_LINE`] in [`zeta_text`].
const OPEN_UNIT: (u32, u32) = (OPEN_LINE, OPEN_LINE + 1);

/// What the cases type after `/` to reach the only match of [`zeta_text`].
const ZETA: &str = "zeta";

/// [`HEADING`], then [`ZETA_PARAGRAPHS`] one-line paragraphs, `para 1` on, each but the last with a
/// blank line after it, so paragraph `k` is line `2k + 1` and its unit `(2k + 1)-(2k + 2)`;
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

/// A started case: its core, its waiter, its cwd holding [`DOC`], its first pane's window and the
/// document's buffer.
struct Case {
    core: WolfCore,
    waiter: FlushWaiter,
    cwd: PathBuf,
    win: i64,
    buf: i64,
}

/// The unit `(first, last)` of the frame `f`'s table lines.
fn lines_of(f: &InPlaceFrame) -> (u32, u32) {
    (f.table_first, f.table_last)
}

/// Writes the setting on, starts a core, writes [`zeta_text`] into its cwd as [`DOC`], edits it in
/// the first pane's window, which must edit in place, defines [`watch_lines`]' autocommands,
/// records every `wolf_refit` from there by [`record_refits`], puts the cursor on [`OPEN_LINE`] and
/// waits for its frame, pinned with no line holding the window. The caller holds [`hold_setting`]'s
/// lock.
fn start_case() -> Case {
    set_setting(true);
    let (core, waiter, cwd, layout) = start_panes();
    std::fs::write(cwd.join(DOC), zeta_text()).expect("failed to write doc.md");
    let pane = layout
        .active
        .expect("the starter returned only with an active first pane");
    let win = pane_window(&layout, pane);
    let layout = poll_layout(&core, &waiter, "the first pane to have a mode", |l| {
        l.pane(pane).and_then(|p| p.edit_mode).is_some()
    });
    assert_eq!(
        layout.pane(pane).and_then(|p| p.edit_mode),
        Some(EditMode::InPlace),
        "premise: the setting on gives the first pane InPlace"
    );
    ex_command(&core, &format!("e {DOC}"));
    let buf = poll_until(
        &waiter,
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
        &core,
        &waiter,
        &format!("premise: window {win}'s frame of buffer {buf}, its body holding {HEADING:?}"),
        |c| {
            c.read_snapshot()
                .in_place_frame(win)
                .filter(|(frame, _)| frame.source_bufnr == buf)
                .map(|(frame, body)| (frame.body_version, body.body.contains(HEADING)))
        },
        |read| read.is_some_and(|(_, heading)| heading),
    );
    let case = Case {
        core,
        waiter,
        cwd,
        win,
        buf,
    };
    watch_lines(&case);
    record_refits(&case);
    ex_command(&case.core, &format!("call cursor({OPEN_LINE}, 1)"));
    wait_frame(
        &case,
        &format!("to name {OPEN_UNIT:?} pinned, with the cursor on line {OPEN_LINE}"),
        |f| lines_of(f) == OPEN_UNIT && f.anchor == 0 && !f.whole && !f.search,
    );
    case
}

/// Defines the autocommands that record, at each change of a `/` or `?` command line, the line's
/// type and text, `line('.')`, `col('.')` and the last [`record_refits`] record, empty before any,
/// and that write the last record, one value a line, to the case's [`LINE_FILE`] once Neovim waits
/// for a key with the line open, at a `SafeState` in Command-line mode.
///
/// That `SafeState` comes only once the keys typed so far are used up, and a `CmdlineChanged`
/// autocommand defined after `init.lua`'s handler runs after it, so a record holds what that
/// handler sent at the same change, as premises P21 and P22 of
/// `crates/wolf-core/tests/edit_in_place_incsearch.rs` measure. A closed line's record is ended as
/// it closes.
fn watch_lines(case: &Case) {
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
        "autocmd CmdlineChanged * if getcmdtype() =~# '[/?]' | \
         let g:wolf_test_line = [getcmdtype() .. getcmdline(), line('.'), col('.'), \
         luaeval(\"_G.wolf_test_refits and _G.wolf_test_refits[#_G.wolf_test_refits] or ''\")] | \
         endif",
    );
}

/// What [`watch_lines`] recorded at one change.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LineRead {
    /// The line's type and text, as `/para`.
    line: String,
    /// `line('.')` and `col('.')`.
    cursor: (String, String),
    /// The last [`record_refits`] record, empty for none.
    refit: String,
}

/// Removes the case's [`LINE_FILE`], so a read waits for a change after it.
fn forget_line(case: &Case) {
    let _ = std::fs::remove_file(case.cwd.join(LINE_FILE));
}

/// Polls the case's [`LINE_FILE`] until it holds what [`watch_lines`] recorded at the change that
/// made the line read `line`, and answers that record.
fn line_read(case: &Case, line: &str) -> LineRead {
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
        |lines| lines.len() == 4 && lines[0] == line,
    );
    LineRead {
        line: read[0].clone(),
        cursor: (read[1].clone(), read[2].clone()),
        refit: read[3].clone(),
    }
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
/// `land.row`, which [`watch_lines`] reads the last of.
///
/// It types a `:lua` line through [`ex_command`], so the record starts after every key sent before
/// it, on the reliance `count_notifications` of `tests/common/` has on every emitter looking
/// `vim.rpcnotify` up when it sends.
fn record_refits(case: &Case) {
    ex_command(&case.core, RECORD_REFITS_LUA);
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

/// The case window's frame of the case's buffer, `None` without one.
fn buf_frame(case: &Case) -> Option<InPlaceFrame> {
    case.core
        .read_snapshot()
        .in_place_frames
        .get(&case.win)
        .copied()
        .filter(|f| f.source_bufnr == case.buf)
}

/// Polls until the case window's frame of the case's buffer satisfies `done`, `step` naming what it
/// waits for, and answers that frame.
fn wait_frame(case: &Case, step: &str, done: impl Fn(&InPlaceFrame) -> bool) -> InPlaceFrame {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {} {step}; the last observation is that frame",
            case.win, case.buf
        ),
        |_| buf_frame(case),
        |frame| frame.as_ref().is_some_and(&done),
    )
    .expect("poll_synced returned only once a frame satisfied the wait")
}

/// The case window's frame of the case's buffer after a [`sync_settle`] for [`SETTLE`], `step`
/// naming what came before. Panics when it has none.
fn settled_frame(case: &Case, step: &str) -> InPlaceFrame {
    sync_settle(&case.core, &case.waiter, SETTLE);
    buf_frame(case).unwrap_or_else(|| {
        panic!(
            "window {}'s frame of buffer {} must stand {step}",
            case.win, case.buf
        )
    })
}

/// What one snapshot holds of the case window: its frame of the case's buffer, the presentation
/// built from it, and whether the snapshot's cursor is on the window's grid, with its row.
#[derive(Debug)]
struct Presented {
    frame: InPlaceFrame,
    p: Presentation,
    cursor: (bool, usize),
}

/// Polls until what one snapshot holds of the case window satisfies `done`, `step` naming what it
/// waits for, and answers it.
fn wait_presented(case: &Case, step: &str, done: impl Fn(&Presented) -> bool) -> Presented {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {} {step}; the last observation is that frame, the \
             presentation built with it and the snapshot's cursor",
            case.win, case.buf
        ),
        |c| {
            let snap = c.read_snapshot();
            let frame = snap
                .in_place_frames
                .get(&case.win)
                .copied()
                .filter(|f| f.source_bufnr == case.buf)?;
            let p: Presentation = serde_json::from_str(&build(&snap, case.win, true)?).ok()?;
            let on_grid = snap.grid_for_win(case.win) == Some(snap.cursor.grid);
            Some(Presented {
                frame,
                p,
                cursor: (on_grid, snap.cursor.row),
            })
        },
        |read| read.as_ref().is_some_and(&done),
    )
    .expect("poll_synced returned only once a snapshot satisfied the wait")
}

/// The background Neovim draws `IncSearch` in under Wolf's runtime, read through [`probe_values`].
/// Asserts as a premise, as P11 of `crates/wolf-core/tests/edit_in_place_incsearch.rs` measures,
/// that it is a colour other than `Search`'s, so a run in it is the typed pattern's match.
fn inc_search_colour(case: &Case) -> String {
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
        "premise: IncSearch's background is a colour other than Search's; IncSearch's reads \
         {inc:?} and Search's {search:?}"
    );
    inc
}

/// LR1: on [`zeta_text`] with the cursor on line 5, each of five keys sends a frame that says a
/// search line holds the window and not that it is shown whole, naming the units of the match its
/// search would land on (premise M8): `/` the range the line opened from, `5-6` (premise M10); `p`
/// and then `a` `7-8`; `ra 2` `41-42`; and `5` `51-52`. Each counts an act only where its range's
/// lines differ from the frame before, so the acts are one, then two, then three above the frame
/// before the `/`. At the change reading `/para 25`, `51-52` is the last `wolf_refit` Neovim has
/// sent.
#[test]
fn each_key_frames_the_units_of_its_landing_match() {
    let _lock = hold_setting();
    let case = start_case();
    let a0 = buf_frame(&case)
        .expect("start_case waited for the frame")
        .act;

    feed(&case.core, "/");
    let opened = wait_frame(
        &case,
        "to say a search line holds the window after /",
        |f| f.search,
    );
    assert_eq!(
        (lines_of(&opened), opened.whole, opened.act),
        (OPEN_UNIT, false, a0),
        "the frame / sends from line {OPEN_LINE} must name the range the line opened from, \
         {OPEN_UNIT:?}, not whole, with the act {a0} of the frame before the /; left is its table \
         lines, whole and act. The frame is {opened:?}"
    );

    let mut last = None;
    for (keys, line, unit, acts) in [
        ("p", "/p", (7, 8), 1),
        ("a", "/pa", (7, 8), 1),
        ("ra 2", "/para 2", (41, 42), 2),
        ("5", "/para 25", ZETA_UNIT, 3),
    ] {
        forget_line(&case);
        feed(&case.core, keys);
        let read = line_read(&case, line);
        let frame = settled_frame(&case, &format!("after {line}"));
        assert_eq!(
            (lines_of(&frame), frame.search, frame.whole, frame.act),
            (unit, true, false, a0 + acts),
            "the frame after {line} from line {OPEN_LINE} must name {unit:?}, the units of the \
             match its search would land on, with a search line holding the window, not whole, \
             and an act {acts} above the {a0} of the frame before the /; left is its table lines, \
             search, whole and act. The frame is {frame:?}, and the cursor at the change stood at \
             {:?}",
            read.cursor
        );
        last = Some(read);
    }
    let read = last.expect("the loop ran its steps");
    let zeta = format!("{}-{} ", ZETA_UNIT.0, ZETA_UNIT.1);
    assert!(
        read.refit.starts_with(&zeta),
        "at the change reading /para 25, the last wolf_refit Neovim sent must name {ZETA_UNIT:?}, \
         the match's units; it is {:?}, table lines, whole, land.seq, land.row and search, empty \
         for none",
        read.refit
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// LR2: on [`zeta_text`] with the cursor on line 5, `/2`, whose match stands in `para 2` on line 5
/// (premise M8), sends a frame of `5-6`, the range the line opened from, pinned at anchor `0` with
/// the view's top on line 5, saying a search line holds the window, and with the act of the frame
/// before the `/`, since its range's lines are that frame's; its presentation's row 0 holds `2` in
/// the background Neovim draws an incremental match in.
#[test]
fn a_match_in_the_block_the_line_opened_from_keeps_its_range() {
    let _lock = hold_setting();
    let case = start_case();
    let inc = inc_search_colour(&case);
    let before = buf_frame(&case).expect("start_case waited for the frame");

    feed(&case.core, "/2");
    let read = wait_presented(
        &case,
        &format!("to say a search line holds the window with row 0 holding 2 in {inc} after /2"),
        |r| {
            r.frame.search
                && r.p.lines.first().is_some_and(|runs| {
                    runs.iter().any(|run| {
                        run.text.contains('2')
                            && run
                                .bg
                                .as_deref()
                                .is_some_and(|bg| bg.eq_ignore_ascii_case(&inc))
                    })
                })
        },
    );
    let frame = read.frame;
    assert_eq!(
        (
            lines_of(&frame),
            i64::from(frame.anchor),
            frame.top_line,
            frame.whole,
            frame.act
        ),
        (OPEN_UNIT, 0, OPEN_LINE, false, before.act),
        "the frame of /2 from line {OPEN_LINE}, whose match stands in the range the line opened \
         from, must name {OPEN_UNIT:?} at anchor 0 and top line {OPEN_LINE}, not whole, with the \
         act {} of the frame before the /; left is its table lines, anchor, top line, whole and \
         act. The frame is {frame:?}",
        before.act
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// LR3: on [`zeta_text`] with the cursor on line 5, `/zeta\n\npara 26`, whose match runs from line
/// 51 into line 53, the cursor at its end (premises M2 and M8), sends a frame of both units it
/// covers, table lines `51-54`, that says a search line holds the window.
#[test]
fn a_match_across_two_blocks_frames_both() {
    let _lock = hold_setting();
    let case = start_case();
    let typed = "/zeta\\n\\npara 26";

    forget_line(&case);
    feed(&case.core, typed);
    line_read(&case, typed);
    let frame = settled_frame(&case, &format!("after {typed}"));
    assert_eq!(
        (lines_of(&frame), frame.search, frame.whole),
        ((ZETA_UNIT.0, ZETA_UNIT.1 + 2), true, false),
        "the frame of {typed} from line {OPEN_LINE}, whose match runs from line {ZETA_LINE} into \
         line {}, must name both units it covers, with a search line holding the window, not \
         whole; left is its table lines, search and whole. The frame is {frame:?}",
        ZETA_LINE + 2
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// LR4: on [`zeta_text`] with the cursor on line 5, `d/zeta` sends a frame of the match's unit
/// `51-52` that says a search line holds the window, as for a line entered in Normal mode (premise
/// M4); its `<CR>` deletes up to the match and lands with a `land.seq` one above the frame's before
/// the `d`, no `land.row`, since the cursor stands where the line opened (premise M8), and no
/// search line holding the window; line 5 then reads `zeta`.
#[test]
fn an_operator_pending_line_frames_its_match_and_lands_on_the_edit() {
    let _lock = hold_setting();
    let case = start_case();
    let seq = buf_frame(&case)
        .expect("start_case waited for the frame")
        .land
        .seq;

    forget_line(&case);
    feed(&case.core, &format!("d/{ZETA}"));
    line_read(&case, &format!("/{ZETA}"));
    let held = settled_frame(&case, "while d/zeta is open");
    assert_eq!(
        (lines_of(&held), held.search, held.whole),
        (ZETA_UNIT, true, false),
        "while d/zeta is open from line {OPEN_LINE}, the frame must name the match's unit \
         {ZETA_UNIT:?}, with a search line holding the window, not whole; left is its table \
         lines, search and whole. The frame is {held:?}"
    );

    feed(&case.core, "<CR>");
    let landed = wait_frame(
        &case,
        &format!("to carry a land.seq above {seq} after d/zeta<CR>"),
        |f| f.land.seq > seq,
    );
    assert_eq!(
        (
            landed.land.seq,
            landed.land.row,
            landed.search,
            landed.whole
        ),
        (seq + 1, None, false, false),
        "the frame that lands d/zeta<CR> from line {OPEN_LINE} must carry a land.seq one above \
         the {seq} before the d and no land.row, since the cursor stands where the line opened, \
         with neither search nor whole set; left is its land.seq, land.row, search and whole. \
         The frame is {landed:?}"
    );
    let line = probe_values(&case.core, &["getline(5)"], &case.cwd.join("line5.txt"));
    assert_eq!(
        line,
        [ZETA],
        "d/zeta<CR> from line {OPEN_LINE}, column 1, must delete up to the match, so line 5 reads \
         {ZETA:?}; left is getline(5)"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// LR5: on [`zeta_text`] with the cursor on line 5, `/para` sends a frame of `7-8`, `<C-g>`, which
/// moves to the next match with no `CmdlineChanged` (premise M6), one of `9-10`, and `<C-t>` one of
/// `7-8` again (premise M8), each saying a search line holds the window.
#[test]
fn ctrl_g_and_ctrl_t_frame_the_match_they_move_to() {
    let _lock = hold_setting();
    let case = start_case();

    forget_line(&case);
    feed(&case.core, "/para");
    line_read(&case, "/para");
    wait_frame(
        &case,
        "to name (7, 8) with a search line holding the window after /para",
        |f| f.search && lines_of(f) == (7, 8),
    );
    case.core.send_input(ctrl(Key::Char('g')));
    wait_frame(
        &case,
        "to name (9, 10) with a search line holding the window after /para<C-g>",
        |f| f.search && lines_of(f) == (9, 10),
    );
    case.core.send_input(ctrl(Key::Char('t')));
    wait_frame(
        &case,
        "to name (7, 8) again with a search line holding the window after /para<C-g><C-t>",
        |f| f.search && lines_of(f) == (7, 8),
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// LR6: on [`zeta_text`] with the cursor on line 5, `/zeta` sends a frame of the match's unit
/// `51-52` with no `skipcol` whose anchor is below `0`, the view's top line less 51, as Neovim's
/// own view puts line 51 below the window's first row (premise M0). Its presentation carries that
/// anchor and says a search line holds the window; it holds a line for each window row down to the
/// range's last, `2 - anchor`, those above row `-anchor` with no runs, row `-anchor` reading `para
/// 25 zeta` and the row after it drawn; and it presents no cursor, which stands on the window's row
/// 0, where it stood as the line opened (premise M3), above the range.
#[test]
fn a_range_that_starts_below_the_windows_first_row_presents_its_rows_there() {
    let _lock = hold_setting();
    let case = start_case();

    feed(&case.core, &format!("/{ZETA}"));
    let read = wait_presented(
        &case,
        &format!("to name {ZETA_UNIT:?} with a search line holding the window after /zeta"),
        |r| r.frame.search && lines_of(&r.frame) == ZETA_UNIT,
    );
    let (frame, p) = (read.frame, &read.p);
    let a = i64::from(frame.anchor);
    assert!(
        a < 0 && a == i64::from(frame.top_line) - i64::from(ZETA_LINE) && frame.skipcol == 0,
        "the frame of {ZETA_UNIT:?} that /zeta sends from line {OPEN_LINE} must have an anchor \
         below 0, the view's top line {} less {ZETA_LINE}, and no skipcol; its anchor is {a} and \
         its skipcol {}. The frame is {frame:?}",
        frame.top_line,
        frame.skipcol
    );
    assert_eq!(
        read.cursor,
        (true, 0),
        "premise M3: while /zeta is open the snapshot's cursor stands on the window's grid at row \
         0, where it stood as the line opened; left is whether it is on that grid and its row"
    );

    let above = usize::try_from(-a).expect("the anchor is below 0");
    let texts = line_texts(p);
    let empty: Vec<usize> = (0..p.lines.len().min(above))
        .filter(|&k| p.lines[k].is_empty())
        .collect();
    assert_eq!(
        (
            i64::from(p.frame.anchor),
            p.frame.search,
            p.lines.len(),
            empty.len(),
            texts.get(above).map(String::as_str),
            p.lines.get(above + 1).map(|runs| !runs.is_empty()),
            p.cursor.is_none(),
        ),
        (
            a,
            true,
            above + 2,
            above,
            Some("para 25 zeta"),
            Some(true),
            true
        ),
        "the presentation of the frame of {ZETA_UNIT:?} at anchor {a} must carry that anchor and \
         search set, and hold {} lines, the {above} above row {above} with no runs, row {above} \
         reading para 25 zeta and row {} drawn, with no cursor; left is its anchor, search, line \
         count, the lines above row {above} with no runs, row {above}'s text, whether row {} has \
         runs, and whether it presents no cursor. Its lines are {texts:?}, and its cursor {:?}",
        above + 2,
        above + 1,
        above + 1,
        p.cursor
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// LR7: on [`zeta_text`] with the cursor on line 5, `v/zeta` sends a frame of the selection's range
/// to the match, `5-52`, which takes 48 rows and says a search line holds the window, with an
/// anchor above `0`, the view's top line less 5, since Neovim's own view starts below line 5
/// (premises M0 and M4). Its presentation holds only the window's rows of the range, `48 - anchor`
/// lines, line `k` reading line `top_line + k` of [`zeta_text`], the last line 52's.
#[test]
fn a_range_that_starts_above_the_windows_first_row_presents_the_rows_the_window_holds() {
    let _lock = hold_setting();
    let case = start_case();
    let range = (OPEN_LINE, ZETA_UNIT.1);

    feed(&case.core, &format!("v/{ZETA}"));
    let read = wait_presented(
        &case,
        &format!("to name {range:?} with a search line holding the window and zeta presented"),
        |r| {
            r.frame.search
                && lines_of(&r.frame) == range
                && line_texts(&r.p).iter().any(|t| t.contains(ZETA))
        },
    );
    let (frame, p) = (read.frame, &read.p);
    let anchor = i64::from(frame.anchor);
    assert!(
        frame.rows == 48
            && anchor > 0
            && anchor == i64::from(frame.top_line) - i64::from(OPEN_LINE),
        "the frame of {range:?} that v/zeta sends from line {OPEN_LINE} must take 48 rows, one a \
         line, with an anchor above 0, the view's top line {} less {OPEN_LINE}; its rows are {} \
         and its anchor {anchor}. The frame is {frame:?}",
        frame.top_line,
        frame.rows
    );
    let text = zeta_text();
    let lines: Vec<&str> = text.lines().collect();
    let first = usize::try_from(frame.top_line).expect("a line number fits usize");
    let wanted: Vec<String> = lines[first - 1..usize::try_from(range.1).expect("fits usize")]
        .iter()
        .map(|line| line.trim_end().to_owned())
        .collect();
    let texts = line_texts(p);
    assert_eq!(
        texts,
        wanted,
        "the presentation of the frame of {range:?} at anchor {anchor} must hold the window's {} \
         rows of the range, 48 less the anchor, line k reading line {} + k of zeta_text, the \
         last line {}'s; left is its lines, right the text's lines {} to {}",
        wanted.len(),
        frame.top_line,
        range.1,
        frame.top_line,
        range.1
    );
    feed(&case.core, "<Esc>");
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

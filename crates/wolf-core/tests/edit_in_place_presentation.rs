//! Integration tests of the presentation core builds of a window of an edit pane that edits in
//! place, `markdown::presentation::build`, by specs/edit-in-place-page.md#the-presentation,
//! against a real, hermetic Neovim: the grid rows its range takes and none below, a wide
//! character's run at its own column, the cursor only on its own window's grid, each run's
//! colours and attributes those of its highlight, on every cell it covers, a row with no run only
//! where Neovim put a marker but for a window shown whole, the cursor's row drawn wherever it
//! stands, the rows where a slice Neovim moved landed, and the count of acts that tells the page
//! to follow the cursor, and the grid's columns it carries.
//!
//! Every case writes the edit-in-place setting on, so it holds [`hold_setting`]'s lock for its
//! whole run. It writes its document into the cwd as [`DOC`], edits it in the first pane's
//! window, asserts the units its body carries as a premise, and builds each presentation from one
//! snapshot, read once a frame of that document's buffer stands in it. Before the edit the window
//! shows another listed buffer, which has a frame of its own, so every read filters frames by the
//! case's buffer. A case reads the presentation as the page does, as JSON.
//!
//! `build` reads only the snapshot it is given, and a session client's snapshot is a replica of
//! its server's, so each case runs in process alone.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim running Wolf's `init.lua`, by a msgpack UI client in Lua
//! over `vim.mpack.Session`, run by `nvim --clean -l`, which spawned
//! `nvim --embed --clean -u runtime/nvim/init.lua -i NONE` and attached at 40 by 20 with
//! `ext_linegrid`, `ext_multigrid`, `ext_popupmenu`, `ext_messages` and `rgb`, as core attaches,
//! or with `tools/nvim-probe.sh` where it says so. Those of P3, P6 and P7 ran from the
//! repository root over a block like [`wrap_doc`]'s at 40 columns, three `code NN` lines and a
//! line of 200 `x` to a group, and P8's over `TALL`'s block; these shell variables build both
//! and hand them to the probe:
//!
//! - `DOC='lua local l = { "# Wrap heading", "", "```text" } for g = 0, 11 do for k = 1, 3 do
//!   l[#l + 1] = string.format("code %02d", g * 3 + k) end l[#l + 1] = string.rep("x", 200) end
//!   vim.list_extend(l, { "```", "", "end" }) vim.api.nvim_buf_set_lines(0, 0, -1, false, l)'`
//! - `SETUP=(--ex 'edit doc.md' --ex "$DOC" --ex 'lua wolf_set_in_place({
//!   vim.api.nvim_get_current_win() })'
//!   --eval 'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick,
//!   {{1, 2}, {3, 53}, {54, 54}})")')`
//! - `E='[winsaveview().topline, winsaveview().skipcol, line("."), virtcol(".")]'`
//! - `CUT='lua _G.cut = function() local v = vim.fn.winsaveview() local h = vim.fn.winheight(0)
//!   local s = vim.api.nvim_win_text_height(0, { start_row = v.topline - 1, start_vcol =
//!   v.skipcol, max_height = h }) return { v.topline, v.skipcol, s.all, s.end_row,
//!   vim.fn.line("."), vim.fn.virtcol(".") } end'`, whose `_G.cut()` answers `[topline, skipcol,
//!   all, end_row, line, virtcol]`
//! - `TALL='lua local l = { "# Tall heading", "", "```text", "code 01", "code 02", "code 03",
//!   string.rep("x", 800) } for k = 4, 20 do l[#l + 1] = string.format("code %02d", k) end
//!   vim.list_extend(l, { "```", "", "end" }) vim.api.nvim_buf_set_lines(0, 0, -1, false, l)'`,
//!   a block whose line 7 takes 20 rows
//!
//! A code span below that breaks across lines is one command, its pieces joined by a space.
//!
//! - P1: the line `ab漢cd ა end` lays `漢` in column 2 and an empty cell in column 3, its second,
//!   and `ა` in column 7, one cell wide (PR2). PR2 asserts the first two.
//! - P2: with that client spawned at 60 by 20 and `:e doc.md` of [`STYLED_DOC`], the treesitter
//!   highlighter active, grid row 2, the styled line, changes `hl_id` at columns 0, 5, 6, 16, 17,
//!   26, 27, 37, 38 and 44 (PR5). PR5 checks that the line's cells resolve to more than one style.
//! - P3: [`wrap_doc`]'s long lines, of no space, each wrap into [`LONG_ROWS`] rows of the window's
//!   columns. A view that starts inside one has a `skipcol` above 0 and begins its first row with
//!   `<<<`; one whose last row shows a line below its first that the window's end cuts ends that
//!   row with `@@@`; and one whose last row ends its line does not (PR6). `nix develop --command
//!   tools/nvim-probe.sh --ui 40x12 --wolf --only grid_line "${SETUP[@]}" --ex "$CUT" --keys 3G
//!   --eval 'luaeval("_G.cut()")' --ex 'lua wolf_show_slice(vim.api.nvim_get_current_win(),
//!   vim.b.changedtick, 3, 53, 1, 1, 1)' --eval 'luaeval("_G.cut()")' --ex 'lua
//!   wolf_show_slice(vim.api.nvim_get_current_win(), vim.b.changedtick, 3, 53, 1, 12, 12)'
//!   --eval 'luaeval("_G.cut()")'` printed, of grid rows 0 and 11: after `3G`, row 11 `code 06`
//!   with no `@@@`, then `[3,0,12,9,3,1]`; after the slice at anchor 1, row 0 `code 01` and row
//!   11 forty `x` then `@@@` at column 37, then `[4,0,16,10,4,1]`; after the slice whose `low` and
//!   `high` are 12, which put the cursor on line 11's first row and had Neovim scroll that line
//!   whole into view, row 0 `<<<` then `x`s and row 11 forty `x` with no `@@@`, then
//!   `[7,40,12,10,11,1]`. PR6 asserts the rows and the markers.
//! - P4: a change of focus between two windows in place runs a refit of the entered window from
//!   its `CursorMoved`, with its cursor unmoved (PR7), as `nix develop --command
//!   tools/nvim-probe.sh --ui 40x12 --wolf --only wolf_refit,wolf_markdown_cursor,flush --ex
//!   'edit p.md' --ex 'call setline(1, ["# H", "", "a1", "a2", "", "b1", "b2"])' --ex 'split'
//!   --ex 'lua wolf_set_in_place(vim.api.nvim_list_wins())' --eval
//!   'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 2},
//!   {3, 5}, {6, 7}})")' --keys 4G --ex 'wincmd w' --ex 'wincmd w'` printed, after the first
//!   `wincmd w`, a flush of both windows' `wolf_refit`, then one of `wolf_markdown_cursor` and
//!   the entered window's `wolf_refit` alone, its cursor line where it was.
//! - P5: `:doautocmd ColorScheme` renders the body again at its tick, and the frame comes to name
//!   the newer body with no refit, as `edit_in_place_bodies.rs`' B4 asserts (PR7).
//! - P6: a cursor that lands in cell 3 or past of the first row of a view that starts inside a
//!   wrapped line, which Neovim marks `<<<` in cells 0 to 2, keeps the view's `skipcol` and stands
//!   on row 0; one that lands in cell 2 has Neovim drop `skipcol` to 0 (PR10).
//!   `nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf --only grid_cursor_goto
//!   "${SETUP[@]}" --keys 3G --keys 10Gj${c}l --eval "$E" --keys 7gk --eval "$E"` printed, with
//!   `c=2`, `[7,40,11,3]`, `grid_cursor_goto [2,1,2]` and `[7,0,7,43]`, and with `c=3`,
//!   `[7,40,11,4]`, `grid_cursor_goto [2,0,3]` and `[7,40,7,44]`. PR10's route, `nix develop
//!   --command tools/nvim-probe.sh --ui 40x12 --wolf --only grid_cursor_goto,wolf_refit
//!   "${SETUP[@]}" --keys 3G --keys 10Gj --eval "$E" --ex 'call cursor(7, 44)' --eval "$E"`,
//!   printed `[7,40,11,1]`, a `wolf_refit` whose `top_line`, `skipcol` and `anchor` read `7,40,5`,
//!   `grid_cursor_goto [2,0,3]` and `[7,40,7,44]`. PR10 asserts the cursor's cell and `skipcol`.
//! - P7: a slice whose cursor lands on the first cell of a view that starts inside a wrapped line
//!   has Neovim drop `skipcol` to 0, and the refit then reports the anchor where the view landed
//!   (PR9). `nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf --only
//!   wolf_refit,grid_cursor_goto "${SETUP[@]}" --keys 3G --ex 'lua
//!   wolf_show_slice(vim.api.nvim_get_current_win(), vim.b.changedtick, 3, 53, 5, 5, 16)' --eval
//!   "$E"` printed the pinned frame `wolf_refit [1000,2,3,3,53,3,53,99,3,0,0,1,0,0,0,"",0,0]`,
//!   the helper's own refit at anchor 5 `wolf_refit [1000,2,3,3,53,3,53,99,7,40,5,1,0,0,0,"",0,0]`,
//!   then `wolf_refit [1000,2,3,3,53,3,53,99,7,0,4,1,0,0,0,"",0,0]`, `grid_cursor_goto [2,1,0]`
//!   and `[7,0,7,41]`. PR9 reads `winsaveview()` before it asserts the frame.
//! - P8: a line taller than the window that a jump makes the view's top line draws no `@@@` in the
//!   window's last row, the cursor on it or not (PR11). `nix develop --command tools/nvim-probe.sh
//!   --ui 40x12 --wolf --only grid_line,grid_cursor_goto --ex 'edit doc.md' --ex "$TALL" --ex 'lua
//!   wolf_set_in_place({ vim.api.nvim_get_current_win() })' --eval
//!   'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 2},
//!   {3, 25}, {26, 26}})")' --keys 3G --eval '"3G"' --keys 7G --eval "$E" --keys 15gj --eval
//!   "$E"` printed, of grid rows 0 and 11: after `3G`, row 11 forty `x` then `@@@` at column 37;
//!   after `7G`, row 11 forty `x` with no `@@@`, then `[7,0,7,1]`; after `15gj`, row 0 `<<<`, row
//!   11 forty `x` with no `@@@`, `grid_cursor_goto [2,11,0]` and `[7,160,7,601]`. PR11 asserts
//!   the last row's text holds no `@@@`.
//!
//! | ID | Test |
//! | --- | --- |
//! | PR1 | [`a_presentation_holds_the_ranges_rows_and_none_below`] |
//! | PR2 | [`a_wide_characters_run_starts_at_its_own_column`] |
//! | PR3 | [`the_cursor_is_presented_only_on_its_windows_grid`] |
//! | PR4 | [`a_runs_colours_are_its_highlights_with_the_default_background_as_none`] |
//! | PR5 | [`every_cell_of_a_run_has_the_runs_highlight`] |
//! | PR6 | [`a_slice_in_a_wrapped_line_presents_no_marker_row`] |
//! | PR7 | [`only_an_act_asks_the_page_to_follow`] |
//! | PR8 | [`the_cursors_row_on_the_windows_last_row_is_presented`] |
//! | PR9 | [`a_slice_neovim_moves_presents_the_rows_where_it_landed`] |
//! | PR10 | [`the_cursors_row_under_neovims_first_row_marker_is_presented_past_it`] |
//! | PR11 | [`a_line_taller_than_the_window_presents_its_last_row`] |
//! | PR12 | [`a_window_shown_whole_presents_its_marked_rows_as_the_grid_holds_them`] |
//! | PR13 | [`a_presentation_holds_its_grids_columns`] |

mod common;

use std::time::Duration;

use serde_json::Value;

use common::{
    edit_in, ex_command, feed, first_pane, focus_pane_now, hold_setting, pane_window, poll_until,
    probe_values, set_setting, split_by_op, start_panes, sync_settle, wait_edit_mode, window_bufnr,
    FlushWaiter,
};
use wolf_core::markdown::active_range::OVERSCAN_ROWS;
use wolf_core::markdown::presentation::build;
use wolf_core::markdown::slice::{PageView, ViewedFrame};
use wolf_core::{
    EditMode, InPlaceFrame, InputEvent, PaneId, Rgb, Snapshot, SplitOrientation, WolfCore,
};

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The name every case's document is written under.
const DOC: &str = "doc.md";

/// PR1's and PR3's document: a heading, two paragraphs of three lines and a last line, every
/// line short and its own, whose units are [`ROWS_UNITS`].
const ROWS_DOC: &str = "# Presented heading\n\nalpha one\nalpha two\nalpha three\n\nbravo one\n\
                        bravo two\nbravo three\n\nlast line\n";

/// The unit table of [`ROWS_DOC`], each unit's `(first_line, last_line)`.
const ROWS_UNITS: [(u32, u32); 4] = [(1, 2), (3, 6), (7, 10), (11, 11)];

/// The first line of the unit after [`ROWS_DOC`]'s unit of lines 3-6.
const NEXT_UNITS_LINE: &str = "bravo one";

/// PR2's document: a heading, a paragraph of one line holding a wide character and a character
/// one cell wide outside ASCII, and a last line, whose units are [`ONE_LINE_UNITS`].
const WIDE_DOC: &str = "# Wide heading\n\nab漢cd ა end\n\nlast line\n";

/// PR4's and PR5's document: a heading, a paragraph of one line in several inline styles and a last line,
/// whose units are [`ONE_LINE_UNITS`].
const STYLED_DOC: &str =
    "# Styled heading\n\nplain **strong** *slanted* ~~struck~~ `code` end\n\nlast line\n";

/// The unit table of [`WIDE_DOC`] and [`STYLED_DOC`].
const ONE_LINE_UNITS: [(u32, u32); 3] = [(1, 2), (3, 4), (5, 5)];

/// A started case: its core and waiter, the first pane and its window, which edits [`DOC`] in
/// place, and the document's buffer.
struct Case {
    core: WolfCore,
    waiter: FlushWaiter,
    pane: PaneId,
    win: i64,
    buf: i64,
}

/// Writes the setting on, starts a core, writes `text` as [`DOC`] into its cwd, edits it in the
/// first pane's window, which must be in place, and asserts as a premise that its body carries
/// `units`. The caller holds [`hold_setting`]'s lock.
fn start_case(text: &str, units: &[(u32, u32)]) -> Case {
    start_case_made(|_, _| text.to_owned(), units)
}

/// [`start_case`] with the document `text` makes from the core and the first pane's window before
/// the window edits it.
fn start_case_made(text: impl FnOnce(&WolfCore, i64) -> String, units: &[(u32, u32)]) -> Case {
    set_setting(true);
    let (core, waiter, cwd, layout) = start_panes();
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    std::fs::write(cwd.join(DOC), text(&core, win)).expect("failed to write the case's document");
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, DOC);
    let buf = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    poll_until(
        &waiter,
        &format!(
            "premise: buffer {buf}'s body to carry the unit table {units:?}; the last \
             observation is the body's"
        ),
        || {
            core.preview_body(buf).map(|body| {
                body.units
                    .iter()
                    .map(|unit| (unit.first_line, unit.last_line))
                    .collect::<Vec<_>>()
            })
        },
        |body| body.as_deref() == Some(units),
    );
    Case {
        core,
        waiter,
        pane,
        win,
        buf,
    }
}

/// Window `win`'s frame in `snap` when it is of buffer `buf`.
fn frame_of_buf(snap: &Snapshot, win: i64, buf: i64) -> Option<InPlaceFrame> {
    snap.in_place_frames
        .get(&win)
        .copied()
        .filter(|frame| frame.source_bufnr == buf)
}

/// Polls, sending no key, until `done` accepts a copy of `core`'s snapshot, and returns that
/// copy. Panics as `poll_until` does, with `observe`'s answer for the last copy.
fn snapshot_where<T: std::fmt::Debug>(
    core: &WolfCore,
    waiter: &FlushWaiter,
    desc: &str,
    observe: impl Fn(&Snapshot) -> T,
    done: impl Fn(&T) -> bool,
) -> Snapshot {
    let mut last: Option<Snapshot> = None;
    poll_until(
        waiter,
        desc,
        || {
            core.sync_panes();
            let snap: Snapshot = (*core.read_snapshot()).clone();
            let seen = observe(&snap);
            last = Some(snap);
            seen
        },
        done,
    );
    last.expect("poll_until observed at least once")
}

/// Polls until window `win`'s frame of the case's buffer names the table lines `table` with its
/// view pinned, anchor `0`, and returns the snapshot that holds it.
fn pinned_on(case: &Case, win: i64, table: (u32, u32)) -> Snapshot {
    snapshot_where(
        &case.core,
        &case.waiter,
        &format!(
            "window {win}'s frame of buffer {} to name the table lines {table:?} with anchor 0; \
             the last observation is its frame",
            case.buf
        ),
        |snap| frame_of_buf(snap, win, case.buf),
        |frame| frame.is_some_and(|f| (f.table_first, f.table_last) == table && f.anchor == 0),
    )
}

/// The presentation `build` answers for window `win` of `snap`, parsed as the page parses it.
/// Panics when it answers none or no JSON.
fn presentation(snap: &Snapshot, win: i64, focused: bool) -> Value {
    let json = build(snap, win, focused).unwrap_or_else(|| {
        panic!(
            "build answered no presentation for window {win}, which has the frame {:?} and the \
             grid {:?}",
            snap.in_place_frames.get(&win),
            snap.grid_for_win(win)
        )
    });
    serde_json::from_str(&json)
        .unwrap_or_else(|e| panic!("build's presentation is not JSON: {e}\n{json}"))
}

/// Window `win`'s grid in `snap`. Panics when it has none.
fn grid_in(snap: &Snapshot, win: i64) -> &wolf_core::Grid {
    snap.grid_for_win(win)
        .and_then(|id| snap.grid(id))
        .unwrap_or_else(|| panic!("premise: window {win} has a grid in the snapshot"))
}

/// The presentation's `lines`, each a list of runs. Panics when it holds none.
fn lines_of(p: &Value) -> Vec<Vec<Value>> {
    p["lines"]
        .as_array()
        .unwrap_or_else(|| panic!("the presentation holds no `lines` list: {p}"))
        .iter()
        .map(|line| {
            line.as_array()
                .unwrap_or_else(|| panic!("a line of the presentation is no list of runs: {line}"))
                .clone()
        })
        .collect()
}

/// A run's whole-number field `key`. Panics when it has none.
fn number(run: &Value, key: &str) -> u64 {
    run[key]
        .as_u64()
        .unwrap_or_else(|| panic!("the run {run} has no whole number `{key}`"))
}

/// `rgb` as the presentation writes a colour, `#rrggbb`, or JSON `null`.
fn hex(rgb: Option<Rgb>) -> Value {
    rgb.map_or(Value::Null, |c| {
        Value::String(format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b))
    })
}

/// The colours and attributes a run of highlight `hl_id` carries in `snap`, as the presentation
/// writes them, with `bg` null where it is the default background.
fn highlight_json(snap: &Snapshot, hl_id: u64) -> Value {
    let defaults = snap.highlights.defaults;
    let style = snap.highlights.resolve(hl_id);
    let bg = if style.bg.is_none() || style.bg == defaults.bg {
        None
    } else {
        style.bg
    };
    serde_json::json!({
        "fg": hex(style.fg),
        "bg": hex(bg),
        "sp": hex(style.special),
        "bold": style.bold,
        "italic": style.italic,
        "underline": style.underline,
        "undercurl": style.undercurl,
        "strikethrough": style.strikethrough,
    })
}

/// A run's colours and attributes, in [`highlight_json`]'s shape.
fn run_json(run: &Value) -> Value {
    serde_json::json!({
        "fg": run["fg"],
        "bg": run["bg"],
        "sp": run["sp"],
        "bold": run["bold"],
        "italic": run["italic"],
        "underline": run["underline"],
        "undercurl": run["undercurl"],
        "strikethrough": run["strikethrough"],
    })
}

/// PR1: the presentation of a pinned range of short lines holds one line per row of the range,
/// each the grid row's text, and no line of the grid below the range.
#[test]
fn a_presentation_holds_the_ranges_rows_and_none_below() {
    let _lock = hold_setting();
    let case = start_case(ROWS_DOC, &ROWS_UNITS);
    feed(&case.core, "4G");
    let snap = pinned_on(&case, case.win, (3, 6));
    let frame = frame_of_buf(&snap, case.win, case.buf).expect("pinned_on returned its frame");
    let grid = grid_in(&snap, case.win);
    let rows = frame.rows as usize;
    assert!(
        rows < grid.rows,
        "premise: the range's {rows} rows leave a row of window {}'s {}-row grid below them; \
         the frame is {frame:?}",
        case.win,
        grid.rows
    );
    assert_eq!(
        grid.row_text(rows).trim_end(),
        NEXT_UNITS_LINE,
        "premise: grid row {rows}, the first below the range, holds the next unit's first line; \
         left is that row's text. The frame is {frame:?}"
    );

    let p = presentation(&snap, case.win, true);
    assert_eq!(
        (
            p["frame"]["version"].as_u64(),
            p["frame"]["first"].as_u64(),
            p["frame"]["last"].as_u64(),
            p["frame"]["rows"].as_u64(),
            p["frame"]["anchor"].as_i64(),
        ),
        (
            Some(frame.body_version),
            Some(u64::from(frame.table_first)),
            Some(u64::from(frame.table_last)),
            Some(u64::from(frame.rows)),
            Some(i64::from(frame.anchor)),
        ),
        "the presentation's frame must be the window's: the body version and the range's table \
         lines, rows and anchor; left is the presentation's (version, first, last, rows, \
         anchor), right the snapshot frame's. The presentation is {p}"
    );
    let lines = lines_of(&p);
    let texts: Vec<String> = lines
        .iter()
        .map(|runs| {
            runs.iter()
                .map(|run| run["text"].as_str().unwrap_or_default())
                .collect::<String>()
        })
        .collect();
    let wanted: Vec<String> = (0..rows)
        .map(|k| grid.row_text(k).trim_end().to_owned())
        .collect();
    assert_eq!(
        texts.iter().map(|t| t.trim_end()).collect::<Vec<_>>(),
        wanted,
        "the presentation must hold one line per row of the range, {rows}, each the grid row's \
         text; left is each line's runs joined and trimmed at the end, right grid rows 0 to \
         {rows}. More lines than rows means rows below the range are presented. The \
         presentation is {p}"
    );
    let starts: Vec<Vec<(u64, u64)>> = lines
        .iter()
        .map(|runs| {
            let mut next = 0;
            runs.iter()
                .map(|run| {
                    let at = (number(run, "col"), next);
                    next = number(run, "col") + number(run, "cells");
                    at
                })
                .collect()
        })
        .collect();
    let misplaced: Vec<(usize, u64, u64)> = starts
        .iter()
        .enumerate()
        .flat_map(|(k, line)| {
            line.iter()
                .filter(|(col, want)| col != want)
                .map(move |&(col, want)| (k, col, want))
        })
        .collect();
    assert!(
        misplaced.is_empty(),
        "on a line of single-cell characters, each run must start at the column after the run \
         before it ends, the first at column 0; each (line, col, wanted col) that does not: \
         {misplaced:?}. The presentation is {p}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR2: a wide character's run starts at its own column and covers both its cells, the run
/// after it starts past them, and a character outside ASCII one cell wide is a run of one cell
/// at its column.
#[test]
fn a_wide_characters_run_starts_at_its_own_column() {
    let _lock = hold_setting();
    let case = start_case(WIDE_DOC, &ONE_LINE_UNITS);
    feed(&case.core, "3G");
    let snap = pinned_on(&case, case.win, (3, 4));
    let grid = grid_in(&snap, case.win);
    let cell = |col: usize| grid.cell(0, col).map(|c| c.text.clone());
    assert_eq!(
        (cell(2), cell(3)),
        (Some("漢".to_owned()), Some(String::new())),
        "premise P1: grid row 0, the paragraph's line, holds `漢` in column 2 and its empty \
         second cell in column 3; left is those two cells' text. Row 0 reads {:?}",
        grid.row_text(0)
    );

    let p = presentation(&snap, case.win, true);
    let lines = lines_of(&p);
    let runs = lines
        .first()
        .unwrap_or_else(|| panic!("the presentation holds no line: {p}"));
    let placed: Vec<(String, u64, u64)> = runs
        .iter()
        .map(|run| {
            (
                run["text"].as_str().unwrap_or_default().to_owned(),
                number(run, "col"),
                number(run, "cells"),
            )
        })
        .collect();
    let wide = placed.iter().position(|(text, _, _)| text == "漢");
    assert_eq!(
        wide.map(|i| (placed[i].1, placed[i].2)),
        Some((2, 2)),
        "line 0 must hold a run of `漢` alone at column 2, two cells wide; left is its (col, \
         cells), None when no run's text is `漢` alone. Its runs as (text, col, cells): \
         {placed:?}"
    );
    let after = wide.and_then(|i| placed.get(i + 1)).map(|run| run.1);
    assert_eq!(
        after,
        Some(4),
        "the run after `漢` must start at column 4, past both its cells; left is its col. Line \
         0's runs as (text, col, cells): {placed:?}"
    );
    let lacking = placed
        .iter()
        .find(|(text, _, _)| text == "ა")
        .map(|run| (run.1, run.2));
    assert_eq!(
        lacking,
        Some((7, 1)),
        "line 0 must hold a run of `ა` alone at column 7, one cell wide; left is its (col, \
         cells), None when no run's text is `ა` alone. Line 0's runs as (text, col, cells): \
         {placed:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR3: with two windows in place on one document, the current window's presentation holds the
/// snapshot's cursor, at its row and column on that window's grid, and the other window's holds
/// none; each carries the focus its caller gives.
#[test]
fn the_cursor_is_presented_only_on_its_windows_grid() {
    let _lock = hold_setting();
    let case = start_case(ROWS_DOC, &ROWS_UNITS);
    let (core, waiter, other) = (&case.core, &case.waiter, case.win);
    feed(core, "4G0lll");
    pinned_on(&case, other, (3, 6));
    let (pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let current = pane_window(&layout, pane);
    feed(core, "4G0lll");
    let snap = snapshot_where(
        core,
        waiter,
        &format!(
            "windows {current} and {other} to hold frames of buffer {} naming the table lines \
             3-6 with anchor 0, and the cursor to stand at row 1, column 3 of window {current}'s \
             grid; the last observation is the two frames, the cursor and that grid",
            case.buf
        ),
        |snap| {
            (
                frame_of_buf(snap, current, case.buf),
                frame_of_buf(snap, other, case.buf),
                snap.cursor,
                snap.grid_for_win(current),
            )
        },
        |(mine, theirs, cursor, grid)| {
            let pinned = |f: &Option<InPlaceFrame>| {
                f.is_some_and(|f| (f.table_first, f.table_last) == (3, 6) && f.anchor == 0)
            };
            pinned(mine)
                && pinned(theirs)
                && Some(cursor.grid) == *grid
                && (cursor.row, cursor.col) == (1, 3)
        },
    );
    let cursor = snap.cursor;
    let shape = snap
        .mode_infos
        .get(cursor.mode_idx)
        .map_or_else(|| "Block".to_owned(), |mode| format!("{:?}", mode.shape));
    let text = grid_in(&snap, current)
        .cell(cursor.row, cursor.col)
        .map(|c| c.text.clone())
        .unwrap_or_default();

    let mine = presentation(&snap, current, true);
    let theirs = presentation(&snap, other, false);
    let presented = &mine["cursor"];
    assert_eq!(
        (
            presented["row"].as_u64(),
            presented["col"].as_u64(),
            presented["shape"].as_str(),
            presented["text"].as_str(),
        ),
        (
            Some(cursor.row as u64),
            Some(cursor.col as u64),
            Some(shape.as_str()),
            Some(text.as_str()),
        ),
        "the current window {current}'s presentation must hold the cursor at the snapshot's row \
         and column on its grid, with its mode's shape and the cell's text; left is the \
         presented (row, col, shape, text), all None when it holds no cursor, right the \
         snapshot's. The presentation is {mine}"
    );
    assert!(
        theirs["cursor"].is_null(),
        "window {other}, not current, must present no cursor, since the snapshot's is on window \
         {current}'s grid; it presents {}",
        theirs["cursor"]
    );
    assert_eq!(
        (mine["focused"].as_bool(), theirs["focused"].as_bool()),
        (Some(true), Some(false)),
        "each presentation's `focused` must be the one its caller gave; left is window \
         {current}'s, built focused, and window {other}'s, built not"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR4: each run's foreground, special colour and attributes are the resolved highlight of the
/// grid cell at its column, and its background too, but none where that is the default.
#[test]
fn a_runs_colours_are_its_highlights_with_the_default_background_as_none() {
    let _lock = hold_setting();
    let case = start_case(STYLED_DOC, &ONE_LINE_UNITS);
    feed(&case.core, "3G");
    let snap = pinned_on(&case, case.win, (3, 4));
    let grid = grid_in(&snap, case.win);
    let defaults = snap.highlights.defaults;
    assert!(
        defaults.bg.is_some(),
        "premise: the editor's default background is known, so a run of it is told from one of \
         another; the defaults read {defaults:?}"
    );

    let p = presentation(&snap, case.win, true);
    let lines = lines_of(&p);
    assert!(
        lines.iter().any(|runs| !runs.is_empty()),
        "premise: the presentation holds a run to judge: {p}"
    );
    let mut misses = Vec::new();
    let mut default_bg = 0;
    for (k, runs) in lines.iter().enumerate() {
        for run in runs {
            let col = number(run, "col") as usize;
            let hl_id = grid.cell(k, col).map_or(0, |c| c.hl_id);
            let wanted = highlight_json(&snap, hl_id);
            if wanted["bg"].is_null() {
                default_bg += 1;
            }
            let read = run_json(run);
            if read != wanted {
                misses.push(format!(
                    "line {k}, col {col}, hl {hl_id}: the run reads {read} and its highlight \
                     resolves to {wanted}"
                ));
            }
        }
    }
    assert!(
        misses.is_empty(),
        "each run's colours and attributes must be its cell's resolved highlight, as #rrggbb, \
         with bg null where it is the default background {}; the runs that differ:\n{}",
        hex(defaults.bg),
        misses.join("\n")
    );
    assert!(
        default_bg > 0,
        "premise: some run's cell resolves to the default background, so a null bg is judged; \
         none does. The presentation is {p}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR5: every cell a run covers, not only its first, resolves to the run's colours and
/// attributes, on a line Neovim colours in more than one highlight, so a run ends where the
/// highlight changes.
#[test]
fn every_cell_of_a_run_has_the_runs_highlight() {
    let _lock = hold_setting();
    let case = start_case(STYLED_DOC, &ONE_LINE_UNITS);
    feed(&case.core, "3G");
    let snap = pinned_on(&case, case.win, (3, 4));
    let grid = grid_in(&snap, case.win);
    let text = grid.row_text(0);
    let styles: Vec<(u64, Value)> = (0..text.trim_end().chars().count().min(grid.cols))
        .filter_map(|col| grid.cell(0, col).map(|c| c.hl_id))
        .map(|hl_id| (hl_id, highlight_json(&snap, hl_id)))
        .collect();
    let mut distinct: Vec<&Value> = styles.iter().map(|(_, style)| style).collect();
    distinct.sort_by_key(|style| style.to_string());
    distinct.dedup();
    assert!(
        distinct.len() >= 2,
        "premise P2: grid row 0, the styled line {text:?}, resolves to at least two styles, so a \
         run that spans a change of highlight is told from one that does not; its cells' \
         (hl_id, style), column by column: {styles:?}"
    );

    let p = presentation(&snap, case.win, true);
    let lines = lines_of(&p);
    let mut judged = 0;
    let mut misses = Vec::new();
    for (k, runs) in lines.iter().enumerate() {
        for run in runs {
            let (col, cells) = (number(run, "col") as usize, number(run, "cells") as usize);
            let read = run_json(run);
            for c in col..col + cells {
                judged += 1;
                let hl_id = grid.cell(k, c).map_or(0, |cell| cell.hl_id);
                let wanted = highlight_json(&snap, hl_id);
                if read != wanted {
                    misses.push(format!(
                        "line {k}, the run at col {col} of {cells} cell(s), its cell {c} of hl \
                         {hl_id}: the run reads {read} and the cell resolves to {wanted}"
                    ));
                }
            }
        }
    }
    assert!(
        judged > 0,
        "premise: the presentation holds a run with a cell to judge: {p}"
    );
    assert!(
        misses.is_empty(),
        "every cell a run covers must resolve to the run's colours and attributes; of {judged} \
         cells judged, those that differ:\n{}\nThe presentation is {p}",
        misses.join("\n")
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- PR6 to PR11: the slice and the marker rows -----------------------------------------------

/// How many `code NN` lines stand before each long line of [`wrap_doc`]. With four, a group
/// takes nine rows, which lets a window of the harness's `DEFAULT_ROWS` start inside a long line
/// and end where a line ends (PR6).
const GROUP_CODE: usize = 4;

/// How many rows each long line of [`wrap_doc`] wraps into.
const LONG_ROWS: usize = 5;

/// How many groups of lines [`wrap_doc`]'s block holds.
const GROUPS: usize = 12;

/// The unit table of [`wrap_doc`]: its heading, its fenced block and its last line.
const WRAP_UNITS: [(u32, u32); 3] = [(1, 2), (3, 65), (66, 66)];

/// PR6, PR9 and PR10's document: a heading, then a fenced block of [`GROUPS`] groups, each
/// [`GROUP_CODE`] lines `code NN` then a line of [`LONG_ROWS`] times `width` `x`, which
/// `linebreak` has no space to break at, then a last line.
fn wrap_doc(width: usize) -> String {
    let mut block = String::new();
    for group in 0..GROUPS {
        for k in 1..=GROUP_CODE {
            block += &format!("code {:02}\n", group * GROUP_CODE + k);
        }
        block += &"x".repeat(LONG_ROWS * width);
        block.push('\n');
    }
    format!("# Wrap heading\n\n```text\n{block}```\n\nend\n")
}

/// Each row of [`wrap_doc`]'s block unit by premise P3, in order: the index of its line in the
/// unit, the rows of that line above it, and that line's rows.
fn wrap_rows() -> Vec<(usize, usize, usize)> {
    let mut heights = vec![1];
    for _ in 0..GROUPS {
        heights.extend([1; GROUP_CODE]);
        heights.push(LONG_ROWS);
    }
    heights.extend([1, 1]);
    heights
        .iter()
        .enumerate()
        .flat_map(|(line, &rows)| (0..rows).map(move |above| (line, above, rows)))
        .collect()
}

/// PR7 and PR8's document: a heading, a fenced code block of the lines `code 001` to `code 120`,
/// several times taller than the window, and a last line, whose units are [`TALL_UNITS`].
fn tall_doc() -> String {
    let lines: String = (1..=120).map(|n| format!("code {n:03}\n")).collect();
    format!("# Tall heading\n\n```text\n{lines}```\n\nend\n")
}

/// The unit table of [`tall_doc`].
const TALL_UNITS: [(u32, u32); 3] = [(1, 2), (3, 125), (126, 126)];

/// Window `win`'s grid columns in `core`'s snapshot. Panics when it has no grid.
fn grid_cols(core: &WolfCore, win: i64) -> usize {
    grid_in(&core.read_snapshot(), win).cols
}

/// Sends the view the page of window `win` answers when its viewport's top lies `top` cells
/// below the top of the slot of `frame`'s range and is `height` cells tall.
fn send_view(core: &WolfCore, win: i64, frame: &InPlaceFrame, top: f64, height: f64) {
    let view = PageView {
        frame: ViewedFrame {
            version: frame.body_version,
            first: frame.table_first,
            last: frame.table_last,
        },
        top,
        height,
        shows: Vec::new(),
        grown: 0.0,
    };
    let view = serde_json::to_string(&view).expect("a page view serializes");
    core.send_input(InputEvent::PageView { win, view });
}

/// The viewport's height in cells, as the page reports it, over a window grid of `rows` rows:
/// the grid less core's overscan.
fn viewport(rows: usize) -> f64 {
    (rows - OVERSCAN_ROWS as usize) as f64
}

/// Polls until the case window's frame of the case's buffer satisfies `done`, and returns the
/// snapshot that holds it.
fn frame_where(case: &Case, desc: &str, done: impl Fn(&InPlaceFrame) -> bool) -> Snapshot {
    snapshot_where(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {} {desc}; the last observation is its frame",
            case.win, case.buf
        ),
        |snap| frame_of_buf(snap, case.win, case.buf),
        |frame| frame.as_ref().is_some_and(&done),
    )
}

/// Each line of `p`, its runs' text joined and trimmed at the end, or `None` for a line of no
/// runs.
fn line_texts(p: &Value) -> Vec<Option<String>> {
    lines_of(p)
        .iter()
        .map(|runs| {
            (!runs.is_empty()).then(|| {
                runs.iter()
                    .map(|run| run["text"].as_str().unwrap_or_default())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
        })
        .collect()
}

/// Sends the case window's view for anchor `anchor`, its top the overscan's upper half below
/// it, against `before`, waits for a frame with another anchor, and asserts as a premise that
/// the view landed at `anchor`. Returns the snapshot that holds that frame, the frame and the
/// window's grid rows.
///
/// The view must cover a row `before`'s frame does not paint, or core asks no slice
/// (specs/edit-in-place.md#the-slice) and the wait times out naming no cause.
fn slice_at(case: &Case, before: &InPlaceFrame, anchor: usize) -> (Snapshot, InPlaceFrame, usize) {
    let rows = grid_in(&case.core.read_snapshot(), case.win).rows;
    let top = anchor + (OVERSCAN_ROWS / 2) as usize;
    send_view(&case.core, case.win, before, top as f64, viewport(rows));
    let snap = frame_where(
        case,
        &format!(
            "to leave anchor {} after a view at top {top}",
            before.anchor
        ),
        |f| f.anchor != before.anchor,
    );
    let frame = frame_of_buf(&snap, case.win, case.buf).expect("frame_where returned its frame");
    assert_eq!(
        usize::try_from(frame.anchor).ok(),
        Some(anchor),
        "premise: a view at top {top} lands the window's view at anchor {anchor}, as asked, \
         since its cursor goes to a line below the view's first; left is the frame's anchor, \
         None below 0. The frame is {frame:?}"
    );
    (snap, frame, rows)
}

/// Starts a case on [`wrap_doc`] at the window's width, moves the cursor to the block's first
/// line and waits for its pinned frame. Asserts as premise P3 that the block takes the rows
/// [`wrap_rows`] maps. Returns the case, that frame, the window grid's rows and the map.
fn start_wrap() -> (Case, InPlaceFrame, usize, Vec<(usize, usize, usize)>) {
    let case = start_case_made(|core, win| wrap_doc(grid_cols(core, win)), &WRAP_UNITS);
    feed(&case.core, "3G");
    let snap = pinned_on(&case, case.win, WRAP_UNITS[1]);
    let frame = frame_of_buf(&snap, case.win, case.buf).expect("pinned_on returned its frame");
    let rows = grid_in(&snap, case.win).rows;
    let map = wrap_rows();
    assert_eq!(
        frame.rows as usize,
        map.len(),
        "premise P3: each long line wraps into {LONG_ROWS} rows of window {}'s columns and every \
         other line of the block takes one; left is the block's rows. The frame is {frame:?}",
        case.win
    );
    (case, frame, rows, map)
}

/// Whether range row `r` of `map` is the last row of its line.
fn ends_line(map: &[(usize, usize, usize)], r: usize) -> bool {
    map[r].1 + 1 == map[r].2
}

/// Whether the row two below range row `r` of `map`, where [`slice_at`]'s view puts the cursor,
/// lies on a later line than `r`'s.
fn cursor_below(map: &[(usize, usize, usize)], r: usize) -> bool {
    map[r].1 + 2 >= map[r].2
}

/// The first anchor of a window of `rows` rows over `map` that starts inside a long line, not
/// its first row, and whose last row ends its line, with rows of the range below it: PR6's view
/// A. Panics as a premise when there is none.
fn inside_anchor(map: &[(usize, usize, usize)], rows: usize) -> usize {
    (1..map.len().saturating_sub(rows))
        .find(|&r| map[r].1 > 0 && cursor_below(map, r) && ends_line(map, r + rows - 1))
        .unwrap_or_else(|| {
            panic!(
                "premise: a window of {rows} rows can start inside a long line and end where a \
                 line ends; the block's rows as (line, rows above, line's rows) are {map:?}"
            )
        })
}

/// PR6: a slice is presented with no run only in a row Neovim marks. One that starts inside a
/// wrapped line, whose first row Neovim marks `<<<`, and whose last row ends its line, presents
/// row 0 with no run and every other row, the last included, as the grid holds it. One that
/// starts at a line's start and whose last row cuts a wrapped line, which Neovim marks `@@@`,
/// presents every row but the last as the grid holds it, and the last with no run.
#[test]
fn a_slice_in_a_wrapped_line_presents_no_marker_row() {
    let _lock = hold_setting();
    let (case, frame, rows, map) = start_wrap();
    let inside = inside_anchor(&map, rows);
    // View B's window lies below view A's, since core asks no slice for a view whose covered rows
    // the page already paints. See specs/edit-in-place.md#the-slice
    let start = (inside + rows..map.len().saturating_sub(rows))
        .find(|&r| map[r].1 == 0 && cursor_below(&map, r) && !ends_line(&map, r + rows - 1))
        .unwrap_or_else(|| {
            panic!(
                "premise: a window of {rows} rows below view A's, anchored at {inside}, can start \
                 at a line's start and end inside a long line, but its end"
            )
        });
    assert!(
        start + rows + 2 * (GROUP_CODE + LONG_ROWS) <= map.len(),
        "premise: two groups of the block lie below the window anchored at {start}, so neither \
         view is clamped to the block's end; the block takes {} rows",
        map.len()
    );

    let (snap, sliced, _) = slice_at(&case, &frame, inside);
    let grid = grid_in(&snap, case.win);
    let foot = grid.row_text(rows - 1);
    assert!(
        sliced.skipcol > 0
            && grid.row_text(0).starts_with("<<<")
            && !foot.trim_end().ends_with("@@@"),
        "premise P3: a view anchored at row {inside}, inside a long line, skips that line's \
         first columns, Neovim marks its first row `<<<`, and its last row, which ends its line, \
         holds no `@@@`; the frame is {sliced:?}, row 0 reads {:?} and row {} {foot:?}",
        grid.row_text(0),
        rows - 1
    );
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    let wanted: Vec<Option<String>> = (0..rows)
        .map(|k| (k > 0).then(|| grid.row_text(k).trim_end().to_owned()))
        .collect();
    assert_eq!(
        (p["frame"]["anchor"].as_i64(), &texts),
        (Some(i64::from(sliced.anchor)), &wanted),
        "a presentation of a view starting inside a wrapped line and ending where a line ends, \
         with rows of the range below the window, must carry the frame's anchor, present row 0, \
         which Neovim marks `<<<`, with no run, and rows 1 to {}, the last included, as the grid \
         holds them; left is its anchor and lines, None for no run, right the frame's anchor and \
         the grid's rows. A None in the last line is a row left out that Neovim did not mark",
        rows - 1
    );
    let marked: Vec<&String> = texts
        .iter()
        .flatten()
        .filter(|t| t.contains("<<<"))
        .collect();
    assert!(
        marked.is_empty(),
        "no presented line may hold Neovim's `<<<`; the lines that do: {marked:?}"
    );

    let (snap, sliced, _) = slice_at(&case, &sliced, start);
    let grid = grid_in(&snap, case.win);
    let foot = grid.row_text(rows - 1);
    assert!(
        sliced.skipcol == 0 && foot.trim_end().ends_with("@@@"),
        "premise P3: a view anchored at row {start}, a line's start, skips no column, and its \
         last row cuts a long line, which Neovim ends with `@@@`; the frame is {sliced:?} and row \
         {} reads {foot:?}",
        rows - 1
    );
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    let wanted: Vec<Option<String>> = (0..rows)
        .map(|k| (k + 1 < rows).then(|| grid.row_text(k).trim_end().to_owned()))
        .collect();
    assert_eq!(
        (p["frame"]["anchor"].as_i64(), &texts),
        (Some(i64::from(sliced.anchor)), &wanted),
        "a presentation of a view starting at a line's start whose last row cuts a wrapped line \
         must carry the frame's anchor, present rows 0 to {} as the grid holds them and row {}, \
         which Neovim marks `@@@`, with no run; left is its anchor and lines, None for no run, \
         right the frame's anchor and the grid's rows. A None in line 0 is a row left out that \
         Neovim did not mark",
        rows - 2,
        rows - 1
    );
    let marked: Vec<&String> = texts
        .iter()
        .flatten()
        .filter(|t| t.contains("@@@"))
        .collect();
    assert!(
        marked.is_empty(),
        "no presented line may hold Neovim's `@@@`; the lines that do: {marked:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The case window's presentation's `frame.act`, read once Neovim has settled, and the
/// presentation.
fn settled_act(case: &Case) -> (u64, Value) {
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let snap: Snapshot = (*case.core.read_snapshot()).clone();
    let p = presentation(&snap, case.win, true);
    let act = p["frame"]["act"]
        .as_u64()
        .unwrap_or_else(|| panic!("the presentation's frame holds no whole-number `act`: {p}"));
    (act, p)
}

/// PR7: the presentation's `frame.act` stays as it was across a change of focus, a view's slice,
/// a colour change and an edit in another pane, none of them the user acting in the case's
/// window, and changes once a typed `l` moves its cursor.
///
/// Each step reads `act` after a settle, so that the refits its event runs have landed: a focus
/// move's from its `CursorMoved`, by premise P4.
#[test]
fn only_an_act_asks_the_page_to_follow() {
    let _lock = hold_setting();
    let case = start_case(&tall_doc(), &TALL_UNITS);
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);
    feed(core, "3G");
    let snap = pinned_on(&case, win, (3, 125));
    let rows = grid_in(&snap, win).rows;
    let (split, _) = split_by_op(core, waiter, SplitOrientation::Vertical);
    focus_pane_now(core, waiter, case.pane);
    let (act, _) = settled_act(&case);

    focus_pane_now(core, waiter, split);
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    focus_pane_now(core, waiter, case.pane);
    let (after, p) = settled_act(&case);
    assert_eq!(
        after, act,
        "(1) a focus move to the split pane and back, which refits window {win} and moves \
         nothing in it, must leave its frame.act as it was; left is the act after, right \
         before. The presentation is {p}"
    );

    let frame = frame_of_buf(&core.read_snapshot(), win, case.buf)
        .unwrap_or_else(|| panic!("window {win}'s frame must stand after the focus moves"));
    let anchor = 50 - OVERSCAN_ROWS / 2;
    send_view(core, win, &frame, 50.0, viewport(rows));
    frame_where(
        &case,
        &format!("to have anchor {anchor} after a view at top 50"),
        |f| i64::from(f.anchor) == i64::from(anchor),
    );
    let (after, p) = settled_act(&case);
    assert_eq!(
        after, act,
        "(2) a view at top 50, whose slice moves window {win}'s cursor into the viewport, must \
         leave its frame.act as it was; left is the act after, right before. The presentation \
         is {p}"
    );

    let version = p["frame"]["version"].as_u64().unwrap_or_default();
    ex_command(core, "doautocmd ColorScheme");
    frame_where(
        &case,
        &format!("to name a body newer than {version} after the colour change, by premise P5"),
        |f| f.body_version > version,
    );
    let (after, p) = settled_act(&case);
    assert_eq!(
        after, act,
        "(3) a colour change, which renders the body again, must leave window {win}'s frame.act \
         as it was; left is the act after, right before. The presentation is {p}"
    );

    let version = p["frame"]["version"].as_u64().unwrap_or_default();
    focus_pane_now(core, waiter, split);
    feed(core, "Gix<Esc>");
    focus_pane_now(core, waiter, case.pane);
    frame_where(
        &case,
        &format!("to name a body newer than {version} after the edit in the split pane"),
        |f| f.body_version > version,
    );
    let (after, p) = settled_act(&case);
    assert_eq!(
        after, act,
        "(4) an edit of the last line in the split pane, then a focus move back, must leave \
         window {win}'s frame.act as it was; left is the act after, right before. The \
         presentation is {p}"
    );

    let col = core.read_snapshot().cursor.col;
    feed(core, "l");
    snapshot_where(
        core,
        waiter,
        &format!(
            "the cursor to stand at column {} of window {win}'s grid after l; the last \
             observation is the cursor and that grid",
            col + 1
        ),
        |snap| (snap.cursor, snap.grid_for_win(win)),
        |(cursor, grid)| Some(cursor.grid) == *grid && cursor.col == col + 1,
    );
    let (after, p) = settled_act(&case);
    assert_ne!(
        after, act,
        "(5) a typed l, which moves window {win}'s cursor, must change its frame.act; left is \
         the act after, right before. The presentation is {p}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// Polls until the snapshot's cursor stands on window `win`'s grid at `(row, col)`, `col` any
/// column for `None`, and returns that snapshot.
fn cursor_at(case: &Case, win: i64, row: usize, col: Option<usize>, after: &str) -> Snapshot {
    snapshot_where(
        &case.core,
        &case.waiter,
        &format!(
            "the cursor to stand at row {row}, column {col:?} of window {win}'s grid after \
             {after}; the last observation is the cursor, that grid and the window's frame"
        ),
        |snap| {
            (
                snap.cursor,
                snap.grid_for_win(win),
                frame_of_buf(snap, win, case.buf),
            )
        },
        |(cursor, grid, frame)| {
            Some(cursor.grid) == *grid
                && cursor.row == row
                && col.is_none_or(|c| cursor.col == c)
                && frame.is_some()
        },
    )
}

/// PR8: with the cursor moved down a range taller than the window, of one-row lines, onto the
/// window's last row while rows of the range lie below it, the presentation draws that row as
/// the grid holds it and presents the cursor there.
#[test]
fn the_cursors_row_on_the_windows_last_row_is_presented() {
    let _lock = hold_setting();
    let case = start_case(&tall_doc(), &TALL_UNITS);
    feed(&case.core, "3G");
    let snap = pinned_on(&case, case.win, TALL_UNITS[1]);
    let rows = grid_in(&snap, case.win).rows;
    let last = rows - 1;
    feed(&case.core, &format!("{}G", 3 + last));
    let snap = cursor_at(&case, case.win, last, None, &format!("{}G", 3 + last));
    let frame = frame_of_buf(&snap, case.win, case.buf).expect("cursor_at returned its frame");
    assert!(
        frame.anchor == 0 && frame.rows as usize > rows,
        "premise: a move onto the window's last row scrolls nothing, so the frame keeps anchor \
         0, and the range's rows lie below the window's {rows}; the frame is {frame:?}"
    );
    let grid = grid_in(&snap, case.win);
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    let want = grid.row_text(last).trim_end().to_owned();
    assert_eq!(
        (
            texts.len(),
            texts.get(last).cloned().flatten(),
            p["cursor"]["row"].as_u64()
        ),
        (rows, Some(want), Some(last as u64)),
        "with the cursor on window {}'s last row, {last}, and rows of the range below it, which \
         Neovim marks with nothing, the presentation must hold {rows} lines, draw line {last} as \
         the grid holds it and present the cursor on it; left is its line count, line {last}'s \
         text, None for no run, and the cursor's row. The presentation is {p}",
        case.win
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR9: a slice whose cursor lands on the first cell of a view inside a wrapped line, which
/// Neovim moves to the line's start, gives a frame of the view where it landed, and a
/// presentation whose rows are the block's rows from that frame's anchor, its first row drawn,
/// since Neovim marks no row 0 of a view that starts at a line's start.
#[test]
fn a_slice_neovim_moves_presents_the_rows_where_it_landed() {
    let _lock = hold_setting();
    let (case, frame, rows, map) = start_wrap();
    let cols = grid_cols(&case.core, case.win);
    let inside = (1..map.len())
        .find(|&r| map[r].1 > 0)
        .expect("the block holds a long line");
    let (line, above) = (map[inside].0, map[inside].1);
    let long_line = WRAP_UNITS[1].0 + line as u32;
    assert!(
        inside + rows <= map.len(),
        "premise: a window of {rows} rows anchored at range row {inside} lies within the block's \
         {} rows, so the slice is not clamped",
        map.len()
    );
    send_view(&case.core, case.win, &frame, inside as f64, rows as f64);
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    let view = probe_values(
        &case.core,
        &["winsaveview().topline", "winsaveview().skipcol"],
        &probe,
    );
    assert_eq!(
        view,
        [long_line.to_string(), "0".to_owned()],
        "premise P7: a view at top {inside}, {above} rows into line {long_line}, as tall as the \
         window, slices at anchor {inside} with the cursor on that row's first cell, and Neovim \
         drops skipcol to 0 at the line's start; left is winsaveview()'s [topline, skipcol]"
    );
    let landed = inside - above;
    let snap = frame_where(
        &case,
        &format!(
            "to report the view where Neovim moved it, top line {long_line}, skipcol 0 and anchor \
             {landed}, the line's first range row, rather than the anchor {inside} the slice \
             asked for"
        ),
        |f| {
            f.top_line == long_line
                && f.skipcol == 0
                && usize::try_from(f.anchor).ok() == Some(landed)
        },
    );
    let sliced = frame_of_buf(&snap, case.win, case.buf).expect("frame_where returned its frame");
    let text = wrap_doc(cols);
    let unit: Vec<&str> = text.lines().skip(WRAP_UNITS[1].0 as usize - 1).collect();
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    let wrong: Vec<(usize, String, String)> = texts
        .iter()
        .enumerate()
        .filter_map(|(k, t)| t.as_ref().map(|t| (k, t)))
        .filter_map(|(k, t)| {
            let anchor =
                usize::try_from(sliced.anchor).expect("frame_where waited for anchor landed");
            let (line, _, line_rows) = map[anchor + k];
            let want = if line_rows > 1 {
                "x".repeat(cols)
            } else {
                unit[line].to_owned()
            };
            (*t != want).then(|| (k, t.clone(), want))
        })
        .collect();
    assert!(
        texts.first().is_some_and(Option::is_some) && wrong.is_empty(),
        "the presentation must draw line 0, since the landed view starts at a line's start, which \
         Neovim marks with nothing, and each line it draws with runs must hold the block's text \
         at range row {landed} plus its index, from the frame's anchor; line 0 reads {:?}, None \
         for no run, and each (line, text, wanted) that does not hold its text: {wrong:?}. The \
         frame is {sliced:?}",
        texts.first()
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR10: with the cursor moved onto the first row of a view inside a wrapped line, which Neovim
/// marks `<<<`, past the marker's cells, the presentation draws that row from the column after
/// the marker, as the grid holds it there, and presents the cursor on it.
#[test]
fn the_cursors_row_under_neovims_first_row_marker_is_presented_past_it() {
    let _lock = hold_setting();
    let (case, frame, rows, map) = start_wrap();
    let (_, sliced, _) = slice_at(&case, &frame, inside_anchor(&map, rows));
    assert!(
        sliced.skipcol > 0,
        "premise P3: PR6's view A skips columns of its top line; the frame is {sliced:?}"
    );
    let marker = "<<<".len();
    let col = sliced.skipcol as usize + marker + 1;
    let jump = format!("call cursor({}, {col})", sliced.top_line);
    ex_command(&case.core, &jump);
    let snap = cursor_at(&case, case.win, 0, Some(marker), &format!(":{jump}"));
    let now = frame_of_buf(&snap, case.win, case.buf).expect("cursor_at returned its frame");
    assert!(
        now.skipcol == sliced.skipcol && now.anchor == sliced.anchor,
        "premise P6: the cursor in cell {marker} of the view's first row keeps the view, \
         skipcol {} at anchor {}; the frame is {now:?}",
        sliced.skipcol,
        sliced.anchor
    );
    let grid = grid_in(&snap, case.win);
    let want: String = grid.row_text(0).chars().skip(marker).collect();
    let p = presentation(&snap, case.win, true);
    let lines = lines_of(&p);
    let first = lines.first().cloned().unwrap_or_default();
    let joined: String = first
        .iter()
        .map(|run| run["text"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        (
            first.first().map(|run| number(run, "col")),
            joined.trim_end(),
            joined.contains("<<<")
        ),
        (Some(marker as u64), want.trim_end(), false),
        "with the cursor on row 0, which Neovim marks `<<<` in its first {marker} cells, line 0 \
         must start its runs at column {marker} and hold the grid's row from there, with no \
         `<<<`; left is its first run's column, None for no run, its runs' text and whether it \
         holds `<<<`. Row 0 reads {:?}",
        grid.row_text(0)
    );
    assert_eq!(
        (p["cursor"]["row"].as_u64(), p["cursor"]["col"].as_u64()),
        (Some(0), Some(marker as u64)),
        "the presentation must hold the cursor at row 0, column {marker}; left is its (row, \
         col), None for no cursor. The presentation is {p}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The line of [`taller_doc`] taller than the window.
const TALLER_LINE: u32 = 7;

/// PR11's document: a heading, then a fenced block of `code 01` to `code 03`, a line of `x`
/// [`TALLER_EXTRA`] rows taller than a window of `rows` rows and `cols` columns, which
/// `linebreak` has no space to break at, `code 04` to `code 20`, and a last line, whose units
/// are [`TALLER_UNITS`].
fn taller_doc(rows: usize, cols: usize) -> String {
    let after: String = (4..=20).map(|n| format!("code {n:02}\n")).collect();
    let long = "x".repeat((rows + TALLER_EXTRA) * cols);
    format!("# Taller heading\n\n```text\ncode 01\ncode 02\ncode 03\n{long}\n{after}```\n\nend\n")
}

/// How many rows [`taller_doc`]'s long line takes beyond the window's.
const TALLER_EXTRA: usize = 8;

/// The unit table of [`taller_doc`].
const TALLER_UNITS: [(u32, u32); 3] = [(1, 2), (3, 26), (27, 27)];

/// PR11: with a line taller than the window made the view's top line, and the cursor moved down
/// it onto the window's last row, which Neovim marks with nothing, the presentation draws that
/// row as the grid holds it and presents the cursor there.
#[test]
fn a_line_taller_than_the_window_presents_its_last_row() {
    let _lock = hold_setting();
    let case = start_case_made(
        |core, win| {
            let snap = core.read_snapshot();
            let grid = grid_in(&snap, win);
            taller_doc(grid.rows, grid.cols)
        },
        &TALLER_UNITS,
    );
    feed(&case.core, "3G");
    let snap = pinned_on(&case, case.win, TALLER_UNITS[1]);
    let rows = grid_in(&snap, case.win).rows;
    let last = rows - 1;
    feed(&case.core, &format!("{TALLER_LINE}G"));
    frame_where(
        &case,
        &format!("to have line {TALLER_LINE}, taller than the window, as its view's top line"),
        |f| f.top_line == TALLER_LINE,
    );
    feed(&case.core, &format!("{last}gj"));
    let snap = cursor_at(&case, case.win, last, None, &format!("{last}gj"));
    let frame = frame_of_buf(&snap, case.win, case.buf).expect("cursor_at returned its frame");
    let grid = grid_in(&snap, case.win);
    let foot = grid.row_text(last);
    assert!(
        frame.top_line == TALLER_LINE
            && frame.skipcol == 0
            && foot.trim_end().ends_with('x')
            && !foot.contains("@@@"),
        "premise P8: after {TALLER_LINE}G and {last}gj the view's top line is line \
         {TALLER_LINE} with no column skipped, and the window's last row, inside that line, \
         holds its `x`s and no `@@@`; the frame is {frame:?} and row {last} reads {foot:?}"
    );
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    assert_eq!(
        (
            texts.get(last).cloned().flatten(),
            p["cursor"]["row"].as_u64()
        ),
        (Some(foot.trim_end().to_owned()), Some(last as u64)),
        "with the top line taller than the window and the cursor on its last row, {last}, which \
         Neovim marks with nothing though rows of the range lie below it, the presentation must \
         draw line {last} as the grid holds it and present the cursor on it; left is line \
         {last}'s text, None for no run, and the cursor's row. The presentation is {p}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR12: a slice that starts inside a wrapped line, whose first row Neovim marks `<<<` (premise
/// P3), then `:%s/zzzq`, a substitute over the buffer that matches nothing, gives a frame that
/// says the window is shown whole with the slice's `skipcol` kept, and its presentation holds
/// every row of the grid as the grid holds it, row 0's `<<<` included, since no refit says where
/// Neovim marks a row while its `:` line is open.
#[test]
fn a_window_shown_whole_presents_its_marked_rows_as_the_grid_holds_them() {
    let _lock = hold_setting();
    let (case, frame, rows, map) = start_wrap();
    let inside = inside_anchor(&map, rows);
    let (_, sliced, _) = slice_at(&case, &frame, inside);
    assert!(
        sliced.skipcol > 0,
        "premise P3: a view anchored at row {inside}, inside a long line, skips that line's first \
         columns; the frame is {sliced:?}"
    );

    feed(&case.core, ":%s/zzzq");
    let snap = frame_where(
        &case,
        "to say it is shown whole with a skipcol above 0 after :%s/zzzq",
        |f| f.whole && f.skipcol > 0,
    );
    let grid = grid_in(&snap, case.win);
    let head = grid.row_text(0);
    assert!(
        head.starts_with("<<<"),
        "premise P3: Neovim marks the first row of the window shown whole `<<<` while the view \
         skips columns of its line; row 0 reads {head:?}"
    );
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    let wanted: Vec<Option<String>> = (0..rows)
        .map(|k| Some(grid.row_text(k).trim_end().to_owned()))
        .collect();
    assert_eq!(
        texts, wanted,
        "the presentation of the window shown whole over a view that starts inside a wrapped line \
         must hold every one of the grid's {rows} rows as the grid holds it, row 0's `<<<` \
         included; left is its lines, None for no run, right the grid's rows. A None in line 0 \
         is the marker row left out as for a pinned window"
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// PR13: the presentation's frame holds the window grid's columns, at which Neovim wraps the
/// range's rows, and holds the fewer columns once the grid is resized narrower.
#[test]
fn a_presentation_holds_its_grids_columns() {
    let _lock = hold_setting();
    let case = start_case(ROWS_DOC, &ROWS_UNITS);
    feed(&case.core, "4G");
    let snap = pinned_on(&case, case.win, (3, 6));
    let (wide, height) = {
        let grid = grid_in(&snap, case.win);
        (grid.cols, grid.rows)
    };
    let p = presentation(&snap, case.win, true);
    assert_eq!(
        p["frame"]["columns"].as_u64(),
        u64::try_from(wide).ok(),
        "the presentation's frame must carry the {wide} columns of window {}'s grid, at which \
         Neovim wrapped the rows; left is its `columns`, None for none. The presentation is {p}",
        case.win
    );

    let narrow = wide.checked_sub(10).filter(|&n| n > 0).unwrap_or_else(|| {
        panic!(
            "premise: window {}'s grid of {wide} columns has more than 10",
            case.win
        )
    });
    let id = snap
        .grid_for_win(case.win)
        .unwrap_or_else(|| panic!("premise: window {} has a grid", case.win));
    case.core.resize_grid(
        id,
        u16::try_from(narrow).expect("a grid's columns fit u16"),
        u16::try_from(height).expect("a grid's rows fit u16"),
    );
    let resized = snapshot_where(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s grid to be {narrow} columns wide with a frame of buffer {}; the last \
             observation is its columns and frame",
            case.win, case.buf
        ),
        |snap| {
            let cols = snap
                .grid_for_win(case.win)
                .and_then(|id| snap.grid(id))
                .map(|grid| grid.cols);
            (cols, frame_of_buf(snap, case.win, case.buf))
        },
        |(cols, frame)| *cols == Some(narrow) && frame.is_some(),
    );
    let p = presentation(&resized, case.win, true);
    assert_eq!(
        p["frame"]["columns"].as_u64(),
        u64::try_from(narrow).ok(),
        "once window {}'s grid is resized from {wide} to {narrow} columns, the presentation's \
         frame must carry {narrow}; left is its `columns`, None for none. {wide} is the grid \
         before the resize. The presentation is {p}",
        case.win
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

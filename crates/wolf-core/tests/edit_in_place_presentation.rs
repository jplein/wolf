//! Integration tests of the presentation core builds of a window of an edit pane that edits in
//! place, `markdown::presentation::build`, by specs/markdown-stylesheet.md#the-presentation,
//! against a real, hermetic Neovim: the grid rows its range takes and none below, a wide
//! character's run at its own column, the cursor only on its own window's grid, each run's
//! colours and attributes those of its highlight, on every cell it covers, no run in a row that
//! holds Neovim's marker of a cut line, and the count of acts that tells the page to follow the
//! cursor.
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
//! `ext_linegrid`, `ext_multigrid`, `ext_popupmenu`, `ext_messages` and `rgb`, as core attaches.
//!
//! - P1: the line `ab漢cd ა end` lays `漢` in column 2 and an empty cell in column 3, its second,
//!   and `ა` in column 7, one cell wide (PR2). PR2 asserts the first two.
//! - P2: with that client spawned at 60 by 20 and `:e doc.md` of [`STYLED_DOC`], the treesitter
//!   highlighter active, grid row 2, the styled line, changes `hl_id` at columns 0, 5, 6, 16, 17,
//!   26, 27, 37, 38 and 44 (PR5). PR5 checks that the line's cells resolve to more than one style.
//! - P3: [`wrap_doc`]'s long lines, of no space, each wrap into [`LONG_ROWS`] rows of the window's
//!   columns; a view that starts inside one begins its first row with `<<<`, and one whose last
//!   row cuts one ends that row with `@@@` (PR6). PR6 asserts the rows and both markers.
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

mod common;

use std::time::Duration;

use serde_json::Value;

use common::{
    edit_in, ex_command, feed, first_pane, focus_pane_now, hold_setting, pane_window, poll_until,
    set_setting, split_by_op, start_panes, sync_settle, wait_edit_mode, window_bufnr, FlushWaiter,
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
            p["frame"]["anchor"].as_u64(),
        ),
        (
            Some(frame.body_version),
            Some(u64::from(frame.table_first)),
            Some(u64::from(frame.table_last)),
            Some(u64::from(frame.rows)),
            Some(u64::from(frame.anchor)),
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

// --- PR6 and PR7: the slice ---------------------------------------------------------------------

/// How many `code NN` lines stand before each long line of [`wrap_doc`].
const GROUP_CODE: usize = 3;

/// How many rows each long line of [`wrap_doc`] wraps into.
const LONG_ROWS: usize = 5;

/// How many groups of lines [`wrap_doc`]'s block holds.
const GROUPS: usize = 12;

/// The unit table of [`wrap_doc`]: its heading, its fenced block and its last line.
const WRAP_UNITS: [(u32, u32); 3] = [(1, 2), (3, 53), (54, 54)];

/// PR6's document: a heading, then a fenced block of [`GROUPS`] groups, each [`GROUP_CODE`] lines
/// `code NN` then a line of [`LONG_ROWS`] times `width` `x`, which `linebreak` has no space to
/// break at, then a last line.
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

/// PR7's document: a heading, a fenced code block of the lines `code 001` to `code 120`, several
/// times taller than the window, and a last line, whose units are [`TALL_UNITS`].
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
        frame.anchor as usize, anchor,
        "premise: a view at top {top} lands the window's view at anchor {anchor}, as asked, \
         since its cursor goes to a line below the view's first; left is the frame's anchor. \
         The frame is {frame:?}"
    );
    (snap, frame, rows)
}

/// PR6: a slice starting inside a wrapped line, whose first row Neovim marks `<<<`, presents
/// that row with no run, and one whose last row cuts a wrapped line, which Neovim marks `@@@`,
/// presents that row with no run, each with the rows between as the grid holds them.
#[test]
fn a_slice_in_a_wrapped_line_presents_no_marker_row() {
    let _lock = hold_setting();
    let case = start_case_made(|core, win| wrap_doc(grid_cols(core, win)), &WRAP_UNITS);
    feed(&case.core, "3G");
    let snap = pinned_on(&case, case.win, (3, 53));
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
    // A view's cursor goes two rows below its first, which must lie on a later line.
    let cursor_below = |r: usize| map[r].1 + 2 >= map[r].2;
    let inside = (1..map.len())
        .find(|&r| map[r].1 > 0 && cursor_below(r))
        .expect("the block holds a long line");
    let cut = (inside + 2..map.len().saturating_sub(rows))
        .find(|&r| cursor_below(r) && map[r + rows - 1].1 + 1 < map[r + rows - 1].2)
        .unwrap_or_else(|| panic!("premise: a window of {rows} rows can end inside a long line"));
    assert!(
        cut + rows + 2 * (GROUP_CODE + LONG_ROWS) <= map.len(),
        "premise: two groups of the block lie below the window anchored at {cut}, so neither \
         view is clamped to the block's end; the block takes {} rows",
        map.len()
    );

    let (snap, sliced, _) = slice_at(&case, &frame, inside);
    let grid = grid_in(&snap, case.win);
    assert!(
        sliced.skipcol > 0 && grid.row_text(0).starts_with("<<<"),
        "premise P3: a view anchored at row {inside}, inside a long line, skips that line's \
         first columns and Neovim marks its first row `<<<`; the frame is {sliced:?} and row 0 \
         reads {:?}",
        grid.row_text(0)
    );
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    let wanted: Vec<Option<String>> = (0..rows - 1)
        .map(|k| (k > 0).then(|| grid.row_text(k).trim_end().to_owned()))
        .collect();
    assert_eq!(
        (p["frame"]["anchor"].as_u64(), texts.get(..rows - 1)),
        (Some(u64::from(sliced.anchor)), Some(&wanted[..])),
        "a presentation of a view starting inside a wrapped line must carry the frame's anchor, \
         present row 0, which Neovim marks `<<<`, with no run, and rows 1 to {} as the grid \
         holds them; left is its anchor and lines 0 to {}, None for no run, right the frame's \
         anchor and the grid's rows",
        rows - 2,
        rows - 2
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

    let (snap, sliced, _) = slice_at(&case, &sliced, cut);
    let grid = grid_in(&snap, case.win);
    let foot = grid.row_text(rows - 1);
    assert!(
        foot.trim_end().ends_with("@@@"),
        "premise P3: a view anchored at row {cut} cuts a long line in its last row, which Neovim \
         ends with `@@@`; the frame is {sliced:?} and row {} reads {foot:?}",
        rows - 1
    );
    let p = presentation(&snap, case.win, true);
    let texts = line_texts(&p);
    let wanted: Vec<Option<String>> = (1..rows)
        .map(|k| (k + 1 < rows).then(|| grid.row_text(k).trim_end().to_owned()))
        .collect();
    assert_eq!(
        (p["frame"]["anchor"].as_u64(), texts.get(1..)),
        (Some(u64::from(sliced.anchor)), Some(&wanted[..])),
        "a presentation of a view whose last row cuts a wrapped line must carry the frame's \
         anchor, present rows 1 to {} as the grid holds them and row {}, which Neovim marks \
         `@@@`, with no run; left is its anchor and lines 1 on, None for no run, right the \
         frame's anchor and the grid's rows",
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
        |f| f.anchor == anchor,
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

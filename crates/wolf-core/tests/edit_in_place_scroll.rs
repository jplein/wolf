//! Integration tests of Vim's scroll commands in a window of an edit pane that edits in place,
//! remapped against the page's viewport by specs/edit-in-place.md#vims-scroll-commands, against a
//! real, hermetic Neovim: `H`, `M` and `L` against the rows a page's view names, with a count,
//! after `d` and in Visual mode, inside a range taller than the window and after an edit the body
//! has not caught up with; the scroll counts `<C-e>`, `<C-y>` and the `z` family raise in the
//! window's frame; `<C-d>`, `<C-u>`, `<C-f>` and `<C-b>` moving the cursor by the page's rows and
//! stopping at the document's end; and Neovim's own keys in a window that shows its plain grid.
//!
//! Every case writes the edit-in-place setting on, so it holds [`hold_setting`]'s lock for its
//! whole run. It writes its document into the cwd as [`DOC`], edits it in the first pane's window,
//! asserts the units its body carries as a premise, and waits for the window's frame of that
//! document's buffer. Before the edit the window shows another listed buffer, which has a frame
//! of its own, so every wait filters frames by the case's buffer.
//!
//! VS1 and VS7 assert only what any client sees, so each also runs through a session server,
//! `<name>_through_server`, whose client's replica must never diverge. The rest run in process
//! alone, since what they assert is Neovim's answer to a key, which a client relays as VS1 covers.
//!
//! ## The page a case describes
//!
//! A case builds the view a page would answer by hand, with [`page_view`], and sends it as a
//! front-end forwards it, then its keys, which the pump sends only once core has handed the view
//! to Neovim. The view names the window's frame, so core hands it on, and its `shows` describes a
//! page of the case's own: [`page_rows`] renders every unit one row tall, but the window's active
//! range, whose slot draws one row per range row. The viewport is [`ROWS`] rows tall, and `shows`
//! holds as many rows above it and below it, `null` past either end of the page. Its `grown` is
//! the slot's rows less the one row the range would take rendered.
//!
//! On that page a step of `<C-d>` or `<C-f>` from the slot's first row lands on the unit that many
//! rows below once the range is rendered one row tall, so a case can say which unit each key lands
//! on, and the view the page answers after a key is the same page scrolled by the key's rows.
//! VS10 and VS11 run on [`list_doc`], whose units are one line each. A case reads the cursor
//! through [`probe_values`], and the scroll counts from the presentation
//! `markdown::presentation::build` answers, as JSON.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim, with `tools/nvim-probe.sh` from the repository root.
//!
//! - P1: Neovim's own `<C-e>` scrolls a window whose buffer is longer than it by one line and
//!   moves no cursor, and Wolf's runtime leaves `scrolloff` at `0`, so Neovim's own `H` lands on
//!   `line('w0')` (VS1, VS12). `E='[mode(1), line("w0"), line("."), col(".")]'; nix develop
//!   --command tools/nvim-probe.sh --wolf --ui 40x12 --only '' --ex 'call setline(1,
//!   map(range(1,60), {_,n -> "  line number " . n}))' --ex 'lua vim.keymap.set({"n","x"},
//!   "<C-e>", function() vim.cmd("normal! " .. (vim.v.count > 0 and vim.v.count or "") ..
//!   vim.keycode("<C-e>")) end)' --keys '5G06l' --eval "$E" --keys '<C-e>' --eval "$E" --keys
//!   '3<C-e>' --eval "$E" --keys 'V<C-e>' --eval "$E" --eval '[&startofline, &scrolloff,
//!   &smoothscroll, &wrap]'` printed `["n",1,5,7]`, `["n",2,5,7]`, `["n",5,5,7]`,
//!   `["V",6,6,7]` and `[0,0,1,1]`.
//! - P2: `:normal!` run from a mapping keeps the column a cursor moved by lines lands on, so a
//!   key that moves the cursor by `j` or `k` comes back to its column (VS9, VS10).
//!   `E='[mode(1), line("v"), line("."), col("."), getcurpos()[4]]'; nix develop --command
//!   tools/nvim-probe.sh --wolf --ui 40x12 --only '' --ex 'call setline(1, map(range(1,30), {_,n
//!   -> "  line number " . n}))' --ex 'xnoremap Q <Cmd>normal! 5j<CR>' --ex 'xnoremap R <Cmd>lua
//!   vim.api.nvim_win_set_cursor(0, {20, 9})<CR>' --keys '3G08l' --keys VQ --eval "$E" --keys
//!   '<Esc>' --keys '3G08l' --keys vR --eval "$E" --keys '<Esc>' --ex 'nnoremap Q <Cmd>normal!
//!   5j<CR>' --keys '3G011l' --keys 'Q' --eval "$E"` printed `["V",3,8,9,9]`, `["v",3,20,10,10]`
//!   and `["n",8,8,12,12]`.
//! - P3: a mapping that calls `nvim__redraw` with `flush = true` is followed by a flush though
//!   nothing on screen changed, so a scroll count a key raises reaches a published frame (VS7,
//!   VS8).
//!   `nix develop --command tools/nvim-probe.sh --ui 40x12 --wolf --only
//!   wolf_refit,stand_in,grid_cursor_goto,win_viewport,flush --ex 'edit units.md' --ex 'call
//!   setline(1, ["First unit,", "two lines.", "", "Second unit,", "its end.", "", "Third."])'
//!   --ex 'lua wolf_set_in_place({ vim.api.nvim_get_current_win() })' --eval
//!   'luaeval("wolf_set_unit_table(vim.api.nvim_get_current_buf(), vim.b.changedtick, {{1, 3},
//!   {4, 6}, {7, 7}})")' --ex 'nnoremap <C-e> <Cmd>lua vim.rpcnotify(0, "stand_in",
//!   vim.fn.line(".")) vim.api.nvim__redraw({ win = vim.api.nvim_get_current_win(), valid = true,
//!   flush = true })<CR>' --eval '"alone"' --keys '<C-e>'` printed, after the key, `stand_in
//!   [1]`, a `win_viewport` and a `flush`.
//! - P4: after `<Esc>` ends Visual mode, `line("'<")` and `line("'>")` are the first and last
//!   line of the selection and the cursor stays on the line it ended on (VS4).
//!   `E='[line("'"'"'<"), line("'"'"'>"), line("."), visualmode()]'; nix develop --command
//!   tools/nvim-probe.sh --ui 40x12 --only '' --ex 'call setline(1, map(range(1,30), {_,n ->
//!   "line " . n}))' --keys 7G --keys V5j --keys '<Esc>' --eval "$E" --keys 12G --keys v9k --keys
//!   '<Esc>' --eval "$E"` printed `[7,12,12,"V"]` and `[3,12,3,"v"]`.
//! - P5: `runtime/nvim/init.lua` sets `linebreak`, so [`tall_doc`]'s line of no space wraps at the
//!   window's width; VS5 reads its rows through `nvim_win_text_height` before it expects them.
//!
//! | ID | Test |
//! | --- | --- |
//! | VS1 | [`h_m_and_l_land_on_the_lines_the_view_names`] |
//! | VS2 | [`a_count_counts_rows_from_the_top_and_the_bottom`] |
//! | VS3 | [`dl_deletes_linewise_to_the_line_l_names`] |
//! | VS4 | [`in_visual_mode_h_and_l_extend_the_selection`] |
//! | VS5 | [`h_into_a_tall_range_lands_on_the_line_neovim_shows_at_that_row`] |
//! | VS6 | [`after_an_edit_above_l_lands_on_the_same_text`] |
//! | VS7 | [`the_scroll_keys_raise_the_frames_scroll_once_each`] |
//! | VS8 | [`z_enter_z_dot_and_z_minus_move_to_the_first_non_blank`] |
//! | VS9 | [`ctrl_d_then_ctrl_u_returns_the_cursor_to_its_line`] |
//! | VS10 | [`ctrl_f_and_ctrl_b_step_a_viewport_less_two_rows`] |
//! | VS11 | [`ctrl_d_at_the_documents_end_moves_on_to_the_last_line_and_stops`] |
//! | VS12 | [`in_a_plain_window_each_key_is_neovims_own`] |
//! | VS13 | [`a_view_of_another_buffer_than_the_window_shows_is_none`] |
//! | VS14 | [`a_view_held_for_an_unlisted_window_is_none`] |

mod common;

use std::path::PathBuf;

use serde_json::{json, Value};

use common::{
    ctrl, edit_in, ex_command, feed, first_pane, flip, focus_pane_now, hold_setting, pane_window,
    poll_synced, probe_values, set_setting, split_by_op, start_panes, start_served_panes,
    wait_edit_mode, window_bufnr, FlushWaiter, Panes, HOLD,
};
use wolf_core::markdown::presentation::build;
use wolf_core::{CoreApi, EditMode, InPlaceFrame, InputEvent, Key, PaneId, SplitOrientation};

/// The name every case's document is written under.
const DOC: &str = "doc.md";

/// A file that is not Markdown, which VS12 edits in place.
const NOTES: &str = "notes.txt";

/// The viewport's whole rows in every view a case sends, its `height` in cells.
const ROWS: usize = 10;

// --- The documents ----------------------------------------------------------------------------

/// How many paragraphs [`paras_doc`] holds.
const PARAS: u32 = 40;

/// The paragraph of [`paras_doc`] whose line is indented, so its first non-blank is column 3.
const INDENTED: u32 = 4;

/// The line paragraph `k` of [`paras_doc`] stands on.
fn para_line(k: u32) -> u32 {
    2 * k + 1
}

/// The text of paragraph `k` of [`paras_doc`].
fn para_text(k: u32) -> String {
    let indent = if k == INDENTED { "  " } else { "" };
    format!("{indent}para {k:02}")
}

/// A heading, then [`PARAS`] one-line paragraphs, each followed by a blank line but the last,
/// whose units are [`paras_units`].
fn paras_doc() -> String {
    let paras: Vec<String> = (1..=PARAS).map(para_text).collect();
    format!("# Scroll heading\n\n{}\n", paras.join("\n\n"))
}

/// The unit table of [`paras_doc`]: the heading's, each paragraph's with its blank line, and the
/// last paragraph's alone.
fn paras_units() -> Vec<(u32, u32)> {
    let mut units = vec![(1, 2)];
    units.extend((1..PARAS).map(|k| (para_line(k), para_line(k) + 1)));
    units.push((para_line(PARAS), para_line(PARAS)));
    units
}

/// How many items [`list_doc`] holds.
const ITEMS: u32 = 40;

/// A tight list of [`ITEMS`] items, item `k` on line `k`, then two blank lines, which the last
/// item's unit owns. Its units are [`list_units`].
fn list_doc() -> String {
    let items: String = (1..=ITEMS).map(|k| format!("- item {k:02}\n")).collect();
    format!("{items}\n\n")
}

/// The unit table of [`list_doc`]: each item's line, and the last item's with the blank lines.
fn list_units() -> Vec<(u32, u32)> {
    let mut units: Vec<(u32, u32)> = (1..ITEMS).map(|k| (k, k)).collect();
    units.push((ITEMS, ITEMS + 2));
    units
}

/// The line of [`tall_doc`] that no space breaks, so it wraps at the window's width.
const LONG_LINE: u32 = 7;

/// [`tall_doc`]'s line after [`LONG_LINE`].
const AFTER_LONG: &str = "after long";

/// A heading, then a fenced code block taller than the window whose fifth line is
/// [`LONG_LINE`], then a last line. Its units are [`TALL_UNITS`].
fn tall_doc() -> String {
    let lines: String = (4..=40).map(|n| format!("code {n:02}\n")).collect();
    let long = "x".repeat(250);
    format!(
        "# Tall heading\n\n```text\ncode 01\ncode 02\ncode 03\n{long}\n{AFTER_LONG}\n\
         {lines}```\n\nend\n"
    )
}

/// The unit table of [`tall_doc`].
const TALL_UNITS: [(u32, u32); 3] = [(1, 2), (3, 47), (48, 48)];

// --- The case ---------------------------------------------------------------------------------

/// A started case: its core and waiter, its cwd, the first pane and its window, which edits
/// [`DOC`] in place, the document's buffer and a probe file.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    cwd: PathBuf,
    pane: PaneId,
    win: i64,
    buf: i64,
    _probe_dir: tempfile::TempDir,
    probe: PathBuf,
}

/// Writes the setting on, starts a core from `start`, writes `text` as [`DOC`] into its cwd, edits
/// it in the first pane's window, which must be in place, asserts as a premise that its body
/// carries `units`, and waits for the window's frame of the document. The caller holds
/// [`hold_setting`]'s lock.
fn start_case<C: CoreApi>(start: fn() -> Panes<C>, text: &str, units: &[(u32, u32)]) -> Case<C> {
    set_setting(true);
    let (core, waiter, cwd, layout) = start();
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    std::fs::write(cwd.join(DOC), text).expect("failed to write the case's document");
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, DOC);
    let buf = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    poll_synced(
        &core,
        &waiter,
        &format!(
            "premise: buffer {buf}'s body to carry the unit table {units:?}; the last \
             observation is the body's"
        ),
        |c| {
            c.preview_body(buf).map(|body| {
                body.units
                    .iter()
                    .map(|unit| (unit.first_line, unit.last_line))
                    .collect::<Vec<_>>()
            })
        },
        |body| body.as_deref() == Some(units),
    );
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    let case = Case {
        core,
        waiter,
        cwd,
        pane,
        win,
        buf,
        _probe_dir: probe_dir,
        probe,
    };
    wait_unit(&case, units[0]);
    case
}

/// Polls, with no key sent, until the case window's frame is of the case's buffer and names the
/// table lines `unit`, and returns it.
fn wait_unit<C: CoreApi>(case: &Case<C>, unit: (u32, u32)) -> InPlaceFrame {
    let (win, buf) = (case.win, case.buf);
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {win}'s frame of buffer {buf} to name the table lines {unit:?}; the last \
             observation is its frame"
        ),
        |c| c.read_snapshot().in_place_frames.get(&win).copied(),
        |frame| {
            frame.is_some_and(|f| f.source_bufnr == buf && (f.table_first, f.table_last) == unit)
        },
    )
    .expect("the poll returned only once the window had the frame")
}

/// The values of `exprs` in the case's Neovim, read after every key sent before.
fn read<C: CoreApi>(case: &Case<C>, exprs: &[&str]) -> Vec<String> {
    probe_values(&case.core, exprs, &case.probe)
}

/// The cursor's `[line('.'), col('.')]`, read after every key sent before.
fn cursor_at<C: CoreApi>(case: &Case<C>) -> Vec<String> {
    read(case, &["line('.')", "col('.')"])
}

/// `[line, col]` as [`cursor_at`] reads it.
fn at(line: u32, col: u32) -> Vec<String> {
    vec![line.to_string(), col.to_string()]
}

/// Sends `keys` as [`feed`] does, and each `<C-x>` in them as Ctrl and that character.
fn press<C: CoreApi>(core: &C, keys: &str) {
    let mut rest = keys;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<C-") {
            let c = after
                .chars()
                .next()
                .expect("a `<C-` is followed by its key");
            let tail = &after[c.len_utf8()..];
            let tail = tail
                .strip_prefix('>')
                .unwrap_or_else(|| panic!("`<C-{c}` in {keys:?} is not closed by `>`"));
            core.send_input(ctrl(Key::Char(c)));
            rest = tail;
        } else {
            let end = rest[1..].find("<C-").map_or(rest.len(), |i| i + 1);
            feed(core, &rest[..end]);
            rest = &rest[end..];
        }
    }
}

// --- The page ---------------------------------------------------------------------------------

/// The rows of a page that renders each of `units` one row tall, top to bottom, as `shows` names
/// them: `{line: first}` for each, but the unit `active` names, which the slot draws as its
/// `rows` rows, `{row: 0}` to `{row: rows - 1}`.
fn page_rows(units: &[(u32, u32)], active: (u32, u32), rows: u32) -> Vec<Value> {
    units
        .iter()
        .flat_map(|&unit| {
            if unit == active {
                (0..rows).map(|r| json!({ "row": r })).collect::<Vec<_>>()
            } else {
                vec![json!({ "line": unit.0 })]
            }
        })
        .collect()
}

/// The index in `page` of the slot's first row.
fn slot_index(page: &[Value]) -> usize {
    page.iter()
        .position(|row| row.get("row").is_some())
        .expect("a page of page_rows holds the slot")
}

/// The view `page` answers with row `top` of it at the viewport's top, against `frame`: [`ROWS`]
/// rows in the viewport, as many above and below, `null` past the page's ends, `top` in cells
/// below the slot's top, and `grown` the slot's rows less the one row [`page_rows`] renders every
/// other unit in.
fn page_view(frame: &InPlaceFrame, page: &[Value], top: usize) -> String {
    let shows: Vec<Value> = (0..3 * ROWS)
        .map(|i| {
            (top + i)
                .checked_sub(ROWS)
                .and_then(|at| page.get(at))
                .cloned()
                .unwrap_or(Value::Null)
        })
        .collect();
    let slot = slot_index(page);
    let slot_rows = page.iter().filter(|row| row.get("row").is_some()).count();
    json!({
        "frame": {
            "version": frame.body_version,
            "first": frame.table_first,
            "last": frame.table_last,
        },
        "top": top as f64 - slot as f64,
        "height": ROWS as f64,
        "shows": shows,
        "grown": slot_rows as f64 - 1.0,
    })
    .to_string()
}

/// Sends `view` for the case's window, as a front-end forwards the page's answer.
fn send_view<C: CoreApi>(case: &Case<C>, view: String) {
    case.core.send_input(InputEvent::PageView {
        win: case.win,
        view,
    });
}

/// Sends the view of a page of `units` whose slot draws `frame`'s range, with the slot's first
/// row `row` rows below the viewport's top.
fn view_slot_at<C: CoreApi>(
    case: &Case<C>,
    units: &[(u32, u32)],
    frame: &InPlaceFrame,
    row: usize,
) {
    let page = page_rows(units, (frame.table_first, frame.table_last), frame.rows);
    let top = slot_index(&page) - row;
    send_view(case, page_view(frame, &page, top));
}

// --- The scroll counts ------------------------------------------------------------------------

/// The scroll counts of the case window's presentation, as `build` writes them, or `Null` when it
/// answers no presentation.
fn scroll_counts<C: CoreApi>(core: &C, win: i64) -> Value {
    build(&core.read_snapshot(), win, true)
        .and_then(|json| serde_json::from_str::<Value>(&json).ok())
        .map_or(Value::Null, |p| p["frame"]["scroll"].clone())
}

/// Polls, with no key sent, until the case window's scroll counts have a `seq` of at least
/// `seq`, and returns them.
fn wait_seq<C: CoreApi>(case: &Case<C>, seq: u64) -> Value {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s presentation's frame.scroll.seq to reach {seq}; the last observation is \
             its frame.scroll",
            case.win
        ),
        |c| scroll_counts(c, case.win),
        |scroll| scroll["seq"].as_u64().is_some_and(|s| s >= seq),
    )
}

/// The scroll counts `{seq, cells, align, to}` as the presentation writes them.
fn counts(seq: u64, cells: i64, align: u64, to: Option<&str>) -> Value {
    json!({ "seq": seq, "cells": cells, "align": align, "to": to })
}

// --- VS1 ---------------------------------------------------------------------------------------

/// VS1.
#[test]
fn h_m_and_l_land_on_the_lines_the_view_names() {
    let _lock = hold_setting();
    let case = hml_case(start_panes);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// VS1 through a session server: VS1's steps, and the client's replica never diverged from the
/// server's.
#[test]
fn h_m_and_l_land_on_the_lines_the_view_names_through_server() {
    let _lock = hold_setting();
    let case = hml_case(start_served_panes);
    let divergences = case.core.divergences();
    assert_eq!(
        divergences, 0,
        "the client's replica must fold every frame as the server published it, with no resync; \
         left is how many digests disagreed with it"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// VS1's body: with no view held `H` is Neovim's own, on the line of the window's first row.
/// Then a view whose rows 0, 4 and 9 name the paragraphs 1, [`INDENTED`] and 9, with the
/// cursor's unit, paragraph 3, in the slot at rows 2 and 3, puts `H`, `M` and `L` on the first
/// non-blank of each. Returns the case.
fn hml_case<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    let case = start_case(start, &paras_doc(), &paras_units());
    let start_line = para_line(3) + 1;
    feed(&case.core, &format!("{start_line}G"));
    let frame = wait_unit(&case, (para_line(3), start_line));
    feed(&case.core, "H");
    let own = read(&case, &["line('.')", "line('w0')"]);
    assert_eq!(
        own,
        [para_line(3).to_string(), para_line(3).to_string()],
        "with no view held, H must be Neovim's own and move the cursor from line {start_line} to \
         the window's first line, the range's first, {}; left is [line('.'), line('w0')]. A \
         line('.') of {start_line} means H did nothing",
        para_line(3)
    );

    view_slot_at(&case, &paras_units(), &frame, 2);
    let mut landed = Vec::new();
    for key in ["H", "M", "L"] {
        feed(&case.core, key);
        landed.push(cursor_at(&case));
    }
    assert_eq!(
        landed,
        [
            at(para_line(1), 1),
            at(para_line(INDENTED), 3),
            at(para_line(9), 1)
        ],
        "after a view naming paragraph 1 at row 0, {INDENTED} at row 4 and 9 at row 9, of 10 \
         rows, H, M and L must each put the cursor on that paragraph's line at its first \
         non-blank; left is [line, col] after each. H on {} is Neovim's own H, which ignored the \
         view; M on {} picked the middle as row 5; column 1 for M is no first non-blank",
        para_line(3),
        para_line(5)
    );
    case
}

// --- VS2 ---------------------------------------------------------------------------------------

/// VS2: `3H` and `2L` count rows from the viewport's top and bottom, and with a view at the
/// document's end, whose last rows are `null`, `L` lands on the last row that is not and `M` on
/// the middle one of those that are not.
#[test]
fn a_count_counts_rows_from_the_top_and_the_bottom() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let units = paras_units();
    feed(&case.core, &format!("{}G", para_line(15)));
    let frame = wait_unit(&case, (para_line(15), para_line(15) + 1));
    view_slot_at(&case, &units, &frame, 4);
    feed(&case.core, "3H");
    let three_h = cursor_at(&case);
    feed(&case.core, "2L");
    let two_l = cursor_at(&case);
    assert_eq!(
        (three_h, two_l),
        (at(para_line(13), 1), at(para_line(18), 1)),
        "with paragraphs 11 to 14 at rows 0 to 3, the cursor's paragraph 15 in the slot at rows \
         4 and 5, and 16 to 19 at rows 6 to 9, 3H must land on row 2's paragraph 13, line {}, \
         and 2L on row 8's paragraph 18, line {}; left is [line, col] after each. Line {} for \
         3H is row 0's, Neovim's own 3H lands on line {}, and line {} for 2L is row 9's",
        para_line(13),
        para_line(18),
        para_line(11),
        para_line(15) + 2,
        para_line(19)
    );

    feed(&case.core, &format!("{}G", para_line(30)));
    let frame = wait_unit(&case, (para_line(30), para_line(30) + 1));
    let page = page_rows(&units, (frame.table_first, frame.table_last), frame.rows);
    let top = page.len() - (ROWS - 3);
    send_view(&case, page_view(&frame, &page, top));
    feed(&case.core, "L");
    let l = cursor_at(&case);
    feed(&case.core, "M");
    let m = cursor_at(&case);
    assert_eq!(
        (l, m),
        (at(para_line(PARAS), 1), at(para_line(37), 1)),
        "at the document's end, with paragraphs 34 to 40 at rows 0 to 6 and rows 7 to 9 null, L \
         must land on row 6's paragraph 40, line {}, and M on the middle of the 7 rows that are \
         not null, row 3's paragraph 37, line {}; left is [line, col] after each. Line {} for M \
         is the middle of all 10 rows, row 4",
        para_line(PARAS),
        para_line(37),
        para_line(38)
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS3 ---------------------------------------------------------------------------------------

/// VS3: `dL` from column 3 of a paragraph above row 9's deletes the whole lines from the cursor's
/// to row 9's, as a linewise motion does.
#[test]
fn dl_deletes_linewise_to_the_line_l_names() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let from = para_line(3);
    feed(&case.core, &format!("{from}G0ll"));
    let frame = wait_unit(&case, (from, from + 1));
    view_slot_at(&case, &paras_units(), &frame, 2);
    feed(&case.core, "dL");
    let to = para_line(9);
    let lines = read(
        &case,
        &["line('$')", "getline(6)", "getline(7)", "getline(8)"],
    );
    let left = paras_doc().lines().count() as u32 - (to - from + 1);
    assert_eq!(
        lines,
        [
            left.to_string(),
            String::new(),
            String::new(),
            para_text(10)
        ],
        "dL from column 3 of line {from} must delete lines {from} to {to}, row 9's, whole, \
         leaving {left} lines, line 6 and line 7 blank and line 8 {:?}; left is [line('$'), \
         getline(6), getline(7), getline(8)]. A line 7 that starts `pa` is a characterwise \
         delete, and {from} lines fewer a delete to another line",
        para_text(10)
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS4 ---------------------------------------------------------------------------------------

/// VS4: in Visual mode `L` extends a linewise selection to row 9's line, and `H` a characterwise
/// one up to row 0's, each keeping the selection's start and kind.
#[test]
fn in_visual_mode_h_and_l_extend_the_selection() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let from = para_line(3);
    feed(&case.core, &format!("{from}G"));
    let frame = wait_unit(&case, (from, from + 1));
    let last = read(&case, &["line('w$')"]);
    let (top, bottom) = (para_line(1), para_line(9));
    assert_ne!(
        last,
        [bottom.to_string()],
        "premise: the window's own last line differs from row 9's line {bottom}, so Neovim's own \
         L is told from the view's; left is line('w$')"
    );
    view_slot_at(&case, &paras_units(), &frame, 2);
    let ends = ["line(\"'<\")", "line(\"'>\")", "line('.')", "visualmode()"];

    feed(&case.core, "VL<Esc>");
    let down = read(&case, &ends);
    assert_eq!(
        down,
        [
            from.to_string(),
            bottom.to_string(),
            bottom.to_string(),
            "V".to_owned()
        ],
        "VL from line {from} must extend a linewise selection from line {from} to row 9's line \
         {bottom} and leave the cursor there, by premise P4; left is [line(\"'<\"), \
         line(\"'>\"), line('.'), visualmode()] after <Esc>. An end of {last:?} is Neovim's own \
         L, which ignored the view"
    );

    feed(&case.core, "vH<Esc>");
    let up = read(&case, &ends);
    assert_eq!(
        up,
        [
            top.to_string(),
            bottom.to_string(),
            top.to_string(),
            "v".to_owned()
        ],
        "vH from line {bottom} must extend a characterwise selection up to row 0's line {top} \
         and leave the cursor there; left is [line(\"'<\"), line(\"'>\"), line('.'), \
         visualmode()] after <Esc>. Both ends on {bottom} is Neovim's own H, the window's first \
         line being the cursor's"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS5 ---------------------------------------------------------------------------------------

/// VS5: in a code block taller than the window, whose line [`LONG_LINE`] wraps, a view inside the
/// slot whose row 0 is the range row of the next line's first row puts `H` on that next line.
#[test]
fn h_into_a_tall_range_lands_on_the_line_neovim_shows_at_that_row() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &tall_doc(), &TALL_UNITS);
    let block = TALL_UNITS[1];
    feed(&case.core, &format!("{}G", block.0));
    let frame = wait_unit(&case, block);
    let height = |first: u32, last: u32| {
        format!(
            "luaeval(\"vim.api.nvim_win_text_height(0, {{start_row = {}, end_row = {}}}).all\")",
            first - 1,
            last - 1
        )
    };
    let rows = read(
        &case,
        &[
            &height(LONG_LINE, LONG_LINE),
            &height(block.0, LONG_LINE),
            "winheight(0)",
        ],
    );
    let [long, above_next, window]: [u32; 3] = rows
        .iter()
        .map(|v| v.parse().expect("each height reads as a whole number"))
        .collect::<Vec<u32>>()
        .try_into()
        .expect("three values were read");
    assert!(
        long >= 2 && frame.rows > window && above_next + (ROWS as u32) < window,
        "premise P5: line {LONG_LINE} wraps, the block is taller than the window and a viewport \
         of {ROWS} rows from the next line's first row lies within the window's rows, so core \
         asks Neovim for no slice; line {LONG_LINE} takes {long} rows, the block {} rows, the \
         lines from {} through {LONG_LINE} {above_next} rows and the window {window} rows",
        frame.rows,
        block.0
    );

    let page = page_rows(&TALL_UNITS, block, frame.rows);
    let top = slot_index(&page) + above_next as usize;
    send_view(&case, page_view(&frame, &page, top));
    let still = read(&case, &["line('.')"]);
    assert_eq!(
        still,
        [block.0.to_string()],
        "premise: the view moved no cursor, so H's landing is its own; left is line('.')"
    );
    feed(&case.core, "H");
    let landed = read(&case, &["line('.')", "getline('.')"]);
    assert_eq!(
        landed,
        [(LONG_LINE + 1).to_string(), AFTER_LONG.to_owned()],
        "a view whose row 0 is range row {above_next}, the first row of line {}, must put H on \
         that line; left is [line('.'), getline('.')]. Line {LONG_LINE} is the wrapped line \
         above it, a row counted as its last; line {} is Neovim's own H",
        LONG_LINE + 1,
        block.0
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS6 ---------------------------------------------------------------------------------------

/// VS6: with the unit table held, a view naming paragraph 9 at row 9, then a line opened above
/// paragraph 9, `L` lands on paragraph 9's text, one line below the line the view's table names.
#[test]
fn after_an_edit_above_l_lands_on_the_same_text() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let from = para_line(3);
    feed(&case.core, &format!("{from}G"));
    let frame = wait_unit(&case, (from, from + 1));
    ex_command(&case.core, HOLD);
    view_slot_at(&case, &paras_units(), &frame, 2);
    let named = para_line(9);
    feed(&case.core, &format!("{named}GOopened<Esc>"));
    let opened = read(&case, &[&format!("getline({named})")]);
    assert_eq!(
        opened,
        ["opened"],
        "premise: the line opened above paragraph 9 stands on line {named}; left is its text"
    );
    feed(&case.core, "L");
    let landed = read(&case, &["line('.')", "getline('.')"]);
    assert_eq!(
        landed,
        [(named + 1).to_string(), para_text(9)],
        "after a line opened above paragraph 9, which the view names by its table line {named}, \
         L must land on the paragraph's text, now on line {}; left is [line('.'), \
         getline('.')]. Line {named}, `opened`, is the table line taken as the buffer's",
        named + 1
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS7 ---------------------------------------------------------------------------------------

/// VS7.
#[test]
fn the_scroll_keys_raise_the_frames_scroll_once_each() {
    let _lock = hold_setting();
    let case = scroll_keys_case(start_panes);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// VS7 through a session server: VS7's steps read from the client's presentation, and the
/// client's replica never diverged from the server's.
#[test]
fn the_scroll_keys_raise_the_frames_scroll_once_each_through_server() {
    let _lock = hold_setting();
    let case = scroll_keys_case(start_served_panes);
    let divergences = case.core.divergences();
    assert_eq!(
        divergences, 0,
        "the client's replica must fold every frame as the server published it, with no resync; \
         left is how many digests disagreed with it"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// VS7's body: from counts of 0, `<C-e>`, `3<C-e>`, `<C-y>`, `zt`, `zz`, `zb` and, in Visual
/// mode, `<C-e>` each raise `seq` by one, move `cells` by their count, or set it to 0 and name
/// the alignment, and move no cursor. Returns the case.
fn scroll_keys_case<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    let case = start_case(start, &paras_doc(), &paras_units());
    let line = para_line(3);
    feed(&case.core, &format!("{line}G0ll"));
    wait_unit(&case, (line, line + 1));
    let before = cursor_at(&case);
    assert_eq!(
        (before, scroll_counts(&case.core, case.win)),
        (at(line, 3), counts(0, 0, 0, None)),
        "premise: the cursor stands on line {line}, column 3, and the window's scroll counts are \
         all 0 before any key; left is [line, col] and the presentation's frame.scroll"
    );
    let steps: [(&str, Value); 7] = [
        ("<C-e>", counts(1, 1, 0, None)),
        ("3<C-e>", counts(2, 4, 0, None)),
        ("<C-y>", counts(3, 3, 0, None)),
        ("zt", counts(4, 0, 4, Some("top"))),
        ("zz", counts(5, 0, 5, Some("middle"))),
        ("zb", counts(6, 0, 6, Some("bottom"))),
        ("V<C-e><Esc>", counts(7, 1, 6, Some("bottom"))),
    ];
    for (n, (keys, want)) in steps.into_iter().enumerate() {
        press(&case.core, keys);
        let seq = n as u64 + 1;
        let scroll = wait_seq(&case, seq);
        let cursor = cursor_at(&case);
        assert_eq!(
            (scroll, cursor),
            (want, at(line, 3)),
            "after {keys}, key {seq} of the run, the presentation's frame.scroll must count one \
             more command, move cells by the key's count or set it to 0 at an alignment that it \
             names, and the cursor must stay on line {line}, column 3; left is frame.scroll and \
             [line, col]. A seq above {seq} counts a key twice; cells of the count before is a \
             key that scrolled nothing"
        );
    }
    case
}

// --- VS8 ---------------------------------------------------------------------------------------

/// VS8: `z<CR>`, `z.` and `z-` on an indented line from its column 1 name the top, the middle and
/// the bottom and leave the cursor on the line's first non-blank; `3zt` moves the cursor to line
/// 3, keeping its column.
#[test]
fn z_enter_z_dot_and_z_minus_move_to_the_first_non_blank() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let line = para_line(INDENTED);
    feed(&case.core, &format!("{line}G0"));
    wait_unit(&case, (line, line + 1));
    let steps: [(&str, Value, Vec<String>); 4] = [
        ("z<CR>", counts(1, 0, 1, Some("top")), at(line, 3)),
        ("0z.", counts(2, 0, 2, Some("middle")), at(line, 3)),
        ("0z-", counts(3, 0, 3, Some("bottom")), at(line, 3)),
        ("0lll3zt", counts(4, 0, 4, Some("top")), at(3, 4)),
    ];
    for (n, (keys, want, cursor)) in steps.into_iter().enumerate() {
        press(&case.core, keys);
        let scroll = wait_seq(&case, n as u64 + 1);
        let landed = cursor_at(&case);
        assert_eq!(
            (scroll, landed),
            (want, cursor),
            "after {keys} on line {line}, {:?}, the presentation's frame.scroll must name the \
             alignment and the cursor stand where the key puts it; left is frame.scroll and \
             [line, col]. Column 1 after a z<CR>, z. or z- is no first non-blank, and line {line} \
             after 3zt is a count the key ignored",
            para_text(INDENTED)
        );
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS9 to VS11: the steps of a viewport ------------------------------------------------------

/// The column of the lines of [`paras_doc`] and [`list_doc`] the cases of the steps start on.
const STEP_COL: u32 = 6;

/// Moves the cursor to item `item` of [`list_doc`], column [`STEP_COL`], and returns its frame.
fn to_item<C: CoreApi>(case: &Case<C>, item: u32) -> InPlaceFrame {
    feed(&case.core, &format!("{item}G0{}l", STEP_COL - 1));
    wait_unit(case, (item, item))
}

/// Moves the cursor to paragraph `k`'s line of [`paras_doc`], column [`STEP_COL`], and returns
/// its frame.
fn to_para<C: CoreApi>(case: &Case<C>, k: u32) -> InPlaceFrame {
    let line = para_line(k);
    feed(&case.core, &format!("{line}G0{}l", STEP_COL - 1));
    wait_unit(case, (line, line + 1))
}

/// VS9: on one-line paragraphs, whose slot draws the paragraph and its blank line as two rows
/// and so stands a row taller than the paragraph rendered, `<C-d>` from paragraph 10 at row 2
/// moves the cursor to paragraph 15, the unit 5 rows below once paragraph 10 is rendered one row
/// tall, and `cells` by 5. After the view of the page with paragraph 15's slot at row 2, `<C-u>`
/// brings it back to paragraph 10, column [`STEP_COL`], and `cells` to 0.
#[test]
fn ctrl_d_then_ctrl_u_returns_the_cursor_to_its_line() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let units = paras_units();
    let frame = to_para(&case, 10);
    view_slot_at(&case, &units, &frame, 2);
    press(&case.core, "<C-d>");
    let cells = wait_seq(&case, 1)["cells"].clone();
    let down = cursor_at(&case);
    assert_eq!(
        (down, cells),
        (at(para_line(15), STEP_COL), json!(5)),
        "<C-d> with paragraph 10's two-row slot at rows 2 and 3 of 10 must move the cursor half \
         the viewport, 5 rows of the page with paragraph 10 rendered one row tall, to paragraph \
         15, line {}, at its column, and cells by 5; left is [line, col] and \
         frame.scroll.cells. Line {} is paragraph 14, 5 rows counting the slot's second row, and \
         line {} is paragraph 16, a step of 6",
        para_line(15),
        para_line(14),
        para_line(16)
    );

    let frame = wait_unit(&case, (para_line(15), para_line(15) + 1));
    view_slot_at(&case, &units, &frame, 2);
    press(&case.core, "<C-u>");
    let cells = wait_seq(&case, 2)["cells"].clone();
    let up = cursor_at(&case);
    assert_eq!(
        (up, cells),
        (at(para_line(10), STEP_COL), json!(0)),
        "after the view of the page scrolled 5 rows, paragraph 15's slot at row 2, <C-u> must \
         bring the cursor back to paragraph 10, line {}, at its column, and cells back to 0; \
         left is [line, col] and frame.scroll.cells. Line {} is paragraph 9, a step of 6 rows, \
         and a line below paragraph 15's slot is a step up moved down by the slot's grown row",
        para_line(10),
        para_line(9)
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// VS10: `<C-f>` from item 10 at row 1 moves the cursor a viewport less two rows, 8, to item 18;
/// after the view of the page scrolled by those rows `<C-b>` brings it back; and `2<C-f>` takes
/// no count.
#[test]
fn ctrl_f_and_ctrl_b_step_a_viewport_less_two_rows() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &list_doc(), &list_units());
    let units = list_units();
    let frame = to_item(&case, 10);
    view_slot_at(&case, &units, &frame, 1);
    press(&case.core, "<C-f>");
    let cells = wait_seq(&case, 1)["cells"].clone();
    let forward = cursor_at(&case);
    assert_eq!(
        (forward, cells),
        (at(18, STEP_COL), json!(8)),
        "<C-f> with item 10 at row 1 of 10 must move the cursor 8 rows, to item 18 at its \
         column, and cells by 8; left is [line, col] and frame.scroll.cells. Item 19 is a step \
         of 9 rows"
    );

    let frame = wait_unit(&case, (18, 18));
    view_slot_at(&case, &units, &frame, 1);
    press(&case.core, "<C-b>");
    let cells = wait_seq(&case, 2)["cells"].clone();
    let back = cursor_at(&case);
    assert_eq!(
        (back, cells),
        (at(10, STEP_COL), json!(0)),
        "after the view of the page scrolled 8 rows, item 18 at row 1, <C-b> must bring the \
         cursor back to item 10 at its column, and cells back to 0; left is [line, col] and \
         frame.scroll.cells"
    );

    let frame = wait_unit(&case, (10, 10));
    view_slot_at(&case, &units, &frame, 1);
    press(&case.core, "2<C-f>");
    let cells = wait_seq(&case, 3)["cells"].clone();
    let counted = cursor_at(&case);
    assert_eq!(
        (counted, cells),
        (at(18, STEP_COL), json!(8)),
        "2<C-f> must land where <C-f> does, item 18, and move cells by 8; left is [line, col] \
         and frame.scroll.cells. Item 26 is a count taken as two steps"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// VS11: at the page's end, `<C-d>` from item 34 at row 3 lands on item 39; from there its step
/// falls past the page's end, so the next lands on the buffer's last line, a blank line no unit
/// starts on, and the one after stays there.
#[test]
fn ctrl_d_at_the_documents_end_moves_on_to_the_last_line_and_stops() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &list_doc(), &list_units());
    let units = list_units();
    let last = ITEMS + 2;
    let total = read(&case, &["line('$')"]);
    assert!(
        total == [last.to_string()] && units.iter().all(|&(first, _)| first != last),
        "premise: the buffer's last line is {last}, which no unit starts on; left is line('$') \
         {total:?} and the units are {units:?}"
    );
    let mut frame = to_item(&case, 34);
    let steps = [
        (
            "from item 34 at row 3, 5 rows down on item 39",
            39,
            (39, 39),
        ),
        (
            "from item 39, whose step falls past the page's end, on the buffer's last line",
            last,
            (ITEMS, last),
        ),
        (
            "from the buffer's last line, there again",
            last,
            (ITEMS, last),
        ),
    ];
    for (seq, (what, line, next)) in steps.into_iter().enumerate() {
        let page = page_rows(&units, (frame.table_first, frame.table_last), frame.rows);
        send_view(&case, page_view(&frame, &page, page.len() - ROWS));
        press(&case.core, "<C-d>");
        wait_seq(&case, seq as u64 + 1);
        let landed = read(&case, &["line('.')"]);
        assert_eq!(
            landed,
            [line.to_string()],
            "with the page scrolled to its end, <C-d> {} must land {what}, line {line}; left is \
             line('.'). Line 1 is a row past the end taken as the page's top",
            seq + 1
        );
        frame = wait_unit(&case, next);
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS12 --------------------------------------------------------------------------------------

/// VS12: in a plain pane on the buffer a pane in place shows, `<C-e>` scrolls Neovim's window by
/// one line and `H` lands on its first line; in a pane in place on a file that is not Markdown,
/// `<C-e>` scrolls Neovim's window by one line.
#[test]
fn in_a_plain_window_each_key_is_neovims_own() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let (core, waiter) = (&case.core, &case.waiter);
    let (pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let plain = pane_window(&layout, pane);
    flip(core, "the split pane from in place to plain");
    poll_synced(
        core,
        waiter,
        &format!(
            "premise: window {plain} to leave the in_place list while window {} stays; the last \
             observation is whether each is listed",
            case.win
        ),
        |c| {
            let snap = c.read_snapshot();
            (
                snap.in_place.contains_key(&plain),
                snap.in_place.contains_key(&case.win),
            )
        },
        |listed| *listed == (false, true),
    );
    feed(core, "20G");
    let before = read(&case, &["line('w0')"]);
    press(core, "<C-e>");
    let after = read(&case, &["line('w0')", "line('.')"]);
    assert_ne!(
        after[0], after[1],
        "premise: the cursor stands below window {plain}'s first line, so H has a line to move \
         to; left is line('w0') and right line('.') after <C-e>"
    );
    feed(core, "H");
    let h = read(&case, &["line('.')", "line('w0')"]);
    let raised = before[0].parse::<u32>().map(|w| (w + 1).to_string());
    assert_eq!(
        (Ok(after[0].clone()), h[0] == h[1]),
        (raised, true),
        "in plain window {plain} on the buffer window {} shows in place, <C-e> must be Neovim's \
         own, raising line('w0') by one from {before:?}, and H must land on line('w0'); left is \
         line('w0') after <C-e>, [line, line('w0')] then {after:?}, and whether H's line is \
         line('w0'), [line, line('w0')] {h:?}",
        case.win
    );

    focus_pane_now(core, waiter, case.pane);
    let notes: String = (1..=60).map(|k| format!("note {k:02}\n")).collect();
    std::fs::write(case.cwd.join(NOTES), notes).expect("failed to write the notes file");
    edit_in(core, waiter, case.win, NOTES);
    let (mode, _) = wait_edit_mode(core, waiter, case.pane, "the pane on notes.txt");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: pane {} edits in place while window {} shows {NOTES}, so core keeps the window \
         in the list it gives Neovim, though the snapshot's in_place map lacks it",
        case.pane,
        case.win
    );
    let before = read(&case, &["line('w0')"]);
    press(core, "<C-e>");
    let after = read(&case, &["line('w0')"]);
    let raised = before[0].parse::<u32>().map(|w| (w + 1).to_string());
    assert_eq!(
        Ok(after[0].clone()),
        raised,
        "in window {}, in place on {NOTES}, which is not Markdown, <C-e> must be Neovim's own and \
         raise line('w0') by one from {before:?}; left is line('w0') after it",
        case.win
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- VS13 and VS14: a view held for no page -----------------------------------------------------

/// The Markdown file VS13 edits in the case's window after the view is held.
const OTHER: &str = "other.md";

/// VS13: a view held for the window while it showed [`DOC`] is none once the window shows
/// another buffer, so `H` there is Neovim's own and lands on the window's first line.
#[test]
fn a_view_of_another_buffer_than_the_window_shows_is_none() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);
    let start_line = para_line(3) + 1;
    feed(core, &format!("{start_line}G"));
    let frame = wait_unit(&case, (para_line(3), start_line));
    view_slot_at(&case, &paras_units(), &frame, 2);
    feed(core, "H");
    let held = cursor_at(&case);
    assert_eq!(
        held,
        at(para_line(1), 1),
        "premise: the view naming paragraph 1 at row 0 is held for window {win} on {DOC}, so H \
         lands on line {}; left is [line, col]",
        para_line(1)
    );
    feed(core, &format!("{start_line}G"));

    std::fs::write(case.cwd.join(OTHER), paras_doc()).expect("failed to write the other file");
    edit_in(core, waiter, win, OTHER);
    let other = window_bufnr(core, win).expect("edit_in returned only once the window showed it");
    let units = paras_units();
    poll_synced(
        core,
        waiter,
        &format!(
            "premise: buffer {other}'s body to carry the unit table {units:?} and window {win}'s \
             frame to be of it; the last observation is the body's table and the frame's buffer"
        ),
        |c| {
            (
                c.preview_body(other).map(|body| {
                    body.units
                        .iter()
                        .map(|unit| (unit.first_line, unit.last_line))
                        .collect::<Vec<_>>()
                }),
                c.read_snapshot()
                    .in_place_frames
                    .get(&win)
                    .map(|f| f.source_bufnr),
            )
        },
        |(body, framed)| body.as_deref() == Some(&units[..]) && *framed == Some(other),
    );
    let line = para_line(9);
    feed(core, &format!("{line}G"));
    poll_synced(
        core,
        waiter,
        &format!(
            "window {win}'s frame of buffer {other} to name the table lines {line}-{}; the last \
             observation is its frame",
            line + 1
        ),
        |c| c.read_snapshot().in_place_frames.get(&win).copied(),
        |f| {
            f.is_some_and(|f| {
                f.source_bufnr == other && (f.table_first, f.table_last) == (line, line + 1)
            })
        },
    );
    feed(core, "H");
    let landed = read(&case, &["line('.')", "line('w0')"]);
    assert_eq!(
        landed,
        [line.to_string(), line.to_string()],
        "in window {win} on {OTHER}, the view held while it showed {DOC} must count as none, so \
         H is Neovim's own and stays on the window's first line, paragraph 9's {line}; left is \
         [line('.'), line('w0')]. A line('.') of {} is the view of the other buffer taken as \
         this one's",
        para_line(1)
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// VS14: `wolf_set_page_view` for a window outside the list core gives Neovim holds nothing, so
/// once the window is listed again `H` in it is Neovim's own and lands on its first line.
#[test]
fn a_view_held_for_an_unlisted_window_is_none() {
    let _lock = hold_setting();
    let case = start_case(start_panes, &paras_doc(), &paras_units());
    let (core, waiter) = (&case.core, &case.waiter);
    let start_line = para_line(3) + 1;
    feed(core, &format!("{start_line}G"));
    let frame = wait_unit(&case, (para_line(3), start_line));
    let (pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let plain = pane_window(&layout, pane);
    let listed = |want: bool, what: &str| {
        poll_synced(
            core,
            waiter,
            &format!(
                "premise: window {plain} to be {what} the in_place list with a frame of buffer {} \
                 or none; the last observation is whether it is listed and its frame's buffer",
                case.buf
            ),
            |c| {
                let snap = c.read_snapshot();
                (
                    snap.in_place.contains_key(&plain),
                    snap.in_place_frames.get(&plain).map(|f| f.source_bufnr),
                )
            },
            |(is, framed)| *is == want && (!want || *framed == Some(case.buf)),
        );
    };
    flip(core, "the split pane from in place to plain");
    listed(false, "out of");

    let units = paras_units();
    let page = page_rows(&units, (frame.table_first, frame.table_last), frame.rows);
    let view = page_view(&frame, &page, slot_index(&page) - 2);
    ex_command(
        core,
        &format!(
            "lua wolf_set_page_view({plain}, {}, [[{view}]])",
            frame.tick
        ),
    );
    flip(core, "the split pane from plain back in place");
    listed(true, "back in");
    let line = para_line(9);
    feed(core, &format!("{line}G"));
    poll_synced(
        core,
        waiter,
        &format!(
            "window {plain}'s frame of buffer {} to name the table lines {line}-{}; the last \
             observation is its frame",
            case.buf,
            line + 1
        ),
        |c| c.read_snapshot().in_place_frames.get(&plain).copied(),
        |f| {
            f.is_some_and(|f| {
                f.source_bufnr == case.buf && (f.table_first, f.table_last) == (line, line + 1)
            })
        },
    );
    feed(core, "H");
    let landed = read(&case, &["line('.')", "line('w0')"]);
    assert_eq!(
        landed,
        [line.to_string(), line.to_string()],
        "in window {plain}, listed again, the view wolf_set_page_view was given while it was \
         unlisted must hold nothing, so H is Neovim's own and stays on the window's first line, \
         paragraph 9's {line}; left is [line('.'), line('w0')]. A line('.') of {} is the view \
         held for the unlisted window",
        para_line(1)
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

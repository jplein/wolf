//! Integration tests of the unit marks Neovim keeps for a buffer an edit pane edits in place, by
//! specs/init-lua-contract.md#wolf_set_unit_tablebuf-tick-units, against a real, hermetic Neovim:
//! the table core offers with each body it publishes, taken only at the buffer's `changedtick`;
//! the lookup `wolf_units_at` as the user edits between two tables; the marks going with the last
//! in-place window and coming back with it, and after a restart; and the tick a body carries.
//!
//! Every case writes the edit-in-place setting on, so it holds [`hold_setting`]'s lock for its
//! whole run. A poll calls `sync_panes` before it reads ([`poll_synced`]), since an in-process
//! core tells Neovim which windows edit in place only from its caller's thread. The lookup is read
//! through [`probe_values`], typed after every key the case sent before it.
//!
//! A case that edits between two tables first types [`HOLD`], which keeps core's later tables
//! from Neovim, so that its answers are those of the marks the first table left.
//!
//! A case whose assertions hold for any client takes any `CoreApi` and runs twice: `<name>` on a
//! `WolfCore` in process, and `<name>_through_server` on a `SessionClient` through a session
//! server. M8 runs in process alone, for the reason `edit_in_place_page.rs`'s I11 gives.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim with `tools/nvim-probe.sh`, with a unit table taken on
//! [`DOC_TEXT`] by the lookup's own code, as plan 1 of the task w03 records.
//!
//! - P1: a mark's end at `(line_count, 0)` is accepted, and `o` on the last line moves it.
//! - P2: for each edit of [`EDITS`], its keys leave the cursor on the line the row gives and the
//!   marks so that the lookup answers the row's units there, and its `u` likewise. M2 asserts
//!   each cursor line.
//! - P3: `ggOtop<Esc>` opens a line no mark covers, and `ggdd` leaves the first unit's mark
//!   covering no line (M3).
//! - P4: `vim.json.encode({})` prints `[]`, so an empty answer parses as a list.
//! - P5: `:e` of a loaded buffer no window shows shows that buffer again, unread, so M6's version
//!   stays. M6 asserts the buffer number and the version.
//! - P6: `:doautocmd ColorScheme` makes core render every page source again, as
//!   `preview_push.rs` relies on too (M10).
//! - P7: `nvim_buf_set_lines` on a buffer that is not current fires no `TextChanged` while it
//!   stays so, so core's `markdown_ticks` keeps the tick it had. M10 asserts it.
//!
//! | ID | Test |
//! | --- | --- |
//! | M1 | [`a_table_at_the_buffers_tick_is_taken_and_one_at_another_is_dropped`] |
//! | M2 | [`the_lookup_follows_each_edit_between_two_tables`] |
//! | M3 | [`a_line_no_mark_covers_takes_the_nearest_unit_above_or_the_first`] |
//! | M4 | [`a_blank_line_in_a_paragraph_is_one_unit_until_the_next_table`] |
//! | M5 | [`the_marks_go_when_the_pane_flips_plain_and_come_back_with_it`] |
//! | M6 | [`the_marks_go_when_the_window_shows_another_buffer_and_come_back`] |
//! | M7 | [`two_in_place_windows_on_one_buffer_keep_one_set_of_marks`] |
//! | M8 | [`the_marks_come_back_after_a_restart_with_no_edit`] |
//! | M9 | [`neovim_takes_the_table_of_the_body_core_published`] |
//! | M10 | [`a_body_read_ahead_of_its_report_carries_its_texts_tick`] |

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::{
    ch, edit_in, ex_command, first_pane, flip, grid_of_win, hold_setting, key, pane_window,
    poll_synced, poll_until, preview_in_another_pane, probe_values, self_sigkill, set_setting,
    split_by_op, start_panes, start_served_panes, sync_settle, wait_edit_mode, window_bufnr,
    window_file, FlushWaiter,
};
use wolf_core::{CoreApi, EditMode, Key, Liveness, PaneLayout, SplitOrientation};

/// How long a body that must not be rendered again, or an edit that must not be reported, is
/// given to be anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file most cases edit in place.
const DOC: &str = "doc.md";

/// A file that is not Markdown.
const NOTES: &str = "notes.txt";

/// [`DOC`]'s text: a heading, a paragraph, a table and a last paragraph, whose units are
/// [`DOC_UNITS`].
const DOC_TEXT: &str =
    "# Heading\nalpha\nbravo\ncharlie\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nlast\n";

/// The unit table of [`DOC_TEXT`], each unit's `(first_line, last_line)`.
const DOC_UNITS: [(u32, u32); 4] = [(1, 1), (2, 5), (6, 9), (10, 10)];

/// M9's document, holding each leaf `wolf_core::markdown::unit_table`'s doc names: a heading, a
/// paragraph of two lines, a fenced code block, a raw-markup block, a thematic break, a table, a
/// tight list item with a nested item, an empty list item, a loose item and a paragraph inside a
/// block quote.
const LEAVES_TEXT: &str = concat!(
    "# Heading\n",
    "first line\n",
    "second line\n",
    "\n",
    "```\n",
    "fenced code\n",
    "```\n",
    "\n",
    "<div>\n",
    "raw markup\n",
    "</div>\n",
    "\n",
    "---\n",
    "\n",
    "| a | b |\n",
    "| - | - |\n",
    "| 1 | 2 |\n",
    "\n",
    "- tight item\n",
    "  - nested item\n",
    "-\n",
    "\n",
    "1. loose item\n",
    "\n",
    "2. second loose item\n",
    "\n",
    "> quoted paragraph\n",
);

/// The `:lua` line that holds every table core offers from here on: it keeps `init.lua`'s helper
/// as `_G.wolf_test_take`, and a wrapper in its place keeps the last offer's arguments in
/// `_G.wolf_test_held` and answers that it took it. Core looks the helper up by its global name
/// at each offer.
const HOLD: &str = "lua _G.wolf_test_take = _G.wolf_test_take or wolf_set_unit_table; \
     _G.wolf_test_held = nil; \
     wolf_set_unit_table = function(...) _G.wolf_test_held = { ... }; return true end";

/// The `:lua` line that puts `init.lua`'s helper back after [`HOLD`] and replays the last offer
/// it held.
const RELEASE: &str = "lua wolf_set_unit_table = _G.wolf_test_take; \
     if _G.wolf_test_held then \
     wolf_set_unit_table((table.unpack or unpack)(_G.wolf_test_held)) end";

/// A unit as the lookup answers it: `(first, last, table_first, table_last)`.
type Lines = (u32, u32, u32, u32);

/// One unit `wolf_units_at` answers: its lines as the buffer stands, its lines in the table its
/// mark came from, and that table's tick.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    first: u32,
    last: u32,
    table_first: u32,
    table_last: u32,
    tick: u64,
}

/// Each of `units` as an [`Answer`] from the table at `tick`.
fn at_tick(units: &[Lines], tick: u64) -> Vec<Answer> {
    units
        .iter()
        .map(|&(first, last, table_first, table_last)| Answer {
            first,
            last,
            table_first,
            table_last,
            tick,
        })
        .collect()
}

/// The answers of a JSON list the lookup encoded. Panics naming `json` when it is not one.
fn parse_answers(json: &serde_json::Value) -> Vec<Answer> {
    let list = json
        .as_array()
        .unwrap_or_else(|| panic!("the lookup's answer is no JSON list: {json}"));
    list.iter()
        .map(|unit| {
            let field = |name: &str| {
                unit.get(name)
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_else(|| panic!("the lookup's unit {unit} has no number {name}"))
            };
            let line = |name: &str| {
                u32::try_from(field(name))
                    .unwrap_or_else(|_| panic!("the lookup's unit {unit} has {name} past u32"))
            };
            Answer {
                first: line("first"),
                last: line("last"),
                table_first: line("table_first"),
                table_last: line("table_last"),
                tick: field("tick"),
            }
        })
        .collect()
}

/// Parses `text`, a value a probe read, as JSON. Panics naming `text` when it is none.
fn parse_json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("the probe read no JSON ({e}): {text}"))
}

/// The lookup's answer for buffer `buf` at the line the Lua expression `line_expr` gives.
fn units_at<C: CoreApi>(core: &C, buf: i64, line_expr: &str, probe: &Path) -> Vec<Answer> {
    let expr = format!("luaeval(\"vim.json.encode(wolf_units_at({buf}, {line_expr}))\")");
    let json = probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    parse_answers(&parse_json(&json))
}

/// The current window's cursor line and the lookup's answer for buffer `buf` there, read in one
/// probe.
fn cursor_units<C: CoreApi>(core: &C, buf: i64, probe: &Path) -> (u32, Vec<Answer>) {
    let expr = format!("luaeval(\"vim.json.encode(wolf_units_at({buf}, vim.fn.line('.')))\")");
    let values = probe_values(core, &["line('.')", &expr], probe);
    let line = values[0]
        .parse()
        .unwrap_or_else(|e| panic!("line('.') read {:?}, which is no line ({e})", values[0]));
    (line, parse_answers(&parse_json(&values[1])))
}

/// The lookup's answer for every line of buffer `buf`, in order, read in one probe.
fn every_line<C: CoreApi>(core: &C, buf: i64, probe: &Path) -> Vec<Vec<Answer>> {
    let expr = format!(
        "luaeval(\"vim.json.encode(vim.tbl_map(function(l) return wolf_units_at({buf}, l) end, \
         vim.fn.range(1, vim.api.nvim_buf_line_count({buf}))))\")"
    );
    let json = probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    let json = parse_json(&json);
    json.as_array()
        .unwrap_or_else(|| panic!("the lookup over every line is no JSON list: {json}"))
        .iter()
        .map(parse_answers)
        .collect()
}

/// Offers `init.lua`'s `wolf_set_unit_table` buffer `buf`'s table `table_lua`, a Lua list of
/// `{ first_line, last_line }`, at the tick the Lua expression `tick_expr` gives, and returns its
/// answer as Lua's `tostring` prints it.
fn offer<C: CoreApi>(core: &C, buf: i64, tick_expr: &str, table_lua: &str, probe: &Path) -> String {
    let expr =
        format!("luaeval(\"tostring(wolf_set_unit_table({buf}, {tick_expr}, {table_lua}))\")");
    probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression")
}

/// Buffer `buf`'s `changedtick` in Neovim, read through [`probe_values`].
fn changedtick<C: CoreApi>(core: &C, buf: i64, probe: &Path) -> u64 {
    let value = probe_values(core, &[&format!("getbufvar({buf}, 'changedtick')")], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    value
        .parse()
        .unwrap_or_else(|e| panic!("buffer {buf}'s changedtick read {value:?}, no tick ({e})"))
}

/// Buffer `buf`'s body's `(version, tick)`, as `preview_body` answers it.
fn body_version<C: CoreApi>(core: &C, buf: i64) -> Option<(u64, u64)> {
    core.preview_body(buf).map(|body| (body.version, body.tick))
}

/// Buffer `buf`'s body's unit table, each unit's `(first_line, last_line)`, and its tick.
fn body_units<C: CoreApi>(core: &C, buf: i64) -> Option<(Vec<(u32, u32)>, u64)> {
    core.preview_body(buf).map(|body| {
        let units = body
            .units
            .iter()
            .map(|unit| (unit.first_line, unit.last_line))
            .collect();
        (units, body.tick)
    })
}

/// Polls until the lookup at buffer `buf`'s line 1 answers a unit from a table at the tick of
/// the body core published for `buf`, and returns that tick.
fn wait_marks<C: CoreApi>(core: &C, waiter: &FlushWaiter, buf: i64, probe: &Path) -> u64 {
    poll_synced(
        core,
        waiter,
        &format!(
            "the lookup at buffer {buf}'s line 1 to answer a unit from the table of the body core \
             published; the last observation is the answer and the body's tick"
        ),
        |c| {
            (
                units_at(c, buf, "1", probe),
                body_version(c, buf).map(|b| b.1),
            )
        },
        |(answers, tick)| tick.is_some_and(|t| answers.iter().any(|a| a.tick == t)),
    )
    .1
    .expect("the poll returned only once the body was there")
}

/// Where `lines`, the lookup's answer for every line of a buffer, is not one unit per line from
/// the table `units` at `tick`, with the lines it has in that table: each a line and what went
/// wrong there. Empty when the marks are those of a table just taken.
fn partition_misses(lines: &[Vec<Answer>], units: &[(u32, u32)], tick: u64) -> Vec<String> {
    let mut misses = Vec::new();
    let last = units.last().map_or(0, |unit| unit.1);
    if usize::try_from(last).ok() != Some(lines.len()) {
        misses.push(format!(
            "the buffer has {} lines and the table ends at {last}",
            lines.len()
        ));
    }
    for (line, answers) in (1..).zip(lines) {
        let expected: Vec<Answer> = units
            .iter()
            .filter(|unit| unit.0 <= line && line <= unit.1)
            .map(|&(first, last)| Answer {
                first,
                last,
                table_first: first,
                table_last: last,
                tick,
            })
            .collect();
        if answers != &expected {
            misses.push(format!("line {line}: {answers:?}, not {expected:?}"));
        }
    }
    misses
}

/// Sends `keys` as typed, reading `<CR>` and `<Esc>` in them as Enter and Escape.
fn feed<C: CoreApi>(core: &C, keys: &str) {
    let mut rest = keys;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("<CR>") {
            core.send_input(key(Key::Enter));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("<Esc>") {
            core.send_input(key(Key::Esc));
            rest = after;
        } else {
            core.send_input(ch(c));
            rest = &rest[c.len_utf8()..];
        }
    }
}

/// A started case: its core, its waiter, its cwd, the first pane's window, which edits the
/// case's document in place, the document's buffer and a probe file.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    cwd: PathBuf,
    win: i64,
    buf: i64,
    _probe_dir: tempfile::TempDir,
    probe: PathBuf,
}

/// Writes the setting on, starts a core from `start`, writes `text` as `name` into its cwd and
/// edits it in the first pane's window, which must be in place. The caller holds
/// [`hold_setting`]'s lock.
fn start_on<C: CoreApi>(
    start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>),
    name: &str,
    text: &str,
) -> Case<C> {
    set_setting(true);
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(name), text).expect("failed to write the case's document");
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, name);
    let buf = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    Case {
        core,
        waiter,
        cwd,
        win,
        buf,
        _probe_dir: probe_dir,
        probe,
    }
}

/// Starts on [`DOC`], waits for its marks as [`wait_marks`] does and asserts as a premise that
/// the body carries [`DOC_UNITS`]. Returns the case and the body's tick.
fn start_doc<C: CoreApi>(
    start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>),
) -> (Case<C>, u64) {
    let case = start_on(start, DOC, DOC_TEXT);
    let tick = wait_marks(&case.core, &case.waiter, case.buf, &case.probe);
    let units = body_units(&case.core, case.buf).map(|(units, _)| units);
    assert_eq!(
        units.as_deref(),
        Some(&DOC_UNITS[..]),
        "premise: the body of {DOC} carries the unit table of {DOC_TEXT:?}; left is the body's"
    );
    (case, tick)
}

/// M1.
#[test]
fn a_table_at_the_buffers_tick_is_taken_and_one_at_another_is_dropped() {
    table_at_tick_case(start_panes);
}

/// M1 through a session server.
#[test]
fn a_table_at_the_buffers_tick_is_taken_and_one_at_another_is_dropped_through_server() {
    table_at_tick_case(start_served_panes);
}

/// M1's body: once core's table is taken, a table offered one tick past or before the buffer's
/// is dropped and the marks of core's still answer; the same table at the buffer's tick is
/// taken and answers.
fn table_at_tick_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t) = start_doc(start);
    let (core, b, probe) = (&case.core, case.buf, case.probe.as_path());
    let other = "{{1, 5}, {6, 10}}";

    for (step, tick_expr) in [
        (
            "plus one",
            format!("vim.api.nvim_buf_get_changedtick({b}) + 1"),
        ),
        (
            "minus one",
            format!("vim.api.nvim_buf_get_changedtick({b}) - 1"),
        ),
    ] {
        let taken = offer(core, b, &tick_expr, other, probe);
        assert_eq!(
            taken, "false",
            "a table offered at buffer {b}'s changedtick {step} must be dropped, so \
             wolf_set_unit_table must answer false; it answered {taken:?}"
        );
        let answers = units_at(core, b, "1", probe);
        assert_eq!(
            answers,
            at_tick(&[(1, 1, 1, 1)], t),
            "after the table at the changedtick {step} was dropped, line 1 must still answer the \
             unit of core's table at tick {t}; left is the lookup's answer"
        );
    }

    let tick_expr = format!("vim.api.nvim_buf_get_changedtick({b})");
    let taken = offer(core, b, &tick_expr, other, probe);
    assert_eq!(
        taken, "true",
        "a table offered at buffer {b}'s own changedtick, {t} as core's body read it, must be \
         taken; wolf_set_unit_table answered {taken:?}"
    );
    let (one, seven) = (units_at(core, b, "1", probe), units_at(core, b, "7", probe));
    assert_eq!(
        (one, seven),
        (at_tick(&[(1, 5, 1, 5)], t), at_tick(&[(6, 10, 6, 10)], t)),
        "once the table [(1, 5), (6, 10)] is taken at tick {t}, lines 1 and 7 must answer its \
         units; left is the lookup at line 1 and at line 7"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// An edit of M2 and P2: its keys, the cursor line after them and the lookup's answer there,
/// then the same after `u`.
struct Edit {
    keys: &'static str,
    line: u32,
    answer: &'static [Lines],
    undo_line: u32,
    undo_answer: &'static [Lines],
}

/// The edits M2 makes in turn on [`DOC_TEXT`], each with the cursor lines and answers measured
/// on the pinned Neovim.
const EDITS: [Edit; 6] = [
    Edit {
        keys: "5Goadded<Esc>",
        line: 6,
        answer: &[(2, 6, 2, 5)],
        undo_line: 5,
        undo_answer: &[(2, 5, 2, 5)],
    },
    Edit {
        keys: "3G2|i<CR><Esc>",
        line: 4,
        answer: &[(2, 6, 2, 5)],
        undo_line: 3,
        undo_answer: &[(2, 5, 2, 5)],
    },
    Edit {
        keys: "7G4|i<CR><Esc>",
        line: 8,
        answer: &[(6, 10, 6, 9)],
        undo_line: 7,
        undo_answer: &[(6, 9, 6, 9)],
    },
    Edit {
        keys: "3Gdd",
        line: 3,
        answer: &[(2, 4, 2, 5)],
        undo_line: 3,
        undo_answer: &[(2, 5, 2, 5)],
    },
    Edit {
        keys: "2G4dd",
        line: 2,
        answer: &[(2, 5, 6, 9)],
        undo_line: 2,
        undo_answer: &[(2, 5, 2, 5)],
    },
    Edit {
        keys: "1GJ",
        line: 1,
        answer: &[(1, 1, 1, 1), (1, 4, 2, 5)],
        undo_line: 1,
        undo_answer: &[(1, 1, 1, 1)],
    },
];

/// Asserts that the cursor is on `line` after `keys`, as P2 measured, and that the lookup there
/// answers `expected` from the table at `tick`.
fn assert_at_cursor<C: CoreApi>(
    case: &Case<C>,
    keys: &str,
    line: u32,
    expected: &[Lines],
    tick: u64,
) {
    let (cursor, answers) = cursor_units(&case.core, case.buf, &case.probe);
    assert_eq!(
        cursor, line,
        "premise P2: {keys} leaves the cursor on line {line}, as measured on the pinned Neovim; \
         left is the cursor's line"
    );
    assert_eq!(
        answers,
        at_tick(expected, tick),
        "after {keys}, with the table at tick {tick} held, the lookup at the cursor's line {line} \
         must answer each unit there with its lines as the buffer stands and its lines in the \
         table; left is the answer, an empty list when no mark covers the line"
    );
}

/// M2.
#[test]
fn the_lookup_follows_each_edit_between_two_tables() {
    lookup_follows_case(start_panes);
}

/// M2 through a session server.
#[test]
fn the_lookup_follows_each_edit_between_two_tables_through_server() {
    lookup_follows_case(start_served_panes);
}

/// M2's body: with core's later tables held, each edit of [`EDITS`] and its `u` leave the
/// lookup answering the cursor's units as the buffer stands, from the first table.
fn lookup_follows_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t) = start_doc(start);
    ex_command(&case.core, HOLD);
    for edit in &EDITS {
        feed(&case.core, edit.keys);
        assert_at_cursor(&case, edit.keys, edit.line, edit.answer, t);
        feed(&case.core, "u");
        let undo = format!("u after {}", edit.keys);
        assert_at_cursor(&case, &undo, edit.undo_line, edit.undo_answer, t);
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M3.
#[test]
fn a_line_no_mark_covers_takes_the_nearest_unit_above_or_the_first() {
    nearest_unit_case(start_panes);
}

/// M3 through a session server.
#[test]
fn a_line_no_mark_covers_takes_the_nearest_unit_above_or_the_first_through_server() {
    nearest_unit_case(start_served_panes);
}

/// M3's body: a line opened above every mark takes the first unit that still has lines, and a
/// line past the last mark, once that mark is deleted, the nearest unit above it.
fn nearest_unit_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t) = start_doc(start);
    let (core, b, probe) = (&case.core, case.buf, case.probe.as_path());
    ex_command(core, HOLD);

    feed(core, "ggOtop<Esc>");
    assert_at_cursor(&case, "ggOtop<Esc>", 1, &[(2, 2, 1, 1)], t);
    feed(core, "u");
    feed(core, "ggddggOtop<Esc>");
    assert_at_cursor(&case, "ggdd then ggOtop<Esc>", 1, &[(2, 5, 2, 5)], t);
    feed(core, "uu");
    let undo = "two u after ggdd then ggOtop<Esc>";
    assert_at_cursor(&case, undo, 1, &[(1, 1, 1, 1)], t);

    let before = units_at(core, b, "10", probe);
    assert_eq!(
        before,
        at_tick(&[(10, 10, 10, 10)], t),
        "premise: line 10 answers the last unit's mark before the case deletes it"
    );
    ex_command(
        core,
        &format!(
            "lua local ns = vim.api.nvim_get_namespaces().wolf_units; \
             local m = vim.api.nvim_buf_get_extmarks({b}, ns, -1, 0, {{ limit = 1 }})[1]; \
             vim.api.nvim_buf_del_extmark({b}, ns, m[1])"
        ),
    );
    let after = units_at(core, b, "10", probe);
    assert_eq!(
        after,
        at_tick(&[(6, 9, 6, 9)], t),
        "once the last unit's mark is deleted, line 10, which no mark covers, must answer the \
         nearest unit above it; left is the lookup's answer, an empty list when it answered none \
         and line 10 when the mark was not deleted"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M4.
#[test]
fn a_blank_line_in_a_paragraph_is_one_unit_until_the_next_table() {
    blank_line_case(start_panes);
}

/// M4 through a session server.
#[test]
fn a_blank_line_in_a_paragraph_is_one_unit_until_the_next_table_through_server() {
    blank_line_case(start_served_panes);
}

/// M4's body: a blank line opened inside the paragraph leaves one unit over both halves while
/// core's tables are held, and two once the next table is taken.
fn blank_line_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t) = start_doc(start);
    let (core, waiter, b, probe) = (&case.core, &case.waiter, case.buf, case.probe.as_path());
    ex_command(core, HOLD);

    feed(core, "2Go<Esc>");
    let (two, four) = (units_at(core, b, "2", probe), units_at(core, b, "4", probe));
    assert_eq!(
        (two, four),
        (at_tick(&[(2, 6, 2, 5)], t), at_tick(&[(2, 6, 2, 5)], t)),
        "with the table at tick {t} held, a blank line opened after line 2 must leave lines 2 and \
         4 in one unit, grown to line 6; left is the lookup at line 2 and at line 4"
    );

    poll_synced(
        core,
        waiter,
        &format!(
            "premise: buffer {b}'s body to render the buffer's changedtick after the edit; the \
             last observation is the changedtick and the body's (version, tick)"
        ),
        |c| (changedtick(c, b, probe), body_version(c, b)),
        |(tick, body)| body.is_some_and(|(_, t)| t == *tick),
    );
    ex_command(core, RELEASE);
    poll_synced(
        core,
        waiter,
        "once the next table is taken, line 2 to answer exactly the unit of lines 2-3 and line 4 \
         exactly that of lines 4-6, each from the table at the body's tick; the last observation \
         is the lookup at line 2, at line 4, and the body's (version, tick)",
        |c| {
            (
                units_at(c, b, "2", probe),
                units_at(c, b, "4", probe),
                body_version(c, b),
            )
        },
        |(two, four, body)| {
            body.is_some_and(|(_, t2)| {
                *two == at_tick(&[(2, 3, 2, 3)], t2) && *four == at_tick(&[(4, 6, 4, 6)], t2)
            })
        },
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M5.
#[test]
fn the_marks_go_when_the_pane_flips_plain_and_come_back_with_it() {
    flip_plain_case(start_panes);
}

/// M5 through a session server.
#[test]
fn the_marks_go_when_the_pane_flips_plain_and_come_back_with_it_through_server() {
    flip_plain_case(start_served_panes);
}

/// M5's body: with a preview keeping the buffer's body, the marks go when the pane flips plain,
/// a table offered then is dropped, and the marks come back when it flips in place again, from
/// the body that stayed.
fn flip_plain_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t) = start_doc(start);
    let (core, waiter, b, probe) = (&case.core, &case.waiter, case.buf, case.probe.as_path());
    preview_in_another_pane(core, waiter, case.win, b);
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let v = body_version(core, b).map(|body| body.0);

    flip(core, "from in place to plain");
    poll_synced(
        core,
        waiter,
        &format!("line 1 of buffer {b} to answer no unit once its only in-place pane is plain"),
        |c| units_at(c, b, "1", probe),
        Vec::is_empty,
    );
    let tick_expr = format!("vim.api.nvim_buf_get_changedtick({b})");
    let taken = offer(
        core,
        b,
        &tick_expr,
        "{{1, 1}, {2, 5}, {6, 9}, {10, 10}}",
        probe,
    );
    let answers = units_at(core, b, "1", probe);
    assert_eq!(
        (taken.as_str(), answers),
        ("false", Vec::new()),
        "a table offered at buffer {b}'s own tick while no in-place window shows it must be \
         dropped; left is wolf_set_unit_table's answer and the lookup at line 1 after it"
    );

    flip(core, "from plain back in place");
    poll_synced(
        core,
        waiter,
        &format!(
            "line 1 of buffer {b} to answer the unit of the table at tick {t} once its pane is in \
             place again"
        ),
        |c| units_at(c, b, "1", probe),
        |answers| *answers == at_tick(&[(1, 1, 1, 1)], t),
    );
    let after = body_version(core, b).map(|body| body.0);
    assert_eq!(
        after, v,
        "premise: no render made the marks come back, so buffer {b}'s body is at the version the \
         preview kept; left is the version after, right before"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M6.
#[test]
fn the_marks_go_when_the_window_shows_another_buffer_and_come_back() {
    another_buffer_case(start_panes);
}

/// M6 through a session server.
#[test]
fn the_marks_go_when_the_window_shows_another_buffer_and_come_back_through_server() {
    another_buffer_case(start_served_panes);
}

/// M6's body: with a preview keeping the buffer's body, the marks go when the in-place window
/// shows [`NOTES`], and come back when it shows [`DOC`] again, from the body that stayed.
fn another_buffer_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t) = start_doc(start);
    let (core, waiter, win, b, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    std::fs::write(case.cwd.join(NOTES), "plain notes\n").expect("failed to write notes.txt");
    preview_in_another_pane(core, waiter, win, b);
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let v = body_version(core, b).map(|body| body.0);

    edit_in(core, waiter, win, NOTES);
    poll_synced(
        core,
        waiter,
        &format!("line 1 of buffer {b} to answer no unit once window {win} shows {NOTES}"),
        |c| units_at(c, b, "1", probe),
        Vec::is_empty,
    );

    edit_in(core, waiter, win, DOC);
    assert_eq!(
        window_bufnr(core, win),
        Some(b),
        "premise P5: {DOC} edited again in window {win} is buffer {b} again; left is the buffer \
         the window shows"
    );
    poll_synced(
        core,
        waiter,
        &format!(
            "line 1 of buffer {b} to answer the unit of the table at tick {t} once window {win} \
             shows it in place again"
        ),
        |c| units_at(c, b, "1", probe),
        |answers| *answers == at_tick(&[(1, 1, 1, 1)], t),
    );
    let after = body_version(core, b).map(|body| body.0);
    assert_eq!(
        after, v,
        "premise P5: no render made the marks come back, so buffer {b}'s body is at the version \
         the preview kept; left is the version after, right before"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M7.
#[test]
fn two_in_place_windows_on_one_buffer_keep_one_set_of_marks() {
    two_windows_case(start_panes);
}

/// M7 through a session server.
#[test]
fn two_in_place_windows_on_one_buffer_keep_one_set_of_marks_through_server() {
    two_windows_case(start_served_panes);
}

/// M7's body: two in-place windows on [`DOC`] leave one unit per line, from core's table, before
/// and after an edit in the second, and closing the second keeps them.
fn two_windows_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t) = start_doc(start);
    let (core, waiter, win, b, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    let (p2, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let w2 = pane_window(&layout, p2);
    poll_synced(
        core,
        waiter,
        &format!("premise: windows {win} and {w2} both to show buffer {b} in place"),
        |c| {
            let snap = c.read_snapshot();
            [win, w2].map(|w| snap.in_place.get(&w).map(|e| e.source_bufnr))
        },
        |shown| shown.iter().all(|s| *s == Some(b)),
    );
    let lines = every_line(core, b, probe);
    let misses = partition_misses(&lines, &DOC_UNITS, t);
    assert!(
        misses.is_empty(),
        "with windows {win} and {w2} showing buffer {b} in place, every line must answer exactly \
         the unit of core's table at tick {t} that holds it; the lines that do not: {misses:?}"
    );

    feed(core, "5Goadded<Esc>");
    let (_, _, lines) = poll_synced(
        core,
        waiter,
        &format!(
            "after an edit in window {w2}, every line of buffer {b} to answer exactly the unit of \
             the table of the body at the buffer's changedtick that holds it; the last \
             observation is the changedtick, the body's table and tick, and the lookup per line"
        ),
        |c| {
            let tick = changedtick(c, b, probe);
            (tick, body_units(c, b), every_line(c, b, probe))
        },
        |(tick, body, lines)| {
            body.as_ref().is_some_and(|(units, t)| {
                t == tick && partition_misses(lines, units, *t).is_empty()
            })
        },
    );

    ex_command(core, "close");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {w2} to leave the in-place entries once it is closed"),
        |c| c.read_snapshot().in_place.contains_key(&w2),
        |shown| !shown,
    );
    let after = every_line(core, b, probe);
    assert_eq!(
        after, lines,
        "closing window {w2} leaves window {win} showing buffer {b} in place, so its marks must \
         stay; left is the lookup per line after the close, right before it"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M8: after a Neovim restart, the buffer the restarted Neovim shows in place has its marks again
/// with no edit. In process alone, for I11's reason in `edit_in_place_page.rs`.
#[test]
fn the_marks_come_back_after_a_restart_with_no_edit() {
    let _lock = hold_setting();
    let (case, _) = start_doc(start_panes);
    let (core, waiter, probe) = (&case.core, &case.waiter, case.probe.as_path());

    self_sigkill(core);
    poll_until(
        waiter,
        "liveness() to become Dead after the SIGKILL",
        || core.liveness(),
        |l| *l == Liveness::Dead,
    );
    assert!(
        matches!(core.restart_nvim(), Ok(true)),
        "premise: restart_nvim from Dead must respawn Neovim"
    );
    let w = poll_until(
        waiter,
        &format!("premise: the restarted Neovim's active window to have a grid and show {DOC}"),
        || {
            let active = core.read_snapshot().active_win;
            active.filter(|w| window_file(core, *w).as_deref() == Some(DOC))
        },
        |w| w.is_some_and(|w| grid_of_win(core, w).is_some()),
    )
    .expect("poll_until returned only once the active window showed the document");
    let b2 = window_bufnr(core, w).expect("the poll returned only once the window showed a buffer");

    poll_synced(
        core,
        waiter,
        &format!(
            "with no key but the probes' sent, line 1 of buffer {b2} in the restarted Neovim to \
             answer the unit of the table of the body core published there; the last observation \
             is the lookup's answer and the body's (version, tick)"
        ),
        |c| (units_at(c, b2, "1", probe), body_version(c, b2)),
        |(answers, body)| body.is_some_and(|(_, t2)| *answers == at_tick(&[(1, 1, 1, 1)], t2)),
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M9.
#[test]
fn neovim_takes_the_table_of_the_body_core_published() {
    published_table_case(start_panes);
}

/// M9 through a session server.
#[test]
fn neovim_takes_the_table_of_the_body_core_published_through_server() {
    published_table_case(start_served_panes);
}

/// M9's body: on [`LEAVES_TEXT`], every line answers exactly the unit of the body's own table
/// that holds it, with that table's lines and tick.
fn published_table_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let case = start_on(start, "leaves.md", LEAVES_TEXT);
    let (core, waiter, b, probe) = (&case.core, &case.waiter, case.buf, case.probe.as_path());
    let (units, _) = poll_synced(
        core,
        waiter,
        &format!("premise: buffer {b} to have a body"),
        |c| body_units(c, b),
        Option::is_some,
    )
    .expect("the poll returned only once the body was there");
    let expected: Vec<(u32, u32)> = wolf_core::markdown::unit_table(LEAVES_TEXT)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        units, expected,
        "premise: the body of leaves.md carries the unit table of LEAVES_TEXT; left is the body's"
    );
    assert!(
        units.iter().any(|unit| unit.0 < unit.1),
        "premise: a unit of LEAVES_TEXT spans several lines, so a table sent with wrong last \
         lines differs from the body's; the table is {units:?}"
    );

    poll_synced(
        core,
        waiter,
        &format!(
            "every line of buffer {b} to answer exactly the unit of the body's table that holds \
             it, with that table's lines and the body's tick; the last observation is each line \
             that does not, None while the body is missing"
        ),
        |c| {
            body_units(c, b)
                .map(|(units, tick)| partition_misses(&every_line(c, b, probe), &units, tick))
        },
        |misses| misses.as_ref().is_some_and(Vec::is_empty),
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// M10.
#[test]
fn a_body_read_ahead_of_its_report_carries_its_texts_tick() {
    read_ahead_case(start_panes);
}

/// M10 through a session server.
#[test]
fn a_body_read_ahead_of_its_report_carries_its_texts_tick_through_server() {
    read_ahead_case(start_served_panes);
}

/// M10's body: an edit to [`DOC`] while no current window shows it goes unreported (P7); the
/// render a colour change starts reads the edited text, and its body carries that text's tick,
/// which Neovim takes, and is not rendered again while the report stays behind it.
fn read_ahead_case<C: CoreApi>(start: fn() -> (C, FlushWaiter, PathBuf, Arc<PaneLayout>)) {
    let _lock = hold_setting();
    let (case, t1) = start_doc(start);
    let (core, waiter, b, probe) = (&case.core, &case.waiter, case.buf, case.probe.as_path());
    std::fs::write(case.cwd.join(NOTES), "plain notes\n").expect("failed to write notes.txt");
    let (p2, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let w2 = pane_window(&layout, p2);
    edit_in(core, waiter, w2, NOTES);

    ex_command(
        core,
        &format!("lua vim.api.nvim_buf_set_lines({b}, 2, 3, true, {{'bravo', '', 'omega'}})"),
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let reported = core.read_snapshot().markdown_ticks.get(&b).copied();
    assert_eq!(
        reported,
        Some(t1),
        "premise P7: an edit to buffer {b} while window {w2}, on {NOTES}, is current is not \
         reported, so markdown_ticks keeps the tick of the body before it, {t1}; left is the \
         snapshot's tick"
    );

    ex_command(core, "doautocmd ColorScheme");
    let (_, body) = poll_synced(
        core,
        waiter,
        &format!(
            "after a colour change, line 5 of buffer {b}, the edit's omega, to answer the unit of \
             lines 5-7 from the table of the body at the body's tick; the last observation is the \
             lookup's answer and the body's (version, tick)"
        ),
        |c| (units_at(c, b, "5", probe), body_version(c, b)),
        |(answers, body)| body.is_some_and(|(_, tb)| *answers == at_tick(&[(5, 7, 5, 7)], tb)),
    );
    let (v, tb) = body.expect("the poll returned only once the body was there");
    let tick = changedtick(core, b, probe);
    assert_eq!(
        tb, tick,
        "the body rendered after the edit must carry the changedtick of the text it read; left is \
         the body's tick, right the buffer's, and the unreported tick was {t1}"
    );

    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let after = body_version(core, b);
    assert_eq!(
        after,
        Some((v, tb)),
        "a body whose tick {tb} is ahead of the reported {t1} renders the current text, so it \
         must not be rendered again; left is the body's (version, tick) after a settle, right \
         before"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

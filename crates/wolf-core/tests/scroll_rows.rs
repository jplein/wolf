//! Real-Neovim tests of a window's document in screen rows, which a scrollbar is measured in, and
//! of the scrolls a scrollbar asks for: `Snapshot.scroll_rows` following each scroll and counted
//! again after a change to the text, the buffer, the width or the wrapping, a resize of the
//! window's grid or of the UI included, with the height a grid resize gives;
//! `WolfCore::scroll_to_row` landing where `nvim_win_text_height`'s `max_height` puts the row,
//! moving the cursor only as Neovim's own scroll does, in process and through a session server,
//! scrolling a window that is not current and leaving a floating one alone; and
//! `terminal_scroll_to` through a session server.
//!
//! Each case starts its own core on a fixture of wrapped lines ([`wrapped_doc`]) or of long lines
//! with a closed fold and virtual lines ([`folded_doc`]), at the default 80x24.
//!
//! ## Premises about the components
//!
//! Each is measured by the case that rests on it, against the real Neovim, not assumed:
//!
//! - Neovim counts [`wrapped_doc`] as [`WRAPPED_ROWS`] rows in a window [`HEIGHT`] rows high, and
//!   [`folded_doc`], once [`FOLDED_SETUP`] has run, as [`FOLDED_ROWS`]. [`ready_rows`] and SR3
//!   assert them through [`probe_values`] before anything relies on them.
//! - In [`wrapped_doc`], a single `30<C-y>` from row 32 lands on row 3, a row short. ST1 asserts it
//!   first: it is what makes the second scroll of `wolf_scroll_to_row` observable.
//! - In [`folded_doc`], after 100 one-row `<C-e>` steps and 100 one-row `<C-y>` steps, the last
//!   `<C-y>` scrolls the window to the start of line 9, and the redraw after it scrolls the window
//!   back to line 9 at `skipcol` 160, with the cursor on the closed fold. SR3 asserts the view it
//!   ends on, since the scroll back is what makes the follow after a redraw observable.
//! - A floating window that `nvim_open_win` opens without entering it stays open through a settle;
//!   ST4 asserts it before it reads the window's top line.
//! - An appended 200-character line of words, a 60-column window grid or UI and
//!   `signcolumn=yes:9` each change Neovim's count of [`wrapped_doc`], and a 20-row window grid
//!   changes `winheight(0)`; SR4 and SR5 assert Neovim's count and height before they compare the
//!   published ones with them.
//! - A blocking query such as `ignorecase()` answers only once Neovim has applied every key sent
//!   before it and waits for input again, so a [`step`]'s scroll and its redraw are done before the
//!   next step's key. Two scroll keys never go in one batch, since Neovim skips its redraw while
//!   keys wait. Such a query also has Neovim fire `WinScrolled` for a scroll that a key's redraw
//!   made, which otherwise waits for the next input, so SR3 sends its last `<C-y>` with nothing
//!   after it until it reads the rows.
//! - A scroll lands where the landing rule of [`landing`] reads it off `nvim_win_text_height` with
//!   `max_height`, which counts from the document's first row whatever the view.
//! - [`probe_values`] types keys, so a case reads the published rows before a probe whenever the
//!   next input could change them, and never probes in insert mode.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{
    active_window, ctrl, ex_command, grid_of_win, key, open_session, poll_frame, poll_until,
    probe_values, settle_for, sh_script, start_core_with_temp_md, start_served_at,
    start_served_with_temp_md, temp_md, type_str, FlushWaiter,
};
use wolf_core::{CoreApi, InputEvent, Key, ScrollRows, SplitOrientation, TerminalTarget};

/// The lines of [`wrapped_doc`].
const WRAPPED_LINES: u64 = 60;
/// The words on each line of [`wrapped_doc`], `word1` to `word30`: 200 characters a line.
const WRAPPED_WORDS: u64 = 30;
/// The rows Neovim counts in [`wrapped_doc`] at 80 columns: three a line.
const WRAPPED_ROWS: u64 = 180;
/// The editor window's height in rows at the default 80x24.
const HEIGHT: u64 = 24;

/// The lines of [`folded_doc`].
const FOLDED_LINES: usize = 40;
/// The rows Neovim counts in [`folded_doc`] after [`FOLDED_SETUP`]: 30 lines of 4 rows, the closed
/// fold as 1, the 3 virtual lines and the empty line `Go` adds.
const FOLDED_ROWS: u64 = 125;

/// The Ex commands that fold lines 15 to 24 of [`folded_doc`] and set its virtual lines: two
/// above line 6 and one below line 10.
const FOLDED_SETUP: [&str; 2] = [
    "15,24fold",
    "lua local ns = vim.api.nvim_create_namespace('wolf_test'); \
     vim.api.nvim_buf_set_extmark(0, ns, 5, 0, { virt_lines = { { { 'va' } }, { { 'vb' } } }, \
     virt_lines_above = true }); \
     vim.api.nvim_buf_set_extmark(0, ns, 9, 0, { virt_lines = { { { 'vc' } } } })",
];

/// How long a case lets a change that must not happen have its chance to.
const SETTLE: Duration = Duration::from_millis(500);

/// Neovim's own count of the rows above the current window's first visible row.
const NEOVIM_ABOVE: &str = "luaeval(\"(function() local v = vim.fn.winsaveview() return \
     vim.api.nvim_win_text_height(0, { end_row = v.topline - 1, end_vcol = v.skipcol }).all - \
     v.topfill end)()\")";
/// Neovim's own count of the current window's document.
const NEOVIM_TOTAL: &str = "luaeval(\"vim.api.nvim_win_text_height(0, {}).all\")";

/// [`WRAPPED_LINES`] lines of `word1` to `word30`, each 200 characters.
fn wrapped_doc() -> String {
    let line = (1..=WRAPPED_WORDS)
        .map(|n| format!("word{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    (0..WRAPPED_LINES).map(|_| format!("{line}\n")).collect()
}

/// [`FOLDED_LINES`] lines of 249 `y`s and a `z`, four rows each at 80 columns.
fn folded_doc() -> String {
    (0..FOLDED_LINES)
        .map(|_| format!("{}z\n", "y".repeat(249)))
        .collect()
}

/// The first visible row of a window, as `winsaveview()` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct View {
    topline: u64,
    skipcol: u64,
    topfill: u64,
}

/// The cursor, as `winsaveview()` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor {
    lnum: u64,
    col: u64,
    curswant: u64,
}

/// What Neovim reports of its current window and buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Neovim {
    above: u64,
    total: u64,
    height: u64,
    view: View,
    cursor: Cursor,
    changedtick: u64,
}

/// Parses probe value `i` of `values` as a number, naming the probe on failure.
fn number<T: std::str::FromStr>(values: &[String], i: usize) -> T
where
    T::Err: std::fmt::Display,
{
    values[i]
        .parse()
        .unwrap_or_else(|e| panic!("probe value {i} of {values:?} is no number: {e}"))
}

/// Neovim's own counts, view and cursor for its current window, read behind every key queued
/// before it.
fn neovim<C: CoreApi + ?Sized>(core: &C, probe: &Path) -> Neovim {
    let values = probe_values(
        core,
        &[
            NEOVIM_ABOVE,
            NEOVIM_TOTAL,
            "winheight(0)",
            "get(winsaveview(), 'topline')",
            "get(winsaveview(), 'skipcol')",
            "get(winsaveview(), 'topfill')",
            "get(winsaveview(), 'lnum')",
            "get(winsaveview(), 'col')",
            "get(winsaveview(), 'curswant')",
            "b:changedtick",
        ],
        probe,
    );
    Neovim {
        above: number(&values, 0),
        total: number(&values, 1),
        height: number(&values, 2),
        view: View {
            topline: number(&values, 3),
            skipcol: number(&values, 4),
            topfill: number(&values, 5),
        },
        cursor: Cursor {
            lnum: number(&values, 6),
            col: number(&values, 7),
            curswant: number(&values, 8),
        },
        changedtick: number(&values, 9),
    }
}

/// The view a scroll to `row` lands on, read off `nvim_win_text_height` with `max_height = row`
/// for the current window: line 1 for row 0; else the line after `end_row`'s when the height is
/// reached at its end (`all == row`), and `end_row`'s at `skipcol = end_vcol` when it is reached
/// inside it. A height reached inside virtual lines, which [`wrapped_doc`] has none of, panics.
fn landing<C: CoreApi + ?Sized>(core: &C, row: u64, probe: &Path) -> View {
    if row == 0 {
        return View {
            topline: 1,
            skipcol: 0,
            topfill: 0,
        };
    }
    let field = |name: &str| {
        format!("luaeval(\"vim.api.nvim_win_text_height(0, {{ max_height = {row} }}).{name}\")")
    };
    let exprs = [field("all"), field("end_row"), field("end_vcol")];
    let refs: Vec<&str> = exprs.iter().map(String::as_str).collect();
    let values = probe_values(core, &refs, probe);
    let (all, end_row, end_vcol): (u64, u64, i64) =
        (number(&values, 0), number(&values, 1), number(&values, 2));
    if all == row {
        View {
            topline: end_row + 2,
            skipcol: 0,
            topfill: 0,
        }
    } else if all > row && end_vcol >= 0 {
        View {
            topline: end_row + 1,
            skipcol: end_vcol.unsigned_abs(),
            topfill: 0,
        }
    } else {
        panic!(
            "max_height = {row} read all {all}, end_row {end_row}, end_vcol {end_vcol}: a height \
             reached inside virtual lines, which the landing rule here does not cover"
        )
    }
}

/// The rows the snapshot publishes for window `win`, if any.
fn rows_of<C: CoreApi + ?Sized>(core: &C, win: i64) -> Option<ScrollRows> {
    core.read_snapshot().scroll_rows.get(&win).copied()
}

/// Polls until the snapshot publishes rows for `win` that `done` accepts, and returns them.
fn poll_rows<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    desc: &str,
    done: impl Fn(&ScrollRows) -> bool,
) -> ScrollRows {
    poll_until(
        waiter,
        &format!("{desc}; None means the snapshot publishes no rows for window {win}"),
        || rows_of(core, win),
        |seen| seen.as_ref().is_some_and(&done),
    )
    .expect("poll_until returned only once rows were published")
}

/// Polls until `win`'s published rows above are `above`, and returns the rows.
fn poll_above<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    above: u64,
    after: &str,
) -> ScrollRows {
    poll_rows(
        core,
        waiter,
        win,
        &format!("window {win}'s published rows above to read {above} after {after}"),
        |rows| rows.above == above,
    )
}

/// Sends `event` and waits for a blocking query, so Neovim has applied it and redrawn.
fn step<C: CoreApi + ?Sized>(core: &C, event: InputEvent) {
    core.send_input(event);
    let _ = core.ignorecase();
}

/// `count` then `<C-e>` (`down`) or `<C-y>`, as one scroll.
fn scroll_keys<C: CoreApi + ?Sized>(core: &C, count: u64, down: bool) {
    type_str(core, &count.to_string());
    step(core, ctrl(Key::Char(if down { 'e' } else { 'y' })));
}

/// Waits for [`wrapped_doc`]'s first published rows, the window's full count at the top, and
/// asserts Neovim's own count and height. Returns the window.
fn ready_rows<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter, probe: &Path) -> i64 {
    let win = active_window(core, waiter);
    let nvim = neovim(core, probe);
    assert_eq!(
        (nvim.total, nvim.height),
        (WRAPPED_ROWS, HEIGHT),
        "premise: Neovim must count the wrapped fixture as {WRAPPED_ROWS} rows in a window \
         {HEIGHT} rows high; left is Neovim's count and winheight(0). Every expected row below \
         rests on it"
    );
    poll_rows(
        core,
        waiter,
        win,
        &format!(
            "the first published rows, total {WRAPPED_ROWS}, above 0, height {HEIGHT}: another \
             total or height means the count or the height is not Neovim's"
        ),
        |rows| {
            *rows
                == ScrollRows {
                    total: WRAPPED_ROWS,
                    above: 0,
                    height: HEIGHT,
                }
        },
    );
    win
}

/// SR1. One row at a time, down across three line boundaries and back, the published rows above
/// follow Neovim's own count while the total and the height stay as they are.
#[test]
fn rows_follow_a_scroll_one_row_at_a_time() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);

    scroll_keys(&core, 90, true);
    poll_above(&core, &waiter, win, 90, "90<C-e> from the top");

    let check = |above: u64, what: &str| {
        let rows = poll_above(&core, &waiter, win, above, what);
        let nvim = neovim(&core, &probe);
        assert_eq!(
            (rows.above, rows.total, rows.height),
            (nvim.above, WRAPPED_ROWS, HEIGHT),
            "after {what}, the published rows above, total and height (left) must be Neovim's \
             own count above its first visible row, at view {:?}, and the unchanged total and \
             height (right)",
            nvim.view
        );
    };
    for i in 1..=9 {
        scroll_keys(&core, 1, true);
        check(90 + i, &format!("<C-e> number {i} from row 90"));
    }
    for i in 1..=9 {
        scroll_keys(&core, 1, false);
        check(99 - i, &format!("<C-y> number {i} from row 99"));
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// SR2. After a jump to the end and back to the start, the published rows above are Neovim's.
#[test]
fn a_jump_counts_from_the_nearer_end() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);

    type_str(&core, "G");
    let nvim = neovim(&core, &probe);
    assert!(
        nvim.above > 0,
        "premise: G must scroll the window off the top; Neovim reads {nvim:?}"
    );
    poll_above(
        &core,
        &waiter,
        win,
        nvim.above,
        &format!("G, where Neovim counts {} rows above", nvim.above),
    );

    type_str(&core, "gg");
    poll_above(&core, &waiter, win, 0, "gg from the end");

    core.shutdown().expect("shutdown should be Ok");
}

/// SR3. A closed fold counts one row and each virtual line one, as Neovim counts them, while the
/// window scrolls down one row at a time; and once a redraw has scrolled the window back after the
/// last of the steps up, the published rows above are still Neovim's, read before any input
/// follows that step.
#[test]
fn a_closed_fold_and_virtual_lines_count_as_neovim_counts_them() {
    let (core, waiter, _file) = start_core_with_temp_md(&folded_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = active_window(&core, &waiter);
    for cmd in FOLDED_SETUP {
        ex_command(&core, cmd);
    }
    type_str(&core, "Go");
    core.send_input(key(Key::Esc));
    type_str(&core, "gg");
    let nvim = neovim(&core, &probe);
    assert_eq!(
        (nvim.total, nvim.above),
        (30 * 4 + 1 + 3 + 1, 0),
        "premise: Neovim must count the folded fixture as 30 lines of 4 rows, the closed fold as \
         1, 3 virtual lines and the empty line, at the top; left is its count and rows above"
    );
    poll_rows(
        &core,
        &waiter,
        win,
        &format!("the rows counted again after the edit, total {FOLDED_ROWS} and above 0"),
        |rows| rows.total == FOLDED_ROWS && rows.above == 0,
    );

    for i in 1..=100 {
        scroll_keys(&core, 1, true);
        poll_above(
            &core,
            &waiter,
            win,
            i,
            &format!("<C-e> number {i} from the top"),
        );
        if [20, 21, 42, 59, 60].contains(&i) {
            let nvim = neovim(&core, &probe);
            assert_eq!(
                nvim.above, i,
                "after <C-e> number {i}, at a virtual line, the closed fold or the line after \
                 it, the published rows above read {i} and Neovim's own count (left) must agree; \
                 Neovim's view is {:?}",
                nvim.view
            );
        }
    }
    for _ in 1..100 {
        scroll_keys(&core, 1, false);
    }
    type_str(&core, "1");
    core.send_input(ctrl(Key::Char('y')));

    settle_for(&waiter, SETTLE);
    let published = rows_of(&core, win);
    let nvim = neovim(&core, &probe);
    assert_eq!(
        nvim.view,
        View {
            topline: 9,
            skipcol: 160,
            topfill: 0,
        },
        "premise: after the last <C-y>, which scrolls to the start of line 9, the redraw must \
         scroll the window back to line 9 at skipcol 160 (right), short of the top; Neovim reads \
         {nvim:?}. Without that scroll back this case cannot tell whether the rows follow a \
         redraw's own scroll"
    );
    assert_eq!(
        published.map(|rows| rows.above),
        Some(nvim.above),
        "{SETTLE:?} after the last of 100 <C-y> steps, the published rows above (left) must be \
         Neovim's own count (right) at its view {:?}, the one its redraw scrolled back to",
        nvim.view
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SR4. An edit counts the document again, in normal mode and while still in insert mode.
#[test]
fn a_text_change_counts_the_document_again() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);
    ex_command(&core, "call append(0, repeat('word ', 40))");
    let nvim = neovim(&core, &probe);
    assert_eq!(
        nvim.total,
        WRAPPED_ROWS + 3,
        "premise: an appended 200-character line of words must add 3 rows; left is Neovim's count"
    );
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the total to be counted again as {} after the :call append; {WRAPPED_ROWS} means the \
             edit was never counted",
            nvim.total
        ),
        |rows| rows.total == nvim.total,
    );
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let win = ready_rows(&core, &waiter, &probe);
    type_str(&core, "2GA");
    core.send_input(key(Key::Enter));
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the total to be counted again as {} while insert mode splits off an empty line; \
             {WRAPPED_ROWS} means an edit in insert mode is never counted",
            WRAPPED_ROWS + 1
        ),
        |rows| rows.total == WRAPPED_ROWS + 1,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SR5. A narrower window grid, `nowrap`, a wider sign column and a narrower UI each count the
/// document again, and a shorter window grid publishes its height.
#[test]
fn a_width_or_wrapping_change_counts_the_document_again() {
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");

    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let win = ready_rows(&core, &waiter, &probe);
    let grid = grid_of_win(&core, win).expect("premise: the window has a grid");
    core.send_input(InputEvent::ResizeGrid {
        grid,
        cols: 60,
        rows: 20,
    });
    let nvim = neovim(&core, &probe);
    assert!(
        nvim.total != WRAPPED_ROWS && nvim.height != HEIGHT,
        "premise: a 60x20 grid must make Neovim count other than {WRAPPED_ROWS} rows in a window \
         other than {HEIGHT} rows high; it reads {nvim:?}"
    );
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the total and height to be Neovim's {} and {} once the grid is 60x20; {WRAPPED_ROWS} \
             means a grid resize is never counted, and {HEIGHT} that the height is the layout's",
            nvim.total, nvim.height
        ),
        |rows| rows.total == nvim.total && rows.height == nvim.height,
    );
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let win = ready_rows(&core, &waiter, &probe);
    ex_command(&core, "set nowrap");
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the total to be counted again as {WRAPPED_LINES}, a row a line, after :set nowrap; \
             {WRAPPED_ROWS} means a wrapping change is never counted"
        ),
        |rows| rows.total == WRAPPED_LINES,
    );
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let win = ready_rows(&core, &waiter, &probe);
    ex_command(&core, "set signcolumn=yes:9");
    let nvim = neovim(&core, &probe);
    assert_ne!(
        nvim.total, WRAPPED_ROWS,
        "premise: with signcolumn=yes:9 Neovim must count other than {WRAPPED_ROWS} rows; it \
         reads {nvim:?}"
    );
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the total to be counted again as Neovim's {} with signcolumn=yes:9; {WRAPPED_ROWS} \
             means a sign column change is never counted",
            nvim.total
        ),
        |rows| rows.total == nvim.total,
    );
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let win = ready_rows(&core, &waiter, &probe);
    core.send_input(InputEvent::Resize { cols: 60, rows: 24 });
    let nvim = neovim(&core, &probe);
    assert_ne!(
        nvim.total, WRAPPED_ROWS,
        "premise: a 60-column UI must make Neovim count other than {WRAPPED_ROWS} rows; it reads \
         {nvim:?}"
    );
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the total to be counted again as Neovim's {} once the UI is 60 columns wide; \
             {WRAPPED_ROWS} means a WinScrolled that changes a window's width is never counted",
            nvim.total
        ),
        |rows| rows.total == nvim.total,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SR6. A window that switches to another buffer is counted again, and a split's new window is
/// counted beside the one it split from.
#[test]
fn a_buffer_switch_and_a_split_are_counted() {
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");

    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let win = ready_rows(&core, &waiter, &probe);
    let other = temp_md("alpha\nbravo\n");
    core.send_input(InputEvent::Open {
        path: other.path().to_path_buf(),
    });
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "window {win}'s total to be counted again as 2 once it shows a file of two short \
             lines; {WRAPPED_ROWS} means a buffer switch is never counted"
        ),
        |rows| rows.total == 2,
    );
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let win = ready_rows(&core, &waiter, &probe);
    core.send_input(InputEvent::SplitPane {
        orientation: SplitOrientation::Horizontal,
    });
    let new = poll_until(
        &waiter,
        &format!("a split's new window to be active, not {win}"),
        || core.read_snapshot().active_win,
        |active| active.is_some_and(|w| w != win),
    )
    .expect("poll_until returned only once a window was active");
    let both = poll_until(
        &waiter,
        &format!(
            "the published rows to hold windows {win} and {new}, each with total {WRAPPED_ROWS}; \
             a window missing means the split's new window is never counted"
        ),
        || (rows_of(&core, win), rows_of(&core, new)),
        |(old, split)| {
            old.is_some_and(|r| r.total == WRAPPED_ROWS)
                && split.is_some_and(|r| r.total == WRAPPED_ROWS)
        },
    );
    let heights = probe_values(
        &core,
        &[&format!("winheight({win})"), &format!("winheight({new})")],
        &probe,
    );
    let published = (both.0.map(|r| r.height), both.1.map(|r| r.height));
    let neovim_heights = (Some(number(&heights, 0)), Some(number(&heights, 1)));
    assert_eq!(
        published, neovim_heights,
        "after the split, the published heights of windows {win} and {new} (left) must be \
         Neovim's winheight() for each (right)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// ST1. From each of several first rows, a scroll to each of several rows, an absurd one
/// included, lands where `max_height` puts the row, clamped to the last, and publishes it, with
/// the text untouched. Each scroll to a row starts again from the first row, so that a scroll that
/// leaves the view where it was cannot meet the poll for another row.
#[test]
fn scroll_to_row_lands_where_max_height_puts_the_row() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);
    let tick = neovim(&core, &probe).changedtick;

    core.scroll_to_row(win, 32);
    poll_above(&core, &waiter, win, 32, "scroll_to_row(32)");
    scroll_keys(&core, 30, false);
    let nvim = neovim(&core, &probe);
    assert_eq!(
        nvim.above, 3,
        "premise: a single 30<C-y> from row 32 must land a row short, on row 3, as Neovim's own \
         count reads it (left); on row 2 no case here sees whether a scroll that misses its row \
         is made again. Neovim reads {nvim:?}"
    );
    poll_above(&core, &waiter, win, 3, "30<C-y> from row 32");

    let last = WRAPPED_ROWS - 1;
    for start in [0, 29, 32, 35, 90] {
        for target in [0, 1, 2, 3, 4, 5, 41, 100, last, u64::MAX] {
            core.scroll_to_row(win, start);
            poll_above(
                &core,
                &waiter,
                win,
                start,
                &format!("scroll_to_row({start}) before scroll_to_row({target})"),
            );
            let row = target.min(last);
            core.scroll_to_row(win, target);
            let rows = poll_above(
                &core,
                &waiter,
                win,
                row,
                &format!("scroll_to_row({target}) from row {start}, clamped to {row}"),
            );
            let nvim = neovim(&core, &probe);
            let expected = landing(&core, row, &probe);
            assert_eq!(
                nvim.view, expected,
                "scroll_to_row({target}) from row {start} must land Neovim's view (left) where \
                 max_height puts row {row} (right)"
            );
            assert_eq!(
                (rows.total, rows.height, nvim.changedtick),
                (WRAPPED_ROWS, HEIGHT, tick),
                "scroll_to_row({target}) from row {start} must leave the published total and \
                 height and Neovim's b:changedtick (left) as they were (right): a moved tick \
                 means the scroll typed into the buffer"
            );
        }
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// ST2. A scroll to a row leaves a cursor that stays in view where it is, and moves one the new
/// view leaves out exactly where Neovim's own scroll by the same rows moves it, both ways.
#[test]
fn scroll_to_row_moves_the_cursor_only_as_a_scroll_moves_it() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);

    type_str(&core, "5G");
    core.scroll_to_row(win, 3);
    poll_above(&core, &waiter, win, 3, "5G then scroll_to_row(3)");
    let cursor = neovim(&core, &probe).cursor;
    assert_eq!(
        (cursor.lnum, cursor.col),
        (5, 0),
        "a scroll to row 3, whose view still shows line 5, must leave the cursor on line 5 at \
         its first column; left is the cursor's line and 0-based column"
    );

    type_str(&core, "gg05l");
    core.scroll_to_row(win, 40);
    poll_above(&core, &waiter, win, 40, "gg05l then scroll_to_row(40)");
    let ours = neovim(&core, &probe).cursor;
    type_str(&core, "gg05l");
    poll_above(&core, &waiter, win, 0, "gg05l back at the top");
    scroll_keys(&core, 40, true);
    poll_above(&core, &waiter, win, 40, "40<C-e> from the top");
    let theirs = neovim(&core, &probe).cursor;
    assert_eq!(
        ours, theirs,
        "with the cursor at line 1, column 5, scroll_to_row(40)'s cursor (left) must be the one \
         Neovim's own 40<C-e> from the same view leaves (right)"
    );

    type_str(&core, "G");
    let end = neovim(&core, &probe).above;
    assert!(
        end >= 20,
        "premise: G must leave at least 20 rows above the view, and Neovim counts {end}"
    );
    poll_above(&core, &waiter, win, end, "G");
    core.scroll_to_row(win, end - 20);
    poll_above(&core, &waiter, win, end - 20, "G then a scroll 20 rows up");
    let ours = neovim(&core, &probe).cursor;
    type_str(&core, "G");
    poll_above(&core, &waiter, win, end, "G again");
    scroll_keys(&core, 20, false);
    poll_above(&core, &waiter, win, end - 20, "20<C-y> from the end");
    let theirs = neovim(&core, &probe).cursor;
    assert_eq!(
        ours,
        theirs,
        "with the cursor on the last line, scroll_to_row({})'s cursor (left) must be the one \
         Neovim's own 20<C-y> from the same view leaves (right)",
        end - 20
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// ST3. A scroll to a row through a session server lands on its row and publishes it to the
/// client.
#[test]
fn scroll_to_row_through_a_session_server() {
    let (client, waiter, _file) = start_served_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&client, &waiter, &probe);

    client.scroll_to_row(win, 41);
    poll_above(&client, &waiter, win, 41, "the client's scroll_to_row(41)");
    let view = neovim(&client, &probe).view;
    let expected = landing(&client, 41, &probe);
    assert_eq!(
        expected,
        View {
            topline: 14,
            skipcol: 160,
            topfill: 0,
        },
        "premise: max_height must put row 41 at line 14, skipcol 160, the third of its three rows; \
         left is where it puts it"
    );
    assert_eq!(
        view, expected,
        "through a server, scroll_to_row(41) must land Neovim's view (left) where max_height puts \
         row 41 (right)"
    );

    client.shutdown().expect("shutdown should be Ok");
}

/// ST4. A scroll to a row of a floating window, which is not one of the counted windows, leaves
/// its view as it is.
#[test]
fn scroll_to_row_on_a_floating_window_does_nothing() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    ready_rows(&core, &waiter, &probe);

    ex_command(
        &core,
        "lua vim.api.nvim_open_win(0, false, { relative = 'editor', row = 2, col = 2, \
         width = 40, height = 6 })",
    );
    let float: i64 = number(
        &probe_values(
            &core,
            &["luaeval(\"vim.tbl_filter(function(w) return vim.api.nvim_win_get_config(w).relative ~= '' end, vim.api.nvim_list_wins())[1]\")"],
            &probe,
        ),
        0,
    );
    core.scroll_to_row(float, 10);
    settle_for(&waiter, SETTLE);
    let after = probe_values(
        &core,
        &[
            &format!("win_id2win({float})"),
            &format!("line('w0', {float})"),
        ],
        &probe,
    );
    let (number_of_float, top): (u64, u64) = (number(&after, 0), number(&after, 1));
    assert!(
        number_of_float > 0,
        "premise: the floating window {float} must still be open {SETTLE:?} after the scroll, but \
         win_id2win reads {number_of_float}, so its top line below would prove nothing"
    );
    assert_eq!(
        top, 1,
        "{SETTLE:?} after scroll_to_row(10) on the floating window {float}, its top line (left) \
         must still be line 1 (right): another line means the scroll reached a window the rows \
         do not count"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// ST6. A scroll to a row of a window that is not current scrolls that window, and not the
/// current one.
#[test]
fn scroll_to_row_scrolls_a_window_that_is_not_current() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);

    core.send_input(InputEvent::SplitPane {
        orientation: SplitOrientation::Horizontal,
    });
    let new = poll_until(
        &waiter,
        &format!("premise: a split's new window to be active, not {win}"),
        || core.read_snapshot().active_win,
        |active| active.is_some_and(|w| w != win),
    )
    .expect("poll_until returned only once a window was active");
    poll_until(
        &waiter,
        &format!(
            "premise: the published rows to hold windows {win} and {new}, each with total \
             {WRAPPED_ROWS} and above 0"
        ),
        || (rows_of(&core, win), rows_of(&core, new)),
        |(old, split)| {
            [old, split]
                .iter()
                .all(|rows| rows.is_some_and(|r| r.total == WRAPPED_ROWS && r.above == 0))
        },
    );

    core.scroll_to_row(win, 10);
    poll_above(
        &core,
        &waiter,
        win,
        10,
        &format!("scroll_to_row(10) on window {win}, while window {new} is current"),
    );
    settle_for(&waiter, SETTLE);
    assert_eq!(
        rows_of(&core, new).map(|r| r.above),
        Some(0),
        "{SETTLE:?} after scroll_to_row(10) on window {win}, the current window {new}'s published \
         rows above (left) must still be 0 (right): another count means the current window was \
         scrolled too"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// ST5. A scroll to a row dismisses a showing toast, as a wheel scroll does.
#[test]
fn scroll_to_row_dismisses_a_toast() {
    const MARKER: &str = "rows toast xray";
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);

    let toast = || {
        let snap = core.read_snapshot();
        let text: String = snap
            .toast
            .lines()
            .iter()
            .flatten()
            .map(|chunk| chunk.text.clone())
            .collect();
        (snap.toast.visible, snap.toast.messages.len(), text)
    };
    ex_command(&core, &format!("echo \"{MARKER}\""));
    poll_until(
        &waiter,
        &format!("premise: the :echo to show {MARKER:?} in the toast"),
        toast,
        |(visible, _, text)| *visible && text.contains(MARKER),
    );
    settle_for(&waiter, SETTLE);
    let held = toast();
    assert!(
        held.0 && held.2.contains(MARKER),
        "premise: the toast must still show {MARKER:?} {SETTLE:?} later with no input, but reads \
         {held:?}, so a dismissal seen below would prove nothing"
    );

    core.scroll_to_row(win, 10);
    poll_until(
        &waiter,
        "the toast to be hidden and hold no message after scroll_to_row(10); a timeout means a \
         scroll to a row never dismisses it",
        toast,
        |(visible, messages, _)| !*visible && *messages == 0,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// TS2. A scroll of a terminal session to an offset through a session server moves its viewport
/// there, as the client's frame shows.
#[test]
fn terminal_scroll_to_through_a_session_server() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (client, waiter) = start_served_at(cwd);
    let id = open_session(
        &client,
        TerminalTarget::Window(0),
        sh_script("i=1; while [ $i -le 100 ]; do echo L$i; i=$((i+1)); done; exec sleep 1000"),
    );
    let bottom = poll_frame(&client, &waiter, id, "L100 on screen", |frame| {
        (0..frame.rows).any(|row| frame.row_text(row) == "L100")
    });
    let at_bottom = bottom.scrollbar.total - bottom.scrollbar.len;
    assert!(
        bottom.scrollbar.offset == at_bottom && at_bottom > 20,
        "premise: the viewport must start at the bottom, offset {at_bottom}, with more than 20 \
         rows above it; the scrollbar reads {:?}",
        bottom.scrollbar
    );

    client.terminal_scroll_to(id, at_bottom - 20);
    poll_frame(
        &client,
        &waiter,
        id,
        &format!(
            "the client's frame to show offset {} after its terminal_scroll_to; the bottom's \
             offset means the call never reached the session, another that it carried another \
             offset",
            at_bottom - 20
        ),
        |frame| frame.scrollbar.offset == at_bottom - 20,
    );

    client.shutdown().expect("shutdown should be Ok");
}

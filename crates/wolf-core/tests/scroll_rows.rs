//! Real-Neovim tests of a window's document in screen rows, which a scrollbar is measured in, of
//! the scrolls a scrollbar asks for, and of the last screen every scroll stops at:
//! `Snapshot.scroll_rows` following each scroll and counted again after a change to the text, the
//! buffer, the width or the wrapping, a resize of the window's grid or of the UI included, with the
//! height a grid resize gives; `WolfCore::scroll_to_row` landing where `nvim_win_text_height`'s
//! `max_height` puts the row, up to the window's limit, moving the cursor only as Neovim's own
//! scroll does, in process and through a session server, scrolling a window that is not current
//! and leaving a floating one alone; `terminal_scroll_to` through a session server; and every
//! scroll, by key, wheel, a mapping's `winrestview`, a deletion, a taller grid or a fold opened,
//! stopping with at most the limit above the first visible row, partway into a wrapped line
//! under `smoothscroll`, a document that fits staying at its first row, with any virtual lines
//! above its first line shown, and keeping characters typed into it in order, an insert-mode
//! cursor left past its line's end with and without `smoothscroll`, and no frame past the limit
//! reaching a session client.
//!
//! Each case starts its own core on a fixture of wrapped lines ([`wrapped_doc`]) or of long lines
//! with a closed fold and virtual lines ([`folded_doc`]), at the default 80x24. A window's limit
//! is its document's rows less its height, or `0` when the document fits: [`LIMIT`] for
//! [`wrapped_doc`].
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
//!   keys wait, but in SL7, which types two ahead on purpose. Such a query also has Neovim fire
//!   `WinScrolled` for a scroll that a key's redraw made, which otherwise waits for the next
//!   input, so SR3 sends its last `<C-y>` with nothing after it until it reads the rows.
//! - A scroll lands where the landing rule of [`landing`] reads it off `nvim_win_text_height` with
//!   `max_height`, which counts from the document's first row whatever the view.
//! - [`probe_values`] types keys, so a case reads the published rows before a probe whenever the
//!   next input could change them, and never probes in insert mode.
//! - `G` leaves [`wrapped_doc`]'s window at [`LIMIT`], its last row at its bottom, with no stop of
//!   Wolf's; SL1, SL9 and [`served_at_the_limit`] assert it before they scroll on from there.
//!   Neovim's own `<C-d>` never passes the limit, so SL1's and SL5's `<C-d>` kinds pass without
//!   the stop too: they are kept so that a Neovim whose `<C-d>` passes it shows.
//! - Four of [`wrapped_doc`]'s lines count 12 rows, fewer than the window holds, and SL6's last
//!   line wraps to more rows than the window holds; each case asserts its count first.
//! - Without `smoothscroll` a scroll moves by whole lines, and [`LIMIT`] is a line boundary, since
//!   [`HEIGHT`] is a whole number of [`wrapped_doc`]'s 3-row lines; SL9 and SL12 rest on it.
//! - A fold opened with no edit fires no count, so the published total keeps the closed fold's
//!   count while Neovim counts the opened one; SL10 asserts both before it scrolls.
//! - Under `splitkeep=topline` a window grid grown from 20 rows to 24 at the end keeps its view,
//!   160 rows above, past the limit, until its rows are counted again. It was measured on the
//!   pinned Neovim when the stop was designed and is not asserted, since it lasts only until that
//!   count; SL4 rests on it.
//! - Neovim draws each row past a document's end as `~`, `fillchars`' default `eob`, so a frame
//!   that shows a row past the end shows `~` on its window grid's last row. SL3 and SL7 read that
//!   row, and [`served_at_the_limit`] asserts the option first.
//! - Neovim leaves virtual lines above line 1 hidden at the window's first line, `topfill` 0,
//!   until `<C-y>` scrolls them in. It was measured on the pinned Neovim when the stop was
//!   designed and is not asserted, since Wolf's stop scrolls them in; SL13 rests on it, and fails
//!   on a stop that takes the first line for the first row.
//! - A `:normal!` run from insert mode fires a `ModeChanged` into insert mode even when it scrolls
//!   nothing. It was measured as the one above was and is not asserted; SL11's count of entries
//!   into insert mode rests on it, and counts one for each key on a stop that runs `<C-y>` at the
//!   window's first row.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{
    active_window, ch, config_in, ctrl, ex_command, grid_of_win, key, open_session, poll_frame,
    poll_until, probe_values, serve, settle_for, sh_script, start_core_with_temp_md,
    start_served_at, start_served_with_temp_md, temp_md, type_str, FlushWaiter, RawConnection,
    RawReader, Served, DEFAULT_COLS, DEFAULT_ROWS,
};
use wolf_core::session::Replica;
use wolf_core::{
    CoreApi, InputEvent, Key, ScrollDirection, ScrollEvent, ScrollRows, ServerOptions,
    SplitOrientation, TerminalTarget,
};

/// The lines of [`wrapped_doc`].
const WRAPPED_LINES: u64 = 60;
/// The words on each line of [`wrapped_doc`], `word1` to `word30`: 200 characters a line.
const WRAPPED_WORDS: u64 = 30;
/// The rows Neovim counts in [`wrapped_doc`] at 80 columns: three a line.
const WRAPPED_ROWS: u64 = 180;
/// The editor window's height in rows at the default 80x24.
const HEIGHT: u64 = 24;
/// The most rows above the first visible row that any scroll leaves [`wrapped_doc`]'s window: its
/// last screen, where its last row is at its bottom.
const LIMIT: u64 = WRAPPED_ROWS - HEIGHT;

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
    wrapped_lines(WRAPPED_LINES)
}

/// `lines` of [`wrapped_doc`]'s lines.
fn wrapped_lines(lines: u64) -> String {
    let line = (1..=WRAPPED_WORDS)
        .map(|n| format!("word{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    (0..lines).map(|_| format!("{line}\n")).collect()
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
    /// The last line the window shows, as `line('w$')` reads it.
    last_line: u64,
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
            "line('w$')",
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
        last_line: number(&values, 10),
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
/// included, lands where `max_height` puts the row, clamped to the limit, and publishes it, with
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
            let row = target.min(LIMIT);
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
/// view leaves out exactly where Neovim's own scroll by the same rows moves it, both ways; and a
/// scroll to a row past the limit moves it as Neovim's own scroll to the limit does.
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

    type_str(&core, "gg05l");
    poll_above(
        &core,
        &waiter,
        win,
        0,
        "gg05l before scroll_to_row(u64::MAX)",
    );
    core.scroll_to_row(win, u64::MAX);
    poll_above(
        &core,
        &waiter,
        win,
        LIMIT,
        "gg05l then scroll_to_row(u64::MAX)",
    );
    let ours = neovim(&core, &probe).cursor;
    type_str(&core, "gg05l");
    poll_above(
        &core,
        &waiter,
        win,
        0,
        &format!("gg05l before {LIMIT}<C-e>"),
    );
    scroll_keys(&core, LIMIT, true);
    poll_above(
        &core,
        &waiter,
        win,
        LIMIT,
        &format!("{LIMIT}<C-e> from the top"),
    );
    let theirs = neovim(&core, &probe).cursor;
    assert_eq!(
        ours, theirs,
        "with the cursor at line 1, column 5, scroll_to_row(u64::MAX)'s cursor (left) must be the \
         one Neovim's own {LIMIT}<C-e> to the limit leaves (right): another means the scroll to \
         a row past the limit moves the cursor otherwise than a scroll to the limit"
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

/// A wheel scroll down over row 5, column 5 of window grid `grid`.
fn wheel(grid: u64) -> InputEvent {
    InputEvent::Scroll(ScrollEvent {
        direction: ScrollDirection::Down,
        grid,
        row: 5,
        col: 5,
    })
}

/// Sends `events` and waits for a blocking query, as [`step`] does for one.
fn steps<C: CoreApi + ?Sized>(core: &C, events: &[InputEvent]) {
    for event in events {
        core.send_input(event.clone());
    }
    let _ = core.ignorecase();
}

/// The `:nnoremap` line that maps `<F2>` to a `winrestview` with the last line as the top line, as
/// a user's mapping or a plugin may scroll, counting its runs in `g:wolf_test_maps`.
const TOPLINE_MAPPING: &str =
    "nnoremap <F2> <Cmd>let g:wolf_test_maps = get(g:, 'wolf_test_maps', \
     0) + 1<Bar>call winrestview({'topline': line('$')})<CR>";

/// How many times [`TOPLINE_MAPPING`] has run, read through [`probe_values`].
fn mapping_runs<C: CoreApi + ?Sized>(core: &C, probe: &Path) -> u64 {
    number(
        &probe_values(core, &["get(g:, 'wolf_test_maps', 0)"], probe),
        0,
    )
}

/// Asserts that Neovim's current window, as `nvim` reads it, is at its limit `limit` after
/// `what`: that many rows above its first visible row, its document's last row at its bottom and
/// line `last_line` the last it shows.
fn assert_at_limit(nvim: &Neovim, limit: u64, last_line: u64, what: &str) {
    assert_eq!(
        (nvim.above, nvim.total - nvim.above, nvim.last_line),
        (limit, nvim.height, last_line),
        "after {what}, Neovim's rows above its first visible row, its rows from there to the \
         document's end and the last line it shows (left) must be the limit {limit}, the window's \
         height and line {last_line} (right): more rows above and fewer to the end than the \
         height mean the window shows rows past its last screen, fewer above that it stopped \
         short of it. Neovim reads {nvim:?}"
    );
}

/// What a session client's published snapshot showed of one window after one recorded message:
/// the text of the window grid's last row and the window's published rows, each `None` when the
/// snapshot held none.
#[derive(Debug)]
struct Shown {
    last_row: Option<String>,
    rows: Option<ScrollRows>,
}

/// Applies every message `recording` holds to `replica`, in order, and returns what its published
/// snapshot showed of window `win` after each.
fn replay(recording: &RawReader, replica: &mut Replica, win: i64) -> Vec<Shown> {
    recording
        .drain()
        .into_iter()
        .map(|message| {
            let _ = replica.apply(message);
            let snap = replica.published();
            let last_row = snap
                .windows
                .values()
                .find(|info| info.win == win)
                .and_then(|info| snap.grid(info.grid))
                .map(|grid| grid.row_text(grid.rows.saturating_sub(1)));
            Shown {
                last_row,
                rows: snap.scroll_rows.get(&win).copied(),
            }
        })
        .collect()
}

/// Asserts that no frame of `shown`, recorded after `what`, showed a row past window `win`'s
/// document's end on its last row, nor, with a `limit`, published more rows above than it, and
/// that at least one showed the window's grid.
fn assert_no_frame_past(shown: &[Shown], win: i64, limit: Option<u64>, what: &str) {
    let with_grid = shown.iter().filter(|s| s.last_row.is_some()).count();
    assert!(
        with_grid > 0,
        "of the {} messages recorded after {what}, none showed window {win}'s grid, so no frame \
         past the limit could be seen",
        shown.len()
    );
    let past: Vec<(usize, &Shown)> = shown
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.last_row
                .as_deref()
                .is_some_and(|row| row.starts_with('~'))
                || s.rows
                    .zip(limit)
                    .is_some_and(|(rows, limit)| rows.above > limit)
        })
        .collect();
    assert!(
        past.is_empty(),
        "of the {} messages recorded after {what}, each listed here (its index and what the \
         published snapshot showed) has `~` on window {win}'s last row, a row past the document's \
         end, or more rows above than the limit {limit:?}: {past:?}",
        shown.len()
    );
}

/// A session server on [`wrapped_doc`] as `doc.md` in a fresh canonical cwd, with a recorder
/// attached before the file opens, and the server's window at [`LIMIT`] after `G`. Returns the
/// server, the recording, the recorder's replica and the window.
///
/// The recorder is a connection attached as `session_replica.rs`'s R2 attaches one, whose
/// messages [`replay`] applies to a `Replica`. Every message up to the replica's publishing
/// [`LIMIT`] is applied unchecked, since the startup buffer's frames show `~` rows.
fn served_at_the_limit(probe: &Path) -> (Served, RawReader, Replica, i64) {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let doc = cwd.join("doc.md");
    std::fs::write(&doc, wrapped_doc()).expect("failed to write doc.md");
    let served = serve(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let (raw, _hello, attach) = RawConnection::attach(&served.server, "frames");
    let recording = raw.into_reader();
    let mut replica = Replica::new(attach);

    served.client.send_input(InputEvent::Open { path: doc });
    let win = ready_rows(&served.client, &served.waiter, probe);
    let eob = probe_values(
        &served.client,
        &[r"matchstr(&fillchars, 'eob:\zs[^,]*')"],
        probe,
    );
    assert!(
        eob[0].is_empty() || eob[0] == "~",
        "premise: 'fillchars' must leave rows past the end drawn as `~`, its default, but its eob \
         reads {:?}, so a frame past the end could show no `~` below",
        eob[0]
    );
    type_str(&served.client, "G");
    let nvim = neovim(&served.client, probe);
    assert_eq!(
        nvim.above, LIMIT,
        "premise: G must leave the window at the limit (right); Neovim reads {nvim:?}"
    );
    poll_above(&served.client, &served.waiter, win, LIMIT, "G");
    poll_until(
        &served.waiter,
        &format!("the recorder's replica to publish window {win}'s rows above as {LIMIT} after G"),
        || {
            let _ = replay(&recording, &mut replica, win);
            replica.published().scroll_rows.get(&win).copied()
        },
        |rows| rows.is_some_and(|r| r.above == LIMIT),
    );
    (served, recording, replica, win)
}

/// How many of [`wrapped_doc`]'s lines make a document shorter than the window.
const FITTING_LINES: u64 = 4;

/// Waits for the first published rows of [`FITTING_LINES`] of [`wrapped_doc`]'s lines, the whole
/// document at the top, and asserts that Neovim counts fewer rows than the window holds. Returns
/// the window.
fn ready_fitting_rows<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter, probe: &Path) -> i64 {
    let rows = FITTING_LINES * 3;
    let win = active_window(core, waiter);
    let nvim = neovim(core, probe);
    assert_eq!(
        (nvim.total, nvim.height),
        (rows, HEIGHT),
        "premise: Neovim must count {FITTING_LINES} wrapped lines as {rows} rows, fewer than the \
         window's {HEIGHT}; left is its count and winheight(0)"
    );
    poll_rows(
        core,
        waiter,
        win,
        &format!("the first published rows, total {rows} and above 0"),
        |seen| seen.total == rows && seen.above == 0,
    );
    win
}

/// SL1. From the last screen, which `G` reaches, repeated `<C-e>`, wheel scrolls, `<C-d>` and
/// `<C-f>`, and `zt`, each leave the window at the limit, its last row at its bottom, and publish
/// it. The `<C-d>` kind passes without Wolf's stop too, as the module's premises say.
#[test]
fn every_scroll_stops_at_the_last_screen() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);
    let grid = grid_of_win(&core, win).expect("premise: the window has a grid");

    let kinds = [
        ("<C-e> x5", 5, vec![ctrl(Key::Char('e'))]),
        ("the wheel x5", 5, vec![wheel(grid)]),
        ("<C-d> x5", 5, vec![ctrl(Key::Char('d'))]),
        ("<C-f> x5", 5, vec![ctrl(Key::Char('f'))]),
        ("zt", 1, vec![ch('z'), ch('t')]),
    ];
    for (what, times, events) in kinds {
        type_str(&core, "gg");
        type_str(&core, "G");
        let start = neovim(&core, &probe);
        assert_eq!(
            start.above, LIMIT,
            "premise: gg then G must leave the window at the limit (right) before {what}; Neovim \
             reads {start:?}"
        );
        for _ in 0..times {
            steps(&core, &events);
        }
        settle_for(&waiter, SETTLE);
        let published = rows_of(&core, win);
        let nvim = neovim(&core, &probe);
        assert_at_limit(&nvim, LIMIT, WRAPPED_LINES, &format!("G then {what}"));
        assert_eq!(
            published.map(|rows| rows.above),
            Some(LIMIT),
            "{SETTLE:?} after G then {what}, the published rows above (left) must be the limit \
             (right), where Neovim's view is"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// SL2. A user's mapping that scrolls by `winrestview` to the last line as the top line leaves
/// the window at the limit.
#[test]
fn a_mappings_winrestview_stops_at_the_last_screen() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    ready_rows(&core, &waiter, &probe);

    ex_command(&core, TOPLINE_MAPPING);
    type_str(&core, "G");
    step(&core, key(Key::F(2)));
    settle_for(&waiter, SETTLE);
    let nvim = neovim(&core, &probe);
    let runs = mapping_runs(&core, &probe);
    assert_eq!(
        runs, 1,
        "premise: <F2> must run the mapping once (right), but it ran {runs} times, so the view \
         below says nothing of its scroll"
    );
    assert_at_limit(
        &nvim,
        LIMIT,
        WRAPPED_LINES,
        "G then a mapping's winrestview({'topline': line('$')})",
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL3. Lines deleted at the end while the window shows them leave the window at the new limit,
/// and no frame a session client receives shows a row past the document's end. The published
/// rows above are not read frame by frame here, since their total waits for the count.
#[test]
fn a_deletion_at_the_end_publishes_no_frame_past_it() {
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let (served, recording, mut replica, win) = served_at_the_limit(&probe);
    let total = WRAPPED_ROWS - 2 * 3;
    let limit = total - HEIGHT;

    type_str(&served.client, "dd");
    type_str(&served.client, "dd");
    poll_rows(
        &served.client,
        &served.waiter,
        win,
        &format!(
            "the published rows to read total {total} and above {limit}, the new limit, after dd \
             twice at the last screen; above {LIMIT} means the window stayed past the new limit"
        ),
        |rows| rows.total == total && rows.above == limit,
    );
    let mut shown = Vec::new();
    poll_until(
        &served.waiter,
        &format!("the recorder's replica to publish total {total} and above {limit}"),
        || {
            shown.extend(replay(&recording, &mut replica, win));
            replica.published().scroll_rows.get(&win).copied()
        },
        |rows| rows.is_some_and(|r| r.total == total && r.above == limit),
    );
    assert_no_frame_past(&shown, win, None, "dd twice at the last screen");

    served.end();
}

/// SL4. A window grid grown taller at the end, which leaves the view where it was, past the new
/// limit, under `splitkeep=topline`, stops at the limit once its rows are counted again.
#[test]
fn a_window_grown_taller_stops_at_the_last_screen() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);
    let grid = grid_of_win(&core, win).expect("premise: the window has a grid");

    ex_command(&core, "set splitkeep=topline");
    core.send_input(InputEvent::ResizeGrid {
        grid,
        cols: 80,
        rows: 20,
    });
    poll_rows(
        &core,
        &waiter,
        win,
        "premise: the published height to read 20 once the grid is 80x20",
        |rows| rows.height == 20,
    );
    type_str(&core, "G");
    poll_above(
        &core,
        &waiter,
        win,
        WRAPPED_ROWS - 20,
        "G in the 20-row grid",
    );

    core.send_input(InputEvent::ResizeGrid {
        grid,
        cols: 80,
        rows: 24,
    });
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the published rows to read height {HEIGHT} and above {LIMIT}, the limit, once the \
             grid is 80x24 again; above {} means the taller window stayed past its last screen",
            WRAPPED_ROWS - 20
        ),
        |rows| rows.height == HEIGHT && rows.above == LIMIT,
    );
    let nvim = neovim(&core, &probe);
    assert_at_limit(
        &nvim,
        LIMIT,
        WRAPPED_LINES,
        "the grid grown from 20 rows to 24",
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL5. A document shorter than its window stays at its first row under `<C-e>`, wheel scrolls,
/// `<C-d>`, `<C-f>`, `G` then `zt`, and `G` then a mapping's `winrestview`. The `<C-d>` kind
/// passes without Wolf's stop too, as the module's premises say.
#[test]
fn a_document_that_fits_stays_at_its_first_row() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_lines(FITTING_LINES));
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_fitting_rows(&core, &waiter, &probe);
    let grid = grid_of_win(&core, win).expect("premise: the window has a grid");
    ex_command(&core, TOPLINE_MAPPING);

    let kinds = [
        ("<C-e> x3", 3, vec![ctrl(Key::Char('e'))]),
        ("the wheel x3", 3, vec![wheel(grid)]),
        ("<C-d>", 1, vec![ctrl(Key::Char('d'))]),
        ("<C-f>", 1, vec![ctrl(Key::Char('f'))]),
        ("G then zt", 1, vec![ch('G'), ch('z'), ch('t')]),
        ("G then the mapping", 1, vec![ch('G'), key(Key::F(2))]),
    ];
    for (what, times, events) in kinds {
        type_str(&core, "gg");
        for _ in 0..times {
            steps(&core, &events);
        }
        settle_for(&waiter, SETTLE);
        let published = rows_of(&core, win);
        let nvim = neovim(&core, &probe);
        assert_eq!(
            (nvim.above, nvim.view),
            (
                0,
                View {
                    topline: 1,
                    skipcol: 0,
                    topfill: 0,
                }
            ),
            "after gg then {what} on a document that fits, Neovim's rows above and view (left) \
             must be its first row (right): rows above mean the window shows rows past the end"
        );
        assert_eq!(
            published.map(|rows| rows.above),
            Some(0),
            "{SETTLE:?} after gg then {what}, the published rows above (left) must be 0 (right)"
        );
    }
    let runs = mapping_runs(&core, &probe);
    assert_eq!(
        runs, 1,
        "premise: <F2> must run the mapping once (right), but it ran {runs} times, so its kind \
         above says nothing of its scroll"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL6. A last line that wraps to more rows than the window holds stops partway into it, at the
/// limit, under `smoothscroll`.
#[test]
fn a_last_line_taller_than_the_window_stops_partway_into_it() {
    const LEAD: u64 = 20;
    let doc = format!("{}{}\n", wrapped_lines(LEAD), "long ".repeat(600));
    let (core, waiter, _file) = start_core_with_temp_md(&doc);
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = active_window(&core, &waiter);
    let counts = probe_values(
        &core,
        &[
            NEOVIM_TOTAL,
            &format!("luaeval(\"vim.api.nvim_win_text_height(0, {{ start_row = {LEAD} }}).all\")"),
        ],
        &probe,
    );
    let (total, last_rows): (u64, u64) = (number(&counts, 0), number(&counts, 1));
    assert!(
        last_rows > HEIGHT,
        "premise: the last line must wrap to more rows than the window's {HEIGHT}, but Neovim \
         counts {last_rows} of the document's {total}"
    );
    let limit = total - HEIGHT;
    poll_rows(
        &core,
        &waiter,
        win,
        &format!("the first published rows, total {total} and above 0"),
        |rows| rows.total == total && rows.above == 0,
    );

    type_str(&core, "G");
    for _ in 0..3 {
        step(&core, ctrl(Key::Char('f')));
    }
    poll_above(&core, &waiter, win, limit, "G then <C-f> x3");
    let nvim = neovim(&core, &probe);
    assert_at_limit(&nvim, limit, LEAD + 1, "G then <C-f> x3");
    assert!(
        nvim.view.topline == LEAD + 1 && nvim.view.skipcol > 0,
        "after G then <C-f> x3, Neovim's view must start inside the last line, line {}, past its \
         first row: it reads {:?}",
        LEAD + 1,
        nvim.view
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL7. `<C-e>` typed ahead at the last screen, two keys at a time, publishes no frame past the
/// limit to a session client. The two may reach Neovim in one input or in two back to back.
#[test]
fn typed_ahead_scrolls_publish_no_frame_past_the_last_screen() {
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let (served, recording, mut replica, win) = served_at_the_limit(&probe);

    let mut shown = Vec::new();
    for _ in 0..3 {
        served.client.send_input(ctrl(Key::Char('e')));
        served.client.send_input(ctrl(Key::Char('e')));
        settle_for(&served.waiter, SETTLE);
        shown.extend(replay(&recording, &mut replica, win));
    }
    // The probe's own frames follow every frame of the keys, so the recording holds them all.
    let nvim = neovim(&served.client, &probe);
    settle_for(&served.waiter, SETTLE);
    shown.extend(replay(&recording, &mut replica, win));
    assert_at_limit(&nvim, LIMIT, WRAPPED_LINES, "<C-e> typed ahead in pairs");
    assert_no_frame_past(&shown, win, Some(LIMIT), "<C-e> typed ahead in pairs");

    served.end();
}

/// SL8. Scrolls in insert mode at the end stop at the limit and leave the cursor past its line's
/// end, where `A` put it, so a character typed next lands at the end.
#[test]
fn an_insert_mode_scroll_stops_at_the_last_screen_and_keeps_the_cursor() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    ready_rows(&core, &waiter, &probe);

    type_str(&core, "GA");
    for _ in 0..3 {
        step(&core, key(Key::PageDown));
    }
    type_str(&core, "Q");
    core.send_input(key(Key::Esc));
    let nvim = neovim(&core, &probe);
    let last = probe_values(&core, &["getline('$')"], &probe).remove(0);
    assert_at_limit(&nvim, LIMIT, WRAPPED_LINES, "G, A and <PageDown> x3");
    let tail = &last[last.len().saturating_sub(12)..];
    assert!(
        last.ends_with("word30Q"),
        "after G, A, <PageDown> x3 and a typed Q, the last line must end `word30Q`, but it ends \
         {tail:?}: `word3Q0` means the Q landed before the line's last character"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL9. Without `smoothscroll`, each `<C-e>` from the last screen leaves the window at the limit,
/// a line boundary, rather than a line or more short of it.
#[test]
fn without_smoothscroll_a_scroll_stops_at_the_last_screen() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    ready_rows(&core, &waiter, &probe);

    ex_command(&core, "set nosmoothscroll");
    type_str(&core, "G");
    let start = neovim(&core, &probe);
    assert_eq!(
        start.above, LIMIT,
        "premise: G must leave the window at the limit (right); Neovim reads {start:?}"
    );
    for i in 1..=3 {
        step(&core, ctrl(Key::Char('e')));
        settle_for(&waiter, SETTLE);
        let nvim = neovim(&core, &probe);
        assert_at_limit(
            &nvim,
            LIMIT,
            WRAPPED_LINES,
            &format!("<C-e> number {i} from the last screen without smoothscroll"),
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// SL10. A fold opened with no edit, while the published total still counts it closed, lets
/// wheel scrolls reach the limit of the document as Neovim counts it.
#[test]
fn a_fold_opened_with_no_edit_lets_a_scroll_reach_the_end() {
    const FOLDED_TOTAL: u64 = WRAPPED_ROWS - 9 * 3 + 1;
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_rows(&core, &waiter, &probe);
    let grid = grid_of_win(&core, win).expect("premise: the window has a grid");

    ex_command(&core, "50,58fold");
    ex_command(&core, "1s/word1/WORD1/");
    let folded = neovim(&core, &probe);
    assert_eq!(
        folded.total, FOLDED_TOTAL,
        "premise: Neovim must count lines 50 to 58 folded as one row (right); it reads {folded:?}"
    );
    poll_rows(
        &core,
        &waiter,
        win,
        &format!("premise: the edit's count to publish the folded total {FOLDED_TOTAL}"),
        |rows| rows.total == FOLDED_TOTAL,
    );

    type_str(&core, "50Gzo");
    settle_for(&waiter, SETTLE);
    let published = rows_of(&core, win).map(|rows| rows.total);
    let opened = neovim(&core, &probe).total;
    assert_eq!(
        (opened, published),
        (WRAPPED_ROWS, Some(FOLDED_TOTAL)),
        "premise: once zo opens the fold, Neovim must count {WRAPPED_ROWS} rows while the \
         published total keeps the folded {FOLDED_TOTAL}, which is what makes the counts lag; \
         left is Neovim's count and the published total"
    );

    type_str(&core, "gg");
    for _ in 0..90 {
        step(&core, wheel(grid));
    }
    settle_for(&waiter, SETTLE);
    let nvim = neovim(&core, &probe);
    assert_at_limit(
        &nvim,
        LIMIT,
        WRAPPED_LINES,
        "the fold opened, gg and the wheel x90",
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL11. Characters typed one at a time at a line's end in a document that fits land in order,
/// with insert mode entered once, for the `A`.
#[test]
fn typing_at_a_line_end_in_a_document_that_fits_keeps_its_order() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_lines(FITTING_LINES));
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    ready_fitting_rows(&core, &waiter, &probe);

    ex_command(
        &core,
        "autocmd ModeChanged *:i* let g:wolf_test_inserts = get(g:, 'wolf_test_inserts', 0) + 1",
    );
    type_str(&core, "GA");
    for c in ['a', 'b', 'c', 'd'] {
        step(&core, ch(c));
    }
    core.send_input(key(Key::Esc));
    let values = probe_values(
        &core,
        &["getline('$')", "get(g:, 'wolf_test_inserts', 0)"],
        &probe,
    );
    let last = &values[0];
    let inserts: u64 = number(&values, 1);
    let tail = &last[last.len().saturating_sub(12)..];
    assert!(
        last.ends_with("word30abcd"),
        "after G, A and a, b, c, d typed one at a time in a document that fits, the last line \
         must end `word30abcd`, but it ends {tail:?}: any other order means a character landed \
         before the one typed ahead of it"
    );
    assert_eq!(
        inserts, 1,
        "from G, A and a, b, c, d typed one at a time in a document that fits, Neovim must enter \
         insert mode once, for the A (right), but ModeChanged into insert mode fired {inserts} \
         times (left): each above 1 is an entry into insert mode while typing"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL12. Without `smoothscroll`, scrolls in insert mode at the end stop at the limit and leave the
/// cursor past its line's end, where `A` put it, so a character typed next lands at the end.
#[test]
fn without_smoothscroll_an_insert_mode_scroll_keeps_the_cursor() {
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_doc());
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    ready_rows(&core, &waiter, &probe);

    ex_command(&core, "set nosmoothscroll");
    type_str(&core, "GA");
    for _ in 0..2 {
        step(&core, key(Key::PageDown));
    }
    type_str(&core, "Q");
    core.send_input(key(Key::Esc));
    let nvim = neovim(&core, &probe);
    let last = probe_values(&core, &["getline('$')"], &probe).remove(0);
    assert_at_limit(
        &nvim,
        LIMIT,
        WRAPPED_LINES,
        "nosmoothscroll, G, A and <PageDown> x2",
    );
    let tail = &last[last.len().saturating_sub(12)..];
    assert!(
        last.ends_with("word30Q"),
        "after nosmoothscroll, G, A, <PageDown> x2 and a typed Q, the last line must end \
         `word30Q`, but it ends {tail:?}: `word3Q0` means the Q landed before the line's last \
         character"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// SL13. In a document that fits, with virtual lines above its first line, a stop leaves the
/// window at its first row, the virtual lines shown.
#[test]
fn a_document_that_fits_shows_its_virtual_lines_above_the_first_line() {
    const VIRTUAL: u64 = 2;
    let (core, waiter, _file) = start_core_with_temp_md(&wrapped_lines(FITTING_LINES));
    let dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = dir.path().join("probe");
    let win = ready_fitting_rows(&core, &waiter, &probe);
    let total = FITTING_LINES * 3 + VIRTUAL;

    ex_command(
        &core,
        "lua local ns = vim.api.nvim_create_namespace('wolf_test'); \
         vim.api.nvim_buf_set_extmark(0, ns, 0, 0, { virt_lines = { { { 'va' } }, { { 'vb' } } }, \
         virt_lines_above = true })",
    );
    // The edit keeps every line's rows, and its text change counts the virtual lines.
    ex_command(&core, "1s/word1/WORD1/");
    poll_rows(
        &core,
        &waiter,
        win,
        &format!(
            "the published rows to read total {total} and above 0 after an edit with {VIRTUAL} \
             virtual lines above line 1; above {VIRTUAL} means the window starts below them, \
             total {} that the edit was not counted",
            FITTING_LINES * 3
        ),
        |rows| rows.total == total && rows.above == 0,
    );
    let nvim = neovim(&core, &probe);
    assert_eq!(
        (nvim.above, nvim.total, nvim.view),
        (
            0,
            total,
            View {
                topline: 1,
                skipcol: 0,
                topfill: VIRTUAL,
            }
        ),
        "after {VIRTUAL} virtual lines above line 1 and an edit, Neovim's rows above, total and \
         view (left) must be the window's first row with the virtual lines shown (right): a \
         smaller topfill and as many more rows above mean the window starts below them"
    );

    core.shutdown().expect("shutdown should be Ok");
}

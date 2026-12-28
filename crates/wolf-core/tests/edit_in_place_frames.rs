//! Integration tests of the frame Neovim's refit reports for each window of an edit pane that
//! edits in place, by specs/edit-in-place.md#the-refit, against a real, hermetic
//! Neovim: the window's view pinned to its active range and the frame published with the grid
//! rows it describes, after an edit, a move, a scroll and a grid resize; the window's
//! `scrolloff`; the range of a join and of a line opened above a unit; the frame of a window that
//! is not current after an edit in another; the table a frame names; the windows that have no
//! frame; a session client's frame; a restart; a restored view; an edit while the completion
//! menu is open; and the page's view of a range taller than the window, which asks Neovim for the
//! slice the viewport covers and moves the cursor into the viewport, and the views that ask for
//! none. They also cover the range of a selection in Visual, Visual Line, Visual Block and Select
//! mode, its collapse in the snapshot that ends the mode, a second window's own range beside it,
//! the slice of a selection taller than the window, an option set with no edit, the one refit a
//! key sends, a slice while a `:` command line is open, and a `:` line that shows the window
//! whole before a row of the window leaves its range.
//!
//! Every case writes the edit-in-place setting on, so it holds [`hold_setting`]'s lock for its
//! whole run. It writes its fixture into the cwd as [`DOC`], edits it in the first pane's window,
//! asserts the units its body carries as a premise, and waits for that window's first frame. A
//! wait for a frame reads the snapshot and sends no key, since a key makes Neovim flush, which
//! would publish a frame that no flush of its own carried. A case that edits between two tables
//! first types [`HOLD`].
//!
//! A case whose assertions hold for any client takes any `CoreApi` and runs twice: `<name>` on a
//! `WolfCore` in process, and `<name>_through_server` on a `SessionClient` through a session
//! server. W13 also runs through a server with a [`Recorder`], so that the publish of the
//! restart's reset is judged with the rest, and W15 runs in process alone, since what it asserts
//! is Neovim's refit, which a session client relays as W12 covers. So do W17 to W21, whose views
//! reach a session server as W16's does, and W23, W24 and W27 to W32, whose selections reach one
//! as W22's does, and W33 and W34, whose views reach one as W16's does. W25, W26 and W35 run
//! through a server with a [`Recorder`].
//!
//! A case types no `:` while its selection must stand, since a typed `:` ends Visual mode: it
//! reads the snapshot there, and Neovim's values before the selection or after it ends.
//!
//! ## The recorder
//!
//! A case that asserts what one published snapshot holds together runs through a session server
//! and a [`Recorder`], which keeps what every publish showed. A wake cannot read a `WolfCore`,
//! which is not `Sync`; the records a session server sends are those its own fold applies, in
//! order, so each publish a replica of them makes is one the server's core made. Every recorder
//! case asserts that no recorded snapshot holds a frame for a window whose `in_place` entry is gone
//! or shows another buffer.
//!
//! The row check of W1, W2 and W4 reads a frame of the case's buffer against the grid published with
//! it: row `k` of the window's grid holds buffer line `first_line + anchor + k`, for each row the
//! range takes from the window's first. It holds only on a fixture no line of which wraps. It
//! leaves out a frame of the buffer the window shows before the case's document, whose rows are
//! not the fixture's, and a frame whose window is shown whole, whose rows are the window's view
//! as a search line draws it (specs/page-search.md#a-search-command-line).
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim running Wolf's `init.lua`, with a msgpack UI client
//! attached with `ext_linegrid`, `ext_multigrid`, `ext_messages`, `ext_popupmenu` and `rgb`, as
//! core attaches, or with `tools/nvim-probe.sh` where it says so.
//!
//! - P1: each edit of W1 and each move of W2 leaves the cursor in the unit, and the held marks
//!   over the lines, that its row gives, and each edit's rows are its lines', but the wrapped
//!   line's. `init.lua` sets `linebreak`, so the wrapped line 3 breaks at its space and its first
//!   row reads `alpha` (W1).
//! - P2: Neovim's own `<C-e>`, run through `:normal!`, on a unit's second line scrolls the window
//!   and moves no cursor, and a flush follows it (W3). `session_replica.rs` records that `<C-e>`
//!   scrolls a window whose text fits.
//! - P3: with [`tall_doc`]'s cursor moved from line 1 to line 3, Neovim's own view keeps line 1
//!   at the top, and moved on to line 30, it starts at line 7 (W4).
//! - P4: at 40 columns, [`wide_doc`]'s third line wraps into more rows than at the default width
//!   (W6).
//! - P5: after `1GJ` on [`MARKS_DOC`], the marks of both of its first units cover line 1; after
//!   `2GOx<Esc>` the first unit's mark covers line 2; after `ggOtop<Esc>` no mark covers line 1,
//!   and the lookup answers the first unit, then on line 2 (W7, W8).
//! - P6: an insertion above another window's cursor moves that window's cursor and its top line
//!   down with its line and fires `WinScrolled` for it, and one below both moves neither and
//!   fires none (W9). W9 asserts the cursor.
//! - P7: `o<Esc>` on line 4 of [`FRAMES_DOC`] opens a blank line that ends the paragraph, so the
//!   next body's unit holding line 5 is lines 3 to 5 (W10).
//! - P8, with `tools/nvim-probe.sh`: `:set scrolloff=3` sets the global value and leaves the
//!   current window none of its own, and a split copies the local value of the window it splits
//!   into the new window (W5). W5 asserts the global value. After `:set scrolloff=3`,
//!   `:setlocal scrolloff=5` gives the window a local 5 beside the global 3, measured with
//!   `tools/nvim-probe.sh --ex 'set scrolloff=3' --ex 'setlocal scrolloff=5' --eval
//!   '[&l:scrolloff, &g:scrolloff, &scrolloff]'`, which printed `[5,3,5]` (W5).
//! - P9, with a msgpack UI client in Lua over `vim.mpack.Session`, run by `nvim --clean -l`, which
//!   spawned `nvim --embed --clean -u runtime/nvim/init.lua -i NONE` and attached at 40 by 20, on
//!   a first line of 30 columns, with `completeopt=menu,menuone,noinsert`: after `A`, ` s` and
//!   `<C-n>`, each key typed fires `TextChangedP` alone of the refit's events, with `pumvisible()`
//!   1 and mode `ic`, and the key that takes the line past 40 columns makes `nvim_win_text_height`
//!   of the line's unit read 3 rows (W15). W15 asserts the menu open.
//! - P10: after `3G` on [`slice_doc`], the code block's frame is pinned and takes a row per line,
//!   several times the window's rows, so range row `r` shows line `first_line + r` (W16 to W21).
//!   Each case asserts it, and W17 that the window has fewer than 35 rows.
//! - P11, with `tools/nvim-probe.sh`: `Visual`'s background in Wolf's runtime reads `#4f5258`,
//!   measured with `tools/nvim-probe.sh --ui 80x24 --wolf --only '' --eval
//!   'synIDattr(synIDtrans(hlID("Visual")), "bg#")'`, which printed `"#4f5258"` (W22). W22
//!   asserts it.
//! - P12, with `tools/nvim-probe.sh`: `2Ggh<Down>` on a heading and two list items enters Select
//!   mode with the selection's ends on lines 2 and 3, measured with `tools/nvim-probe.sh --ui 40x8
//!   --only '' --ex 'call setline(1, ["# Heading", "- item one", "- item two"])' --keys 2Ggh
//!   --keys '<Down>' --eval '[mode(1), line("v"), line(".")]'`, which printed `["s",2,3]` (W23).
//!   Neovim's UI names the cursor mode `visual` in Select mode as in Visual mode while
//!   `'selection'` is `inclusive`, as Wolf's runtime leaves it, measured with
//!   `tools/nvim-probe.sh --ui 40x8 --wolf --only 'mode_change' --ex 'call setline(1, ["# Heading",
//!   "- item one", "- item two"])' --keys 2Ggh --keys '<Down>' --eval '[mode(1), &selection]'`,
//!   which printed `mode_change ["visual",1]` and `["s","inclusive"]` (W23). So W23 asserts the
//!   cursor mode `visual` after each selection, which tells a selection from none but not Select
//!   mode from Visual mode.
//! - P13: [`wide_doc`]'s third line wraps into 2 rows at the default width (W31). W31 asserts it.
//!
//! | ID | Test |
//! | --- | --- |
//! | W1 | [`an_edit_publishes_its_frame_with_its_rows`] |
//! | W2 | [`a_move_publishes_the_entered_units_frame_with_its_rows`] |
//! | W3 | [`a_scroll_that_moves_no_cursor_is_pinned_back_in_its_flush`] |
//! | W4 | [`a_range_taller_than_the_window_frames_its_anchor`] |
//! | W5 | [`scrolloff_is_zero_while_listed_and_its_own_after`] |
//! | W6 | [`a_grid_width_that_rewraps_the_range_changes_its_rows`] |
//! | W7 | [`a_join_frames_both_units_by_their_table_lines`] |
//! | W8 | [`a_line_opened_above_a_unit_joins_the_unit_above`] |
//! | W9 | [`an_edit_refits_another_window_from_its_own_cursor`] |
//! | W10 | [`a_frame_names_the_table_its_marks_came_from`] |
//! | W11 | [`only_a_listed_markdown_window_has_a_frame`] |
//! | W12 | [`a_session_clients_snapshot_holds_the_servers_frames`] |
//! | W13 | [`a_frame_comes_back_after_a_restart_with_no_edit`] |
//! | W14 | [`a_restored_view_ends_pinned_in_a_window_not_current`] |
//! | W15 | [`a_frame_keeps_its_rows_while_the_completion_menu_is_open`] |
//! | W16 | [`a_view_below_the_window_frames_the_slice_that_covers_it`] |
//! | W17 | [`the_cursor_rides_inside_the_viewport_to_the_ranges_last_line`] |
//! | W18 | [`a_view_of_a_range_that_fits_sends_neovim_nothing`] |
//! | W19 | [`a_view_of_a_range_the_window_left_does_nothing`] |
//! | W20 | [`a_slice_asked_for_a_range_the_window_left_does_nothing`] |
//! | W21 | [`a_run_of_views_reaches_neovim_as_its_last`] |
//! | W22 | [`a_selection_across_a_units_end_frames_both_units`] |
//! | W23 | [`each_selection_mode_frames_the_same_range`] |
//! | W24 | [`o_keeps_the_range_and_moving_back_shrinks_it`] |
//! | W25 | [`esc_collapses_the_range_in_its_flush_and_gv_grows_it`] |
//! | W26 | [`d_collapses_the_range_in_its_flush_and_counts_an_act`] |
//! | W27 | [`a_selection_of_the_whole_document_is_a_slice_that_follows_k`] |
//! | W28 | [`a_slice_far_from_a_selections_cursor_moves_nothing`] |
//! | W29 | [`a_slice_over_a_selections_cursor_moves_the_view`] |
//! | W30 | [`a_second_window_keeps_its_own_range_through_a_selection`] |
//! | W31 | [`a_set_option_measures_the_range_again`] |
//! | W32 | [`a_key_sends_one_refit`] |
//! | W33 | [`a_slice_while_a_colon_line_is_open_keeps_the_act_and_the_cursor_goes_back`] |
//! | W34 | [`a_view_reaching_the_windows_unmarked_edge_rows_asks_no_slice`] |
//! | W35 | [`a_colon_line_turns_before_a_slot_row_leaves_its_range_through_server`] |

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    ch, config_in, count_notifications, ctrl, edit_in, ex_command, feed, first_pane, flip,
    focus_pane_now, fresh_cwd, grid_of_win, hold_setting, key, notification_count, pane_window,
    poll_states_match, poll_synced, poll_until, preview_in_another_pane, probe_values,
    self_sigkill, serve, set_setting, settle_for, split_by_op, start_panes, start_served_panes,
    sync_settle, wait_edit_mode, wait_first_pane, window_bufnr, window_file, FlushWaiter, Panes,
    RawConnection, RawReader, Served, DEFAULT_COLS, DEFAULT_ROWS, HOLD,
};
use wolf_core::app_state::Cursor;
use wolf_core::markdown::active_range::OVERSCAN_ROWS;
use wolf_core::markdown::presentation::{build, Presentation};
use wolf_core::markdown::slice::{PageView, ViewedFrame};
use wolf_core::session::Replica;
use wolf_core::{
    CoreApi, EditMode, InPlaceFrame, InputEvent, Key, Liveness, PaneId, ServerOptions,
    SessionServer, Snapshot, SplitOrientation, WindowCursor,
};

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The name every case's document is written under.
const DOC: &str = "doc.md";

/// A file that is not Markdown.
const NOTES: &str = "notes.txt";

/// Most cases' document: a heading, two paragraphs of three lines and a last line, every line's
/// text its own, whose units are [`FRAMES_UNITS`]. All its lines fit the default window.
const FRAMES_DOC: &str = "# Frames heading\n\nalpha one\nalpha two\nalpha three\n\nbravo one\n\
                          bravo two\nbravo three\n\nlast line\n";

/// The unit table of [`FRAMES_DOC`], each unit's `(first_line, last_line)`.
const FRAMES_UNITS: [(u32, u32); 4] = [(1, 2), (3, 6), (7, 10), (11, 11)];

/// `edit_in_place_marks.rs`'s document: a heading, a paragraph, a table and a last paragraph,
/// whose units are [`MARKS_UNITS`].
const MARKS_DOC: &str =
    "# Heading\nalpha\nbravo\ncharlie\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nlast\n";

/// The unit table of [`MARKS_DOC`].
const MARKS_UNITS: [(u32, u32); 4] = [(1, 1), (2, 5), (6, 9), (10, 10)];

/// The unit table of [`tall_doc`].
const TALL_UNITS: [(u32, u32); 3] = [(1, 2), (3, 43), (44, 44)];

/// The unit table of [`wide_doc`].
const WIDE_UNITS: [(u32, u32); 3] = [(1, 2), (3, 4), (5, 5)];

/// A heading, then a paragraph of forty lines, `tall 01` to `tall 40`, taller than the default
/// window, then a last line.
fn tall_doc() -> String {
    let lines: String = (1..=40).map(|n| format!("tall {n:02}\n")).collect();
    format!("# Tall heading\n\n{lines}\nend\n")
}

/// A heading, then a paragraph of one line of words, which wraps at the default width, then a
/// last line.
fn wide_doc() -> String {
    format!("# Wide\n\n{}\n\nend\n", "words ".repeat(25))
}

/// The unit table of [`completion_doc`].
const COMPLETION_UNITS: [(u32, u32); 2] = [(1, 2), (3, 3)];

/// The words [`completion_doc`] builds its first line from, none starting with the `s` W15
/// completes.
const LINE_WORDS: [&str; 8] = [
    "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
];

/// The word W15 completes, the last line of [`completion_doc`].
const LONG_WORD: &str = "supercalifragilisticexpialidociousxyzzyplughtwisty";

/// How many columns short of a window's width [`completion_doc`]'s first line is.
const FIRST_LINE_SHORT: usize = 6;

/// A first line of [`LINE_WORDS`] [`FIRST_LINE_SHORT`] columns short of `width`, a blank line
/// and [`LONG_WORD`].
fn completion_doc(width: usize) -> String {
    let target = width.saturating_sub(FIRST_LINE_SHORT);
    let mut line = String::new();
    for word in LINE_WORDS.iter().cycle() {
        let gap = usize::from(!line.is_empty());
        if line.len() + gap + word.len() > target {
            break;
        }
        if gap == 1 {
            line.push(' ');
        }
        line.push_str(word);
    }
    while line.len() < target {
        line.push('x');
    }
    format!("{line}\n\n{LONG_WORD}\n")
}

/// Window `win`'s frame in `core`'s snapshot.
fn frame_in<C: CoreApi>(core: &C, win: i64) -> Option<InPlaceFrame> {
    core.read_snapshot().in_place_frames.get(&win).copied()
}

/// A frame's `(table_first, table_last)` and `(first_line, last_line)`.
fn spans(frame: &InPlaceFrame) -> ((u32, u32), (u32, u32)) {
    (
        (frame.table_first, frame.table_last),
        (frame.first_line, frame.last_line),
    )
}

/// Polls, with no key sent, until window `win` has a frame `done` accepts, and returns it.
fn wait_frame<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    desc: &str,
    done: impl Fn(&InPlaceFrame) -> bool,
) -> InPlaceFrame {
    poll_synced(
        core,
        waiter,
        &format!("window {win}'s frame {desc}; the last observation is its frame"),
        |c| frame_in(c, win),
        |frame| frame.as_ref().is_some_and(&done),
    )
    .expect("the poll returned only once the window had a frame")
}

/// Window `win`'s `(grid, width, height)` in `core`'s snapshot. Panics when it has no grid.
fn window_grid<C: CoreApi>(core: &C, win: i64) -> (u64, usize, usize) {
    let snap = core.read_snapshot();
    snap.windows
        .values()
        .find(|info| info.win == win)
        .map(|info| (info.grid, info.width, info.height))
        .unwrap_or_else(|| panic!("premise: window {win} has a grid in the snapshot"))
}

/// Window `win`'s viewport top line, 0-based, in `core`'s snapshot.
fn viewport_top<C: CoreApi>(core: &C, win: i64) -> Option<u64> {
    core.read_snapshot()
        .windows
        .values()
        .find(|info| info.win == win)
        .map(|info| info.viewport.topline)
}

/// Polls until buffer `buf`'s body carries `units`, as a premise.
fn assert_units<C: CoreApi>(core: &C, waiter: &FlushWaiter, buf: i64, units: &[(u32, u32)]) {
    poll_synced(
        core,
        waiter,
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
}

/// Sends `keys` as [`feed`] does, or `<C-o>` as a Ctrl key.
fn send_keys<C: CoreApi>(core: &C, keys: &str) {
    match keys {
        "<C-o>" => core.send_input(ctrl(Key::Char('o'))),
        _ => feed(core, keys),
    }
}

/// Keys that append to the cursor's line 3 enough `x` to wrap it, `alpha one` being 9 columns, at
/// `width`.
fn wrap_line_3(width: usize) -> String {
    format!("3GA{}<Esc>", "x".repeat(width.saturating_sub(8)))
}

/// What a grid row showing line 3's first row reads: the whole line, or once [`wrap_line_3`]
/// wraps it, the word before the space `linebreak` breaks it at, by premise P1.
const LINE_3_ROW_0: [&str; 2] = ["alpha one", "alpha"];

// --- In process and through a server ---------------------------------------------------------

/// A started case: its core, its waiter, the first pane and its window, which edits [`DOC`] in
/// place, the document's buffer and a probe file.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    pane: PaneId,
    win: i64,
    buf: i64,
    _probe_dir: tempfile::TempDir,
    probe: PathBuf,
}

/// Writes the setting on, starts a core from `start`, writes `text` as [`DOC`] into its cwd,
/// edits it in the first pane's window, which must be in place, asserts as a premise that its
/// body carries `units`, and waits for the window's first frame. The caller holds
/// [`hold_setting`]'s lock.
fn start_on<C: CoreApi>(start: fn() -> Panes<C>, text: &str, units: &[(u32, u32)]) -> Case<C> {
    start_on_made(start, |_, _| text.to_owned(), units).0
}

/// [`start_on`] with the document `text` makes from the core and the first pane's window before
/// the window edits it, which it returns beside the case.
fn start_on_made<C: CoreApi>(
    start: fn() -> Panes<C>,
    text: impl FnOnce(&C, i64) -> String,
    units: &[(u32, u32)],
) -> (Case<C>, String) {
    set_setting(true);
    let (core, waiter, cwd, layout) = start();
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    let text = text(&core, win);
    std::fs::write(cwd.join(DOC), &text).expect("failed to write the case's document");
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, DOC);
    let buf = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    assert_units(&core, &waiter, buf, units);
    wait_frame(&core, &waiter, win, "to come", |_| true);
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    let case = Case {
        core,
        waiter,
        pane,
        win,
        buf,
        _probe_dir: probe_dir,
        probe,
    };
    (case, text)
}

/// Splits the case's pane, and waits for the new pane's window, in place on [`DOC`], to have a
/// frame with no key sent after the split. Returns that window and its frame.
fn split_in_place<C: CoreApi>(case: &Case<C>) -> (i64, InPlaceFrame) {
    let (core, waiter) = (&case.core, &case.waiter);
    let (pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let win = pane_window(&layout, pane);
    let frame = wait_frame(
        core,
        waiter,
        win,
        "of the split pane's window, in place on the case's buffer, with no key sent after the \
         split",
        |_| true,
    );
    (win, frame)
}

// --- The recorder ------------------------------------------------------------------------------

/// What one published snapshot showed of a window's grid.
#[derive(Debug, Clone)]
struct View {
    /// Each row's text, trimmed at the end.
    rows: Vec<String>,
    /// The viewport's first line, 0-based.
    topline: u64,
    /// The viewport's cursor line, 0-based.
    curline: u64,
}

/// What one published snapshot held of the frames and of each window.
#[derive(Debug, Clone)]
struct Record {
    /// The snapshot's `seq`.
    seq: u64,
    /// `in_place_frames`.
    frames: HashMap<i64, InPlaceFrame>,
    /// Each `in_place` entry's buffer, by window.
    entries: HashMap<i64, i64>,
    /// Each window's grid and viewport, by window.
    views: HashMap<i64, View>,
    /// Whether the snapshot's cursor is in Visual mode, by [`Snapshot::is_visual_mode`].
    visual: bool,
}

impl Record {
    /// What `snap` holds.
    fn of(snap: &Snapshot) -> Self {
        let views = snap
            .windows
            .values()
            .map(|info| {
                let rows = snap.grid(info.grid).map_or_else(Vec::new, |grid| {
                    (0..grid.rows)
                        .map(|row| grid.row_text(row).trim_end().to_owned())
                        .collect()
                });
                let view = View {
                    rows,
                    topline: info.viewport.topline,
                    curline: info.viewport.curline,
                };
                (info.win, view)
            })
            .collect();
        Self {
            seq: snap.seq,
            frames: snap.in_place_frames.clone(),
            entries: snap
                .in_place
                .iter()
                .map(|(win, entry)| (*win, entry.source_bufnr))
                .collect(),
            views,
            visual: snap.is_visual_mode(),
        }
    }

    /// Window `win`'s frame.
    fn frame(&self, win: i64) -> Option<&InPlaceFrame> {
        self.frames.get(&win)
    }

    /// Window `win`'s grid and viewport.
    fn view(&self, win: i64) -> Option<&View> {
        self.views.get(&win)
    }

    /// Row `k` of window `win`'s grid.
    fn row(&self, win: i64, k: usize) -> Option<&str> {
        self.view(win)
            .and_then(|view| view.rows.get(k))
            .map(String::as_str)
    }
}

/// A raw connection attached to a session server beside the case's client, whose records a
/// [`Replica`] folds one message at a time, keeping a [`Record`] of each publish.
struct Recorder {
    /// The connection's messages.
    reader: RawReader,
    /// The replica the messages are applied to.
    replica: Replica,
    /// The published `generation` of the last record, which every publish advances.
    generation: u64,
    /// A record of the attach's snapshot, then one of each publish, in order.
    records: Vec<Record>,
}

impl Recorder {
    /// A recorder attached to `server`.
    fn attach(server: &SessionServer) -> Self {
        let (raw, _, attach) = RawConnection::attach(server, "recorder");
        let replica = Replica::new(attach);
        let (generation, first) = {
            let published = replica.published();
            (published.generation, Record::of(&published))
        };
        Self {
            reader: raw.into_reader(),
            replica,
            generation,
            records: vec![first],
        }
    }

    /// Applies every message that has arrived, recording each publish.
    fn pump(&mut self) {
        for message in self.reader.drain() {
            let _ = self.replica.apply(message);
            let published = self.replica.published();
            if published.generation != self.generation {
                self.generation = published.generation;
                self.records.push(Record::of(&published));
            }
        }
    }

    /// The index the next record will take, once every message that has arrived is applied.
    fn mark(&mut self) -> usize {
        self.pump();
        self.records.len()
    }

    /// Polls until a record from index `from` on satisfies `done`, and returns the index of the
    /// first that does. Panics as `poll_until` does, with the last record.
    fn wait(
        &mut self,
        waiter: &FlushWaiter,
        from: usize,
        desc: &str,
        done: impl Fn(&Record) -> bool,
    ) -> usize {
        let (found, _) = poll_until(
            waiter,
            &format!("{desc}; the last observation is the found index and the last record"),
            || {
                self.pump();
                let found = self.records[from..]
                    .iter()
                    .position(&done)
                    .map(|i| from + i);
                (found, self.records.last().cloned())
            },
            |(found, _)| found.is_some(),
        );
        found.expect("the poll returned only once a record was found")
    }

    /// Asserts that no record holds a frame for a window whose `in_place` entry is gone or shows
    /// another buffer.
    fn assert_no_stale_frame(&mut self) {
        self.pump();
        let stale: Vec<String> = self
            .records
            .iter()
            .flat_map(|record| {
                record
                    .frames
                    .iter()
                    .filter(|(win, frame)| record.entries.get(win) != Some(&frame.source_bufnr))
                    .map(|(win, frame)| {
                        format!(
                            "seq {}: window {win}'s frame {frame:?} beside the entry of buffer \
                             {:?}",
                            record.seq,
                            record.entries.get(win)
                        )
                    })
            })
            .collect();
        assert!(
            stale.is_empty(),
            "no published snapshot may hold a frame for a window whose in_place entry is gone or \
             shows another buffer; the frames that are: {stale:?}"
        );
    }
}

/// Where `records` break the row check for window `win`'s frames of buffer `buf`, whose text is
/// `text`: each a record's `seq`, the row, what it reads and what the frame says it holds.
fn row_misses(records: &[Record], win: i64, buf: i64, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut misses = Vec::new();
    for record in records {
        let (Some(frame), Some(view)) = (record.frame(win), record.view(win)) else {
            continue;
        };
        if frame.source_bufnr != buf || frame.whole {
            continue;
        }
        let shown = usize::try_from(i64::from(frame.rows) - i64::from(frame.anchor)).unwrap_or(0);
        for (k, row) in view.rows.iter().enumerate().take(shown) {
            let top = i64::from(frame.first_line) + i64::from(frame.anchor);
            let line = usize::try_from(top).expect("the window's first row shows a line") + k;
            let expected = line.checked_sub(1).and_then(|i| lines.get(i)).copied();
            if expected != Some(row.as_str()) {
                misses.push(format!(
                    "seq {}: row {k} reads {row:?} and line {line} is {expected:?}, by frame \
                     {frame:?}",
                    record.seq
                ));
            }
        }
    }
    misses
}

/// A started recorder case: its server and client, its recorder, its cwd, the first pane and its
/// window, which edits [`DOC`] in place, and the document's buffer.
struct Recorded {
    served: Served,
    recorder: Recorder,
    cwd: PathBuf,
    pane: PaneId,
    win: i64,
    buf: i64,
}

/// Writes the setting on and `text` as [`DOC`] into a fresh cwd, serves a core there with a
/// [`Recorder`] attached beside its client, edits the document in the first pane's window, which
/// must be in place, asserts as a premise that its body carries `units`, and waits for the
/// window's first recorded frame of the document's buffer. The caller holds [`hold_setting`]'s
/// lock.
fn start_recorded(text: &str, units: &[(u32, u32)]) -> Recorded {
    set_setting(true);
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    std::fs::write(cwd.join(DOC), text).expect("failed to write the case's document");
    let served = serve(
        config_in(cwd.clone(), DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let mut recorder = Recorder::attach(&served.server);
    let (client, waiter) = (&served.client, &served.waiter);
    let layout = wait_first_pane(client, waiter);
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    let (mode, _) = wait_edit_mode(client, waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(client, waiter, win, DOC);
    let buf = window_bufnr(client, win).expect("edit_in returned only once the window showed it");
    assert_units(client, waiter, buf, units);
    recorder.wait(
        waiter,
        0,
        &format!("window {win}'s first frame of buffer {buf}"),
        |r| r.frame(win).is_some_and(|f| f.source_bufnr == buf),
    );
    Recorded {
        served,
        recorder,
        cwd,
        pane,
        win,
        buf,
    }
}

// --- W1 ----------------------------------------------------------------------------------------

/// An edit of W1: its keys, its frame's `(first_line, last_line, rows)`, each grid row it
/// changes with the text the row then holds, and the document's text after it, `None` for one
/// whose rows the row check cannot read.
struct Edit {
    keys: String,
    frame: (u32, u32, u32),
    changed: &'static [(usize, &'static str)],
    text: Option<String>,
}

/// An [`Edit`].
fn edit(
    keys: &str,
    frame: (u32, u32, u32),
    changed: &'static [(usize, &'static str)],
    text: Option<String>,
) -> Edit {
    Edit {
        keys: keys.to_owned(),
        frame,
        changed,
        text,
    }
}

/// [`FRAMES_DOC`] with its lines changed by `change`.
fn frames_doc_with(change: impl FnOnce(&mut Vec<&'static str>)) -> String {
    let mut lines: Vec<&'static str> = FRAMES_DOC.lines().collect();
    change(&mut lines);
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// W1: after each edit, one published snapshot holds the frame with the edit's rows and the grid
/// rows the edit changed, with the view's top line on the range's first line. Every published
/// snapshot passes the row check against the text it shows: [`FRAMES_DOC`] before the first
/// edit, and around each edit the text before it up to the first snapshot holding its frame and
/// the edit's own from there. The snapshots from the wrapping edit until its undo lands are left
/// out, since the check holds only where no line wraps.
#[test]
fn an_edit_publishes_its_frame_with_its_rows() {
    let _lock = hold_setting();
    let Recorded {
        served,
        mut recorder,
        win,
        buf,
        ..
    } = start_recorded(FRAMES_DOC, &FRAMES_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);
    ex_command(client, HOLD);
    let (_, width, _) = window_grid(client, win);
    assert!(
        width > 9,
        "premise: window {win} is wider than line 3's `alpha one`; it is {width} columns"
    );

    let undone = || Some(FRAMES_DOC.to_owned());
    let edits = [
        edit(
            "6Go",
            (3, 7, 5),
            &[(5, "bravo one")],
            Some(frames_doc_with(|l| l.insert(6, ""))),
        ),
        edit("<Esc>u", (3, 6, 4), &[(4, "bravo one")], undone()),
        edit(
            &wrap_line_3(width),
            (3, 6, 5),
            &[(0, "alpha"), (2, "alpha two")],
            None,
        ),
        edit("u", (3, 6, 4), &[(4, "bravo one")], undone()),
        edit(
            "4G2|i<CR><Esc>",
            (3, 7, 5),
            &[(1, "a"), (2, "lpha two")],
            Some(frames_doc_with(|l| {
                l[3] = "a";
                l.insert(4, "lpha two");
            })),
        ),
        edit("u", (3, 6, 4), &[(4, "bravo one")], undone()),
        edit(
            "4Gdd",
            (3, 5, 3),
            &[(1, "alpha three")],
            Some(frames_doc_with(|l| {
                l.remove(3);
            })),
        ),
        edit("u", (3, 6, 4), &[(4, "bravo one")], undone()),
    ];
    // Each edit's mark and the index of the first snapshot holding its frame.
    let mut landed: Vec<(usize, usize)> = Vec::new();
    for Edit {
        keys,
        frame: expected,
        changed,
        ..
    } in &edits
    {
        let from = recorder.mark();
        feed(client, keys);
        let at_rows = recorder.wait(
            waiter,
            from,
            &format!("a published snapshot after {keys} whose grid shows the rows {changed:?}"),
            |r| {
                changed
                    .iter()
                    .all(|(k, text)| r.row(win, *k) == Some(*text))
            },
        );
        let at_frame = recorder.wait(
            waiter,
            from,
            &format!(
                "a published snapshot after {keys} whose frame has (first_line, last_line, \
                 rows) {expected:?}"
            ),
            |r| {
                r.frame(win)
                    .is_some_and(|f| (f.first_line, f.last_line, f.rows) == *expected)
            },
        );
        assert_eq!(
            at_frame,
            at_rows,
            "after {keys}, the first published snapshot holding the frame {expected:?} must be \
             the first showing the rows {changed:?}; left is the index of the first with the \
             frame, right of the first with the rows, of the {} records since the edit's {from}",
            recorder.records.len()
        );
        landed.push((from, at_frame));
        let record = &recorder.records[at_frame];
        let frame = record.frame(win).copied();
        let seen = (
            frame.map(|f| (f.table_first, f.table_last, f.first_line, f.top_line)),
            record
                .row(win, 0)
                .is_some_and(|r| LINE_3_ROW_0.contains(&r)),
        );
        assert_eq!(
            seen,
            (Some((3, 6, 3, 3)), true),
            "the snapshot after {keys} holding its frame must name the held table's lines 3-6, \
             with the view's top line on the range's first line, 3, and grid row 0 must show line \
             3's first row, one of {LINE_3_ROW_0:?}; left is the frame's (table_first, \
             table_last, first_line, top_line) and whether row 0 does. The frame is {frame:?}, \
             row 0 {:?}",
            record.row(win, 0)
        );
    }

    recorder.pump();
    let unpinned: Vec<(u64, Option<&str>)> = recorder
        .records
        .iter()
        .filter(|r| {
            r.frame(win)
                .is_some_and(|f| (f.table_first, f.table_last) == (3, 6))
        })
        .filter(|r| !r.row(win, 0).is_some_and(|row| LINE_3_ROW_0.contains(&row)))
        .map(|r| (r.seq, r.row(win, 0)))
        .collect();
    assert!(
        unpinned.is_empty(),
        "every published snapshot whose frame names table lines 3-6 must show line 3's first \
         row, one of {LINE_3_ROW_0:?}, in grid row 0; the seq and row 0 of those that do not: \
         {unpinned:?}"
    );

    let misses = edit_row_misses(&recorder.records, win, buf, &edits, &landed);
    assert!(
        misses.is_empty(),
        "in every published snapshot around W1's edits, row k of window {win}'s grid must hold \
         line first_line + anchor + k of its frame's range in the text the snapshot shows; the \
         rows that do not, each by the text it was read against: {misses:?}"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

/// [`row_misses`] over every one of `records` that W1's `edits` publish, each edit's mark and
/// first snapshot with its frame being `landed`'s: the records before the first mark against
/// [`FRAMES_DOC`], those from each mark to its landing against the text before the edit, and
/// those from the landing to the next mark, or the end, against the edit's own text. The records
/// whose text an edit gives as `None`, from its mark to the next edit's landing, are left out.
fn edit_row_misses(
    records: &[Record],
    win: i64,
    buf: i64,
    edits: &[Edit],
    landed: &[(usize, usize)],
) -> Vec<String> {
    let start = landed.first().map_or(records.len(), |&(from, _)| from);
    let mut spans: Vec<(usize, usize, Option<&str>, String)> = vec![(
        0,
        start,
        Some(FRAMES_DOC),
        "before the first edit".to_owned(),
    )];
    let mut before = Some(FRAMES_DOC);
    for (i, (edit, &(from, at))) in edits.iter().zip(landed).enumerate() {
        let text = edit.text.as_deref();
        let next = landed.get(i + 1).map_or(records.len(), |&(from, _)| from);
        let ahead = before.filter(|_| text.is_some());
        spans.push((from, at, ahead, format!("before {} landed", edit.keys)));
        spans.push((at, next, text, format!("after {}", edit.keys)));
        before = text;
    }
    spans
        .into_iter()
        .filter_map(|(from, to, text, what)| Some((&records[from..to], text?, what)))
        .flat_map(|(span, text, what)| {
            row_misses(span, win, buf, text)
                .into_iter()
                .map(move |miss| format!("{what}: {miss}"))
        })
        .collect()
}

// --- W2 ----------------------------------------------------------------------------------------

/// W2: after each move into another unit, one published snapshot holds the frame naming the
/// entered unit and the grid starting at its first line.
#[test]
fn a_move_publishes_the_entered_units_frame_with_its_rows() {
    let _lock = hold_setting();
    let Recorded {
        served,
        mut recorder,
        win,
        buf,
        ..
    } = start_recorded(FRAMES_DOC, &FRAMES_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);
    let lines: Vec<&str> = FRAMES_DOC.lines().collect();

    // Each move's keys and the unit it enters, the search landing on the unit's third line.
    let moves: [(&str, (u32, u32)); 7] = [
        ("6G", (3, 6)),
        ("j", (7, 10)),
        ("k", (3, 6)),
        ("G", (11, 11)),
        ("gg", (1, 2)),
        ("/bravo three<CR>", (7, 10)),
        ("<C-o>", (1, 2)),
    ];
    for (keys, unit) in moves {
        let from = recorder.mark();
        send_keys(client, keys);
        let at = recorder.wait(
            waiter,
            from,
            &format!("a published snapshot after {keys} whose frame names the unit {unit:?}"),
            |r| {
                r.frame(win)
                    .is_some_and(|f| (f.table_first, f.table_last) == unit)
            },
        );
        let record = &recorder.records[at];
        let frame = record.frame(win).copied();
        let first = lines.get(unit.0 as usize - 1).copied();
        let seen = (
            frame.map(|f| (f.first_line, f.top_line)),
            record.view(win).map(|v| v.topline),
            record.row(win, 0),
        );
        assert_eq!(
            seen,
            (Some((unit.0, unit.0)), Some(u64::from(unit.0) - 1), first),
            "the first published snapshot after {keys} whose frame names the unit {unit:?} must \
             start the window's view and grid at the unit's first line; left is the frame's \
             (first_line, top_line), the viewport's 0-based top line and grid row 0. The frame \
             is {frame:?}"
        );
    }

    recorder.pump();
    let misses = row_misses(&recorder.records, win, buf, FRAMES_DOC);
    assert!(
        misses.is_empty(),
        "in every published snapshot, row k of window {win}'s grid must hold line first_line + \
         anchor + k of its frame's range; the rows that do not: {misses:?}"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

// --- W3 ----------------------------------------------------------------------------------------

/// W3: Neovim's own `<C-e>`, run through `:normal!`, on a unit's second line, which scrolls the
/// view and moves no cursor, publishes no snapshot whose grid starts anywhere but the range's
/// first line.
#[test]
fn a_scroll_that_moves_no_cursor_is_pinned_back_in_its_flush() {
    let _lock = hold_setting();
    let Recorded {
        served,
        mut recorder,
        win,
        ..
    } = start_recorded(FRAMES_DOC, &FRAMES_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);
    let from = recorder.mark();
    feed(client, "4G");
    recorder.wait(
        waiter,
        from,
        "premise: after 4G, a frame naming the unit of lines 3-6 and the view on line 3",
        |r| {
            r.frame(win)
                .is_some_and(|f| (f.table_first, f.table_last) == (3, 6))
                && r.view(win)
                    .is_some_and(|v| v.topline == 2 && v.curline == 3)
        },
    );

    let from = recorder.mark();
    let seq = recorder.records[from - 1].seq;
    ex_command(client, r#"execute "normal! \<C-e>""#);
    recorder.wait(
        waiter,
        from,
        &format!("premise P2: a flush after Neovim's own <C-e>, past seq {seq}"),
        |r| r.seq > seq,
    );
    settle_for(waiter, NEGATIVE_SETTLE);
    recorder.pump();
    let scrolled: Vec<(u64, Option<u64>, Option<&str>)> = recorder.records[from..]
        .iter()
        .filter(|r| {
            !r.view(win).is_some_and(|v| {
                v.topline == 2 && v.rows.first().is_some_and(|row| row == "alpha one")
            })
        })
        .map(|r| (r.seq, r.view(win).map(|v| v.topline), r.row(win, 0)))
        .collect();
    assert!(
        scrolled.is_empty(),
        "after Neovim's own <C-e> on line 4, no published snapshot may show window {win}'s view \
         anywhere but on line 3, `alpha one`; the seq, 0-based top line and row 0 of those that \
         do: {scrolled:?}"
    );

    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let top = probe_values(client, &["line('w0')"], &probe_dir.path().join("probe.txt"));
    assert_eq!(
        top,
        ["3"],
        "after Neovim's own <C-e>, its view of window {win} must start on line 3 again; left is \
         line('w0')"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

// --- W4 ----------------------------------------------------------------------------------------

/// W4: a range taller than the window is pinned when entered from above, and with the cursor past
/// the window's last row its frame's anchor counts the range's rows above the view.
#[test]
fn a_range_taller_than_the_window_frames_its_anchor() {
    let _lock = hold_setting();
    let text = tall_doc();
    let Recorded {
        served,
        mut recorder,
        win,
        buf,
        ..
    } = start_recorded(&text, &TALL_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);
    let lines: Vec<&str> = text.lines().collect();
    let (_, _, height) = window_grid(client, win);
    assert!(
        height < 41,
        "premise: the unit of lines 3-43 is taller than window {win}, of {height} rows"
    );

    let from = recorder.mark();
    feed(client, "ggjj");
    let at = recorder.wait(
        waiter,
        from,
        "a published snapshot after ggjj whose frame names the unit of lines 3-43",
        |r| {
            r.frame(win)
                .is_some_and(|f| (f.table_first, f.table_last) == (3, 43))
        },
    );
    let frame = recorder.records[at].frame(win).copied();
    assert_eq!(
        frame.map(|f| (f.top_line, f.anchor)),
        Some((3, 0)),
        "a range taller than the window, entered from above, must pin the view's top line to \
         its first line, 3, with no row above the view; left is the frame's (top_line, anchor), \
         and (1, 0) means Neovim's own view stood. The frame is {frame:?}"
    );

    let from = recorder.mark();
    feed(client, "30G");
    let at = recorder.wait(
        waiter,
        from,
        "a published snapshot after 30G whose viewport has the cursor on line 30",
        |r| r.view(win).is_some_and(|v| v.curline == 29),
    );
    let record = &recorder.records[at];
    let frame = record
        .frame(win)
        .copied()
        .unwrap_or_else(|| panic!("the snapshot after 30G must hold window {win}'s frame"));
    let top_text = (frame.top_line as usize)
        .checked_sub(1)
        .and_then(|i| lines.get(i))
        .copied();
    assert_eq!(
        (
            frame.anchor > 0,
            i64::from(frame.anchor),
            record.row(win, 0)
        ),
        (
            true,
            i64::from(frame.top_line) - i64::from(frame.first_line),
            top_text
        ),
        "with the cursor on line 30, past the window's last row, the frame's anchor must count \
         the range's rows above the view, top_line - first_line, and grid row 0 must hold line \
         top_line; left is whether the anchor is above 0, the anchor and row 0. The frame is \
         {frame:?}"
    );

    recorder.pump();
    let above: Vec<(u64, InPlaceFrame)> = recorder
        .records
        .iter()
        .filter_map(|r| r.frame(win).map(|f| (r.seq, *f)))
        .filter(|(_, f)| f.top_line < f.first_line)
        .collect();
    assert!(
        above.is_empty(),
        "no published frame may start the view above its range's first line; the seq and frame \
         of those that do: {above:?}"
    );
    let misses = row_misses(&recorder.records, win, buf, &text);
    assert!(
        misses.is_empty(),
        "in every published snapshot, row k of window {win}'s grid must hold line first_line + \
         anchor + k of its frame's range; the rows that do not: {misses:?}"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

// --- W5 ----------------------------------------------------------------------------------------

/// W5.
#[test]
fn scrolloff_is_zero_while_listed_and_its_own_after() {
    scrolloff_case(start_panes);
}

/// W5 through a session server.
#[test]
fn scrolloff_is_zero_while_listed_and_its_own_after_through_server() {
    scrolloff_case(start_served_panes);
}

/// Polls until window `win`'s `in_place` entry stands, when `listed`, or is gone.
fn wait_entry<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64, listed: bool) {
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win}'s in_place entry to stand: {listed}"),
        |c| c.read_snapshot().in_place.contains_key(&win),
        |stands| *stands == listed,
    );
}

/// The effective `scrolloff` of each of `wins`, read through [`probe_values`].
fn scrolloffs<C: CoreApi>(core: &C, wins: &[i64], probe: &Path) -> Vec<String> {
    let exprs: Vec<String> = wins
        .iter()
        .map(|w| format!("getwinvar({w}, '&scrolloff')"))
        .collect();
    let exprs: Vec<&str> = exprs.iter().map(String::as_str).collect();
    probe_values(core, &exprs, probe)
}

/// W5's body: with a global `scrolloff` of 3 typed in the listed window, the window's is 0 while
/// listed and 3 once its pane is plain, and a window split from it takes 3 once plain. Then a
/// local `scrolloff` of 5 typed in the listed window leaves it 0 while listed, and the window
/// reads 5 once its pane is plain, over the global 3.
fn scrolloff_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start, FRAMES_DOC, &FRAMES_UNITS);
    let (core, waiter, win, probe) = (&case.core, &case.waiter, case.win, case.probe.as_path());

    ex_command(core, "set scrolloff=3");
    let read = probe_values(
        core,
        &[&format!("getwinvar({win}, '&scrolloff')"), "&g:scrolloff"],
        probe,
    );
    assert_eq!(
        read,
        ["0", "3"],
        "with :set scrolloff=3 typed in window {win}, which edits in place, its scrolloff must \
         stay 0; left is its effective value and the global value, which premise P8 says the \
         :set gives 3"
    );

    flip(core, "from in place to plain");
    wait_entry(core, waiter, win, false);
    let read = scrolloffs(core, &[win], probe);
    assert_eq!(
        read,
        ["3"],
        "once its pane is plain, window {win} must take back the scrolloff it was given while \
         listed, so read the global 3; left is its effective value"
    );

    flip(core, "from plain back in place");
    wait_entry(core, waiter, win, true);
    let read = scrolloffs(core, &[win], probe);
    assert_eq!(
        read,
        ["0"],
        "once its pane edits in place again, window {win}'s scrolloff must be 0; left is its \
         effective value"
    );

    let (pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let split = pane_window(&layout, pane);
    wait_entry(core, waiter, split, true);
    flip(core, "the split pane from in place to plain");
    wait_entry(core, waiter, split, false);
    let read = scrolloffs(core, &[split, win], probe);
    assert_eq!(
        read,
        ["3", "0"],
        "a window split from window {win}, which held scrolloff 0 while listed, must read the \
         global 3 once its own pane is plain, while {win} stays listed at 0; left is the split \
         window's {split} and {win}'s effective values"
    );

    focus_pane_now(core, waiter, case.pane);
    ex_command(core, "setlocal scrolloff=5");
    let read = scrolloffs(core, &[win], probe);
    assert_eq!(
        read,
        ["0"],
        "with :setlocal scrolloff=5 typed in window {win}, which edits in place, its scrolloff \
         must stay 0; left is its effective value"
    );
    flip(core, "from in place to plain after the :setlocal");
    wait_entry(core, waiter, win, false);
    let read = scrolloffs(core, &[win], probe);
    assert_eq!(
        read,
        ["5"],
        "once its pane is plain, window {win} must take back the local scrolloff 5 typed while \
         listed, beside a global 3; left is its effective value, which reads 3 when the typed \
         local value was not kept"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W6 ----------------------------------------------------------------------------------------

/// W6.
#[test]
fn a_grid_width_that_rewraps_the_range_changes_its_rows() {
    rewrap_case(start_panes);
}

/// W6 through a session server.
#[test]
fn a_grid_width_that_rewraps_the_range_changes_its_rows_through_server() {
    rewrap_case(start_served_panes);
}

/// W6's body: a resize of the window's grid to a width that rewraps the range changes the
/// frame's rows, and a resize back restores them, with no key sent.
fn rewrap_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start, &wide_doc(), &WIDE_UNITS);
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);
    feed(core, "3G");
    let before = wait_frame(core, waiter, win, "to name the unit of lines 3-4", |f| {
        spans(f).0 == (3, 4)
    });
    let (grid, width, height) = window_grid(core, win);
    assert!(
        width > 40,
        "premise: window {win} is wider than the 40 columns the case narrows it to; it is \
         {width}"
    );
    let height = u16::try_from(height).expect("a window's height fits u16");
    let width = u16::try_from(width).expect("a window's width fits u16");

    core.resize_grid(grid, 40, height);
    wait_frame(
        core,
        waiter,
        win,
        &format!(
            "to take more rows than {} once its grid is 40 columns wide, by premise P4",
            before.rows
        ),
        |f| f.rows > before.rows,
    );
    core.resize_grid(grid, width, height);
    wait_frame(
        core,
        waiter,
        win,
        &format!(
            "to take {} rows again once its grid is {width} columns wide again",
            before.rows
        ),
        |f| f.rows == before.rows,
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W7 ----------------------------------------------------------------------------------------

/// W7.
#[test]
fn a_join_frames_both_units_by_their_table_lines() {
    join_case(start_panes);
}

/// W7 through a session server.
#[test]
fn a_join_frames_both_units_by_their_table_lines_through_server() {
    join_case(start_served_panes);
}

/// W7's body: with the table held, `1GJ` joins the heading and the paragraph, and the frame's
/// range covers both units, by their lines in the table and as the buffer stands.
fn join_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start, MARKS_DOC, &MARKS_UNITS);
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);
    ex_command(core, HOLD);
    feed(core, "1GJ");
    wait_frame(
        core,
        waiter,
        win,
        "after 1GJ to name table lines 1-5, both units, and buffer lines 1-4",
        |f| spans(f) == ((1, 5), (1, 4)),
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W8 ----------------------------------------------------------------------------------------

/// W8.
#[test]
fn a_line_opened_above_a_unit_joins_the_unit_above() {
    opened_above_case(start_panes);
}

/// W8 through a session server.
#[test]
fn a_line_opened_above_a_unit_joins_the_unit_above_through_server() {
    opened_above_case(start_served_panes);
}

/// W8's body: with the table held, a line opened above the paragraph's first line is framed with
/// the unit above it, and one opened above the first line with the first unit, the view's top
/// line on the opened line.
fn opened_above_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start, MARKS_DOC, &MARKS_UNITS);
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);
    ex_command(core, HOLD);

    feed(core, "2GOx<Esc>");
    wait_frame(
        core,
        waiter,
        win,
        "after 2GOx<Esc> to name table lines 1-1 and buffer lines 1-2",
        |f| spans(f) == ((1, 1), (1, 2)),
    );
    feed(core, "u");
    wait_frame(
        core,
        waiter,
        win,
        "after the u to name buffer lines other than 1-2",
        |f| spans(f).1 != (1, 2),
    );

    feed(core, "ggOtop<Esc>");
    wait_frame(
        core,
        waiter,
        win,
        "after ggOtop<Esc> to name table lines 1-1 and buffer lines 1-2, with the view's top \
         line on line 1",
        |f| spans(f) == ((1, 1), (1, 2)) && f.top_line == 1,
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W9 ----------------------------------------------------------------------------------------

/// W9.
#[test]
fn an_edit_refits_another_window_from_its_own_cursor() {
    other_window_case(start_panes);
}

/// W9 through a session server.
#[test]
fn an_edit_refits_another_window_from_its_own_cursor_through_server() {
    other_window_case(start_served_panes);
}

/// W9's body: with the table held, a line opened in one window above the cursor of another on
/// the same buffer refits the other from its own cursor, its range and view moved down a line,
/// and a line opened inside the other's range below its cursor, which moves neither its cursor
/// nor its view, grows its range by a row.
fn other_window_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start, FRAMES_DOC, &FRAMES_UNITS);
    let (core, waiter, probe) = (&case.core, &case.waiter, case.probe.as_path());
    let (other, _) = split_in_place(&case);
    feed(core, "7G");
    wait_frame(
        core,
        waiter,
        other,
        "after 7G in it to name the unit of lines 7-10",
        |f| spans(f) == ((7, 10), (7, 10)),
    );

    focus_pane_now(core, waiter, case.pane);
    ex_command(core, HOLD);
    feed(core, "1Gonew<Esc>");
    let frame = wait_frame(
        core,
        waiter,
        other,
        &format!(
            "after a line opened below line 1 in window {}, to name buffer lines 8-11",
            case.win
        ),
        |f| spans(f).1 == (8, 11),
    );
    assert_eq!(
        (spans(&frame).0, frame.top_line),
        ((7, 10), 8),
        "window {other}'s frame after the edit in window {} must keep the held table's lines \
         7-10 and pin its view to the range's first line, 8; left is its table lines and \
         top_line. The frame is {frame:?}",
        case.win
    );
    let cursor = probe_values(
        core,
        &[&format!(
            "luaeval(\"vim.api.nvim_win_get_cursor({other})[1]\")"
        )],
        probe,
    );
    assert_eq!(
        cursor,
        ["8"],
        "premise P6: the line opened above window {other}'s cursor moves it from line 7 to 8; \
         left is its cursor line"
    );

    feed(core, "9Goinserted<Esc>");
    let frame = wait_frame(
        core,
        waiter,
        other,
        &format!(
            "after a line opened below line 9 in window {}, inside its range and below its \
             cursor, to name buffer lines 8-12",
            case.win
        ),
        |f| spans(f).1 == (8, 12),
    );
    assert_eq!(
        (spans(&frame).0, frame.rows, frame.top_line),
        ((7, 10), 5, 8),
        "window {other}'s frame after a line opened inside its range in window {} must keep the \
         held table's lines 7-10, take one row more than its 4 and keep its view on line 8; left \
         is its table lines, rows and top_line. The frame is {frame:?}",
        case.win
    );
    let cursor = probe_values(
        core,
        &[&format!(
            "luaeval(\"vim.api.nvim_win_get_cursor({other})[1]\")"
        )],
        probe,
    );
    assert_eq!(
        cursor,
        ["8"],
        "premise P6: the line opened below window {other}'s cursor leaves it on line 8; left is \
         its cursor line"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W10 ---------------------------------------------------------------------------------------

/// W10.
#[test]
fn a_frame_names_the_table_its_marks_came_from() {
    table_case(start_panes);
}

/// W10 through a session server.
#[test]
fn a_frame_names_the_table_its_marks_came_from_through_server() {
    table_case(start_served_panes);
}

/// W10's body: a table taken after an edit gives the frame its tick and the range's lines in it;
/// a held table and a dropped one leave the frame's tick and table lines, while its rows follow
/// the edit.
fn table_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start, FRAMES_DOC, &FRAMES_UNITS);
    let (core, waiter, win, b, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    feed(core, "4G");
    let t0 = wait_frame(core, waiter, win, "after 4G to name lines 3-6", |f| {
        spans(f).0 == (3, 6)
    })
    .tick;

    feed(core, "o<Esc>");
    let (frame, body, cursor) = poll_synced(
        core,
        waiter,
        &format!(
            "after o<Esc>, window {win}'s frame to name the tick of buffer {b}'s body, past {t0}; \
             the last observation is the frame, the body's tick and units, and the entry's \
             cursor line"
        ),
        |c| {
            let body = c.preview_body(b).map(|body| {
                let units: Vec<(u32, u32)> = body
                    .units
                    .iter()
                    .map(|unit| (unit.first_line, unit.last_line))
                    .collect();
                (body.tick, units)
            });
            let cursor = c
                .read_snapshot()
                .in_place
                .get(&win)
                .map(|entry| entry.cursor.line);
            (frame_in(c, win), body, cursor)
        },
        |(frame, body, _)| {
            frame
                .as_ref()
                .zip(body.as_ref())
                .is_some_and(|(f, (tick, _))| f.tick == *tick && *tick > t0)
        },
    );
    let frame = frame.expect("the poll returned only once the frame was there");
    let (t1, units) = body.expect("the poll returned only once the body was there");
    let holding = cursor.and_then(|line| {
        units
            .iter()
            .find(|(first, last)| *first <= line && line <= *last)
            .copied()
    });
    assert_eq!(
        (spans(&frame).0, holding),
        ((3, 5), Some((3, 5))),
        "the frame naming the new table at tick {t1} must name the unit of that table holding \
         the cursor's line {cursor:?}, which premise P7 says is lines 3-5; left is the frame's \
         table lines and that unit. The table is {units:?}"
    );

    ex_command(core, HOLD);
    let (_, width, _) = window_grid(core, win);
    feed(core, &wrap_line_3(width));
    let grown = wait_frame(
        core,
        waiter,
        win,
        &format!(
            "once line 3 wraps, with the table held, to take one row more than {}",
            frame.rows
        ),
        |f| f.rows == frame.rows + 1,
    );
    assert_eq!(
        (grown.tick, spans(&grown).0),
        (t1, (3, 5)),
        "with the table held, the frame must keep the tick {t1} and table lines 3-5 of the last \
         table taken while its rows follow the edit; left is its tick and table lines. The frame \
         is {grown:?}"
    );

    let taken = probe_values(
        core,
        &[&format!(
            "luaeval(\"tostring(_G.wolf_test_take({b}, \
             vim.api.nvim_buf_get_changedtick({b}) - 1, {{{{1, 20}}}}))\")"
        )],
        probe,
    );
    assert_eq!(
        taken,
        ["false"],
        "premise: init.lua's helper drops a table at a tick other than buffer {b}'s; left is its \
         answer"
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let after = frame_in(core, win);
    assert_eq!(
        after.map(|f| (f.tick, spans(&f).0)),
        Some((t1, (3, 5))),
        "a dropped table must leave the frame's tick {t1} and table lines 3-5; left is the \
         frame's tick and table lines. The frame is {after:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W11 ---------------------------------------------------------------------------------------

/// W11: a pane flipped plain, a preview and a window showing a buffer that is not Markdown have
/// no frame, a window has one again when it shows its document again, and a frame goes in the
/// snapshot its window's entry goes in.
#[test]
fn only_a_listed_markdown_window_has_a_frame() {
    let _lock = hold_setting();
    let Recorded {
        served,
        mut recorder,
        cwd,
        pane,
        win,
        buf,
    } = start_recorded(FRAMES_DOC, &FRAMES_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);
    std::fs::write(cwd.join(NOTES), "plain notes\n").expect("failed to write notes.txt");

    // (a) A split pane flipped plain.
    let from = recorder.mark();
    let (other_pane, layout) = split_by_op(client, waiter, SplitOrientation::Vertical);
    let other = pane_window(&layout, other_pane);
    recorder.wait(
        waiter,
        from,
        &format!("premise: the split pane's window {other}, listed, to have a frame"),
        |r| r.frame(other).is_some(),
    );
    flip(client, "the split pane from in place to plain");
    let from = recorder.mark();
    recorder.wait(
        waiter,
        from,
        &format!("window {other}'s frame to go once its pane is plain"),
        |r| r.frame(other).is_none() && !r.entries.contains_key(&other),
    );
    let from = recorder.mark();
    feed(client, "7G");
    recorder.wait(
        waiter,
        from,
        &format!("premise: window {other}'s cursor on line 7 after 7G"),
        |r| r.view(other).is_some_and(|v| v.curline == 6),
    );
    settle_for(waiter, NEGATIVE_SETTLE);
    recorder.pump();
    let pinned: Vec<(u64, Option<InPlaceFrame>, Option<u64>)> = recorder.records[from..]
        .iter()
        .filter(|r| r.frame(other).is_some() || r.view(other).is_some_and(|v| v.topline != 0))
        .map(|r| {
            (
                r.seq,
                r.frame(other).copied(),
                r.view(other).map(|v| v.topline),
            )
        })
        .collect();
    assert!(
        pinned.is_empty(),
        "after 7G in window {other}, whose pane is plain, no published snapshot may hold a frame \
         for it or move its view off line 1; the seq, frame and 0-based top line of those that \
         do: {pinned:?}"
    );

    // (b) A preview.
    focus_pane_now(client, waiter, pane);
    let preview = preview_in_another_pane(client, waiter, win, buf);
    settle_for(waiter, NEGATIVE_SETTLE);

    // (c) A buffer that is not Markdown, then the document again.
    let from = recorder.mark();
    edit_in(client, waiter, win, NOTES);
    recorder.wait(
        waiter,
        from,
        &format!("window {win}'s frame to go once it shows {NOTES}"),
        |r| r.frame(win).is_none(),
    );
    let from = recorder.mark();
    edit_in(client, waiter, win, DOC);
    recorder.wait(
        waiter,
        from,
        &format!("window {win} to have a frame once it shows {DOC} again"),
        |r| r.frame(win).is_some_and(|f| f.source_bufnr == buf),
    );

    // (d) The pane flipped plain.
    flip(client, "the first pane from in place to plain");
    let from = recorder.mark();
    let at = recorder.wait(
        waiter,
        from,
        &format!("window {win}'s in_place entry to go once its pane is plain"),
        |r| !r.entries.contains_key(&win),
    );
    let gone_with = recorder.records[at].frame(win).copied();
    assert_eq!(
        gone_with, None,
        "window {win}'s frame must go in the published snapshot its in_place entry goes in; \
         left is its frame there"
    );

    recorder.pump();
    let previewed: Vec<(u64, InPlaceFrame)> = recorder
        .records
        .iter()
        .filter_map(|r| r.frame(preview).map(|f| (r.seq, *f)))
        .collect();
    assert!(
        previewed.is_empty(),
        "the preview window {preview} must never have a frame; the seq and frame of the \
         snapshots that hold one: {previewed:?}"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

// --- W12 ---------------------------------------------------------------------------------------

/// W12: a session client's fold state and published snapshot hold the server's frame, beside the
/// same grid rows, folded from the records the client is sent rather than healed by a resync.
#[test]
fn a_session_clients_snapshot_holds_the_servers_frames() {
    let _lock = hold_setting();
    set_setting(true);
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    std::fs::write(cwd.join(DOC), FRAMES_DOC).expect("failed to write the case's document");
    let served = serve(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let (client, waiter) = (&served.client, &served.waiter);
    let layout = wait_first_pane(client, waiter);
    let win = pane_window(&layout, first_pane(&layout));
    edit_in(client, waiter, win, DOC);
    feed(client, "5G");
    poll_states_match(
        waiter,
        &served.server,
        client,
        &format!(
            "the client's states to equal the server's with window {win}'s frame naming the unit \
             of lines 3-6"
        ),
        |s| {
            s.in_place_frames
                .get(&win)
                .is_some_and(|f| spans(f).0 == (3, 6))
        },
    );
    served.end();
}

// --- W13 ---------------------------------------------------------------------------------------

/// W13: after a Neovim restart, the window the restarted Neovim shows the document in has a
/// frame again with no edit, naming its new body's tick.
#[test]
fn a_frame_comes_back_after_a_restart_with_no_edit() {
    let _lock = hold_setting();
    let case = start_on(start_panes, FRAMES_DOC, &FRAMES_UNITS);
    let (core, waiter) = (&case.core, &case.waiter);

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
            "with no key sent, window {w} in the restarted Neovim to have a frame naming the tick \
             of buffer {b2}'s body; the last observation is the frame and the body's tick"
        ),
        |c| (frame_in(c, w), c.preview_body(b2).map(|body| body.tick)),
        |(frame, tick)| {
            frame
                .as_ref()
                .zip(tick.as_ref())
                .is_some_and(|(f, t)| f.tick == *t)
        },
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W13 through a session server, with a [`Recorder`]: W13's steps, and no published snapshot,
/// the restart's reset among them, holds a frame for a window whose `in_place` entry is gone or
/// shows another buffer.
#[test]
fn a_frame_comes_back_after_a_restart_with_no_edit_through_server() {
    let _lock = hold_setting();
    let Recorded {
        served,
        mut recorder,
        ..
    } = start_recorded(FRAMES_DOC, &FRAMES_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);

    self_sigkill(client);
    poll_until(
        waiter,
        "liveness() to become Dead after the SIGKILL",
        || client.liveness(),
        |l| *l == Liveness::Dead,
    );
    assert!(
        matches!(client.restart_nvim(), Ok(true)),
        "premise: restart_nvim from Dead must respawn Neovim"
    );
    let w = poll_until(
        waiter,
        &format!("premise: the restarted Neovim's active window to have a grid and show {DOC}"),
        || {
            let active = client.read_snapshot().active_win;
            active.filter(|w| window_file(client, *w).as_deref() == Some(DOC))
        },
        |w| w.is_some_and(|w| grid_of_win(client, w).is_some()),
    )
    .expect("poll_until returned only once the active window showed the document");
    let b2 =
        window_bufnr(client, w).expect("the poll returned only once the window showed a buffer");

    poll_synced(
        client,
        waiter,
        &format!(
            "with no key sent, window {w} in the restarted Neovim to have a frame naming the tick \
             of buffer {b2}'s body; the last observation is the frame and the body's tick"
        ),
        |c| (frame_in(c, w), c.preview_body(b2).map(|body| body.tick)),
        |(frame, tick)| {
            frame
                .as_ref()
                .zip(tick.as_ref())
                .is_some_and(|(f, t)| f.tick == *t)
        },
    );
    recorder.assert_no_stale_frame();
    served.end();
}

// --- W14 ---------------------------------------------------------------------------------------

/// W14.
#[test]
fn a_restored_view_ends_pinned_in_a_window_not_current() {
    restored_view_case(start_panes);
}

/// W14 through a session server.
#[test]
fn a_restored_view_ends_pinned_in_a_window_not_current_through_server() {
    restored_view_case(start_served_panes);
}

/// W14's body: a saved view applied to a window that edits in place and is not current, its
/// cursor in another unit, ends with the window's view pinned to that unit and its frame naming
/// it.
fn restored_view_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start, FRAMES_DOC, &FRAMES_UNITS);
    let (core, waiter) = (&case.core, &case.waiter);
    let (other, before) = split_in_place(&case);
    assert_eq!(
        spans(&before).0,
        (1, 2),
        "premise: the split window {other} starts at the cursor of the window it split, line 1; \
         left is its frame's table lines"
    );
    focus_pane_now(core, waiter, case.pane);

    core.set_window_cursor(
        other,
        WindowCursor {
            cursor: Cursor { line: 9, col: 0 },
            top_line: 1,
        },
    );
    poll_synced(
        core,
        waiter,
        &format!(
            "window {other}'s frame to name the unit of lines 7-10 with top_line 7, and its \
             viewport to start on line 7, after a saved view with its cursor on line 9 and top \
             line 1; the last observation is its frame and 0-based viewport top line"
        ),
        |c| (frame_in(c, other), viewport_top(c, other)),
        |(frame, top)| {
            frame.is_some_and(|f| spans(&f).0 == (7, 10) && f.top_line == 7) && *top == Some(6)
        },
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W15 ---------------------------------------------------------------------------------------

/// W15: with the completion menu open in Insert mode, the keys that take the range's line past
/// the window's width publish a frame that counts the wrapped row while the menu is still open,
/// by premise P9. In process alone, as the module doc says.
///
/// A timeout that reads the menu open beside the frame's unwrapped row count means no frame
/// published after the wrap counted its row.
#[test]
fn a_frame_keeps_its_rows_while_the_completion_menu_is_open() {
    let _lock = hold_setting();
    let (case, text) = start_on_made(
        start_panes,
        |core, win| {
            let (_, width, _) = window_grid(core, win);
            completion_doc(width)
        },
        &COMPLETION_UNITS,
    );
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let first = text.lines().next().map_or(0, str::len);
    let (_, width, _) = window_grid(core, win);
    assert!(
        first + 2 < width,
        "premise: window {win}, {width} columns wide, fits the first line, {first} columns, \
         with the ` s` typed after it"
    );
    let letters = width - first - 1;
    assert!(
        letters < LONG_WORD.len(),
        "premise: the {letters} letter(s) after `s` that take the first line past {width} \
         columns are a prefix of {LONG_WORD:?}"
    );
    let before = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to name buffer lines 1-2"),
        |f| f.source_bufnr == buf && spans(f).1 == (1, 2),
    );
    assert_eq!(
        before.rows, 2,
        "premise: the first line and the blank line after it take a row each before the \
         completion; left is the frame's rows. The frame is {before:?}"
    );

    ex_command(core, "set completeopt=menu,menuone,noinsert");
    feed(core, "A s");
    core.send_input(ctrl(Key::Char('n')));
    poll_until(
        waiter,
        "premise: the completion menu to open after <C-n>; the last observation is \
         Snapshot.pum.visible",
        || core.read_snapshot().pum.visible,
        |visible| *visible,
    );

    let typed = &LONG_WORD[1..=letters];
    feed(core, typed);
    poll_synced(
        core,
        waiter,
        &format!(
            "Snapshot.pum.visible and a frame of buffer {buf} in window {win} counting {} rows, \
             once `{typed}` takes the first line to {} columns in a window {width} wide; the \
             last observation is Snapshot.pum.visible and that frame's rows",
            before.rows + 1,
            width + 1
        ),
        |c| {
            let snap = c.read_snapshot();
            let rows = snap
                .in_place_frames
                .get(&win)
                .filter(|f| f.source_bufnr == buf)
                .map(|f| f.rows);
            (snap.pum.visible, rows)
        },
        |(visible, rows)| *visible && *rows == Some(before.rows + 1),
    );
    feed(core, "<Esc><Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W16 to W21: the slice ---------------------------------------------------------------------

/// W16 to W21's document: a heading, a fenced code block of the lines `code 001` to `code 120`,
/// several times taller than the window, and a last line, whose units are [`SLICE_UNITS`]. No
/// line wraps at the default width.
fn slice_doc() -> String {
    let lines: String = (1..=120).map(|n| format!("code {n:03}\n")).collect();
    format!("# Slice heading\n\n```text\n{lines}```\n\nend\n")
}

/// The unit table of [`slice_doc`].
const SLICE_UNITS: [(u32, u32); 3] = [(1, 2), (3, 125), (126, 126)];

/// The table lines of [`slice_doc`]'s code block, the unit the slice cases scroll in.
const BLOCK: (u32, u32) = (3, 125);

/// The `:lua` line that records every call core makes of `init.lua`'s slice helper from here on:
/// it keeps the helper as `_G.wolf_test_slice`, empties `_G.wolf_test_slices`, and a wrapper in
/// its place appends each call's arguments to that list and calls the kept helper. Core looks the
/// helper up by its global name at each call, as [`HOLD`]'s wrapper relies on.
const SLICES: &str = "lua _G.wolf_test_slice = _G.wolf_test_slice or wolf_show_slice; \
     _G.wolf_test_slices = {}; \
     wolf_show_slice = function(...) table.insert(_G.wolf_test_slices, { ... }); \
     return _G.wolf_test_slice(...) end";

/// The expression [`probe_values`] reads the calls [`SLICES`] recorded through: each call's
/// arguments joined by `,`, the calls joined by a space.
const SLICE_CALLS: &str = "luaeval(\"table.concat(vim.tbl_map(function(c) \
     return table.concat(c, ',') end, _G.wolf_test_slices), ' ')\")";

/// The anchor, the helper's fifth argument, of each call in `calls`, a [`SLICE_CALLS`] reading.
fn slice_anchors(calls: &str) -> Vec<String> {
    calls
        .split_whitespace()
        .map(|call| call.split(',').nth(4).unwrap_or_default().to_owned())
        .collect()
}

/// The viewport's height in cells, as the page reports it, over a window grid of `rows` rows:
/// the grid less core's overscan.
fn viewport(rows: usize) -> f64 {
    (rows - OVERSCAN_ROWS as usize) as f64
}

/// Sends the view the page of window `win` answers when its viewport's top lies `top` cells
/// below the top of the slot of `frame`'s range and is `height` cells tall.
fn send_view<C: CoreApi>(core: &C, win: i64, frame: &InPlaceFrame, top: f64, height: f64) {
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

/// Polls until window `win` has a frame of buffer `buf` naming [`BLOCK`], and returns it.
fn wait_block<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64, buf: i64) -> InPlaceFrame {
    wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to name the code block's table lines {BLOCK:?}"),
        |f| f.source_bufnr == buf && spans(f).0 == BLOCK,
    )
}

/// Starts a case on [`slice_doc`] from `start`, moves the cursor to the code block's first line
/// and waits for its frame. Asserts as premises that the frame is pinned, anchor `0`, and that
/// the block takes a row per line, so that range row `r` shows line `first_line + r`. Returns the
/// case, that frame and the window grid's rows.
fn start_slice<C: CoreApi>(start: fn() -> Panes<C>) -> (Case<C>, InPlaceFrame, usize) {
    let case = start_on(start, &slice_doc(), &SLICE_UNITS);
    feed(&case.core, "3G");
    let frame = wait_block(&case.core, &case.waiter, case.win, case.buf);
    let (_, _, rows) = window_grid(&case.core, case.win);
    assert_eq!(
        (frame.anchor, frame.rows),
        (0, frame.last_line - frame.first_line + 1),
        "premise: after 3G the code block's frame is pinned and no line of it wraps; left is its \
         (anchor, rows), right (0, its line count). The frame is {frame:?}"
    );
    assert!(
        rows + 10 < frame.rows as usize,
        "premise: the code block, {} rows, is several times taller than window {}'s {rows}-row \
         grid",
        frame.rows,
        case.win
    );
    (case, frame, rows)
}

/// Sends window `win`'s view at `top`, waits for a frame of buffer `buf` other than `before`,
/// and lets Neovim settle. Returns the frame then and the cursor's range row, the frame's anchor
/// plus the cursor's row on the window's grid, `None` while the cursor is on another grid.
fn view_and_settle<C: CoreApi>(
    case: &Case<C>,
    before: &InPlaceFrame,
    top: f64,
    height: f64,
) -> (InPlaceFrame, Option<usize>) {
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    send_view(core, win, before, top, height);
    wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to change from {before:?} after a view at top {top}"),
        |f| f.source_bufnr == buf && f != before,
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let snap = core.read_snapshot();
    let frame = snap
        .in_place_frames
        .get(&win)
        .copied()
        .unwrap_or_else(|| panic!("window {win}'s frame must stand after the settle"));
    let row = (Some(snap.cursor.grid) == snap.grid_for_win(win)).then(|| {
        let row =
            i64::from(frame.anchor) + i64::try_from(snap.cursor.row).expect("a grid row fits i64");
        usize::try_from(row).expect("the cursor's row lies at or below the range's first")
    });
    (frame, row)
}

/// Window `win`'s presentation in `core`'s snapshot, focused, with its frame. Panics when `build`
/// answers none.
fn presented<C: CoreApi>(core: &C, win: i64) -> (Presentation, Option<InPlaceFrame>) {
    let snap = core.read_snapshot();
    let json = build(&snap, win, true)
        .unwrap_or_else(|| panic!("build answered no presentation for window {win}"));
    let presentation = serde_json::from_str(&json)
        .unwrap_or_else(|e| panic!("build's presentation does not parse: {e}\n{json}"));
    (presentation, snap.in_place_frames.get(&win).copied())
}

/// Each line of `p`, its runs' text joined and trimmed at the end, or `None` for a line of no
/// runs.
fn line_texts(p: &Presentation) -> Vec<Option<String>> {
    p.lines
        .iter()
        .map(|runs| {
            (!runs.is_empty()).then(|| {
                runs.iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
        })
        .collect()
}

/// W16.
#[test]
fn a_view_below_the_window_frames_the_slice_that_covers_it() {
    let _lock = hold_setting();
    let case = view_below_case(start_panes);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W16 through a session server: W16's steps, and the client's replica never diverged from the
/// server's.
#[test]
fn a_view_below_the_window_frames_the_slice_that_covers_it_through_server() {
    let _lock = hold_setting();
    let case = view_below_case(start_served_panes);
    let divergences = case.core.divergences();
    assert_eq!(
        divergences, 0,
        "the client's replica must fold the view's frame as the server published it, with no \
         resync; left is how many digests disagreed with it"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W16's body: with the code block's frame pinned, a view whose viewport covers rows below the
/// window's gives a frame whose anchor puts the overscan half above and half below the viewport,
/// with the view's top line on the range row of that anchor, and a presentation whose every row
/// is the block's line from there, the window's first and last included, since Neovim marks no
/// row of a range of one-row lines. Returns the case.
fn view_below_case<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    let (case, frame, rows) = start_slice(start);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let text = slice_doc();
    let lines: Vec<&str> = text.lines().collect();
    send_view(core, win, &frame, 50.0, viewport(rows));
    let sliced = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to leave anchor 0 after a view at top 50"),
        |f| f.source_bufnr == buf && f.anchor != frame.anchor,
    );
    let anchor = 50 - OVERSCAN_ROWS / 2;
    assert_eq!(
        (
            spans(&sliced).0,
            i64::from(sliced.anchor),
            sliced.top_line,
            sliced.skipcol
        ),
        (BLOCK, i64::from(anchor), frame.first_line + anchor, 0),
        "a view at top 50 must give a frame of the code block whose anchor is 50 less half the \
         overscan of {OVERSCAN_ROWS} rows, its view starting on that row's line with no column \
         skipped; left is its (table lines, anchor, top_line, skipcol). An anchor of 50 means \
         the overscan went below the viewport alone. The frame is {sliced:?}"
    );

    let (p, at) = presented(core, win);
    let wanted: Vec<Option<String>> = (0..rows)
        .map(|k| {
            let line = (frame.first_line + anchor) as usize + k;
            Some(lines[line - 1].to_owned())
        })
        .collect();
    assert_eq!(
        (i64::from(p.frame.anchor), line_texts(&p)),
        (i64::from(anchor), wanted),
        "the presentation after a view at top 50 must hold, for each row k from 0 to {}, the \
         text of line first_line + anchor + k, rows 0 and {} included, since Neovim marks no \
         row of one-row lines; left is its anchor and each line's text, None for no run, right \
         what the slice at anchor {anchor} holds. A None at row 0 or {} is a row left out that \
         Neovim did not mark. The snapshot's frame is {at:?}",
        rows - 1,
        rows - 1,
        rows - 1
    );
    case
}

/// W17: views at top 50, 20 and 200 each leave the cursor on the nearest range row the viewport
/// shows whole, the least move Vim makes when a window scrolls under its cursor, and past the
/// range's end on the range's last line, with the slice ending on the range's last row. In
/// process alone, since what it asserts is Neovim's refit, which a session client relays as W16
/// covers.
#[test]
fn the_cursor_rides_inside_the_viewport_to_the_ranges_last_line() {
    let _lock = hold_setting();
    let (case, frame, rows) = start_slice(start_panes);
    let height = viewport(rows);
    let shown = rows - OVERSCAN_ROWS as usize;
    assert!(
        rows < 35,
        "premise: window {}'s {rows}-row grid puts range row 50 below the viewport's last row at \
         top 20, so the second view moves the cursor up",
        case.win
    );

    let (at_50, row) = view_and_settle(&case, &frame, 50.0, height);
    assert_eq!(
        row,
        Some(50),
        "after a view at top 50, whose viewport shows range rows 50 to {}, the cursor must move \
         from range row 0 to row 50, the nearest it shows; left is the cursor's range row, the \
         frame's anchor plus its grid row, None when it is on another grid. A row below 50 is an \
         overscan row, outside the viewport. The frame is {at_50:?}",
        50 + shown - 1
    );

    let (at_20, row) = view_and_settle(&case, &at_50, 20.0, height);
    let last_shown = 20 + shown - 1;
    assert_eq!(
        row,
        Some(last_shown),
        "after a view at top 20, whose viewport shows range rows 20 to {last_shown}, the cursor \
         must move up from row 50 to row {last_shown}, the nearest it shows; left is the \
         cursor's range row, None when it is on another grid. A row above {last_shown} is a \
         move past the least, one below it an overscan row. The frame is {at_20:?}"
    );

    let (at_200, _) = view_and_settle(&case, &at_20, 200.0, height);
    let line = probe_values(&case.core, &["line('.')"], &case.probe);
    assert_eq!(
        (
            spans(&at_200).0,
            i64::from(at_200.anchor) + i64::try_from(rows).expect("a grid's rows fit i64"),
            line.first().map(String::as_str)
        ),
        (BLOCK, i64::from(at_200.rows), Some("125")),
        "after a view at top 200, past the code block's {} rows, the frame must still name the \
         block, its window ending on the block's last row, and the cursor must stand on the \
         block's last line, 125; left is the frame's table lines, its anchor plus the grid's \
         {rows} rows and the cursor's line. A line past 125 means the cursor left the range. \
         The frame is {at_200:?}",
        frame.rows
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W18: a view of a range that fits the window, past the range's rows, calls no slice helper,
/// moves no cursor and publishes no other frame.
#[test]
fn a_view_of_a_range_that_fits_sends_neovim_nothing() {
    let _lock = hold_setting();
    let case = start_on(start_panes, &slice_doc(), &SLICE_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let before = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to name the heading's unit, lines 1-2"),
        |f| f.source_bufnr == buf && spans(f).0 == (1, 2),
    );
    let (_, _, rows) = window_grid(core, win);
    ex_command(core, SLICES);
    send_view(core, win, &before, 10.0, viewport(rows));
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let after = frame_in(core, win);
    let read = probe_values(core, &["line('.')", SLICE_CALLS], &case.probe);
    assert_eq!(
        (after, read),
        (Some(before), vec!["1".to_owned(), String::new()]),
        "a view at top 10 of the heading's unit, whose 2 rows the window shows whole, must leave \
         its frame as it was, the cursor on line 1 and the slice helper uncalled; left is the \
         frame, the cursor's line and each call's arguments"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W19: a view naming a frame the window has left, as when the cursor moved to another unit
/// after the page computed it, calls no slice helper and leaves the window's view pinned.
#[test]
fn a_view_of_a_range_the_window_left_does_nothing() {
    let _lock = hold_setting();
    let case = start_on(start_panes, &slice_doc(), &SLICE_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let left = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to name the heading's unit, lines 1-2"),
        |f| f.source_bufnr == buf && spans(f).0 == (1, 2),
    );
    feed(core, "3G");
    let block = wait_block(core, waiter, win, buf);
    let (_, _, rows) = window_grid(core, win);
    ex_command(core, SLICES);
    send_view(core, win, &left, 50.0, viewport(rows));
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let after = frame_in(core, win);
    let read = probe_values(core, &["line('.')", SLICE_CALLS], &case.probe);
    assert_eq!(
        (after.map(|f| (spans(&f).0, f.anchor)), read),
        (Some((BLOCK, 0)), vec!["3".to_owned(), String::new()]),
        "a view at top 50 naming the heading's frame, which the window left for the code block, \
         must leave the block's frame pinned at anchor 0, the cursor on line 3 and the slice \
         helper uncalled; left is the frame's table lines and anchor, the cursor's line and each \
         call's arguments. The frame before the view was {block:?}, after it {after:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W20: the slice helper, asked for a range other than the window's active range, moves neither
/// the view nor the cursor.
#[test]
fn a_slice_asked_for_a_range_the_window_left_does_nothing() {
    let _lock = hold_setting();
    let case = start_on(start_panes, &slice_doc(), &SLICE_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    feed(core, "3G");
    let block = wait_block(core, waiter, win, buf);
    ex_command(
        core,
        &format!(
            "lua wolf_show_slice({win}, {}, 1, 2, 10, 20, 30)",
            block.tick
        ),
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let after = frame_in(core, win);
    let line = probe_values(core, &["line('.')"], &case.probe);
    assert_eq!(
        (after.map(|f| (spans(&f).0, f.anchor)), line),
        (Some((BLOCK, 0)), vec!["3".to_owned()]),
        "wolf_show_slice for table lines 1-2 at the block's tick {}, while the window's range is \
         the code block, must leave the block's frame pinned at anchor 0 and the cursor on line \
         3; left is the frame's table lines and anchor and the cursor's line. Anchor 10 means \
         the helper sliced the window's own range. The frame is {after:?}",
        block.tick
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W21: views sent back to back for one window reach Neovim as the last of them alone.
#[test]
fn a_run_of_views_reaches_neovim_as_its_last() {
    let _lock = hold_setting();
    let case = start_on(start_panes, &slice_doc(), &SLICE_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    feed(core, "3G");
    let block = wait_block(core, waiter, win, buf);
    let (_, _, rows) = window_grid(core, win);
    ex_command(core, SLICES);
    for top in [20.0, 50.0, 80.0] {
        send_view(core, win, &block, top, viewport(rows));
    }
    let last = 80 - OVERSCAN_ROWS / 2;
    wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to have the last view's anchor, {last}"),
        |f| f.source_bufnr == buf && i64::from(f.anchor) == i64::from(last),
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let read = probe_values(core, &[SLICE_CALLS], &case.probe);
    let calls = read.first().map_or("", String::as_str);
    assert_eq!(
        slice_anchors(calls),
        [last.to_string()],
        "views at top 20, 50 and 80 sent back to back must reach Neovim as the last alone, one \
         slice helper call at anchor {last}; left is each call's anchor, from the calls {calls:?}. \
         Anchors {} and {} before it mean the earlier views reached Neovim too",
        20 - OVERSCAN_ROWS / 2,
        50 - OVERSCAN_ROWS / 2
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W22 to W32: a selection's range ------------------------------------------------------------

/// W22 to W26 and W30's document: a heading, four list items, the last followed by a blank line,
/// and a last paragraph, whose units are [`LIST_UNITS`]. No line wraps at the default width.
const LIST_DOC: &str =
    "# Visual heading\n- item one\n- item two\n- item three\n- item four\n\nLast paragraph.\n";

/// The unit table of [`LIST_DOC`].
const LIST_UNITS: [(u32, u32); 6] = [(1, 1), (2, 2), (3, 3), (4, 4), (5, 6), (7, 7)];

/// `Visual`'s background in the window, by premise P11.
const VISUAL_BG: &str = "#4f5258";

/// The columns `- item one` and `- item two` each take.
const ITEM_CELLS: usize = 10;

/// The width W30 narrows the other window's grid to, at which `- item four` wraps.
const NARROW: u16 = 10;

/// Window `win`'s cursor line in `snap`'s `in_place` entry.
fn cursor_line(snap: &Snapshot, win: i64) -> Option<u32> {
    snap.in_place.get(&win).map(|entry| entry.cursor.line)
}

/// The name of `snap`'s cursor mode, such as `normal` or `visual`.
fn mode_name(snap: &Snapshot) -> Option<String> {
    snap.mode_infos
        .get(snap.cursor.mode_idx)
        .map(|mode| mode.name.clone())
}

/// Polls until window `win` has a frame of buffer `buf` whose table lines and buffer lines are
/// both `lines`, after `keys`, and returns it.
fn wait_lines<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    (win, buf): (i64, i64),
    keys: &str,
    lines: (u32, u32),
) -> InPlaceFrame {
    wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} after {keys} to name table and buffer lines {lines:?}"),
        |f| f.source_bufnr == buf && spans(f) == (lines, lines),
    )
}

/// Polls until `core`'s snapshot is in Visual mode when `visual`, or out of it.
fn wait_visual<C: CoreApi>(core: &C, waiter: &FlushWaiter, keys: &str, visual: bool) {
    poll_synced(
        core,
        waiter,
        &format!(
            "the snapshot after {keys} to be in Visual mode: {visual}; the last observation is \
             its cursor mode's name"
        ),
        |c| {
            let snap = c.read_snapshot();
            (snap.is_visual_mode(), mode_name(&snap))
        },
        |(seen, _)| *seen == visual,
    );
}

/// Window `win`'s frame of buffer `buf` in `record`, as its table and buffer lines.
fn record_spans(record: &Record, win: i64, buf: i64) -> Option<((u32, u32), (u32, u32))> {
    record
        .frame(win)
        .filter(|f| f.source_bufnr == buf)
        .map(spans)
}

/// W22.
#[test]
fn a_selection_across_a_units_end_frames_both_units() {
    let _lock = hold_setting();
    let case = selection_case(start_panes);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W22 through a session server: W22's steps, and the client's replica never diverged from the
/// server's.
#[test]
fn a_selection_across_a_units_end_frames_both_units_through_server() {
    let _lock = hold_setting();
    let case = selection_case(start_served_panes);
    let divergences = case.core.divergences();
    assert_eq!(
        divergences, 0,
        "the client's replica must fold the selection's frame as the server published it, with \
         no resync; left is how many digests disagreed with it"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W22's body: `vj` from the first item's first column frames both items, pinned, and the
/// presentation holds both items' lines, every cell of the first in `Visual`'s background and
/// none of the second's from column 1, past the cursor's cell, in it. Returns the case.
fn selection_case<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    let case = start_on(start, LIST_DOC, &LIST_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let bg = probe_values(
        core,
        &["synIDattr(synIDtrans(hlID('Visual')), 'bg#')"],
        &case.probe,
    );
    assert_eq!(
        bg,
        [VISUAL_BG],
        "premise P11: `Visual`'s background in Wolf's runtime; left is the reading"
    );
    feed(core, "2G");
    wait_lines(core, waiter, (win, buf), "2G", (2, 2));
    feed(core, "vj");
    let frame = wait_lines(core, waiter, (win, buf), "2Gvj", (2, 3));
    assert_eq!(
        (frame.rows, frame.anchor, frame.top_line),
        (2, 0, 2),
        "the frame of a selection across the first item's end must take both items' 2 rows with \
         its view pinned to line 2; left is its (rows, anchor, top_line). The frame is {frame:?}"
    );

    let (p, at) = presented(core, win);
    assert_eq!(
        line_texts(&p),
        [Some("- item one".to_owned()), Some("- item two".to_owned())],
        "the presentation of the selection's frame must hold both items' lines; left is each \
         line's text, None for no run. The snapshot's frame is {at:?}"
    );
    // Each run of line `k` over the item's cells from column `from`, as (col, cells, bg).
    let over = |k: usize, from: usize| -> Vec<(usize, usize, Option<String>)> {
        p.lines.get(k).map_or_else(Vec::new, |runs| {
            runs.iter()
                .filter(|run| run.col < ITEM_CELLS && run.col + run.cells > from)
                .map(|run| (run.col, run.cells, run.bg.clone()))
                .collect()
        })
    };
    let selected = over(0, 0);
    assert!(
        !selected.is_empty()
            && selected
                .iter()
                .all(|(_, _, bg)| bg.as_deref() == Some(VISUAL_BG)),
        "every cell of `- item one`, which the selection covers, must be drawn in `Visual`'s \
         background {VISUAL_BG}; left is each run over its {ITEM_CELLS} cells as (col, cells, \
         bg): {selected:?}"
    );
    let after = over(1, 1);
    assert!(
        !after.is_empty()
            && after
                .iter()
                .all(|(_, _, bg)| bg.as_deref() != Some(VISUAL_BG)),
        "no cell of `- item two` past the cursor's column 0, which the selection ends at, may be \
         drawn in `Visual`'s background {VISUAL_BG}; each run over columns 1 to {} as (col, \
         cells, bg): {after:?}",
        ITEM_CELLS - 1
    );
    case
}

/// W23: Visual Line mode, Visual Block mode and Select mode, each from the first item to the
/// second, frame both items, and `<Esc>` the second alone. In process alone, as the module doc
/// says.
#[test]
fn each_selection_mode_frames_the_same_range() {
    let _lock = hold_setting();
    let case = start_on(start_panes, LIST_DOC, &LIST_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let digits = [ch('2'), ch('G')];
    let selections: [(&str, Vec<InputEvent>); 3] = [
        ("2GVj", vec![ch('V'), ch('j')]),
        ("2G<C-v>j", vec![ctrl(Key::Char('v')), ch('j')]),
        ("2Ggh<Down>", vec![ch('g'), ch('h'), key(Key::Down)]),
    ];
    for (keys, events) in selections {
        for event in digits.iter().cloned().chain(events) {
            core.send_input(event);
        }
        let frame = wait_lines(core, waiter, (win, buf), keys, (2, 3));
        let seen = mode_name(&core.read_snapshot());
        assert_eq!(
            seen.as_deref(),
            Some("visual"),
            "premise P12: {keys} leaves a selection, whose cursor mode Neovim's UI names `visual` \
             in Select mode too; left is the snapshot's cursor mode. The frame is {frame:?}"
        );
        feed(core, "<Esc>");
        wait_lines(core, waiter, (win, buf), &format!("{keys}<Esc>"), (3, 3));
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W24: with a selection from the first item to the blank line after the fourth, `o` swaps its
/// ends and keeps its range, and each `j` from the first end shrinks it by the unit the cursor
/// leaves, pinned to its first line. In process alone, as the module doc says.
#[test]
fn o_keeps_the_range_and_moving_back_shrinks_it() {
    let _lock = hold_setting();
    let case = start_on(start_panes, LIST_DOC, &LIST_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    feed(core, "2Gv3j");
    let frame = wait_lines(core, waiter, (win, buf), "2Gv3j", (2, 6));
    assert_eq!(
        frame.rows, 5,
        "the selection from line 2 to line 5 must frame lines 2 to 6, 5 rows; left is its rows. \
         The frame is {frame:?}"
    );

    feed(core, "o");
    let (line, swapped) = poll_synced(
        core,
        waiter,
        &format!(
            "premise: after o, window {win}'s cursor on line 2, the selection's other end; the \
             last observation is the entry's cursor line and the frame"
        ),
        |c| {
            let snap = c.read_snapshot();
            (
                cursor_line(&snap, win),
                snap.in_place_frames.get(&win).copied(),
            )
        },
        |(line, _)| *line == Some(2),
    );
    assert_eq!(
        swapped.map(|f| spans(&f)),
        Some(((2, 6), (2, 6))),
        "after o swaps the selection's ends, the cursor on line {line:?}, the frame must still \
         name lines 2 to 6; left is its table and buffer lines. The frame is {swapped:?}"
    );

    for (first, rows) in [(3, 4), (4, 3), (5, 2)] {
        feed(core, "j");
        let keys = format!("j to line {first}");
        let frame = wait_lines(core, waiter, (win, buf), &keys, (first, 6));
        assert_eq!(
            (frame.rows, frame.anchor, frame.top_line),
            (rows, 0, first),
            "after {keys}, the selection's range of lines {first} to 6 must take {rows} rows, \
             pinned to line {first}; left is its (rows, anchor, top_line). The frame is {frame:?}"
        );
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W25: `<Esc>` collapses a selection's range to the cursor's unit in the published snapshot
/// that ends Visual mode, and `gv` grows it again, counting an act.
#[test]
fn esc_collapses_the_range_in_its_flush_and_gv_grows_it() {
    let _lock = hold_setting();
    let Recorded {
        served,
        mut recorder,
        win,
        buf,
        ..
    } = start_recorded(LIST_DOC, &LIST_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);
    let both = Some(((2, 3), (2, 3)));
    let from = recorder.mark();
    feed(client, "2Gvj");
    recorder.wait(
        waiter,
        from,
        "a published snapshot after 2Gvj in Visual mode whose frame names lines 2-3",
        |r| r.visual && record_spans(r, win, buf) == both,
    );

    let from = recorder.mark();
    feed(client, "<Esc>");
    let third = Some(((3, 3), (3, 3)));
    recorder.wait(
        waiter,
        from,
        "a published snapshot after <Esc> whose frame names line 3, the cursor's unit",
        |r| record_spans(r, win, buf) == third,
    );
    recorder.pump();
    let stale: Vec<(u64, Option<InPlaceFrame>)> = recorder.records[from..]
        .iter()
        .filter(|r| !r.visual && record_spans(r, win, buf) == both)
        .map(|r| (r.seq, r.frame(win).copied()))
        .collect();
    assert!(
        stale.is_empty(),
        "after <Esc>, no published snapshot out of Visual mode may still frame the selection's \
         lines 2-3; the seq and frame of those that do: {stale:?}"
    );
    let ended = recorder.records[from..].iter().find(|r| !r.visual);
    assert_eq!(
        ended.map(|r| record_spans(r, win, buf)),
        Some(third),
        "the first published snapshot out of Visual mode after <Esc> must frame line 3 alone; \
         left is its table and buffer lines, None when no snapshot left Visual mode. Its seq is \
         {:?}",
        ended.map(|r| r.seq)
    );

    let from = recorder.mark();
    feed(client, "5G");
    let at = recorder.wait(
        waiter,
        from,
        "a published snapshot after 5G whose frame names lines 5-6",
        |r| record_spans(r, win, buf) == Some(((5, 6), (5, 6))),
    );
    let act = recorder.records[at].frame(win).map(|f| f.act);
    let from = recorder.mark();
    feed(client, "gv");
    let at = recorder.wait(
        waiter,
        from,
        "a published snapshot after gv in Visual mode whose frame names lines 2-3",
        |r| r.visual && record_spans(r, win, buf) == both,
    );
    let regrown = recorder.records[at].frame(win).map(|f| f.act);
    assert!(
        regrown > act,
        "gv must count an act in the frame that grows the range again; left is that frame's act \
         {regrown:?}, right the act {act:?} after 5G"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

/// W26: `d` on a selection collapses its range to the cursor's unit in the published snapshot
/// that ends Visual mode, counting an act, with the table held across the edit.
#[test]
fn d_collapses_the_range_in_its_flush_and_counts_an_act() {
    let _lock = hold_setting();
    let Recorded {
        served,
        mut recorder,
        win,
        buf,
        ..
    } = start_recorded(LIST_DOC, &LIST_UNITS);
    let (client, waiter) = (&served.client, &served.waiter);
    ex_command(client, HOLD);
    let from = recorder.mark();
    feed(client, "2Gvj");
    recorder.wait(
        waiter,
        from,
        "a published snapshot after 2Gvj in Visual mode whose frame names lines 2-3",
        |r| r.visual && record_spans(r, win, buf) == Some(((2, 3), (2, 3))),
    );

    let from = recorder.mark();
    let act = recorder.records[from - 1].frame(win).map(|f| f.act);
    feed(client, "d");
    let at = recorder.wait(
        waiter,
        from,
        "a published snapshot after d out of Visual mode",
        |r| !r.visual,
    );
    recorder.pump();
    let stale: Vec<(u64, Option<InPlaceFrame>)> = recorder.records[from..]
        .iter()
        .filter(|r| !r.visual && record_spans(r, win, buf).is_some_and(|s| s.0 == (2, 3)))
        .map(|r| (r.seq, r.frame(win).copied()))
        .collect();
    assert!(
        stale.is_empty(),
        "after d, no published snapshot out of Visual mode may still frame the selection's \
         table lines 2-3; the seq and frame of those that do: {stale:?}"
    );
    let ended = recorder.records[at].frame(win).copied();
    assert_eq!(
        ended.map(|f| (spans(&f), f.act > act.unwrap_or(u64::MAX))),
        Some((((3, 3), (2, 2)), true)),
        "the first published snapshot out of Visual mode after d must frame the cursor's unit, \
         table line 3 now on buffer line 2, and count an act past {act:?}; left is its table \
         and buffer lines and whether its act is past that. The frame is {ended:?}"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

/// W27 and W29's climb from the selection of [`tall_doc`] whole that the caller's `ggVG` made,
/// which a second `V` would end: sends `k`, then `k` one key at a time, each waited for, until the
/// cursor is on line `44 - h - 3`, `h` being the window's rows, above the view `ggVG` left.
/// Returns that line and the snapshot's frame and grid rows, once the view's top line is on it.
fn climb<C: CoreApi>(case: &Case<C>, h: usize) -> (u32, InPlaceFrame, Vec<String>) {
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    feed(core, "k");
    wait_lines(core, waiter, (win, buf), "ggVGk", (1, 43));
    let target = 44 - u32::try_from(h).expect("a window's rows fit u32") - 3;
    for line in (target..43).rev() {
        feed(core, "k");
        poll_synced(
            core,
            waiter,
            &format!("window {win}'s cursor on line {line} after a k; the last observation is it"),
            |c| cursor_line(&c.read_snapshot(), win),
            |seen| *seen == Some(line),
        );
    }
    let (frame, rows) = poll_synced(
        core,
        waiter,
        &format!(
            "window {win}'s frame with the view's top line on the cursor's line {target}; the \
             last observation is the frame and the window's grid rows"
        ),
        |c| {
            let snap = c.read_snapshot();
            let rows = snap
                .grid_for_win(win)
                .and_then(|grid| snap.grid(grid))
                .map_or_else(Vec::new, |grid| {
                    (0..grid.rows)
                        .map(|row| grid.row_text(row).trim_end().to_owned())
                        .collect()
                });
            (snap.in_place_frames.get(&win).copied(), rows)
        },
        |(frame, _)| frame.is_some_and(|f| f.source_bufnr == buf && f.top_line == target),
    );
    let frame = frame.expect("the poll returned only once the frame stood");
    (target, frame, rows)
}

/// Window `win`'s rows in `core`'s snapshot, asserting as a premise that [`tall_doc`]'s 44 lines
/// are more than 6 rows taller, so that [`climb`] ends above the view `ggVG` leaves.
fn tall_window<C: CoreApi>(core: &C, win: i64) -> usize {
    let (_, _, h) = window_grid(core, win);
    assert!(
        h + 6 < 44,
        "premise: tall_doc's 44 lines are more than 6 rows taller than window {win}, of {h} rows"
    );
    h
}

/// W27: `ggVG` on a document taller than the window frames it whole, its view on its last rows
/// and the presentation a slice of the window's rows, and `k` held from there shrinks the range
/// off the last unit and moves the view with the cursor, the anchor counting the rows above it.
/// In process alone, as the module doc says.
#[test]
fn a_selection_of_the_whole_document_is_a_slice_that_follows_k() {
    let _lock = hold_setting();
    let text = tall_doc();
    let case = start_on(start_panes, &text, &TALL_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let h = tall_window(core, win);
    let h32 = u32::try_from(h).expect("a window's rows fit u32");
    feed(core, "ggVG");
    let whole = wait_lines(core, waiter, (win, buf), "ggVG", (1, 44));
    assert_eq!(
        (whole.rows, i64::from(whole.anchor)),
        (44, i64::from(44 - h32)),
        "ggVG must frame the whole document, 44 rows, with the window's {h} rows on its last, so \
         {} rows above them; left is its (rows, anchor). The frame is {whole:?}",
        44 - h32
    );
    let (p, at) = presented(core, win);
    assert_eq!(
        p.lines.len(),
        h,
        "the presentation of the whole document's frame must hold the window's {h} rows alone; \
         left is its line count. The snapshot's frame is {at:?}"
    );

    let (target, frame, rows) = climb(&case, h);
    assert_eq!(
        (spans(&frame), frame.rows, i64::from(frame.anchor)),
        (((1, 43), (1, 43)), 43, i64::from(target - 1)),
        "with the cursor on line {target} and the view's top line on it, the frame must name \
         lines 1 to 43, the cursor's unit to the selection's start, and count the {} rows above \
         the view; left is its spans, rows and anchor. The frame is {frame:?}",
        target - 1
    );
    let lines: Vec<&str> = text.lines().collect();
    let misses: Vec<(usize, Option<&str>, Option<&str>)> = (0..h)
        .map(|k| {
            let line =
                usize::try_from(1 + i64::from(frame.anchor)).expect("the anchor is at least 0") + k;
            (
                k,
                rows.get(k).map(String::as_str),
                lines.get(line - 1).copied(),
            )
        })
        .filter(|(_, row, wanted)| row != wanted)
        .collect();
    assert!(
        misses.is_empty(),
        "grid row k of window {win} must hold line 1 + anchor + k of the selection's range, with \
         anchor {}; each row that does not, as (k, its text, the line's): {misses:?}",
        frame.anchor
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W28: a view of a selection of the whole document whose viewport shows rows far above the
/// cursor's reaches the slice helper and moves neither the cursor, nor the selection, nor the
/// frame. In process alone, as the module doc says.
#[test]
fn a_slice_far_from_a_selections_cursor_moves_nothing() {
    let _lock = hold_setting();
    let case = start_on(start_panes, &tall_doc(), &TALL_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let h = tall_window(core, win);
    ex_command(core, SLICES);
    feed(core, "ggVG");
    let whole = wait_lines(core, waiter, (win, buf), "ggVG", (1, 44));
    send_view(core, win, &whole, 0.0, viewport(h));
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let snap = core.read_snapshot();
    let after = snap.in_place_frames.get(&win).copied();
    let seen = (
        after.map(|f| (spans(&f), f.rows, f.anchor)),
        cursor_line(&snap, win),
        snap.is_visual_mode(),
    );
    drop(snap);
    assert_eq!(
        seen,
        (
            Some((spans(&whole), whole.rows, whole.anchor)),
            Some(44),
            true
        ),
        "a view at top 0 of the whole document's selection, whose cursor is on its last row, \
         must leave the frame, the cursor on line 44 and Visual mode as they were; left is the \
         frame's (spans, rows, anchor), the cursor's line and whether the snapshot is in Visual \
         mode. The frame was {whole:?}, and is {after:?}"
    );
    feed(core, "<Esc>");
    wait_visual(core, waiter, "<Esc>", false);
    let read = probe_values(core, &[SLICE_CALLS], &case.probe);
    let calls = read.first().map_or("", String::as_str);
    assert!(
        !calls.is_empty(),
        "premise: the view at top 0 reached Neovim's slice helper; left is each call's arguments, \
         {calls:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W29: a view of a selection of the whole document whose viewport shows the cursor's row moves
/// the window's view to the slice it asks for, and leaves the cursor and the range. In process
/// alone, as the module doc says.
#[test]
fn a_slice_over_a_selections_cursor_moves_the_view() {
    let _lock = hold_setting();
    let case = start_on(start_panes, &tall_doc(), &TALL_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let h = tall_window(core, win);
    feed(core, "ggVG");
    wait_lines(core, waiter, (win, buf), "ggVG", (1, 44));
    let (target, frame, _) = climb(&case, h);
    let anchor = frame.anchor;
    assert_eq!(
        i64::from(anchor),
        i64::from(target - 1),
        "premise: with the cursor on line {target}, the view's top line, the frame's anchor is \
         the {} rows above it, as W27 asserts; left is its anchor. The frame is {frame:?}",
        target - 1
    );
    send_view(core, win, &frame, f64::from(anchor - 3), viewport(h));
    let moved = wait_frame(
        core,
        waiter,
        win,
        &format!(
            "of buffer {buf} to leave anchor {anchor} after a view at top {}, whose viewport \
             shows the cursor's row",
            anchor - 3
        ),
        |f| f.source_bufnr == buf && f.anchor != anchor,
    );
    let snap = core.read_snapshot();
    let seen = (
        spans(&moved),
        cursor_line(&snap, win),
        snap.is_visual_mode(),
    );
    drop(snap);
    assert_eq!(
        seen,
        (((1, 43), (1, 43)), Some(target), true),
        "the view's slice must leave the selection's range of lines 1 to 43, the cursor on line \
         {target} and Visual mode; left is the frame's spans, the cursor's line and whether the \
         snapshot is in Visual mode. The frame is {moved:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W30: a second window on the buffer, refitted by a resize of its grid while the case's window
/// holds a selection, keeps the range of its own cursor's unit. In process alone, as the module
/// doc says.
#[test]
fn a_second_window_keeps_its_own_range_through_a_selection() {
    let _lock = hold_setting();
    let case = start_on(start_panes, LIST_DOC, &LIST_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let (other, _) = split_in_place(&case);
    feed(core, "5G");
    let own = wait_lines(core, waiter, (other, buf), "5G in the split pane", (5, 6));
    focus_pane_now(core, waiter, case.pane);
    ex_command(core, HOLD);
    feed(core, "2Gvj");
    wait_lines(core, waiter, (win, buf), "2Gvj", (2, 3));

    let (grid, _, height) = window_grid(core, other);
    let height = u16::try_from(height).expect("a window's height fits u16");
    core.resize_grid(grid, NARROW, height);
    let grown = wait_frame(
        core,
        waiter,
        other,
        &format!(
            "of buffer {buf} to take more rows than {} once its grid is {NARROW} columns wide, at \
             which `- item four` wraps",
            own.rows
        ),
        |f| f.source_bufnr == buf && f.rows > own.rows,
    );
    assert_eq!(
        spans(&grown),
        ((5, 6), (5, 6)),
        "window {other}, refitted while window {win} holds a selection of lines 2-3, must keep \
         its own cursor's unit, lines 5-6; left is its table and buffer lines. The frame is \
         {grown:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W31: an option set with no edit, `nowrap`, changes the rows the next refit gives the range.
/// In process alone, as the module doc says.
#[test]
fn a_set_option_measures_the_range_again() {
    let _lock = hold_setting();
    let case = start_on(start_panes, &wide_doc(), &WIDE_UNITS);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    feed(core, "3G");
    let wrapped = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} after 3G to name table lines 3-4"),
        |f| f.source_bufnr == buf && spans(f).0 == (3, 4),
    );
    assert_eq!(
        wrapped.rows, 3,
        "premise P13: line 3 wraps into 2 rows at the default width, and the blank line after it \
         takes 1; left is the frame's rows. The frame is {wrapped:?}"
    );
    ex_command(core, "set nowrap");
    feed(core, "l");
    let (_, after) = poll_synced(
        core,
        waiter,
        &format!(
            "window {win}'s cursor on column 1 after l; the last observation is its column and \
             the frame"
        ),
        |c| {
            let snap = c.read_snapshot();
            (
                snap.in_place.get(&win).map(|entry| entry.cursor.col),
                snap.in_place_frames.get(&win).copied(),
            )
        },
        |(col, _)| *col == Some(1),
    );
    assert_eq!(
        after.map(|f| (spans(&f).0, f.rows)),
        Some(((3, 4), 2)),
        "after :set nowrap and l, the frame of lines 3-4 must take 2 rows, one a line; left is \
         its table lines and rows, and 3 means the rows measured before the option stood. The \
         frame is {after:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// W32: a key sends one `wolf_refit`, `j` across a unit's end in Normal mode, and `v`, `j` and
/// `d` each in turn. In process alone, as the module doc says.
#[test]
fn a_key_sends_one_refit() {
    let _lock = hold_setting();
    let case = start_on(start_panes, FRAMES_DOC, &FRAMES_UNITS);
    let (core, waiter, win, buf, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    ex_command(core, HOLD);
    feed(core, "6G");
    wait_lines(core, waiter, (win, buf), "6G", (3, 6));
    count_notifications(core);
    feed(core, "j");
    wait_lines(core, waiter, (win, buf), "6Gj", (7, 10));
    let sent = notification_count(core, "wolf_refit", probe);
    assert_eq!(
        sent, 1,
        "j from line 6 into the unit of lines 7-10 must send one wolf_refit; left is how many \
         Neovim sent, and 2 means a second refit repeated the first"
    );

    feed(core, "10G");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win}'s cursor on line 10 after 10G; the last observation is it"),
        |c| cursor_line(&c.read_snapshot(), win),
        |line| *line == Some(10),
    );
    count_notifications(core);
    feed(core, "v");
    wait_visual(core, waiter, "v", true);
    feed(core, "j");
    let selected = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} after vj to name table lines 7-11"),
        |f| f.source_bufnr == buf && spans(f).0 == (7, 11),
    );
    feed(core, "d");
    poll_synced(
        core,
        waiter,
        &format!(
            "after d, the snapshot out of Visual mode and window {win}'s frame past act {}; the \
             last observation is whether it is in Visual mode and the frame",
            selected.act
        ),
        |c| {
            let snap = c.read_snapshot();
            (
                snap.is_visual_mode(),
                snap.in_place_frames.get(&win).copied(),
            )
        },
        |(visual, frame)| !*visual && frame.is_some_and(|f| f.act > selected.act),
    );
    let sent = notification_count(core, "wolf_refit", probe);
    assert_eq!(
        sent, 3,
        "v, j and d on line 10 must send one wolf_refit each, 3; left is how many Neovim sent"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W33: a slice while a colon line is open ----------------------------------------------------

/// The line of [`slice_doc`] that holds `code 100`, whose row W33's view covers.
const CODE_100_LINE: u32 = 103;

/// W33: with the cursor on the code block's second line and `:code 100` typed, a view whose
/// viewport covers the row of the line holding `code 100` gives a frame of the block whose anchor
/// moved, with the act of the frame before the `:`; after `<Esc>` the cursor stands where the
/// line opened (specs/page-search.md#a-colon-line). In process alone, as the module doc
/// says.
#[test]
fn a_slice_while_a_colon_line_is_open_keeps_the_act_and_the_cursor_goes_back() {
    let _lock = hold_setting();
    let (case, _, rows) = start_slice(start_panes);
    let (core, waiter, win, buf, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    feed(core, "4G");
    let matched = format!("getline({CODE_100_LINE})");
    let opened = probe_values(core, &["line('.')", "col('.')", matched.as_str()], probe);
    assert_eq!(
        opened,
        ["4", "1", "code 100"],
        "premise: 4G puts the cursor on the code block's second line, column 1, and line \
         {CODE_100_LINE} holds the code 100 the view covers; left is line('.'), col('.') and that \
         line"
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let before = frame_in(core, win)
        .unwrap_or_else(|| panic!("window {win}'s frame must stand after the settle"));
    assert_eq!(
        (spans(&before).0, before.anchor),
        (BLOCK, 0),
        "premise: with the cursor on line 4 the frame names the code block, pinned; it is \
         {before:?}"
    );

    feed(core, ":code 100");
    poll_synced(
        core,
        waiter,
        "premise: the command line to be open and read :code 100; the last observation is \
         whether it is open, its first character and its text",
        |c| {
            let snap = c.read_snapshot();
            (
                snap.cmdline.active,
                snap.cmdline.firstc.clone(),
                snap.cmdline.text(),
            )
        },
        |(active, firstc, text)| *active && firstc == ":" && text == "code 100",
    );
    let row = f64::from(CODE_100_LINE - before.first_line);
    send_view(core, win, &before, row - 5.0, viewport(rows));
    let sliced = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to leave anchor 0 after a view over range row {row}"),
        |f| f.source_bufnr == buf && f.anchor != before.anchor,
    );
    assert_eq!(
        (spans(&sliced).0, sliced.act),
        (BLOCK, before.act),
        "a view over range row {row} while :code 100 is open must give a frame of the code block \
         with the act of the frame before the :, {}, since the slice's cursor move counts no \
         act; left is its table lines and act. The frame is {sliced:?}",
        before.act
    );

    feed(core, "<Esc>");
    let back = probe_values(core, &["line('.')", "col('.')"], probe);
    assert_eq!(
        back,
        ["4", "1"],
        "once <Esc> closes the line, the cursor must stand where the line opened, line 4, \
         column 1, though the slice moved it; left is line('.') and col('.')"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W34: the window's edge rows ----------------------------------------------------------------

/// W34: on a range of one-row lines, which Neovim marks with no `<<<` or `@@@`, a view whose
/// covered rows end at the window's last row, while rows of the range lie below it, and one that
/// covers the window's first row, while rows of the range lie above it, each call no slice
/// helper. In process alone, as the module doc says.
#[test]
fn a_view_reaching_the_windows_unmarked_edge_rows_asks_no_slice() {
    let _lock = hold_setting();
    let (case, frame, rows) = start_slice(start_panes);
    let (core, waiter, win, buf) = (&case.core, &case.waiter, case.win, case.buf);
    let height = viewport(rows);
    let calls = || {
        let read = probe_values(core, &[SLICE_CALLS], &case.probe);
        read.first().cloned().unwrap_or_default()
    };

    ex_command(core, SLICES);
    let top = rows as f64 - height;
    send_view(core, win, &frame, top, height);
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let bottom = calls();
    assert_eq!(
        bottom,
        "",
        "with the code block pinned at anchor 0 and rows of it below the {rows}-row window, a \
         view at top {top}, {height} rows tall, whose covered rows end at the window's last row, \
         {}, must call no slice helper, since the window draws that row; left is each call's \
         arguments, joined by `,`, the calls by a space",
        rows - 1
    );

    send_view(core, win, &frame, 50.0, height);
    let anchor = 50 - OVERSCAN_ROWS / 2;
    let sliced = wait_frame(
        core,
        waiter,
        win,
        &format!("of buffer {buf} to have anchor {anchor} after a view at top 50"),
        |f| f.source_bufnr == buf && i64::from(f.anchor) == i64::from(anchor),
    );
    ex_command(core, SLICES);
    send_view(core, win, &sliced, f64::from(anchor), height);
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let top_row = calls();
    assert_eq!(
        top_row, "",
        "with the code block's window at anchor {anchor} and rows of it above, a view at top \
         {anchor}, {height} rows tall, whose covered rows start at the window's first row, must \
         call no slice helper, since the window draws that row; left is each call's arguments, \
         joined by `,`, the calls by a space. The frame before the view was {sliced:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- W35: a colon line shown whole --------------------------------------------------------------

/// How many paragraphs [`far_doc`] writes.
const FAR_PARAGRAPHS: u32 = 30;

/// The paragraph of [`far_doc`] whose line alone holds `zeta`, far below the default window's rows.
const FAR_ZETA: u32 = 25;

/// A heading, then [`FAR_PARAGRAPHS`] one-line paragraphs, `para 1` on, each but the last with a
/// blank line after it, so paragraph `k` is line `2k + 1`; paragraph [`FAR_ZETA`] reads
/// `para 25 zeta`. No line wraps at the default width.
fn far_doc() -> String {
    let paragraphs: Vec<String> = (1..=FAR_PARAGRAPHS)
        .map(|k| {
            if k == FAR_ZETA {
                format!("para {k} zeta")
            } else {
                format!("para {k}")
            }
        })
        .collect();
    format!("# Far\n\n{}\n", paragraphs.join("\n\n"))
}

/// The unit table of [`far_doc`]: `1-2`, then `(2k + 1)-(2k + 2)` for each paragraph but the
/// last, and the last paragraph's line alone.
fn far_units() -> Vec<(u32, u32)> {
    let mut units = vec![(1, 2)];
    for k in 1..=FAR_PARAGRAPHS {
        let first = 2 * k + 1;
        units.push((first, if k < FAR_PARAGRAPHS { first + 1 } else { first }));
    }
    units
}

/// W35: on [`far_doc`] with the cursor on line 5, for each of `:%s/zeta/X` with `'incsearch'` on
/// and `'inccommand'` `nosplit`, the same with `'inccommand'` empty, and `:g/zeta/` with
/// `'inccommand'` `nosplit`, each of which Neovim previews or follows with the view on line 51,
/// past the active range `5-6`, the first published snapshot whose window rows hold line 51 as
/// the line draws it says the window is shown whole, and no snapshot from the line's first key
/// to it breaks the row check (premise P15 of `edit_in_place_incsearch.rs`); each line's `<Esc>`
/// lands with a `land.seq` one above. Every published snapshot passes the row check
/// (specs/page-search.md#a-colon-line). Through a server with a [`Recorder`], as the module doc
/// says.
#[test]
fn a_colon_line_turns_before_a_slot_row_leaves_its_range_through_server() {
    let _lock = hold_setting();
    let text = far_doc();
    let Recorded {
        served,
        mut recorder,
        win,
        buf,
        ..
    } = start_recorded(&text, &far_units());
    let (client, waiter) = (&served.client, &served.waiter);
    let start = recorder.mark();
    ex_command(client, "call cursor(5, 1)");
    recorder.wait(
        waiter,
        start,
        "premise: a published frame naming the unit of lines 5-6, not whole, with the cursor on \
         line 5",
        |r| {
            r.frame(win)
                .is_some_and(|f| (f.table_first, f.table_last) == (5, 6) && !f.whole)
        },
    );

    let steps = [
        (
            "set incsearch inccommand=nosplit",
            ":%s/zeta/X",
            "para 25 X",
        ),
        ("set incsearch inccommand=", ":%s/zeta/X", "para 25 zeta"),
        (
            "set incsearch inccommand=nosplit",
            ":g/zeta/",
            "para 25 zeta",
        ),
    ];
    for (setup, keys, drawn) in steps {
        ex_command(client, setup);
        let from = recorder.mark();
        feed(client, keys);
        let at = recorder.wait(
            waiter,
            from,
            &format!(
                "a published snapshot after :{setup} and {keys} whose window {win} rows hold \
                 {drawn:?}"
            ),
            |r| {
                r.view(win)
                    .is_some_and(|v| v.rows.iter().any(|row| row == drawn))
            },
        );
        let misses = row_misses(&recorder.records[from..=at], win, buf, &text);
        assert!(
            misses.is_empty(),
            "after :{setup}, from the first key of {keys} to the first published snapshot whose \
             rows hold {drawn:?}, row k of window {win}'s grid must hold line first_line + anchor \
             + k of each frame not shown whole; the rows that do not: {misses:?}"
        );
        let frame = recorder.records[at].frame(win).copied();
        assert!(
            frame.is_some_and(|f| f.whole),
            "after :{setup}, the first published snapshot whose window {win} rows hold {drawn:?}, \
             line 51 as {keys} draws it, must hold a frame that says the window is shown whole; \
             its frame is {frame:?}"
        );

        let seq = frame.map_or(0, |f| f.land.seq);
        let from = recorder.mark();
        feed(client, "<Esc>");
        recorder.wait(
            waiter,
            from,
            &format!(
                "a published frame not whole with the land.seq {} after :{setup} and {keys}<Esc>",
                seq + 1
            ),
            |r| {
                r.frame(win)
                    .is_some_and(|f| !f.whole && f.land.seq == seq + 1)
            },
        );
    }

    recorder.pump();
    let misses = row_misses(&recorder.records[start..], win, buf, &text);
    assert!(
        misses.is_empty(),
        "in every published snapshot from the cursor's move to line 5 on, row k of window {win}'s \
         grid must hold line first_line + anchor + k of each frame not shown whole; the rows that \
         do not: {misses:?}"
    );
    recorder.assert_no_stale_frame();
    served.end();
}

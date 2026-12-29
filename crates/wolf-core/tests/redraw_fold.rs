//! Headless coverage for `RedrawFold`'s `wolf_windows`, `wolf_scroll_rows`,
//! `wolf_markdown_cursor` and `wolf_refit` arms: decoded [`Event::Windows`] and
//! [`Event::ScrollRows`] reports, [`Event::MarkdownCursor`] notifications and [`Event::Refit`]
//! frames go in, and each case reads the fold's state and the [`FoldOutcome`] the event returned.
//!
//! No Neovim runs and nothing is published: the fold is pure, so the state it holds and the
//! outcome it returns are everything a report does. Window handles, buffer numbers and paths are
//! the cases' own, and no path is read from the filesystem, since decoding has already
//! canonicalized every path a report carries. Effects and navigation steps are compared as sets,
//! never in the order a map yields them.

use std::collections::HashMap;
use std::path::PathBuf;

use wolf_core::redraw::{
    Effect, Event, Facet, FoldOutcome, NavStep, RedrawFold, WindowReport, WindowShows,
};
use wolf_core::render::{InPlaceFrame, InPlaceInfo, MarkdownCursor, PreviewInfo, WinBuffer};
use wolf_core::{NavTarget, PageLand, ScrollRows, SharedSnapshot, TerminalId};

/// The outer grid's width the fold's snapshot is created at.
const COLS: usize = 80;
/// The outer grid's height.
const ROWS: usize = 24;

/// A window showing a named buffer.
const WIN_A: i64 = 1000;
/// A window showing an unnamed buffer.
const WIN_B: i64 = 1001;
/// A window showing a preview of a named source.
const WIN_C: i64 = 1002;
/// The drawer window, showing a terminal session's placeholder.
const WIN_D: i64 = 1003;
/// A window showing a preview whose source names no document.
const WIN_E: i64 = 1004;
/// A pane window, not the drawer, showing a terminal session's placeholder.
const WIN_F: i64 = 1005;

/// The named buffer [`WIN_A`] shows.
const BUF_A: i64 = 3;
/// The unnamed buffer [`WIN_B`] shows.
const BUF_B: i64 = 4;
/// The Markdown source [`WIN_C`] previews.
const SOURCE_C: i64 = 5;
/// The scratch buffer [`WIN_C`] shows.
const SCRATCH_C: i64 = 10;
/// The placeholder buffer [`WIN_D`] shows.
const BUF_D: i64 = 6;
/// The placeholder buffer [`WIN_F`] shows.
const BUF_F: i64 = 7;

/// The session the drawer shows.
const TERMINAL_D: TerminalId = TerminalId(11);
/// The session the pane [`WIN_F`] shows, which is no drawer's.
const TERMINAL_F: TerminalId = TerminalId(12);

/// A fold over a fresh `COLS * ROWS` snapshot.
fn fold() -> RedrawFold {
    RedrawFold::new(&SharedSnapshot::new(COLS, ROWS))
}

/// The path [`WIN_A`]'s buffer is named.
fn path_a() -> PathBuf {
    PathBuf::from("/w/alpha.txt")
}

/// The path of the source [`WIN_C`] previews.
fn source_c() -> PathBuf {
    PathBuf::from("/w/bravo.md")
}

/// What [`WIN_A`] shows: [`BUF_A`], named [`path_a`].
fn buffer_a() -> WinBuffer {
    WinBuffer {
        bufnr: BUF_A,
        path: Some(path_a()),
        is_drawer: false,
        terminal: None,
    }
}

/// What [`WIN_B`] shows: [`BUF_B`], unnamed.
fn buffer_b() -> WinBuffer {
    WinBuffer {
        bufnr: BUF_B,
        path: None,
        is_drawer: false,
        terminal: None,
    }
}

/// What [`WIN_C`] shows: a preview of [`SOURCE_C`], whose source is full width while the
/// preview window's own flag is not.
fn preview_c() -> PreviewInfo {
    PreviewInfo {
        source_bufnr: SOURCE_C,
        source_path: source_c(),
        source_full_width: true,
        scratch_bufnr: SCRATCH_C,
    }
}

/// What the drawer [`WIN_D`] shows: [`TERMINAL_D`]'s placeholder.
fn buffer_d() -> WinBuffer {
    WinBuffer {
        bufnr: BUF_D,
        path: None,
        is_drawer: true,
        terminal: Some(TERMINAL_D),
    }
}

/// One window of a report, its filetype empty and the window not listed in place.
fn window(win: i64, full_width: bool, shows: WindowShows) -> WindowReport {
    WindowReport {
        win,
        full_width,
        shows,
        filetype: String::new(),
        in_place: None,
    }
}

/// A report of a named buffer window A, an unnamed one B, a preview C of a named source and the
/// drawer D showing a terminal, with full-width flags that differ from window to window.
fn four_windows() -> Vec<WindowReport> {
    vec![
        window(WIN_A, true, WindowShows::Buffer(buffer_a())),
        window(WIN_B, false, WindowShows::Buffer(buffer_b())),
        window(WIN_C, false, WindowShows::Preview(preview_c())),
        window(WIN_D, true, WindowShows::Buffer(buffer_d())),
    ]
}

/// The `Nav` steps among `outcome`'s effects, panicking unless there is exactly one `Nav`.
fn nav_steps(outcome: &FoldOutcome) -> Vec<NavStep> {
    let navs: Vec<&Vec<NavStep>> = outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Nav(steps) => Some(steps),
            _ => None,
        })
        .collect();
    assert_eq!(
        navs.len(),
        1,
        "a report that changes the windows must name exactly one Nav effect; left is how many \
         the outcome's effects {:?} hold",
        outcome.effects
    );
    navs[0].clone()
}

/// One report fills `buffers`, `win_buffers`, `previews` and `full_width` together, each with
/// the windows its contract gives it.
#[test]
fn a_windows_report_fills_the_four_maps_together() {
    let mut fold = fold();

    let outcome = fold.apply(Event::Windows(four_windows()));

    let state = fold.state();
    assert_eq!(
        state.buffers,
        HashMap::from([(WIN_A, path_a())]),
        "buffers must hold the named buffer window {WIN_A} alone: the unnamed {WIN_B}, the \
         drawer {WIN_D} and the preview {WIN_C} name no buffer path"
    );
    assert_eq!(
        state.win_buffers,
        HashMap::from([
            (WIN_A, buffer_a()),
            (WIN_B, buffer_b()),
            (WIN_D, buffer_d())
        ]),
        "win_buffers must hold every window showing a buffer, {WIN_A}, {WIN_B} and {WIN_D}, as \
         reported, and not the preview {WIN_C}"
    );
    assert_eq!(
        state.previews,
        HashMap::from([(WIN_C, preview_c())]),
        "previews must hold the preview window {WIN_C} alone, as reported"
    );
    assert_eq!(
        state.full_width,
        HashMap::from([(WIN_A, true), (WIN_B, false), (WIN_C, false), (WIN_D, true)]),
        "full_width must hold every reported window with the window's own flag: left is the \
         state's map, right the report's flags. The preview {WIN_C}'s own flag is false and \
         its source's true"
    );
    assert_eq!(
        (outcome.facet, outcome.wake),
        (Some(Facet::Windows), true),
        "a report that changes the windows must name the Windows facet and wake; the outcome is \
         {outcome:?}"
    );
}

/// A window the next report leaves out leaves `previews` and `full_width` along with the buffer
/// maps, which keep the windows still reported.
#[test]
fn a_window_the_report_leaves_out_leaves_previews_and_full_width() {
    let mut fold = fold();
    fold.apply(Event::Windows(four_windows()));
    assert!(
        fold.state().previews.contains_key(&WIN_C) && fold.state().full_width.contains_key(&WIN_C),
        "premise: the first report puts the preview {WIN_C} in previews and full_width; they \
         hold {:?} and {:?}",
        fold.state().previews,
        fold.state().full_width
    );

    let without_c: Vec<WindowReport> = four_windows()
        .into_iter()
        .filter(|window| window.win != WIN_C)
        .collect();
    fold.apply(Event::Windows(without_c));

    let state = fold.state();
    assert!(
        !state.previews.contains_key(&WIN_C),
        "the closed preview {WIN_C} must leave previews when a report leaves it out; previews \
         hold {:?}",
        state.previews
    );
    assert!(
        !state.full_width.contains_key(&WIN_C),
        "the closed preview {WIN_C} must leave full_width when a report leaves it out; \
         full_width holds {:?}",
        state.full_width
    );
    assert_eq!(
        state.win_buffers,
        HashMap::from([
            (WIN_A, buffer_a()),
            (WIN_B, buffer_b()),
            (WIN_D, buffer_d())
        ]),
        "win_buffers must still hold the windows both reports name"
    );
    assert_eq!(
        state.buffers,
        HashMap::from([(WIN_A, path_a())]),
        "buffers must still hold the named window both reports name"
    );
}

/// Every report is counted, changed or not, and a report that repeats the state does nothing
/// else: no facet, no other effect and no wake.
#[test]
fn a_repeated_windows_report_is_only_counted() {
    let report = vec![
        window(WIN_A, true, WindowShows::Buffer(buffer_a())),
        window(WIN_B, false, WindowShows::Buffer(buffer_b())),
        window(WIN_C, false, WindowShows::Preview(preview_c())),
    ];
    let mut fold = fold();
    let first = fold.apply(Event::Windows(report.clone()));
    assert_eq!(
        first.facet,
        Some(Facet::Windows),
        "premise: the first report changes the empty state, so it names the Windows facet; the \
         outcome is {first:?}"
    );
    assert!(
        first.effects.contains(&Effect::WindowsReported),
        "a report that changes the windows must be counted too; its effects are {:?}",
        first.effects
    );

    let second = fold.apply(Event::Windows(report));

    assert_eq!(
        second,
        FoldOutcome {
            effects: vec![Effect::WindowsReported],
            ..FoldOutcome::default()
        },
        "a report equal to the state must name no facet and no wake, and no effect but the \
         count of it; left is the second report's outcome"
    );
}

/// A report that changes the windows observes each document window's target and prunes the
/// history of a window showing a terminal.
#[test]
fn a_windows_report_observes_documents_and_prunes_terminals() {
    let mut fold = fold();

    let outcome = fold.apply(Event::Windows(four_windows()));

    let steps = nav_steps(&outcome);
    let expected = [
        NavStep::Observe {
            win: WIN_A,
            target: NavTarget::Edit { path: path_a() },
        },
        NavStep::Observe {
            win: WIN_B,
            target: NavTarget::Untitled { bufnr: BUF_B },
        },
        NavStep::Observe {
            win: WIN_C,
            target: NavTarget::Preview { source: source_c() },
        },
        NavStep::Prune { win: WIN_D },
    ];
    let missing: Vec<&NavStep> = expected.iter().filter(|s| !steps.contains(s)).collect();
    assert!(
        missing.is_empty() && steps.len() == expected.len(),
        "the steps must be exactly an Edit observe of {WIN_A}, an Untitled observe of {WIN_B}, a \
         Preview observe of {WIN_C} and a prune of the terminal's {WIN_D}, in any order; \
         missing {missing:?} from the {} steps {steps:?}",
        steps.len()
    );
}

/// A preview window whose source names no document enters neither `previews` nor `win_buffers`,
/// and is still in `full_width`.
#[test]
fn a_preview_with_no_source_enters_neither_map() {
    let nameless = PreviewInfo {
        source_bufnr: SOURCE_C,
        source_path: PathBuf::new(),
        source_full_width: false,
        scratch_bufnr: SCRATCH_C,
    };
    let mut fold = fold();

    fold.apply(Event::Windows(vec![
        window(WIN_A, false, WindowShows::Buffer(buffer_a())),
        window(WIN_E, true, WindowShows::Preview(nameless)),
    ]));

    let state = fold.state();
    assert!(
        !state.previews.contains_key(&WIN_E),
        "a preview {WIN_E} with an empty source must stay out of previews; previews hold {:?}",
        state.previews
    );
    assert!(
        !state.win_buffers.contains_key(&WIN_E),
        "a preview {WIN_E} with an empty source must stay out of win_buffers; they hold {:?}",
        state.win_buffers
    );
    assert_eq!(
        state.full_width.get(&WIN_E),
        Some(&true),
        "full_width must hold every reported window, the preview {WIN_E} with an empty source \
         among them, with its flag; it holds {:?}",
        state.full_width
    );
}

/// The drawer's terminal is noted on every report that shows it, changed or not, and a pane's
/// terminal is not.
#[test]
fn a_drawer_showing_a_terminal_is_noted_on_every_report() {
    let pane_terminal = WinBuffer {
        bufnr: BUF_F,
        path: None,
        is_drawer: false,
        terminal: Some(TERMINAL_F),
    };
    let report = vec![
        window(WIN_A, false, WindowShows::Buffer(buffer_a())),
        window(WIN_D, true, WindowShows::Buffer(buffer_d())),
        window(WIN_F, true, WindowShows::Buffer(pane_terminal)),
    ];
    let mut fold = fold();

    let outcomes = [
        fold.apply(Event::Windows(report.clone())),
        fold.apply(Event::Windows(report)),
    ];

    for (which, outcome) in ["first", "second, unchanged,"].iter().zip(&outcomes) {
        assert!(
            outcome.effects.contains(&Effect::NoteDrawer(TERMINAL_D)),
            "the {which} report shows the drawer {WIN_D} with {TERMINAL_D:?}, so its effects \
             must note that drawer; they are {:?}",
            outcome.effects
        );
        assert!(
            !outcome.effects.contains(&Effect::NoteDrawer(TERMINAL_F)),
            "{TERMINAL_F:?} shows in the pane {WIN_F}, not the drawer, so the {which} report's \
             effects must not note it as the drawer's; they are {:?}",
            outcome.effects
        );
    }
}

/// SF1. A `wolf_scroll_rows` report replaces `scroll_rows` whole and names its facet and a wake,
/// and a report equal to the state names neither, so a repeated report publishes nothing.
#[test]
fn a_scroll_rows_report_publishes_only_a_change() {
    let rows = |total, above, height| ScrollRows {
        total,
        above,
        height,
    };
    let report = HashMap::from([(WIN_A, rows(180, 41, 24)), (WIN_B, rows(2, 0, 11))]);
    let mut fold = fold();

    let first = fold.apply(Event::ScrollRows(report.clone()));
    assert_eq!(
        (first.facet, first.wake),
        (Some(Facet::ScrollRows), true),
        "a report that changes the empty scroll_rows must name the ScrollRows facet and wake, or \
         no front-end learns the rows; the outcome is {first:?}"
    );
    assert_eq!(
        fold.state().scroll_rows,
        report,
        "scroll_rows must hold the report's two windows as reported: left is the state's map, \
         right the report"
    );

    let second = fold.apply(Event::ScrollRows(report.clone()));
    assert_eq!(
        second,
        FoldOutcome::default(),
        "a report equal to the state must name no facet and no wake, so that it publishes \
         nothing; left is the repeated report's outcome"
    );

    let moved = HashMap::from([(WIN_A, rows(180, 42, 24))]);
    let third = fold.apply(Event::ScrollRows(moved.clone()));
    assert_eq!(
        (third.facet, third.wake, &fold.state().scroll_rows),
        (Some(Facet::ScrollRows), true, &moved),
        "a report with {WIN_A}'s rows above moved by one and {WIN_B} closed must name the facet \
         and wake again and replace the map whole, {WIN_B} gone; left is the outcome's facet and \
         wake and the state's map, right the expected"
    );
}

/// A window listed in place on a named Markdown buffer.
const WIN_G: i64 = 1006;
/// A second window listed in place.
const WIN_H: i64 = 1007;
/// A window listed in place on an unnamed Markdown buffer.
const WIN_J: i64 = 1008;
/// A window listed in place on a terminal session's placeholder whose filetype is Markdown.
const WIN_K: i64 = 1009;
/// A window not listed in place, on a named Markdown buffer.
const WIN_L: i64 = 1010;
/// A preview window listed in place.
const WIN_M: i64 = 1011;
/// A window listed in place on a named Markdown buffer, beside the look-alikes of
/// [`only_a_named_markdown_buffer_window_listed_in_place_gets_an_entry`].
const WIN_N: i64 = 1012;

/// The Markdown buffer the in-place cases' windows show.
const BUF_MD: i64 = 8;
/// Another Markdown buffer, which no window of the cursor cases shows.
const BUF_OTHER: i64 = 9;

/// The path [`BUF_MD`] is named.
fn path_md() -> PathBuf {
    PathBuf::from("/w/charlie.md")
}

/// A cursor at 1-based `line` and 0-based character column `col`.
fn at(line: u32, col: u32) -> MarkdownCursor {
    MarkdownCursor { line, col }
}

/// A buffer window `win` showing `bufnr`, named `path`, as a report gives it with `filetype` and,
/// when listed in place, the window's cursor `in_place`.
fn shown(
    win: i64,
    bufnr: i64,
    path: Option<PathBuf>,
    filetype: &str,
    in_place: Option<MarkdownCursor>,
) -> WindowReport {
    WindowReport {
        win,
        full_width: false,
        shows: WindowShows::Buffer(WinBuffer {
            bufnr,
            path,
            is_drawer: false,
            terminal: None,
        }),
        filetype: filetype.to_owned(),
        in_place,
    }
}

/// The cursor of window `win`'s in-place entry in `fold`'s state.
fn entry_cursor(fold: &RedrawFold, win: i64) -> Option<MarkdownCursor> {
    fold.state().in_place.get(&win).map(|entry| entry.cursor)
}

/// A fold that took a report of [`WIN_G`] and [`WIN_H`], both listed in place on [`BUF_MD`] at
/// line 1, and of [`WIN_L`], not listed, on it too.
fn two_in_place_on_one_buffer() -> RedrawFold {
    let mut fold = fold();
    fold.apply(Event::Windows(vec![
        shown(WIN_G, BUF_MD, Some(path_md()), "markdown", Some(at(1, 0))),
        shown(WIN_H, BUF_MD, Some(path_md()), "markdown", Some(at(1, 0))),
        shown(WIN_L, BUF_MD, Some(path_md()), "markdown", None),
    ]));
    let cursors = (entry_cursor(&fold, WIN_G), entry_cursor(&fold, WIN_H));
    assert_eq!(
        cursors,
        (Some(at(1, 0)), Some(at(1, 0))),
        "premise: the report gives {WIN_G} and {WIN_H} entries at the cursor it reports; left is \
         their entries' cursors"
    );
    fold
}

/// F1: a window listed in place on a named Markdown buffer gets an entry from its report, and
/// stays an editor window in both buffer maps and out of `previews`.
#[test]
fn an_in_place_markdown_window_gets_an_entry_and_stays_an_editor_window() {
    let mut report = shown(WIN_G, BUF_MD, Some(path_md()), "markdown", Some(at(3, 2)));
    report.full_width = true;
    let mut fold = fold();

    let outcome = fold.apply(Event::Windows(vec![report]));

    let state = fold.state();
    assert_eq!(
        state.in_place,
        HashMap::from([(
            WIN_G,
            InPlaceInfo {
                source_bufnr: BUF_MD,
                source_path: path_md(),
                source_full_width: true,
                cursor: at(3, 2),
            }
        )]),
        "in_place must hold {WIN_G} alone, with its buffer, the buffer's path and full-width \
         flag, and the cursor its report gives; left is the state's map"
    );
    let placed = (
        state.win_buffers.contains_key(&WIN_G),
        state.buffers.contains_key(&WIN_G),
        state.previews.contains_key(&WIN_G),
    );
    assert_eq!(
        placed,
        (true, true, false),
        "the in-place window {WIN_G} must be in win_buffers and buffers and not in previews; left \
         is whether it is in each"
    );
    assert_eq!(
        (outcome.facet, outcome.wake),
        (Some(Facet::Windows), true),
        "a report that gives a window an entry must name the Windows facet and wake; the outcome \
         is {outcome:?}"
    );
}

/// F2: of one report's windows, only the one listed in place on a named Markdown buffer that is
/// no terminal's placeholder gets an entry.
#[test]
fn only_a_named_markdown_buffer_window_listed_in_place_gets_an_entry() {
    let listed = Some(at(1, 0));
    let mut terminal = shown(
        WIN_K,
        21,
        Some(PathBuf::from("/w/k.md")),
        "markdown",
        listed,
    );
    if let WindowShows::Buffer(buffer) = &mut terminal.shows {
        buffer.terminal = Some(TERMINAL_F);
    }
    let mut preview = window(WIN_M, false, WindowShows::Preview(preview_c()));
    preview.filetype = "markdown".to_owned();
    preview.in_place = listed;
    let mut fold = fold();

    fold.apply(Event::Windows(vec![
        shown(WIN_H, 20, Some(PathBuf::from("/w/h.txt")), "text", listed),
        shown(WIN_J, 22, None, "markdown", listed),
        terminal,
        shown(WIN_L, 23, Some(PathBuf::from("/w/l.md")), "markdown", None),
        preview,
        shown(WIN_N, BUF_MD, Some(path_md()), "markdown", listed),
    ]));

    let mut keys: Vec<i64> = fold.state().in_place.keys().copied().collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [WIN_N],
        "only {WIN_N} may get an entry: {WIN_H} is text, {WIN_J}'s buffer has no name, {WIN_K} \
         shows a terminal, {WIN_L} is not listed and {WIN_M} is a preview; left is in_place's \
         keys"
    );
}

/// F3: a cursor moves the entry of the window it was read from alone, and only when that
/// window's entry shows the cursor's buffer; `markdown_cursors` takes every cursor as before.
#[test]
fn a_cursor_moves_only_the_entry_of_the_window_it_was_read_from() {
    let mut fold = two_in_place_on_one_buffer();

    let outcome = fold.apply(Event::MarkdownCursor {
        bufnr: BUF_MD,
        cursor: at(4, 1),
        win: Some(WIN_H),
    });
    let seen = (
        entry_cursor(&fold, WIN_G),
        entry_cursor(&fold, WIN_H),
        fold.state().markdown_cursors.get(&BUF_MD).copied(),
    );
    assert_eq!(
        seen,
        (Some(at(1, 0)), Some(at(4, 1)), Some(at(4, 1))),
        "a cursor read from {WIN_H} must move {WIN_H}'s entry and markdown_cursors[{BUF_MD}] and \
         leave {WIN_G}'s entry at line 1; left is {WIN_G}'s, {WIN_H}'s and markdown_cursors'"
    );
    assert_eq!(
        (outcome.facet, outcome.wake),
        (Some(Facet::MarkdownCursors), true),
        "a cursor that moves an entry must name the MarkdownCursors facet and wake; the outcome \
         is {outcome:?}"
    );

    fold.apply(Event::MarkdownCursor {
        bufnr: BUF_MD,
        cursor: at(5, 2),
        win: Some(WIN_L),
    });
    let seen = (
        entry_cursor(&fold, WIN_G),
        entry_cursor(&fold, WIN_H),
        fold.state().markdown_cursors.get(&BUF_MD).copied(),
    );
    assert_eq!(
        seen,
        (Some(at(1, 0)), Some(at(4, 1)), Some(at(5, 2))),
        "a cursor read from {WIN_L}, which is not in place, must move markdown_cursors[{BUF_MD}] \
         alone; left is {WIN_G}'s, {WIN_H}'s and markdown_cursors'"
    );

    fold.apply(Event::MarkdownCursor {
        bufnr: BUF_OTHER,
        cursor: at(6, 3),
        win: Some(WIN_G),
    });
    assert_eq!(
        entry_cursor(&fold, WIN_G),
        Some(at(1, 0)),
        "a cursor of buffer {BUF_OTHER}, which {WIN_G}'s entry does not show, must leave that \
         entry where it was; left is its cursor"
    );
}

/// F4: a cursor that moves an entry and repeats the cursor `markdown_cursors` holds for its
/// buffer still publishes.
#[test]
fn a_cursor_that_moves_only_an_entry_still_publishes() {
    let mut fold = two_in_place_on_one_buffer();
    fold.apply(Event::MarkdownCursor {
        bufnr: BUF_MD,
        cursor: at(4, 1),
        win: Some(WIN_H),
    });
    assert_eq!(
        fold.state().markdown_cursors.get(&BUF_MD),
        Some(&at(4, 1)),
        "premise: {WIN_H}'s cursor sets markdown_cursors[{BUF_MD}]"
    );

    let outcome = fold.apply(Event::MarkdownCursor {
        bufnr: BUF_MD,
        cursor: at(4, 1),
        win: Some(WIN_G),
    });

    assert_eq!(
        entry_cursor(&fold, WIN_G),
        Some(at(4, 1)),
        "premise: {WIN_G}'s cursor moves its own entry"
    );
    assert_eq!(
        (outcome.facet, outcome.wake),
        (Some(Facet::MarkdownCursors), true),
        "a cursor that moves {WIN_G}'s entry but repeats markdown_cursors[{BUF_MD}] must still \
         name the MarkdownCursors facet and wake; the outcome is {outcome:?}"
    );
}

/// The path [`BUF_OTHER`] is named.
fn path_other() -> PathBuf {
    PathBuf::from("/w/delta.md")
}

/// A frame of buffer `bufnr` whose fields are told apart by their values.
fn frame_of(bufnr: i64) -> InPlaceFrame {
    InPlaceFrame {
        source_bufnr: bufnr,
        tick: 41,
        table_first: 3,
        table_last: 6,
        first_line: 4,
        last_line: 7,
        rows: 5,
        anchor: 0,
        top_line: 4,
        skipcol: 0,
        cut: false,
        act: 0,
        body_version: 0,
        scroll: Default::default(),
        click: Default::default(),
        whole: false,
        land: PageLand::default(),
        search: false,
        search_row: None,
    }
}

/// A fold that took a report of [`WIN_G`] listed in place on [`BUF_MD`].
fn g_in_place() -> RedrawFold {
    let mut fold = fold();
    fold.apply(Event::Windows(vec![shown(
        WIN_G,
        BUF_MD,
        Some(path_md()),
        "markdown",
        Some(at(1, 0)),
    )]));
    assert!(
        fold.state().in_place.contains_key(&WIN_G),
        "premise: the report gives {WIN_G} an in-place entry"
    );
    fold
}

/// F5: a refit for a window in place on the buffer it names enters the fold's state, and asks
/// for no publish, effect or wake, since a frame goes out with the redraw state at a flush.
#[test]
fn a_refit_for_a_window_in_place_on_its_buffer_enters_the_state_unpublished() {
    let mut fold = g_in_place();

    let outcome = fold.apply(Event::Refit {
        win: WIN_G,
        frame: frame_of(BUF_MD),
    });

    assert_eq!(
        fold.state().in_place_frames,
        HashMap::from([(WIN_G, frame_of(BUF_MD))]),
        "a refit for {WIN_G}, in place on buffer {BUF_MD}, must enter in_place_frames as sent; \
         left is the state's map"
    );
    assert_eq!(
        outcome,
        FoldOutcome::default(),
        "a refit must name no flush, facet, effect or wake: its frame is published at the next \
         flush; left is the outcome"
    );
}

/// F6: a refit for a window with no in-place entry, and one naming a buffer other than its
/// entry's, enter nothing.
#[test]
fn a_refit_for_a_window_with_no_entry_or_another_buffer_is_dropped() {
    let mut fold = g_in_place();

    fold.apply(Event::Refit {
        win: WIN_H,
        frame: frame_of(BUF_MD),
    });
    assert_eq!(
        fold.state().in_place_frames,
        HashMap::new(),
        "a refit for {WIN_H}, which has no in-place entry, must enter nothing; left is the \
         state's map"
    );

    fold.apply(Event::Refit {
        win: WIN_G,
        frame: frame_of(BUF_OTHER),
    });
    assert_eq!(
        fold.state().in_place_frames,
        HashMap::new(),
        "a refit for {WIN_G} naming buffer {BUF_OTHER}, while its entry shows {BUF_MD}, must \
         enter nothing; left is the state's map"
    );
}

/// F7: a windows report drops the frame of a window it leaves out or shows on another buffer,
/// and keeps the frame of a window it keeps on its buffer.
#[test]
fn a_windows_report_drops_the_frame_of_an_entry_gone_or_moved() {
    let mut fold = g_in_place();
    fold.apply(Event::Refit {
        win: WIN_G,
        frame: frame_of(BUF_MD),
    });

    let outcome = fold.apply(Event::Windows(vec![
        shown(WIN_G, BUF_MD, Some(path_md()), "markdown", Some(at(2, 0))),
        shown(WIN_L, BUF_OTHER, Some(path_other()), "markdown", None),
    ]));
    assert_eq!(
        outcome.facet,
        Some(Facet::Windows),
        "premise: a report that adds {WIN_L} changes the windows; the outcome is {outcome:?}"
    );
    assert_eq!(
        fold.state().in_place_frames.get(&WIN_G),
        Some(&frame_of(BUF_MD)),
        "a report that keeps {WIN_G} in place on buffer {BUF_MD} must keep its frame; left is \
         its frame"
    );

    fold.apply(Event::Windows(vec![shown(
        WIN_L,
        BUF_OTHER,
        Some(path_other()),
        "markdown",
        None,
    )]));
    assert_eq!(
        fold.state().in_place_frames,
        HashMap::new(),
        "a report that leaves {WIN_G} out must drop its frame; left is the state's map"
    );

    fold.apply(Event::Windows(vec![shown(
        WIN_G,
        BUF_MD,
        Some(path_md()),
        "markdown",
        Some(at(1, 0)),
    )]));
    fold.apply(Event::Refit {
        win: WIN_G,
        frame: frame_of(BUF_MD),
    });
    assert!(
        fold.state().in_place_frames.contains_key(&WIN_G),
        "premise: {WIN_G}, in place on {BUF_MD} again, takes its frame again"
    );
    fold.apply(Event::Windows(vec![shown(
        WIN_G,
        BUF_OTHER,
        Some(path_other()),
        "markdown",
        Some(at(1, 0)),
    )]));
    let entry = fold.state().in_place.get(&WIN_G).map(|e| e.source_bufnr);
    assert_eq!(
        entry,
        Some(BUF_OTHER),
        "premise: the report gives {WIN_G} an entry on {BUF_OTHER}"
    );
    assert_eq!(
        fold.state().in_place_frames,
        HashMap::new(),
        "a report that shows {WIN_G} in place on buffer {BUF_OTHER} must drop its frame of \
         {BUF_MD}; left is the state's map"
    );
}

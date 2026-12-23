//! Headless coverage for `RedrawFold`'s `wolf_windows` and `wolf_scroll_rows` arms: decoded
//! [`Event::Windows`] and [`Event::ScrollRows`] reports go in, and each case reads the fold's
//! state and the [`FoldOutcome`] the report returned.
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
use wolf_core::render::{PreviewInfo, WinBuffer};
use wolf_core::{NavTarget, ScrollRows, SharedSnapshot, TerminalId};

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

/// One window of a report.
fn window(win: i64, full_width: bool, shows: WindowShows) -> WindowReport {
    WindowReport {
        win,
        full_width,
        shows,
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

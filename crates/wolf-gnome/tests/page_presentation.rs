//! Tests for `wolf_gnome::page_presentation`: when the page of an edit pane that edits in place is
//! presented its window's frame, whether its pane counts as focused, the grid its pane takes from
//! the page's answer, and the scripts that tell the page.
//!
//! Pure: no display, no Neovim and no compositor. Whether WebKitGTK shows what the scripts ask,
//! and whether the pane's grid takes the answer, are the questions of
//! `smoke_headless/edit_in_place_frames.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | PP1 | [`a_page_showing_another_body_swaps_the_named_one_in`] | step |
//! | PP2 | [`a_page_showing_the_named_body_takes_only_a_changed_presentation`] | step |
//! | PP3 | [`only_the_active_pane_of_a_focused_tab_is_focused`] | focus |
//! | PP4 | [`a_grid_answer_is_two_whole_counts_of_cells`] | grid |
//! | PP5 | [`the_grid_is_sent_only_an_answer_it_was_not_last_sent`] | grid |
//! | PP6 | [`the_scripts_present_through_the_page_logic`] | script |

use wolf_gnome::layout::PaneId;
use wolf_gnome::page_presentation::{
    grid_size, is_focused, present_js, resize, step, swap_and_present_js, swap_js, GridSize, Step,
    ASK_GRID_JS, DEACTIVATE_JS,
};

/// The version of the body a frame names in the step tests.
const NAMED: u64 = 7;

/// A presentation, as core's `presentation::build` answers one: the tests read it only as text.
const PRESENTATION: &str = r#"{"p":1}"#;

/// Another presentation than [`PRESENTATION`].
const OTHER_PRESENTATION: &str = r#"{"p":2}"#;

/// The pane the focus tests ask about.
const PANE: PaneId = 4;

/// Another pane of the same tab.
const OTHER_PANE: PaneId = 5;

#[test]
fn a_page_showing_another_body_swaps_the_named_one_in() {
    for shown in [None, Some(NAMED - 1), Some(NAMED + 1)] {
        for presented in [None, Some(PRESENTATION), Some(OTHER_PRESENTATION)] {
            assert_eq!(
                step(shown, presented, NAMED, PRESENTATION),
                Step::SwapAndPresent,
                "a page showing body version {shown:?} (None: no body swapped in since its load) \
                 while the frame names version {NAMED} must swap the named body in and present, \
                 whatever it was last presented ({presented:?}). Present means the page draws \
                 the frame's rows over a body whose units may not be the frame's; None means the \
                 page keeps the other body and the old rows"
            );
        }
    }
}

#[test]
fn a_page_showing_the_named_body_takes_only_a_changed_presentation() {
    for presented in [None, Some(OTHER_PRESENTATION)] {
        assert_eq!(
            step(Some(NAMED), presented, NAMED, PRESENTATION),
            Step::Present,
            "a page showing the named body version {NAMED}, last presented {presented:?}, must be \
             presented {PRESENTATION:?} with no swap. SwapAndPresent reloads a body the page \
             already shows on every change; None leaves the old rows, or none, in its slot"
        );
    }
    assert_eq!(
        step(Some(NAMED), Some(PRESENTATION), NAMED, PRESENTATION),
        Step::None,
        "a page showing the named body version {NAMED} and last presented {PRESENTATION:?} \
         must be sent nothing for that same presentation. Present sends the page a script on \
         every wake; SwapAndPresent swaps the body in again on every wake"
    );
}

#[test]
fn only_the_active_pane_of_a_focused_tab_is_focused() {
    for (tab_focused, active, want) in [
        (true, Some(PANE), true),
        (true, Some(OTHER_PANE), false),
        (false, Some(PANE), false),
        (false, Some(OTHER_PANE), false),
    ] {
        assert_eq!(
            is_focused(tab_focused, PANE, active),
            want,
            "pane {PANE} with the tab focused {tab_focused} and the active pane {active:?} must \
             be focused only when the tab is focused and the pane is its active one, the test \
             GNOME's terminal cursor uses. True for a tab not focused means a window that lost \
             the keyboard still draws a filled cursor; true for another active pane means every \
             pane of the tab draws one; false for the active pane of a focused tab means the \
             pane being typed in draws a hollow one"
        );
    }
}

#[test]
fn a_grid_answer_is_two_whole_counts_of_cells() {
    for (answer, cols, rows) in [("[80,30]", 80, 30), ("[1,65535]", 1, 65535)] {
        assert_eq!(
            grid_size(answer),
            Some(GridSize { cols, rows }),
            "the page's answer {answer:?} must give a grid of {cols} columns and {rows} rows. \
             None means the pane keeps the size it had and never takes the page's cells; \
             another size means the answer was misread"
        );
    }
    for answer in [
        "null",
        "[0,30]",
        "[80.5,30]",
        "[65536,30]",
        "[80]",
        "[80,30,1]",
        "x",
    ] {
        assert_eq!(
            grid_size(answer),
            None,
            "the page's answer {answer:?} is not two whole counts of cells from 1 to 65535, so it \
             must give no grid. Some sends Neovim a grid of no cell, a fraction, a count that \
             overflows a u16, or one read from a malformed answer"
        );
    }
}

#[test]
fn the_grid_is_sent_only_an_answer_it_was_not_last_sent() {
    let answer = GridSize { cols: 80, rows: 30 };
    let other = GridSize { cols: 72, rows: 30 };
    assert_eq!(
        resize(None, Some(other)),
        None,
        "with no answer from the page the pane must send no grid, so it keeps the size it had; \
         Some sends a grid the page never answered"
    );
    assert_eq!(
        resize(Some(answer), Some(answer)),
        None,
        "an answer equal to the grid last sent, {answer:?}, must send nothing; Some sends Neovim \
         the same resize on every report"
    );
    for last_sent in [Some(other), None] {
        assert_eq!(
            resize(Some(answer), last_sent),
            Some(answer),
            "an answer of {answer:?} with {last_sent:?} last sent must be sent. None means the \
             pane's grid stays at the size the native cells give, or at the page's earlier \
             answer"
        );
    }
}

#[test]
fn the_scripts_present_through_the_page_logic() {
    assert_eq!(
        present_js(PRESENTATION),
        r#"window.__wolfInPlace && window.__wolfInPlace.present({"p":1});"#,
        "the present script must call the page logic's present with the presentation, unchanged"
    );
    assert_eq!(
        swap_and_present_js("SWAP;", PRESENTATION),
        r#"(function () { var y = window.scrollY; SWAP; var logic = window.__wolfInPlace; if (!logic) { return; } logic.present({"p":1}, y); })();"#,
        "the swap that presents must read the scroll before the swap, run the swap, then present \
         with the position it read, in one function. A read after the swap takes a position the \
         shorter body clamped; a present before the swap draws rows over the old body"
    );
    assert_eq!(
        swap_js("SWAP;"),
        "(function () { var y = window.scrollY; SWAP; var logic = window.__wolfInPlace; \
         if (!logic) { return; } logic.reapply(y); })();",
        "the swap of a page with no frame must read the scroll before the swap, run the swap, \
         then reapply with the position it read, in one function. A reapply with no position \
         holds the scroll a shorter page clamped"
    );
    assert_eq!(
        DEACTIVATE_JS, "window.__wolfInPlace && window.__wolfInPlace.deactivate();",
        "the deactivation script must call the page logic's deactivate"
    );
    assert_eq!(
        ASK_GRID_JS, "window.__wolfReportGrid && window.__wolfReportGrid();",
        "the grid's ask must call the page's report of its grid, guarded for a page that lacks it"
    );
}

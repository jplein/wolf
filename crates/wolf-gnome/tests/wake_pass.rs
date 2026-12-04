//! Table-driven tests for `wolf_gnome::wake_pass`: what one core wake of a tab runs, and which
//! of its sessions are shown, by `specs/terminal-panes.md`'s render contract.
//!
//! G1 to G5 cover `wake_pass`, with the cases of M1 to M5 in
//! `crates/wolf-macos/Tests/WolfKeyMapTests/WakePassTests.swift`; G6 to G8 cover
//! `shown_sessions`. Pure: no display, no Neovim and no compositor.

use std::collections::{BTreeMap, BTreeSet};

use wolf_core::TerminalId;
use wolf_gnome::layout::PaneId;
use wolf_gnome::wake_pass::{shown_sessions, wake_pass, WakePass};

/// The panes of G7 and G8: pane 1 shows session 7, pane 2 session 8, and pane 3 no session.
fn three_panes() -> BTreeMap<PaneId, Option<TerminalId>> {
    BTreeMap::from([
        (1, Some(TerminalId(7))),
        (2, Some(TerminalId(8))),
        (3, None),
    ])
}

/// G1: a tab whose full pass never ran runs it on its first wake.
#[test]
fn the_first_wake_runs_the_full_pass() {
    let pass = wake_pass(5, None, false, false);
    assert_eq!(
        pass,
        WakePass::Full,
        "a tab with no full pass yet (painted None) must run the full pass on generation 5, not \
         {pass:?}: Skip means a None painted is read as matching the generation"
    );
}

/// G2: a wake that moved `generation` past the one the last full pass read runs the full
/// pass, in a tab that is not selected too.
#[test]
fn a_moved_generation_runs_the_full_pass() {
    let pass = wake_pass(6, Some(5), false, false);
    assert_eq!(
        pass,
        WakePass::Full,
        "generation 6 after a full pass that read 5 must run the full pass, not {pass:?}: Skip \
         means a changed generation is not compared, so a tab not selected misses the change"
    );
}

/// G3: work that only the full pass does forces it although `generation` did not move.
#[test]
fn queued_work_runs_the_full_pass() {
    let pass = wake_pass(5, Some(5), true, false);
    assert_eq!(
        pass,
        WakePass::Full,
        "a wake with work queued must run the full pass, which does it, not {pass:?}: Skip means \
         the work waits until something else moves the generation"
    );
}

/// G4: in the selected tab, an unmoved `generation` runs only the terminal panes.
#[test]
fn an_unmoved_generation_in_the_selected_tab_runs_terminals() {
    let pass = wake_pass(5, Some(5), false, true);
    assert_eq!(
        pass,
        WakePass::Terminals,
        "a selected tab's wake that moved no generation and queued no work must run only the \
         terminal panes, not {pass:?}: Skip leaves a terminal publish unpainted"
    );
}

/// G5: in a tab that is not selected, an unmoved `generation` runs nothing.
#[test]
fn an_unmoved_generation_in_a_tab_not_selected_skips() {
    let pass = wake_pass(5, Some(5), false, false);
    assert_eq!(
        pass,
        WakePass::Skip,
        "a wake of a tab not selected that moved no generation and queued no work must run \
         nothing, not {pass:?}: Terminals repaints panes no one sees"
    );
}

/// G6: a tab that is not selected shows none of its sessions.
#[test]
fn a_tab_not_selected_shows_no_session() {
    let shown = shown_sessions(false, None, &BTreeMap::from([(1, Some(TerminalId(7)))]));
    assert_eq!(
        shown,
        BTreeSet::new(),
        "a tab that is not selected is not on screen, so no session may be shown, not {shown:?}"
    );
}

/// G7: a zoom shows only the zoomed pane's session.
#[test]
fn a_zoom_shows_only_the_zoomed_panes_session() {
    let shown = shown_sessions(true, Some(1), &three_panes());
    assert_eq!(
        shown,
        BTreeSet::from([TerminalId(7)]),
        "with pane 1 zoomed only its session 7 is on screen, not {shown:?}: 8 in it means a \
         zoomed-away pane's session is shown"
    );
}

/// G8: with no zoom, every pane's session is shown, and a pane with none adds nothing.
#[test]
fn with_no_zoom_every_panes_session_is_shown() {
    let shown = shown_sessions(true, None, &three_panes());
    assert_eq!(
        shown,
        BTreeSet::from([TerminalId(7), TerminalId(8)]),
        "with no zoom every pane is on screen, so sessions 7 and 8 must be shown, not {shown:?}: \
         an empty set means no session is ever shown"
    );
}

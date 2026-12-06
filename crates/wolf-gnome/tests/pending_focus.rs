//! Tests for `wolf_gnome::pending_focus::PendingFocus`, the pane a click or a placed file made
//! active, held against render wakes that still read Neovim's window from before the request.
//!
//! The F ids, panes and windows are those of
//! `crates/wolf-macos/Tests/WolfKeyMapTests/PendingFocusTests.swift`, so a case added on one
//! side belongs on the other.
//!
//! Pure: no display, no Neovim and no compositor. The wiring of a click and a wake into the
//! pane view is a person's check.

use wolf_gnome::layout::PaneId;
use wolf_gnome::pending_focus::PendingFocus;

const P1: PaneId = 1;
const P2: PaneId = 2;

/// Neovim's window handles, as `active_win` reads them: P1 shows A and P2 shows B. C is a
/// window neither pane shows.
const A: i64 = 1000;
const B: i64 = 1001;
const C: i64 = 1002;

/// The panes the view binds in every case but F6.
fn both_bound(pane: PaneId) -> bool {
    pane == P1 || pane == P2
}

/// A request for P2 made while Neovim was on A, the click every case but F5's second starts
/// from.
fn clicked_p2_from_a() -> PendingFocus {
    let mut pending = PendingFocus::default();
    pending.request(P2, B, Some(A));
    let pane = pending.pane();
    assert_eq!(
        pane,
        Some(P2),
        "a click on P2 (window B) while Neovim is on A must leave P2 pending, not {pane:?}: \
         None means the request was never recorded, so every hold below has nothing to hold"
    );
    pending
}

/// F1: wakes that still read A keep the clicked pane, however many land before Neovim moves.
#[test]
fn a_click_holds_its_pane_against_wakes_still_reading_the_old_window() {
    let mut pending = clicked_p2_from_a();
    let first = pending.holds(Some(A), both_bound);
    assert!(
        first,
        "the first wake after a click on P2 still reads A, Neovim's window at the click, so it \
         must hold P2 (true), not {first}: false lets the wake set the active pane back to A's"
    );
    let second = pending.holds(Some(A), both_bound);
    assert!(
        second,
        "a second wake still reading A must hold P2 too (true), not {second}: false after a true \
         means a request holds only one wake, so the next wake flips the pane back"
    );
    let pane = pending.pane();
    assert_eq!(
        pane,
        Some(P2),
        "after two held wakes P2 must still be pending, not {pane:?}"
    );
}

/// F2: the wake that reads the clicked window drops the request, and follows Neovim.
#[test]
fn a_wake_reading_the_clicked_window_drops_the_request() {
    let mut pending = clicked_p2_from_a();
    let held = pending.holds(Some(B), both_bound);
    assert!(
        !held,
        "a wake reading B, the clicked window, is Neovim's report of the move, so it must not \
         hold (false), not {held}: true means a window other than A's is held as unmoved"
    );
    let pane = pending.pane();
    assert_eq!(
        pane, None,
        "once Neovim reported B the request must be dropped (None), not {pane:?}: Some(2) means \
         it outlives Neovim's report and holds a later wake reading A"
    );
}

/// F3: the task's whole sequence. After Neovim honoured the click, a move back to A is
/// Neovim's own, and the view follows it.
#[test]
fn a_wake_after_the_drop_follows_neovim_back_to_the_old_window() {
    let mut pending = clicked_p2_from_a();
    let before = pending.holds(Some(A), both_bound);
    assert!(
        before,
        "a wake reading A before Neovim moves must hold P2 (true), not {before}"
    );
    let reported = pending.holds(Some(B), both_bound);
    assert!(
        !reported,
        "the wake reading B must not hold (false), not {reported}"
    );
    let after = pending.holds(Some(A), both_bound);
    assert!(
        !after,
        "a wake reading A after Neovim reported B is a real move back, so it must not hold \
         (false) and the view follows Neovim to A, not {after}: true means the request \
         survived Neovim's report and P2 stays active on a window Neovim left"
    );
}

/// F4: a wake reading a window that is neither the old nor the clicked one is a move Neovim
/// made since, and drops the request.
#[test]
fn a_wake_reading_a_third_window_drops_the_request() {
    let mut pending = clicked_p2_from_a();
    let held = pending.holds(Some(C), both_bound);
    assert!(
        !held,
        "a wake reading C, neither A nor the clicked B, must not hold (false), not {held}: true \
         means only the clicked window ends the hold, so a move made after the click is missed"
    );
    let pane = pending.pane();
    assert_eq!(
        pane, None,
        "after a wake reading C the request must be dropped (None), not {pane:?}"
    );
}

/// F5: a click on the pane of Neovim's current window replaces an earlier request and leaves
/// nothing pending.
#[test]
fn a_click_on_neovims_current_window_leaves_nothing_pending() {
    let mut pending = clicked_p2_from_a();
    pending.request(P1, A, Some(A));
    let pane = pending.pane();
    assert_eq!(
        pane, None,
        "a click on P1 while Neovim is already on its window A must leave nothing pending \
         (None), not {pane:?}: Some(1) means a request is recorded that no wake can predate; \
         Some(2) means the earlier click on P2 was kept rather than replaced"
    );
    let held = pending.holds(Some(A), both_bound);
    assert!(
        !held,
        "with nothing pending a wake reading A must not hold (false), not {held}"
    );
}

/// F6: a request whose pane is no longer bound is dropped, and the wake follows Neovim.
#[test]
fn a_request_for_an_unbound_pane_is_dropped() {
    let mut pending = clicked_p2_from_a();
    let held = pending.holds(Some(A), |pane| pane == P1);
    assert!(
        !held,
        "with P2 no longer bound a wake reading A must not hold (false), not {held}: true keeps \
         a pane active that the view no longer has"
    );
    let pane = pending.pane();
    assert_eq!(
        pane, None,
        "the unbound pane's request must be dropped (None), not {pane:?}: Some(2) means it stays \
         pending for a pane that is gone"
    );
}

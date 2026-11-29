//! Table-driven tests for the tab-move seams of `wolf_gnome::tabs_ui`: what a page's
//! `page-detached` and `page-attached` mean for its tab, whether a window whose last tab
//! has left closes, and whether a Quit or the last window's close waits for a tab in flight.
//!
//! Pure: no display, no Neovim and no compositor. Every expected value is written out by hand,
//! never computed by the function under test, and each table first checks that its rows hold
//! every answer, so a constant body cannot pass it. Whether `tab_view.rs` feeds these seams the
//! registry, the transit hold and the closing flag, and carries out their answers, is the
//! question of `smoke_headless/tab_move.rs`. No smoke holds a tab in flight, since
//! `transfer_page` is synchronous, so whether `Coordinator::quit` and a window's close consult
//! `close_waits_for_move` runs in no test.

use wolf_gnome::tabs_ui::{
    close_waits_for_move, emptied_window_closes, page_attached, page_detached, Attached, Detached,
};

/// `answer`'s variant name, matched exhaustively so the test needs no derive on the enum.
fn detached_name(answer: Detached) -> &'static str {
    match answer {
        Detached::Departed => "Departed",
        Detached::Gone => "Gone",
    }
}

/// `answer`'s variant name, matched exhaustively so the test needs no derive on the enum.
fn attached_name(answer: Attached) -> &'static str {
    match answer {
        Attached::Opened => "Opened",
        Attached::Arrived => "Arrived",
        Attached::ShutDown => "ShutDown",
    }
}

/// One `page_detached` row: whether the page's tab is still registered, whether its window is
/// closing, and the answer by variant name.
struct DetachedRow {
    case: &'static str,
    registered: bool,
    window_closing: bool,
    want: &'static str,
}

/// U1.
#[test]
fn page_detached_table() {
    const ROWS: &[DetachedRow] = &[
        DetachedRow {
            case: "a transfer: the tab is still registered and the window is open",
            registered: true,
            window_closing: false,
            want: "Departed",
        },
        DetachedRow {
            case: "a confirmed close, which deregisters its tab before close_page_finish",
            registered: false,
            window_closing: false,
            want: "Gone",
        },
        DetachedRow {
            case: "a closing window's teardown detaching a page whose tab is still registered",
            registered: true,
            window_closing: true,
            want: "Gone",
        },
        DetachedRow {
            case: "a closing window's teardown detaching a page already deregistered",
            registered: false,
            window_closing: true,
            want: "Gone",
        },
    ];
    for want in ["Departed", "Gone"] {
        assert!(
            ROWS.iter().any(|row| row.want == want),
            "no row of the page_detached table expects {want}, so a body answering only the \
             other variant would pass it"
        );
    }
    for row in ROWS {
        let got = detached_name(page_detached(row.registered, row.window_closing));
        assert_eq!(
            got, row.want,
            "page_detached(registered: {}, window_closing: {}), {}, must be {}. Departed for a \
             close hands a closed tab to SharedTabs, where it waits for an arrival that never \
             comes and its Neovim is never shut down; Gone for a transfer leaves the moved tab \
             registered in the window it left, so that window never empties and its keys and \
             wakes still reach the tab",
            row.registered, row.window_closing, row.case, row.want
        );
    }
}

/// One `page_attached` row: whether `SharedTabs` holds the page's tab, whether the window is
/// closing, and the answer by variant name.
struct AttachedRow {
    case: &'static str,
    in_transit: bool,
    window_closing: bool,
    want: &'static str,
}

/// U2.
#[test]
fn page_attached_table() {
    const ROWS: &[AttachedRow] = &[
        AttachedRow {
            case: "a transfer landing on an open window",
            in_transit: true,
            window_closing: false,
            want: "Arrived",
        },
        AttachedRow {
            case: "a tab in transit landing on a window that is closing",
            in_transit: true,
            window_closing: true,
            want: "ShutDown",
        },
        AttachedRow {
            case: "open_tab's own append or insert, on an open window",
            in_transit: false,
            window_closing: false,
            want: "Opened",
        },
        AttachedRow {
            case: "a page attached while the window closes, held by no transit",
            in_transit: false,
            window_closing: true,
            want: "Opened",
        },
    ];
    for want in ["Arrived", "ShutDown", "Opened"] {
        assert!(
            ROWS.iter().any(|row| row.want == want),
            "no row of the page_attached table expects {want}, so a body that never answers it \
             would pass"
        );
    }
    for row in ROWS {
        let got = attached_name(page_attached(row.in_transit, row.window_closing));
        assert_eq!(
            got, row.want,
            "page_attached(in_transit: {}, window_closing: {}), {}, must be {}. Opened for a \
             tab in transit leaves it in SharedTabs, registered nowhere, so the window it lands \
             in never routes keys or wakes to it; Arrived on a closing window registers it where \
             nothing will shut its Neovim down; ShutDown or Arrived for a page not in transit \
             acts on a tab open_tab is still registering",
            row.in_transit, row.window_closing, row.case, row.want
        );
    }
}

/// One `emptied_window_closes` row: the window's registered tabs, whether a transfer is in
/// progress, whether the window is already closing, and the answer.
struct EmptiedRow {
    case: &'static str,
    tabs: usize,
    transferring: bool,
    window_closing: bool,
    want: bool,
}

/// U3.
#[test]
fn emptied_window_closes_table() {
    const ROWS: &[EmptiedRow] = &[
        EmptiedRow {
            case: "the window's last tab has moved away and the transfer is over",
            tabs: 0,
            transferring: false,
            window_closing: false,
            want: true,
        },
        EmptiedRow {
            case: "a tab moved away and another stays",
            tabs: 1,
            transferring: false,
            window_closing: false,
            want: false,
        },
        EmptiedRow {
            case: "the last tab is still in flight, which a drag holds until it lands or returns",
            tabs: 0,
            transferring: true,
            window_closing: false,
            want: false,
        },
        EmptiedRow {
            case: "the window is already closing, so its own close is under way",
            tabs: 0,
            transferring: false,
            window_closing: true,
            want: false,
        },
    ];
    for want in [true, false] {
        assert!(
            ROWS.iter().any(|row| row.want == want),
            "no row of the emptied_window_closes table expects {want}, so a constant body \
             would pass it"
        );
    }
    for row in ROWS {
        assert_eq!(
            emptied_window_closes(row.tabs, row.transferring, row.window_closing),
            row.want,
            "emptied_window_closes(tabs: {}, transferring: {}, window_closing: {}), {}, must be \
             {}. false where the window's last tab has gone leaves an empty window with no \
             editor; true with a tab left, or mid-transfer, closes a window whose tab is still \
             there or may return to it; true while closing closes the window twice",
            row.tabs,
            row.transferring,
            row.window_closing,
            row.case,
            row.want
        );
    }
}

/// One `close_waits_for_move` row: whether a tab is in flight between windows, whether the
/// close ends the app, and the answer.
struct MoveRow {
    case: &'static str,
    moving: bool,
    ends_the_app: bool,
    want: bool,
}

/// U4.
#[test]
fn close_waits_for_move_table() {
    const ROWS: &[MoveRow] = &[
        MoveRow {
            case: "a Quit, or the last window's close, while a tab is in flight",
            moving: true,
            ends_the_app: true,
            want: true,
        },
        MoveRow {
            case: "another window's close while a tab is in flight",
            moving: true,
            ends_the_app: false,
            want: false,
        },
        MoveRow {
            case: "a Quit, or the last window's close, with no tab in flight",
            moving: false,
            ends_the_app: true,
            want: false,
        },
        MoveRow {
            case: "another window's close with no tab in flight",
            moving: false,
            ends_the_app: false,
            want: false,
        },
    ];
    for want in [true, false] {
        assert!(
            ROWS.iter().any(|row| row.want == want),
            "no row of the close_waits_for_move table expects {want}, so a constant body would \
             pass it"
        );
    }
    for row in ROWS {
        assert_eq!(
            close_waits_for_move(row.moving, row.ends_the_app),
            row.want,
            "close_waits_for_move(moving: {}, ends_the_app: {}), {}, must be {}. false while a \
             tab is in flight at a close that ends the app shuts that tab down unasked, since it \
             is in no window; true for any other close refuses a Quit or a window's close that \
             nothing in flight could lose",
            row.moving,
            row.ends_the_app,
            row.case,
            row.want
        );
    }
}

//! Headless tests of the pane model's pure rules in `wolf-core`: the focus bridge between the
//! tree and the terminal drawer, the zoom rules and a restored tab's zoom and focus, the other
//! pane, the pending focus request and its refusal, the first pane's window, the terminals put
//! back after a restart, and the sessions the pane area shows.
//!
//! Each test ports a front-end's table, named on it, keeping its case ids: GNOME's
//! `drawer.rs`, `pending_focus.rs`, `pane_view/initial.rs` and `wake_pass.rs` tests, and its
//! `pane_zoom.rs` and `other_pane_seam.rs` tests, whose K, E, F and G ids are the macOS
//! tables' too. Core's rules take no width or height where the front-ends' did: both
//! consumers of the rects are scale-invariant, so core resolves them over the unit square.
//!
//! Pure: no Neovim, no display. How the model applies these rules to a running Neovim is the
//! `pane_model_*` files' question.

use std::collections::{BTreeSet, HashMap};

use wolf_core::app_state::PaneRef;
use wolf_core::{
    bottom_most_leaf, drawer_up_target, focus_origin, focus_target, other_pane_target,
    pick_initial_window, restore_targets, terminal_restore, zoomed_after, zoomed_other_pane_target,
    DrawerState, FocusDir, FocusHold, OtherPaneTarget, OtherSide, PaneBinding, PaneId, PaneLayout,
    PaneRect, PaneTree, PendingFocus, RestoreTarget, RestoreTargets, Snapshot, SplitOrientation,
    TerminalId, TerminalRestore, WinInfo, ZoomEvent,
};

const P1: PaneId = 1;
const P2: PaneId = 2;
const P3: PaneId = 3;

/// The drawer's pane id, apart from every tree pane's.
const DRAWER: PaneId = 9;

/// A pane id absent from every fixture: a pane that closed, or one no list holds.
const ABSENT: PaneId = 5;

/// The top editor leaf of the stacked fixture.
const TOP: PaneId = 1;
/// The bottom editor leaf, the one that borders the drawer.
const BOTTOM: PaneId = 2;

/// A `bottom_most_leaf` row: what it is, the rects, and the leaf it must pick.
type BottomRow = (&'static str, Vec<(PaneId, PaneRect)>, Option<PaneId>);

/// A `zoomed_after` row: what it is, the event, the zoom and active pane before it, the
/// view's panes, and the zoom after it.
type ZoomRow = (
    &'static str,
    ZoomEvent,
    Option<PaneId>,
    Option<PaneId>,
    &'static [PaneId],
    Option<PaneId>,
);

/// A `restore_targets` row: what it is, the saved zoom and focus, whether the drawer restores
/// open, the rebuilt leaves, and the targets.
type RestoreRow = (
    &'static str,
    Option<PaneRef>,
    Option<PaneRef>,
    bool,
    &'static [Option<PaneId>],
    RestoreTargets,
);

/// A `pick_initial_window` row: what it is, the active window, the (grid, win) pairs, and the
/// binding.
type InitialRow = (
    &'static str,
    Option<i64>,
    &'static [(u64, i64)],
    Option<(i64, u64)>,
);

/// A `terminal_restore` row: what it is, the noted splits, whether the drawer was open, the
/// live sessions, and the steps.
type TerminalRestoreRow = (
    &'static str,
    Vec<TerminalId>,
    bool,
    Vec<TerminalId>,
    Vec<TerminalRestore>,
);

fn rect(x: f64, y: f64, w: f64, h: f64) -> PaneRect {
    PaneRect { x, y, w, h }
}

/// `TOP` stacked over `BOTTOM`.
fn stacked() -> PaneTree {
    let mut tree = PaneTree::new(TOP);
    tree.split(TOP, BOTTOM, SplitOrientation::Horizontal);
    tree
}

/// A drawer bound to [`DRAWER`], with `mru` recorded as the last editor pane when given.
fn drawer_with(mru: Option<PaneId>) -> DrawerState {
    let mut state = DrawerState::new();
    state.bind(DRAWER);
    if let Some(pane) = mru {
        state.record_active(pane, true);
    }
    state
}

/// U1: the six rules of the editor-drawer focus bridge, from GNOME's `drawer.rs`
/// `focus_target_table`.
#[test]
fn focus_target_bridges_the_tree_and_the_drawer() {
    let tree = stacked();
    assert_eq!(
        (
            tree.leaves(),
            tree.neighbor(TOP, FocusDir::Down, 1.0, 1.0),
            tree.neighbor(BOTTOM, FocusDir::Down, 1.0, 1.0)
        ),
        (vec![TOP, BOTTOM], Some(BOTTOM), None),
        "premise: the fixture must stack 1 over 2, with 2 below 1 and nothing below 2, or the \
         bridge rows are never reached"
    );
    let open_mru = drawer_with(Some(TOP));
    let open_stale = drawer_with(Some(ABSENT));
    let open_fresh = drawer_with(None);
    let closed = DrawerState::new();

    let cases = [
        (
            "rule 1: drawer, Up, live MRU: the pane stepped in from",
            DRAWER,
            FocusDir::Up,
            open_mru,
            Some(TOP),
        ),
        (
            "rule 1: drawer, Up, stale MRU: the bottom-most leaf",
            DRAWER,
            FocusDir::Up,
            open_stale,
            Some(BOTTOM),
        ),
        (
            "rule 1: drawer, Up, no MRU: the bottom-most leaf",
            DRAWER,
            FocusDir::Up,
            open_fresh,
            Some(BOTTOM),
        ),
        (
            "rule 2: drawer, Down: nothing is below the drawer",
            DRAWER,
            FocusDir::Down,
            open_mru,
            None,
        ),
        (
            "rule 2: drawer, Left: nothing is beside it",
            DRAWER,
            FocusDir::Left,
            open_mru,
            None,
        ),
        (
            "rule 2: drawer, Right: nothing is beside it",
            DRAWER,
            FocusDir::Right,
            open_mru,
            None,
        ),
        (
            "rule 3: a tree neighbour below wins over the bridge",
            TOP,
            FocusDir::Down,
            open_mru,
            Some(BOTTOM),
        ),
        (
            "rule 3: a tree neighbour above",
            BOTTOM,
            FocusDir::Up,
            open_mru,
            Some(TOP),
        ),
        (
            "rule 4: editor, Down, no neighbour, drawer open: the drawer",
            BOTTOM,
            FocusDir::Down,
            open_mru,
            Some(DRAWER),
        ),
        (
            "rule 5: editor, Down, no neighbour, no drawer: nothing",
            BOTTOM,
            FocusDir::Down,
            closed,
            None,
        ),
        (
            "rule 6: editor, Up, no neighbour, drawer open: not the drawer",
            TOP,
            FocusDir::Up,
            open_mru,
            None,
        ),
        (
            "rule 6: editor, Left, no neighbour, drawer open: not the drawer",
            BOTTOM,
            FocusDir::Left,
            open_mru,
            None,
        ),
        (
            "rule 6: editor, Right, no neighbour, drawer open: not the drawer",
            BOTTOM,
            FocusDir::Right,
            open_mru,
            None,
        ),
    ];
    for (desc, origin, dir, state, want) in cases {
        let got = focus_target(&tree, origin, dir, state);
        assert_eq!(
            got,
            want,
            "{desc}: focus_target from {origin} {dir:?} (drawer {:?}, last editor {:?}) must be \
             {want:?}, not {got:?}. Some(9) where None was wanted drops the user into the drawer \
             from the wrong edge; None where a pane was wanted leaves the chord doing nothing, \
             from the drawer no exit",
            state.id(),
            state.last_editor()
        );
    }
}

/// U2: `bottom_most_leaf`'s greatest `y + h`, ties to the smallest `x` then id, and
/// `drawer_up_target`'s preference for the last editor pane while it is a leaf, from GNOME's
/// `drawer.rs` `bottom_most_leaf_table` and `focus_target_table`.
#[test]
fn the_drawer_goes_up_to_the_last_editor_else_the_bottom_most_leaf() {
    const GREATER: PaneId = 9;
    const LESSER: PaneId = 3;
    const MIDDLE: PaneId = 6;
    let bottom_cases: [BottomRow; 7] = [
        ("no leaves", vec![], None),
        (
            "a lone leaf",
            vec![(GREATER, rect(0.0, 0.0, 1.0, 1.0))],
            Some(GREATER),
        ),
        (
            "a stacked pair, the lower listed first",
            vec![
                (GREATER, rect(0.0, 0.5, 1.0, 0.5)),
                (LESSER, rect(0.0, 0.0, 1.0, 0.5)),
            ],
            Some(GREATER),
        ),
        (
            "a smaller y can still be bottom-most, because the edge is y + h",
            vec![
                (LESSER, rect(0.0, 0.2, 1.0, 0.3)),
                (GREATER, rect(0.0, 0.0, 1.0, 1.0)),
            ],
            Some(GREATER),
        ),
        (
            "three leaves, the winner in the middle",
            vec![
                (LESSER, rect(0.0, 0.0, 1.0, 0.25)),
                (MIDDLE, rect(0.0, 0.75, 1.0, 0.25)),
                (GREATER, rect(0.0, 0.25, 1.0, 0.5)),
            ],
            Some(MIDDLE),
        ),
        (
            "a tie on the bottom edge breaks to the smallest x",
            vec![
                (LESSER, rect(0.5, 0.5, 0.5, 0.5)),
                (GREATER, rect(0.0, 0.5, 0.5, 0.5)),
            ],
            Some(GREATER),
        ),
        (
            "a tie on the bottom edge and on x breaks to the smallest id",
            vec![
                (GREATER, rect(0.0, 0.5, 1.0, 0.5)),
                (LESSER, rect(0.0, 0.5, 1.0, 0.5)),
            ],
            Some(LESSER),
        ),
    ];
    for (desc, rects, want) in &bottom_cases {
        let got = bottom_most_leaf(rects);
        assert_eq!(
            got, *want,
            "{desc}: bottom_most_leaf({rects:?}) must be {want:?}, not {got:?}: where `<C-w>k` \
             from the drawer lands with no last editor pane"
        );
    }

    let tree = stacked();
    let leaves = tree.leaves();
    let rects = tree.pane_rects(1.0, 1.0);
    let up_cases = [
        (
            "the last editor pane, a live leaf that is not the bottom-most",
            Some(TOP),
            Some(TOP),
        ),
        (
            "a last editor pane that closed: the bottom-most leaf",
            Some(ABSENT),
            Some(BOTTOM),
        ),
        (
            "no last editor pane: the bottom-most leaf",
            None,
            Some(BOTTOM),
        ),
    ];
    for (desc, mru, want) in up_cases {
        let got = drawer_up_target(drawer_with(mru), &leaves, &rects);
        assert_eq!(
            got, want,
            "{desc}: drawer_up_target with last editor {mru:?} over 1 stacked on 2 must be \
             {want:?}, not {got:?}. Some(2) for the first row means the last editor pane is \
             ignored; Some(5) for the second means a closed pane is targeted"
        );
    }
}

/// U3: `DrawerState` records only an editor leaf as the last editor, never the drawer or a pane
/// that is not a leaf, and `clear` empties both the drawer and the record, from GNOME's
/// `drawer.rs` `drawer_state_records_only_editor_leaves_and_clear_empties_both`.
#[test]
fn drawer_state_records_only_editor_leaves_and_clear_empties_both() {
    const EDITOR: PaneId = 3;
    const NOT_A_LEAF: PaneId = 5;
    let mut state = DrawerState::new();
    assert_eq!(
        (
            state.id(),
            state.is_open(),
            state.is_drawer(DRAWER),
            state.last_editor()
        ),
        (None, false, false, None),
        "a new DrawerState must hold no drawer and no last editor"
    );

    state.bind(DRAWER);
    assert_eq!(
        (
            state.id(),
            state.is_open(),
            state.is_drawer(DRAWER),
            state.is_drawer(EDITOR)
        ),
        (Some(DRAWER), true, true, false),
        "bind must make 9 the drawer and only 9"
    );

    state.record_active(EDITOR, true);
    assert_eq!(
        state.last_editor(),
        Some(EDITOR),
        "an editor leaf made active must be recorded as the last editor pane"
    );
    state.record_active(DRAWER, true);
    assert_eq!(
        state.last_editor(),
        Some(EDITOR),
        "the drawer made active must not be recorded: `<C-w>k` from the drawer would target the \
         drawer itself"
    );
    state.record_active(NOT_A_LEAF, false);
    assert_eq!(
        state.last_editor(),
        Some(EDITOR),
        "a pane that is not a tree leaf must not be recorded, or `<C-w>k` targets a pane not on \
         screen"
    );

    state.clear();
    assert_eq!(
        (state.id(), state.is_open(), state.last_editor()),
        (None, false, None),
        "clear must empty both the drawer and the last editor: a surviving drawer id keeps a \
         drawer open against a Neovim that no longer has it, and a surviving last editor names \
         a pane a restart replaced"
    );
}

/// The plus fixture of K11 to K13: `Horizontal[T, Vertical[L, M, R], B]`.
const T: PaneId = 11;
const L: PaneId = 12;
const M: PaneId = 13;
const R: PaneId = 14;
const B: PaneId = 15;

fn plus_tree() -> PaneTree {
    let mut tree = PaneTree::new(T);
    tree.split(T, L, SplitOrientation::Horizontal);
    tree.split(L, B, SplitOrientation::Horizontal);
    tree.split(L, M, SplitOrientation::Vertical);
    tree.split(M, R, SplitOrientation::Vertical);
    tree
}

/// A focus move from `from` while `zoomed` is zoomed, composed as the model composes it: the
/// origin, its target in the unzoomed tree, and the zoom after the move.
fn zoomed_move(zoomed: PaneId, from: PaneId, dir: FocusDir) -> (Option<PaneId>, Option<PaneId>) {
    let tree = plus_tree();
    let target = focus_origin(Some(zoomed), Some(from))
        .and_then(|origin| focus_target(&tree, origin, dir, drawer_with(Some(M))));
    let mut panes = tree.leaves();
    panes.push(DRAWER);
    let after = zoomed_after(
        ZoomEvent::FocusMove { target },
        Some(zoomed),
        Some(zoomed),
        &panes,
    );
    (target, after)
}

/// U4: the Zoom Pane rules, `zoomed_after`, `focus_origin` and `zoomed_other_pane_target`,
/// from GNOME's `tests/pane_zoom.rs`, K1 to K5, K7 to K9 and K11 to K14, and Z1.
#[test]
fn the_zoom_rules() {
    let cases: [ZoomRow; 21] = [
        (
            "K1: an unzoomed toggle zooms the active pane",
            ZoomEvent::Toggle,
            None,
            Some(P2),
            &[P1, P2],
            Some(P2),
        ),
        (
            "K1: an unzoomed toggle zooms the active drawer",
            ZoomEvent::Toggle,
            None,
            Some(DRAWER),
            &[P1, DRAWER],
            Some(DRAWER),
        ),
        (
            "K2: a toggle while zoomed unzooms",
            ZoomEvent::Toggle,
            Some(P2),
            Some(P2),
            &[P1, P2],
            None,
        ),
        (
            "K2: a toggle while zoomed unzooms whichever pane is active",
            ZoomEvent::Toggle,
            Some(P2),
            Some(P1),
            &[P1, P2],
            None,
        ),
        (
            "K3: a lone pane has nothing to hide",
            ZoomEvent::Toggle,
            None,
            Some(P1),
            &[P1],
            None,
        ),
        (
            "K3: an active pane the view does not hold",
            ZoomEvent::Toggle,
            None,
            Some(ABSENT),
            &[P1, P2],
            None,
        ),
        (
            "K3: no active pane",
            ZoomEvent::Toggle,
            None,
            None,
            &[P1, P2],
            None,
        ),
        (
            "K4: a split unzooms",
            ZoomEvent::Split,
            Some(P2),
            Some(P2),
            &[P1, P2],
            None,
        ),
        (
            "K4: the drawer opening unzooms",
            ZoomEvent::DrawerOpen,
            Some(P2),
            Some(P2),
            &[P1, P2],
            None,
        ),
        (
            "Z1: a file opened from outside Wolf unzooms",
            ZoomEvent::OpenFile,
            Some(DRAWER),
            Some(DRAWER),
            &[P1, P2, DRAWER],
            None,
        ),
        (
            "K5: the zoomed pane closing unzooms",
            ZoomEvent::PanesChanged,
            Some(P2),
            Some(P1),
            &[P1, DRAWER],
            None,
        ),
        (
            "K5: a hidden pane closing keeps the zoom",
            ZoomEvent::PanesChanged,
            Some(P2),
            Some(P2),
            &[P2, DRAWER],
            Some(P2),
        ),
        (
            "K7: Toggle Terminal with the drawer closed unzooms",
            ZoomEvent::ToggleTerminal { drawer: None },
            Some(P2),
            Some(P2),
            &[P1, P2],
            None,
        ),
        (
            "K7: Toggle Terminal with the drawer hidden unzooms",
            ZoomEvent::ToggleTerminal {
                drawer: Some(DRAWER),
            },
            Some(P2),
            Some(P2),
            &[P1, P2, DRAWER],
            None,
        ),
        (
            "K7: Toggle Terminal with the drawer zoomed keeps the zoom",
            ZoomEvent::ToggleTerminal {
                drawer: Some(DRAWER),
            },
            Some(DRAWER),
            Some(DRAWER),
            &[P1, P2, DRAWER],
            Some(DRAWER),
        ),
        (
            "K9: a move to another pane unzooms",
            ZoomEvent::FocusMove { target: Some(P1) },
            Some(P2),
            Some(P2),
            &[P1, P2, DRAWER],
            None,
        ),
        (
            "K9: a move with no target keeps the zoom",
            ZoomEvent::FocusMove { target: None },
            Some(P2),
            Some(P2),
            &[P1, P2, DRAWER],
            Some(P2),
        ),
        (
            "K9: Neovim reporting the zoomed pane keeps the zoom",
            ZoomEvent::FocusMove { target: Some(P2) },
            Some(P2),
            Some(P2),
            &[P1, P2, DRAWER],
            Some(P2),
        ),
        (
            "K14: a restore re-zooms a restored pane",
            ZoomEvent::Restore(P2),
            None,
            Some(P1),
            &[P1, P2],
            Some(P2),
        ),
        (
            "K14: a restore of a pane not restored zooms nothing",
            ZoomEvent::Restore(ABSENT),
            None,
            Some(P1),
            &[P1, P2],
            None,
        ),
        (
            "K14: a restore of a lone pane zooms nothing",
            ZoomEvent::Restore(P1),
            None,
            Some(P1),
            &[P1],
            None,
        ),
    ];
    for (desc, event, zoomed, active, panes, want) in cases {
        let got = zoomed_after(event, zoomed, active, panes);
        assert_eq!(
            got, want,
            "{desc}: zoomed_after({event:?}, zoomed {zoomed:?}, active {active:?}, panes \
             {panes:?}) must be {want:?}, not {got:?}. A zoom that stays hides the pane the \
             event shows; a zoom that goes shows panes nobody unzoomed"
        );
    }

    assert_eq!(
        (focus_origin(Some(M), Some(L)), focus_origin(None, Some(L))),
        (Some(M), Some(L)),
        "K13: a move starts from the zoomed pane while zoomed, whatever window it was made in, \
         else from its own pane"
    );
    assert_eq!(
        (
            zoomed_other_pane_target(P2, Some(DRAWER)),
            zoomed_other_pane_target(P2, None),
            zoomed_other_pane_target(DRAWER, Some(DRAWER))
        ),
        (
            Some(OtherPaneTarget::Split),
            Some(OtherPaneTarget::Split),
            None
        ),
        "K8: while zoomed, the other-pane commands split from a tree pane, the only one shown, \
         and do nothing from the drawer"
    );

    assert_eq!(
        plus_tree().leaves(),
        vec![T, L, M, R, B],
        "premise: the plus fixture must read T, L, M, R, B"
    );
    for (zoomed, from, dir, want_target, want_zoom) in [
        (M, M, FocusDir::Up, Some(T), None),
        (M, M, FocusDir::Down, Some(B), None),
        (M, M, FocusDir::Left, Some(L), None),
        (M, M, FocusDir::Right, Some(R), None),
        (B, B, FocusDir::Down, Some(DRAWER), None),
        (DRAWER, DRAWER, FocusDir::Up, Some(M), None),
        (L, L, FocusDir::Left, None, Some(L)),
        (T, T, FocusDir::Up, None, Some(T)),
        (DRAWER, DRAWER, FocusDir::Left, None, Some(DRAWER)),
        (M, L, FocusDir::Right, Some(R), None),
    ] {
        let got = zoomed_move(zoomed, from, dir);
        assert_eq!(
            got,
            (want_target, want_zoom),
            "K11 to K13: zoomed on {zoomed}, a move {dir:?} made in {from} must resolve to \
             {want_target:?} in the unzoomed tree and leave the zoom {want_zoom:?}; got {got:?}"
        );
    }
}

/// U5: `restore_targets` maps a saved tab's zoom and focus onto the rebuilt leaves, the drawer
/// only while it restores open, a leaf the rebuild dropped onto nothing, and the zoom wins the
/// focus, from GNOME's `tests/pane_zoom.rs` E10.
#[test]
fn restore_targets_map_the_saved_zoom_and_focus() {
    const LEAVES: [Option<PaneId>; 2] = [Some(10), Some(11)];
    const DROPPED: [Option<PaneId>; 2] = [Some(10), None];
    let pane = |id: PaneId| Some(RestoreTarget::Pane(id));
    let cases: [RestoreRow; 8] = [
        (
            "E10a: zoomed on 1 and focused on 0, the zoom wins the focus",
            Some(PaneRef::Pane(1)),
            Some(PaneRef::Pane(0)),
            false,
            &LEAVES,
            RestoreTargets {
                zoom: pane(11),
                focus: pane(11),
            },
        ),
        (
            "E10a: focused on 0 with nothing zoomed",
            None,
            Some(PaneRef::Pane(0)),
            false,
            &LEAVES,
            RestoreTargets {
                zoom: None,
                focus: pane(10),
            },
        ),
        (
            "E10b: a zoomed and focused drawer that restores open",
            Some(PaneRef::Drawer),
            Some(PaneRef::Drawer),
            true,
            &LEAVES,
            RestoreTargets {
                zoom: Some(RestoreTarget::Drawer),
                focus: Some(RestoreTarget::Drawer),
            },
        ),
        (
            "E10b: a drawer zoom with the drawer saved closed",
            Some(PaneRef::Drawer),
            None,
            false,
            &LEAVES,
            RestoreTargets {
                zoom: None,
                focus: None,
            },
        ),
        (
            "E10b: a drawer focus with the drawer saved closed",
            None,
            Some(PaneRef::Drawer),
            false,
            &LEAVES,
            RestoreTargets {
                zoom: None,
                focus: None,
            },
        ),
        (
            "E10: an index past the leaves",
            Some(PaneRef::Pane(5)),
            Some(PaneRef::Pane(5)),
            true,
            &LEAVES,
            RestoreTargets {
                zoom: None,
                focus: None,
            },
        ),
        (
            "a focus on a leaf the rebuild dropped",
            None,
            Some(PaneRef::Pane(1)),
            false,
            &DROPPED,
            RestoreTargets {
                zoom: None,
                focus: None,
            },
        ),
        (
            "a zoom on a leaf the rebuild dropped leaves the saved focus",
            Some(PaneRef::Pane(1)),
            Some(PaneRef::Pane(0)),
            false,
            &DROPPED,
            RestoreTargets {
                zoom: None,
                focus: pane(10),
            },
        ),
    ];
    for (desc, zoomed, focused, drawer_open, leaf_ids, want) in cases {
        let got = restore_targets(zoomed, focused, drawer_open, leaf_ids);
        assert_eq!(
            got, want,
            "{desc}: restore_targets({zoomed:?}, {focused:?}, drawer open {drawer_open}) over \
             {leaf_ids:?} must be {want:?}, not {got:?}. A focus other than the zoom focuses a \
             pane the zoom hides; a target on a dropped leaf or a closed drawer names a pane \
             that is not there"
        );
    }
}

/// U6: the other pane an other-pane command binds into, from GNOME's
/// `tests/other_pane_seam.rs`: none from a pane that is not a leaf, a split from a lone pane,
/// the neighbour on the preferred side, else the next or previous leaf, wrapping.
#[test]
fn other_pane_target_rules() {
    let single = PaneTree::new(P1);
    let mut side = PaneTree::new(P1);
    side.split(P1, P2, SplitOrientation::Vertical);
    let mut row = side.clone();
    row.split(P2, P3, SplitOrientation::Vertical);
    let mut stack = PaneTree::new(P1);
    stack.split(P1, P2, SplitOrientation::Horizontal);
    let mut grid = PaneTree::new(P1);
    grid.split(P1, P2, SplitOrientation::Vertical);
    grid.split(P1, P3, SplitOrientation::Horizontal);
    grid.split(P2, 4, SplitOrientation::Horizontal);
    let existing = |p: PaneId| Some(OtherPaneTarget::Existing(p));

    let cases = [
        (
            "single_leaf_splits_both_sides (right)",
            &single,
            P1,
            OtherSide::Right,
            Some(OtherPaneTarget::Split),
        ),
        (
            "single_leaf_splits_both_sides (left)",
            &single,
            P1,
            OtherSide::Left,
            Some(OtherPaneTarget::Split),
        ),
        (
            "two_side_by_side_prefer_right_uses_right_neighbor",
            &side,
            P1,
            OtherSide::Right,
            existing(P2),
        ),
        (
            "two_side_by_side_prefer_left_wraps_to_other_pane",
            &side,
            P1,
            OtherSide::Left,
            existing(P2),
        ),
        (
            "three_in_a_row_middle_uses_geometric_neighbors (right)",
            &row,
            P2,
            OtherSide::Right,
            existing(P3),
        ),
        (
            "three_in_a_row_middle_uses_geometric_neighbors (left)",
            &row,
            P2,
            OtherSide::Left,
            existing(P1),
        ),
        (
            "edge_panes_wrap_in_dfs_order (right)",
            &row,
            P3,
            OtherSide::Right,
            existing(P1),
        ),
        (
            "edge_panes_wrap_in_dfs_order (left)",
            &row,
            P1,
            OtherSide::Left,
            existing(P3),
        ),
        (
            "vertical_stack_falls_back_to_other_pane (right)",
            &stack,
            P1,
            OtherSide::Right,
            existing(P2),
        ),
        (
            "vertical_stack_falls_back_to_other_pane (left)",
            &stack,
            P2,
            OtherSide::Left,
            existing(P1),
        ),
        (
            "grid_prefers_cross_axis_overlap_neighbor_not_diagonal",
            &grid,
            P1,
            OtherSide::Right,
            existing(P2),
        ),
        (
            "non_leaf_active_returns_none",
            &side,
            ABSENT,
            OtherSide::Right,
            None,
        ),
    ];
    for (desc, tree, active, side, want) in cases {
        let got = other_pane_target(active, side, tree);
        assert_eq!(
            got,
            want,
            "{desc}: other_pane_target({active}, {side:?}) over {:?} must be {want:?}, not \
             {got:?}. Some(Split) where a pane exists opens a needless pane; None where one \
             exists makes the command do nothing; another pane binds where the user did not \
             look",
            tree.layout()
        );
    }
}

/// Neovim's window handles as `active_win` reads them in U7: P1 shows A and P2 shows B. C is a
/// window neither pane shows.
const A: i64 = 1000;
const B_WIN: i64 = 1001;
const C: i64 = 1002;

/// The ticket of the `FocusWin` the click in U7 queued.
const TICKET: u64 = 7;

fn both_bound(pane: PaneId) -> bool {
    pane == P1 || pane == P2
}

/// A request for P2 made while Neovim was on A and P1 was active.
fn clicked_p2_from_a() -> PendingFocus {
    let mut pending = PendingFocus::default();
    pending.request(P2, B_WIN, Some(A), Some(P1), TICKET);
    assert_eq!(
        (pending.pane(), pending.ticket()),
        (Some(P2), Some(TICKET)),
        "a click on P2 (window B) while Neovim is on A must leave P2 pending under its FocusWin's \
         ticket; None means the request was never recorded, so every hold below holds nothing"
    );
    pending
}

/// U7: a pending focus request holds its pane against wakes that still read the window
/// Neovim was on at the request, and ends on any other window or an unbound pane, from GNOME's
/// `tests/pending_focus.rs` F1 to F6.
#[test]
fn a_pending_focus_holds_until_neovim_reports_another_window() {
    let mut f1 = clicked_p2_from_a();
    let holds = [
        f1.hold(Some(A), false, both_bound),
        f1.hold(Some(A), false, both_bound),
    ];
    assert_eq!(
        (holds, f1.pane()),
        ([FocusHold::Hold, FocusHold::Hold], Some(P2)),
        "F1: wakes still reading A must hold P2, however many land before Neovim moves; Follow \
         lets a wake set the active pane back to A's"
    );

    let mut f2 = clicked_p2_from_a();
    let hold = f2.hold(Some(B_WIN), false, both_bound);
    assert_eq!(
        (hold, f2.pane()),
        (FocusHold::Follow, None),
        "F2: a wake reading B, the clicked window, is Neovim's report of the move: Follow and \
         the request dropped. Hold means a window other than A is held as unmoved"
    );

    let mut f3 = clicked_p2_from_a();
    let sequence = [
        f3.hold(Some(A), false, both_bound),
        f3.hold(Some(B_WIN), false, both_bound),
        f3.hold(Some(A), false, both_bound),
    ];
    assert_eq!(
        sequence,
        [FocusHold::Hold, FocusHold::Follow, FocusHold::Follow],
        "F3: after Neovim reported B, a move back to A is Neovim's own and must be followed; a \
         last Hold means the request outlived Neovim's report"
    );

    let mut f4 = clicked_p2_from_a();
    let hold = f4.hold(Some(C), false, both_bound);
    assert_eq!(
        (hold, f4.pane()),
        (FocusHold::Follow, None),
        "F4: a wake reading C, neither A nor B, is a move Neovim made since: Follow and dropped"
    );

    let mut f5 = clicked_p2_from_a();
    f5.request(P1, A, Some(A), Some(P2), TICKET + 1);
    let pane = f5.pane();
    let hold = f5.hold(Some(A), false, both_bound);
    assert_eq!(
        (pane, hold),
        (None, FocusHold::Follow),
        "F5: a click on P1 while Neovim is already on its window A replaces the earlier request \
         and leaves nothing pending. Some(1) is a request no wake can predate; Some(2) kept the \
         earlier click"
    );

    let mut f6 = clicked_p2_from_a();
    let hold = f6.hold(Some(A), false, |pane| pane == P1);
    assert_eq!(
        (hold, f6.pane()),
        (FocusHold::Follow, None),
        "F6: with P2 no longer bound the request must be dropped and the wake follow Neovim; Hold \
         keeps a pane active that is gone"
    );
}

/// U7b: F7, a request whose `FocusWin` Neovim refused while still on the old window gives the
/// active pane back to the pane active before it, and ends.
#[test]
fn a_refused_focus_gives_back_the_previous_pane() {
    let mut pending = clicked_p2_from_a();
    let hold = pending.hold(Some(A), true, both_bound);
    assert_eq!(
        hold,
        FocusHold::Refused(Some(P1)),
        "F7: Neovim refused the FocusWin while still on A, so the hold must answer \
         Refused(Some(1)), the pane active before the click, not {hold:?}. Hold keeps P2 active \
         on a window Neovim never entered until its window next moves"
    );
    let after = (pending.pane(), pending.hold(Some(A), true, both_bound));
    assert_eq!(
        after,
        (None, FocusHold::Follow),
        "F7: the refusal ends the request: nothing pending, and the next wake follows Neovim; \
         got {after:?}"
    );
}

/// U8: the first pane binds to Neovim's active window once a flush reported its grid, and to
/// no other window, from GNOME's `pane_view/initial.rs` G1 to G3.
#[test]
fn the_first_pane_binds_only_the_active_window() {
    let cases: [InitialRow; 3] = [
        (
            "G1: the active window binds, though another has a lower grid",
            Some(1001),
            &[(2, 1000), (3, 1001)],
            Some((1001, 3)),
        ),
        (
            "G2: no active window is known yet",
            None,
            &[(2, 1000)],
            None,
        ),
        (
            "G3: an active window that outran the flush adding it",
            Some(1001),
            &[(2, 1000)],
            None,
        ),
    ];
    for (desc, active_win, windows, want) in cases {
        let snapshot = Snapshot {
            active_win,
            windows: windows
                .iter()
                .map(|&(grid, win)| {
                    (
                        grid,
                        WinInfo {
                            grid,
                            win,
                            ..WinInfo::default()
                        },
                    )
                })
                .collect::<HashMap<u64, WinInfo>>(),
            ..Snapshot::default()
        };
        let got = pick_initial_window(&snapshot);
        assert_eq!(
            got, want,
            "{desc}: active_win {active_win:?} over (grid, win) {windows:?} must bind {want:?}, \
             not {got:?}: another window means the first pane types where Neovim's focus is not"
        );
    }
}

/// U9: after a restart, each split's session still running goes back once, in ascending id
/// order, then the drawer when it was open, its session dead or not, from GNOME's
/// `liveness_ui.rs` `terminal_restore`.
#[test]
fn terminal_restore_puts_live_splits_back_then_the_drawer() {
    let t = TerminalId;
    let cases: [TerminalRestoreRow; 4] = [
        (
            "live splits once, ascending, then the drawer",
            vec![t(9), t(7), t(9)],
            true,
            vec![t(7), t(8), t(9)],
            vec![
                TerminalRestore::Split(t(7)),
                TerminalRestore::Split(t(9)),
                TerminalRestore::Drawer,
            ],
        ),
        (
            "a split whose session died is dropped",
            vec![t(7), t(8)],
            false,
            vec![t(8)],
            vec![TerminalRestore::Split(t(8))],
        ),
        (
            "the drawer even when its session died",
            vec![],
            true,
            vec![],
            vec![TerminalRestore::Drawer],
        ),
        (
            "no drawer when it was closed",
            vec![t(7)],
            false,
            vec![t(7)],
            vec![TerminalRestore::Split(t(7))],
        ),
    ];
    for (desc, splits, drawer_open, live, want) in cases {
        let got = terminal_restore(&splits, drawer_open, &live);
        assert_eq!(
            got, want,
            "{desc}: terminal_restore({splits:?}, drawer {drawer_open}, live {live:?}) must be \
             {want:?}, not {got:?}. The drawer before a split puts that split inside the drawer; \
             a dead session in a step binds nothing"
        );
    }
}

/// U10: the sessions the pane area shows: every bound pane's, the zoomed pane's alone while it
/// is bound, and every pane's again when the zoomed id is bound to nothing, from GNOME's
/// `tests/wake_pass.rs` G7 and G8. Core has no tab selection, so G6 has no row.
#[test]
fn shown_terminals_follow_the_zoom() {
    let binding = |id: PaneId, win: i64, terminal: Option<u64>| PaneBinding {
        id,
        win,
        grid: None,
        terminal: terminal.map(TerminalId),
    };
    let layout = |zoomed: Option<PaneId>| PaneLayout {
        panes: vec![
            binding(P1, 1000, Some(7)),
            binding(P2, 1001, Some(8)),
            binding(P3, 1002, None),
        ],
        zoomed,
        ..PaneLayout::default()
    };
    let both = BTreeSet::from([TerminalId(7), TerminalId(8)]);
    let cases = [
        ("G8: no zoom shows every pane's session", None, both.clone()),
        (
            "G7: a zoom on 1 shows its session alone",
            Some(P1),
            BTreeSet::from([TerminalId(7)]),
        ),
        (
            "a zoom on a pane bound to nothing shows every session",
            Some(ABSENT),
            both,
        ),
    ];
    for (desc, zoomed, want) in cases {
        let got = layout(zoomed).shown_terminals();
        assert_eq!(
            got, want,
            "{desc}: with panes 1 on session 7, 2 on 8 and 3 on none, zoomed {zoomed:?}, the \
             shown sessions must be {want:?}, not {got:?}. 8 under a zoom on 1 shows a hidden \
             pane's session; an empty set after a missed unzoom blanks the pane area"
        );
    }
}

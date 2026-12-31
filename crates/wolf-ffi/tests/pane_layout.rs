//! Real-nvim integration test for the bridge to core's pane model: `sync_panes`, the
//! `FfiPaneLayout` that `pane_layout` returns, the `pane_*` operations, `place_file`,
//! `place_file_waiting`, `other_pane_window`, and the two floors `wolf_ffi_min_pane_cols` and
//! `wolf_ffi_min_pane_rows`.
//!
//! ## What this asserts
//!
//! - The layout crosses as pre-order columns, a split before its children, with each pane's
//!   window, grid and session in the bound panes' columns, and the windows Neovim has.
//! - Every operation reaches the model: a focus, a resize and a zoom are in the layout when the
//!   call returns; a resize past the smallest pane stops at the floor the bridge answers, over
//!   the area `pane_set_area` reported; the drawer opens, takes a share and closes.
//! - A placed file lands in the active pane, at its line when one is given.
//! - `other_pane_window` answers a split for a lone pane, the neighbour on the preferred side,
//!   and nothing from the drawer.
//! - A pane drag crosses: `pane_may_drag` answers core's rule, `pane_drop_target` the target
//!   over the rectangles it is given, and `pane_move` moves a pane to an edge, an unknown edge
//!   doing nothing.
//! - A gone core answers the neutral layout, and refuses a drag.
//!
//! Each case starts its own core, and reads the model only through [`poll_columns`], which
//! syncs it as a front-end's wake does, or through [`columns`] right after an operation. Windows
//! are joined to `live_windows` and `active_win`, never named by literal handle.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::{live_windows, poll_until, start_attached};
use wolf_ffi::{
    wolf_ffi_min_pane_cols, wolf_ffi_min_pane_rows, wolf_ffi_open_item, FfiPaneLayout,
    WolfCoreHandle,
};

// `orientation`, mirroring the bridge's private table.
const HORIZONTAL: u8 = 0;
const VERTICAL: u8 = 1;
// `restore_phase`
const RESTORE_NONE: u8 = 0;
// `pane_edge`, and the first value past it.
const EDGE_RIGHT: u8 = 1;
const EDGE_UNKNOWN: u8 = 4;

/// Tolerance for the weight and share comparisons.
const EPS: f64 = 1e-9;

/// The pane area F2 reports, in cells.
const AREA_COLS: u16 = 100;
const AREA_ROWS: u16 = 30;

/// The line F3 places a file at, past the cursor's starting line.
const PLACED_LINE: u64 = 3;

/// Every column of one `FfiPaneLayout`, read once each, so a poll can print what it last read.
#[derive(Clone, Debug, PartialEq)]
struct Columns {
    version: u64,
    panes: Vec<u64>,
    orientations: Vec<u8>,
    children: Vec<u32>,
    weights: Vec<f64>,
    drawer: u64,
    active: u64,
    zoomed: u64,
    drawer_share: f64,
    ids: Vec<u64>,
    wins: Vec<i64>,
    grids: Vec<u64>,
    terminals: Vec<u64>,
    restore: u8,
    default_theme: String,
}

impl Columns {
    /// The tree's leaves, depth-first.
    fn leaves(&self) -> Vec<u64> {
        self.panes.iter().copied().filter(|&p| p != 0).collect()
    }

    /// The window bound pane `pane` is bound to, or `0`.
    fn win(&self, pane: u64) -> i64 {
        self.ids
            .iter()
            .position(|&id| id == pane)
            .map_or(0, |i| self.wins[i])
    }

    /// The grid of bound pane `pane`, or `0`.
    fn grid(&self, pane: u64) -> u64 {
        self.ids
            .iter()
            .position(|&id| id == pane)
            .map_or(0, |i| self.grids[i])
    }
}

/// Reads every column of `layout`.
fn columns(layout: &FfiPaneLayout) -> Columns {
    Columns {
        version: layout.version(),
        panes: layout.node_panes(),
        orientations: layout.node_orientations(),
        children: layout.node_children(),
        weights: layout.node_weights(),
        drawer: layout.drawer(),
        active: layout.active(),
        zoomed: layout.zoomed(),
        drawer_share: layout.drawer_share(),
        ids: layout.pane_ids(),
        wins: layout.pane_wins(),
        grids: layout.pane_grids(),
        terminals: layout.pane_terminals(),
        restore: layout.restore(),
        default_theme: layout.default_theme(),
    }
}

/// Polls `sync_panes` then `pane_layout` until `done` accepts the columns, and returns them.
fn poll_columns(handle: &WolfCoreHandle, what: &str, done: impl Fn(&Columns) -> bool) -> Columns {
    poll_until(
        what,
        || {
            handle.sync_panes();
            columns(&handle.pane_layout())
        },
        done,
    )
}

/// Starts a core in `cwd` and polls until its first pane is active and bound to a grid.
fn start_one_pane(cwd: &Path) -> (WolfCoreHandle, Columns) {
    common::pin_default_shell();
    let handle = start_attached(cwd);
    let one = poll_columns(
        &handle,
        "the first pane to bind to a window with a grid and be active",
        |c| c.leaves().len() == 1 && c.active != 0 && c.grid(c.active) != 0,
    );
    (handle, one)
}

/// Sends `pane_split(VERTICAL)` and polls until a pane the layout did not hold is active and
/// bound to a grid. Returns that pane and the columns.
fn split_right(handle: &WolfCoreHandle) -> (u64, Columns) {
    let before = columns(&handle.pane_layout()).leaves();
    handle.pane_split(VERTICAL);
    let after = poll_columns(
        handle,
        &format!("a new pane beside {before:?}, active and bound to a grid"),
        |c| {
            !before.contains(&c.active)
                && c.leaves().contains(&c.active)
                && c.leaves().iter().all(|&p| c.grid(p) != 0)
        },
    );
    (after.active, after)
}

/// Sends `pane_focus(pane)` and polls until it is active with Neovim's current window its own.
fn settle_focus(handle: &WolfCoreHandle, pane: u64) {
    handle.pane_focus(pane);
    poll_until(
        &format!("pane {pane} to be active with Neovim's current window its own"),
        || {
            handle.sync_panes();
            let c = columns(&handle.pane_layout());
            (c.active, c.win(pane), handle.active_win())
        },
        |&(active, win, active_win)| active == pane && win != 0 && win == active_win,
    );
}

/// Sends `pane_toggle_drawer` and polls until the drawer is bound to a grid and active.
fn open_drawer(handle: &WolfCoreHandle) -> Columns {
    handle.pane_toggle_drawer();
    poll_columns(handle, "the drawer to bind to a grid and be active", |c| {
        c.drawer != 0 && c.active == c.drawer && c.grid(c.drawer) != 0
    })
}

/// Whether `got` and `want` have the same length and agree within [`EPS`].
fn near(got: &[f64], want: &[f64]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() < EPS)
}

/// A fresh temp cwd, canonical, so a placed path reads as the panes report it.
fn canonical_cwd() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let cwd = std::fs::canonicalize(tmp.path()).expect("failed to canonicalize the temp cwd");
    (tmp, cwd)
}

/// The basename of Neovim's current file.
fn current_basename(handle: &WolfCoreHandle) -> Option<String> {
    Path::new(&handle.current_file())
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
}

/// Polls, syncing the model, until Neovim's current file is `name`.
fn wait_current(handle: &WolfCoreHandle, name: &str, what: &str) {
    poll_until(
        what,
        || {
            handle.sync_panes();
            current_basename(handle)
        },
        |seen| seen.as_deref() == Some(name),
    );
}

/// F1: one pane, then a split, cross as pre-order columns.
#[test]
fn the_layout_crosses_as_pre_order_columns() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let (_tmp, cwd) = canonical_cwd();
    let (handle, one) = start_one_pane(&cwd);
    let p1 = one.active;
    assert!(
        one.panes == vec![p1]
            && one.children == vec![0]
            && one.orientations == vec![0]
            && near(&one.weights, &[1.0])
            && one.ids == vec![p1]
            && one.version > 0,
        "a lone pane must cross as one leaf node of weight 1 and one bound pane, at a version \
         above 0; read {one:?}"
    );

    let (p2, two) = split_right(&handle);
    let live: BTreeSet<i64> = live_windows(&handle).iter().map(|&(_, w)| w).collect();
    let bound: BTreeSet<i64> = two.wins.iter().copied().collect();
    let grids_match = two
        .wins
        .iter()
        .zip(&two.grids)
        .all(|(&w, &g)| g != 0 && g == handle.grid_for_win(w));
    assert!(
        two.panes == vec![0, p1, p2] && two.children == vec![2, 0, 0],
        "a Vertical split of {p1} must cross in pre-order as panes [0, {p1}, {p2}] with children \
         [2, 0, 0]; read panes {:?} and children {:?}. The 0 last means a split is pushed after \
         its children",
        two.panes,
        two.children
    );
    assert_eq!(
        two.orientations,
        vec![VERTICAL, 0, 0],
        "the root split of pane_split(VERTICAL) must cross as VERTICAL ({VERTICAL}), and each \
         leaf as 0; HORIZONTAL ({HORIZONTAL}) at the root means the orientation was mismapped"
    );
    assert!(
        near(&two.weights, &[1.0, 0.5, 0.5]),
        "the node weights must be the root's 1 then each half's 0.5; read {:?}",
        two.weights
    );
    assert!(
        two.ids == vec![p1, p2]
            && bound == live
            && grids_match
            && two.terminals == vec![0, 0]
            && two.win(p2) == handle.active_win(),
        "the bound panes must be [{p1}, {p2}] on Neovim's live windows {live:?}, each with its \
         window's grid and no session, {p2} on Neovim's current window {}; read ids {:?}, wins \
         {:?}, grids {:?} and terminals {:?}. Wins equal to the ids mean the window column \
         answers pane ids",
        handle.active_win(),
        two.ids,
        two.wins,
        two.grids,
        two.terminals
    );
    assert!(
        two.active == p2 && two.zoomed == 0 && two.drawer == 0 && two.restore == RESTORE_NONE,
        "the split's pane {p2} must be active, with no zoom, no drawer and restore NONE \
         ({RESTORE_NONE}); read active {}, zoomed {}, drawer {} and restore {}",
        two.active,
        two.zoomed,
        two.drawer,
        two.restore
    );
    handle.shutdown();
}

/// F2: every operation reaches the model.
#[test]
fn the_operations_reach_the_model() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let (_tmp, cwd) = canonical_cwd();
    let (handle, one) = start_one_pane(&cwd);
    let p1 = one.active;
    let (p2, _) = split_right(&handle);
    let min_cols = f64::from(wolf_ffi_min_pane_cols());
    let min_rows = f64::from(wolf_ffi_min_pane_rows());

    handle.pane_focus(p1);
    let focused = columns(&handle.pane_layout());
    assert_eq!(
        focused.active, p1,
        "pane_focus({p1}) must make it active when the call returns, with no sync; read {} \
         ({p2} is the pane active before)",
        focused.active
    );
    settle_focus(&handle, p1);

    handle.pane_resize(Vec::new(), 0, 0.25);
    let resized = columns(&handle.pane_layout()).weights;
    assert!(
        near(&resized, &[1.0, 0.25, 0.75]),
        "pane_resize([], 0, 0.25) must give the root's children 0.25 and 0.75; read {resized:?}. \
         0.75 then 0.25 means the fraction went to the right child"
    );

    handle.pane_toggle_zoom();
    let zoomed = columns(&handle.pane_layout()).zoomed;
    handle.pane_toggle_zoom();
    let unzoomed = columns(&handle.pane_layout()).zoomed;
    assert_eq!(
        (zoomed, unzoomed),
        (p1, 0),
        "pane_toggle_zoom twice must zoom the active pane {p1}, then unzoom; read (zoomed, then) \
         ({zoomed}, {unzoomed})"
    );

    handle.pane_set_area(AREA_COLS, AREA_ROWS);
    handle.pane_resize(Vec::new(), 0, 0.0);
    let floored = columns(&handle.pane_layout()).weights;
    let floor = min_cols / f64::from(AREA_COLS);
    assert!(
        near(&floored, &[1.0, floor, 1.0 - floor]),
        "in a reported {AREA_COLS}-column area, a resize to 0 must stop at the left pane's \
         {min_cols} columns, weights [1, {floor}, {}]; read {floored:?}. A left weight near 0 \
         means the area never reached the model",
        1.0 - floor
    );

    let drawer = open_drawer(&handle).drawer;
    handle.pane_resize_drawer(0.5);
    let half = columns(&handle.pane_layout()).drawer_share;
    handle.pane_resize_drawer(0.99);
    let clamped = columns(&handle.pane_layout()).drawer_share;
    let ceiling = 1.0 - min_rows / f64::from(AREA_ROWS);
    assert!(
        (half - 0.5).abs() < EPS && (clamped - ceiling).abs() < EPS,
        "pane_resize_drawer(0.5) must give a share of 0.5, and 0.99 the {ceiling} that leaves \
         the editor {min_rows} of {AREA_ROWS} rows; read {half} then {clamped}"
    );

    handle.pane_close();
    let closed = poll_columns(&handle, "pane_close to close the active drawer", |c| {
        c.drawer == 0
    });
    assert_eq!(
        closed.leaves(),
        vec![p1, p2],
        "pane_close with the drawer {drawer} active must close it alone, leaving the editor \
         panes; read {closed:?}"
    );
    handle.shutdown();
}

/// F3: a placed file lands in the active pane, at its line when one is given.
#[test]
fn a_placed_file_lands_in_the_active_pane() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let (_tmp, cwd) = canonical_cwd();
    let write = |name: &str, body: &str| {
        let path = cwd.join(name);
        std::fs::write(&path, body).unwrap_or_else(|e| panic!("writing {name}: {e}"));
        path.to_string_lossy().into_owned()
    };
    let first = write("first.md", "# first\n");
    let lines = write("lines.md", "one\ntwo\nthree\nfour\nfive\n");
    let waited = write("waited.md", "# waited\n");
    let (handle, _) = start_one_pane(&cwd);

    handle.place_file(first, 0, 0);
    wait_current(
        &handle,
        "first.md",
        "place_file(first.md, 0, 0) to make it current",
    );

    handle.place_file(lines, PLACED_LINE, 0);
    wait_current(
        &handle,
        "lines.md",
        "place_file(lines.md, 3, 0) to make it current",
    );
    let line = poll_until(
        "the placed file's cursor to reach its line",
        || {
            handle.sync_panes();
            handle.window_cursor(handle.active_win()).line()
        },
        |&line| u64::from(line) == PLACED_LINE,
    );
    assert_eq!(
        u64::from(line),
        PLACED_LINE,
        "place_file(lines.md, {PLACED_LINE}, 0) must put the cursor on line {PLACED_LINE}"
    );

    let item = wolf_ffi_open_item(waited.clone());
    handle.place_file_waiting(waited, 0, 0, &item);
    wait_current(
        &handle,
        "waited.md",
        "place_file_waiting(waited.md, 0, 0, item) to make it current",
    );
    handle.shutdown();
}

/// F4: the other-pane window is a split for a lone pane, the neighbour on the preferred side,
/// and nothing from the drawer.
#[test]
fn the_other_pane_window() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let (_tmp, cwd) = canonical_cwd();
    let (handle, one) = start_one_pane(&cwd);
    let left = one.active;
    assert_eq!(
        handle.other_pane_window(true),
        Some(0),
        "a lone pane must answer Some(0), a split"
    );

    let (middle, _) = split_right(&handle);
    let (right, three) = split_right(&handle);
    assert_eq!(
        three.leaves(),
        vec![left, middle, right],
        "premise: two Vertical splits from the active pane must read three leaves in a row"
    );
    handle.pane_focus(middle);
    let (right_win, left_win) = (three.win(right), three.win(left));
    let answers = (
        handle.other_pane_window(true),
        handle.other_pane_window(false),
    );
    assert_eq!(
        answers,
        (Some(right_win), Some(left_win)),
        "from the middle of three, preferring the right must answer the right pane's window \
         {right_win} and the left the left pane's {left_win}"
    );

    settle_focus(&handle, middle);
    open_drawer(&handle);
    assert_eq!(
        handle.other_pane_window(true),
        None,
        "the drawer active must answer None; Some(0) means none was mapped to a split"
    );
    handle.shutdown();
}

/// F6: a gone core answers the neutral layout.
#[test]
fn a_gone_core_answers_the_neutral_layout() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let (_tmp, cwd) = canonical_cwd();
    let (handle, one) = start_one_pane(&cwd);
    assert!(
        !one.default_theme.is_empty(),
        "premise: the live core's layout names the default its first sync read, so an empty name \
         after shutdown is the neutral layout's; default_theme() answered {:?}",
        one.default_theme
    );
    handle.shutdown();

    let synced = handle.sync_panes();
    let gone = columns(&handle.pane_layout());
    let other = handle.other_pane_window(true);
    assert!(
        !synced
            && gone.version == 0
            && gone.panes.is_empty()
            && gone.orientations.is_empty()
            && gone.children.is_empty()
            && gone.weights.is_empty()
            && gone.ids.is_empty()
            && gone.wins.is_empty()
            && gone.grids.is_empty()
            && gone.terminals.is_empty()
            && gone.active == 0
            && gone.default_theme.is_empty(),
        "after shutdown, sync_panes must answer false and pane_layout the version 0 layout \
         with empty columns and no default, where the live core had published version {}; read \
         {synced} and {gone:?}",
        one.version
    );
    assert_eq!(
        other, None,
        "after shutdown, other_pane_window must answer None; Some(0) would ask for a split"
    );
    assert!(
        !handle.pane_may_drag(one.active),
        "after shutdown, pane_may_drag must refuse every pane"
    );
}

/// F7: a pane drag through the bridge: whether a pane may be dragged, the target over the
/// rectangles a front-end gives, and the move.
#[test]
fn a_pane_drag_crosses_the_bridge() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let (_tmp, cwd) = canonical_cwd();
    let (handle, one) = start_one_pane(&cwd);
    let p1 = one.active;
    assert!(
        !handle.pane_may_drag(p1),
        "pane_may_drag({p1}) must refuse the tree's only pane"
    );
    let (p2, _) = split_right(&handle);
    assert!(
        handle.pane_may_drag(p1) && handle.pane_may_drag(p2) && !handle.pane_may_drag(0),
        "pane_may_drag must allow {p1} and {p2} side by side and refuse 0, which is no pane"
    );

    // The panes side by side; the probe sits 2 points inside p2's right edge, in its right zone
    // for any `DROP_ZONE_SHARE` above 2%, and 20 from the top and bottom edges.
    let panes = vec![p1, p2];
    let rects = vec![0.0, 0.0, 100.0, 40.0, 100.0, 0.0, 100.0, 40.0];
    let right = handle.pane_drop_target(panes, rects, p1, 198.0, 20.0);
    let found = (right.found, right.pane, right.edge);
    let rect = (right.x, right.y, right.w, right.h);
    assert!(
        found == (true, p2, EDGE_RIGHT) && rect == (150.0, 0.0, 50.0, 40.0),
        "a drag of {p1} 2 points inside {p2}'s right edge must target that edge and carry \
         {p2}'s right half (150, 0, 50, 40); read (found, pane, edge) {found:?}, rect {rect:?}"
    );

    handle.pane_move(p1, p2, EDGE_RIGHT);
    let moved = columns(&handle.pane_layout()).leaves();
    assert_eq!(
        moved,
        vec![p2, p1],
        "pane_move({p1}, {p2}, right) must move {p1} right of {p2} when the call returns"
    );
    handle.pane_move(p1, p2, EDGE_UNKNOWN);
    let kept = columns(&handle.pane_layout()).leaves();
    assert_eq!(
        kept,
        vec![p2, p1],
        "pane_move with the unknown edge {EDGE_UNKNOWN} must do nothing; [{p1}, {p2}] means it \
         was read as the left edge"
    );
    handle.shutdown();
}

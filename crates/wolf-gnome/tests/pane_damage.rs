//! Table tests for `wolf_gnome::pane_damage`: which panes a render wake redraws from the
//! samples their last draws painted and the wake's own, and which rows of an editor pane's
//! backing surface a draw repaints from two sets of row versions.
//!
//! A sample here is a grid stamp, or a stamp and the cursor mark a pane showing that grid
//! takes; the rules are generic over the sample, so the pane's real sample type adds nothing.
//!
//! Pure: no display, no Neovim and no compositor. Whether a pane that is not queued draws is
//! `smoke_headless`'s `frame_stats::typing_a_command_line_draws_no_pane_under_cage`.

use std::collections::BTreeMap;

use wolf_gnome::layout::PaneId;
use wolf_gnome::pane_damage::{cursor_mark, panes_to_redraw, rows_to_rebuild};

const P1: PaneId = 1;
const P2: PaneId = 2;
const P3: PaneId = 3;

/// The grid each pane of the cursor cases shows.
const P1_GRID: u64 = 2;
const P2_GRID: u64 = 3;

/// A map of pane samples, from `(pane, sample)` pairs.
fn samples<S>(pairs: impl IntoIterator<Item = (PaneId, S)>) -> BTreeMap<PaneId, S> {
    pairs.into_iter().collect()
}

#[test]
fn an_unchanged_sample_redraws_no_pane() {
    let painted = samples([(P1, 5_u64), (P2, 7)]);
    let current = painted.clone();
    let redraw = panes_to_redraw(&painted, &current);
    assert_eq!(
        redraw,
        Vec::<PaneId>::new(),
        "painted {painted:?} and current {current:?} are equal, so no pane should redraw; got \
         {redraw:?}. A non-empty list means a pane redraws on a wake that moved nothing it paints"
    );
}

#[test]
fn a_moved_stamp_redraws_its_pane_alone() {
    let painted = samples([(P1, 5_u64), (P2, 7)]);
    let current = samples([(P1, 5_u64), (P2, 8)]);
    let redraw = panes_to_redraw(&painted, &current);
    assert_eq!(
        redraw,
        vec![P2],
        "painted {painted:?}, current {current:?}: only pane {P2}'s stamp moved, want [{P2}], got \
         {redraw:?}. An empty list means a moved stamp is missed; [{P1}, {P2}] means an unmoved \
         pane redraws with it"
    );
}

#[test]
fn a_pane_with_no_painted_sample_redraws() {
    let painted = samples([(P1, 5_u64)]);
    let current = samples([(P1, 5_u64), (P3, 9)]);
    let redraw = panes_to_redraw(&painted, &current);
    assert_eq!(
        redraw,
        vec![P3],
        "painted {painted:?}, current {current:?}: pane {P3} has never drawn, want [{P3}], got \
         {redraw:?}. An empty list means a pane with no painted sample is never queued; \
         [{P1}, {P3}] means pane {P1}'s unchanged sample redraws too"
    );
}

#[test]
fn the_cursor_marks_only_the_pane_showing_its_grid() {
    let mark = (4_usize, 7_usize);
    let on_grid = cursor_mark(Some(2), 2, mark);
    assert_eq!(
        on_grid,
        Some(mark),
        "a pane showing grid 2 with the cursor on grid 2 should carry the mark {mark:?}; got \
         {on_grid:?}"
    );
    let other_grid = cursor_mark(Some(3), 2, mark);
    assert_eq!(
        other_grid, None,
        "a pane showing grid 3 with the cursor on grid 2 should carry no mark; got {other_grid:?}, \
         so a cursor move on grid 2 would redraw this pane"
    );
    let no_grid = cursor_mark(None, 2, mark);
    assert_eq!(
        no_grid, None,
        "a pane bound to no grid, with the cursor on grid 2, should carry no mark; got {no_grid:?}"
    );
}

/// The samples of panes 1 and 2, on grids [`P1_GRID`] and [`P2_GRID`] at fixed stamps, with
/// the cursor at `(grid, row, col)`.
fn cursor_samples(cursor: (u64, usize, usize)) -> BTreeMap<PaneId, (u64, Option<(usize, usize)>)> {
    let (grid, row, col) = cursor;
    samples([
        (P1, (5, cursor_mark(Some(P1_GRID), grid, (row, col)))),
        (P2, (7, cursor_mark(Some(P2_GRID), grid, (row, col)))),
    ])
}

#[test]
fn a_cursor_move_within_one_grid_redraws_that_pane_alone() {
    let start = cursor_samples((P1_GRID, 0, 0));
    let moved = cursor_samples((P1_GRID, 0, 1));
    let within = panes_to_redraw(&start, &moved);
    assert_eq!(
        within,
        vec![P1],
        "the cursor moved from (0, 0) to (0, 1) on grid {P1_GRID}, which pane {P1} shows; want \
         [{P1}], got {within:?}. [{P1}, {P2}] means pane {P2}, on grid {P2_GRID}, carries the \
         cursor too; [] means the move changes no sample. Samples: {start:?} then {moved:?}"
    );
    let across = cursor_samples((P2_GRID, 0, 0));
    let crossed = panes_to_redraw(&moved, &across);
    assert_eq!(
        crossed,
        vec![P1, P2],
        "the cursor moved from grid {P1_GRID} to grid {P2_GRID}; want both panes [{P1}, {P2}], \
         the one it left and the one it entered, got {crossed:?}. Samples: {moved:?} then \
         {across:?}"
    );
}

#[test]
fn every_row_rebuilds_on_a_bare_surface() {
    let rows = rows_to_rebuild(None, &[4, 4, 4]);
    assert_eq!(
        rows,
        vec![0, 1, 2],
        "nothing is painted, so every row of versions [4, 4, 4] should rebuild; got {rows:?}"
    );
}

#[test]
fn matching_versions_rebuild_no_row() {
    let rows = rows_to_rebuild(Some(&[4, 5, 6]), &[4, 5, 6]);
    assert_eq!(
        rows,
        Vec::<usize>::new(),
        "painted and current versions are both [4, 5, 6], so no row should rebuild; got {rows:?}"
    );
}

#[test]
fn a_moved_version_rebuilds_its_row_alone() {
    let rows = rows_to_rebuild(Some(&[4, 5, 6]), &[4, 9, 6]);
    assert_eq!(
        rows,
        vec![1],
        "painted [4, 5, 6], current [4, 9, 6]: only row 1 moved, want [1], got {rows:?}. [] means \
         a moved row is missed; [0, 1, 2] means every row rebuilds"
    );
}

#[test]
fn a_lower_version_rebuilds_its_row() {
    let rows = rows_to_rebuild(Some(&[7, 7]), &[7, 3]);
    assert_eq!(
        rows,
        vec![1],
        "painted [7, 7], current [7, 3]: row 1's version differs, lower, want [1], got {rows:?}. \
         [] means only a newer version counts as a change"
    );
}

#[test]
fn rows_the_surface_lacks_rebuild() {
    let rows = rows_to_rebuild(Some(&[4]), &[4, 4, 4]);
    assert_eq!(
        rows,
        vec![1, 2],
        "painted [4], current [4, 4, 4]: rows 1 and 2 were never painted, want [1, 2], got \
         {rows:?}. [] means a row the surface lacks is skipped"
    );
}

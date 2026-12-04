//! Which panes a render wake redraws, and which rows of an editor pane's backing surface a draw
//! repaints. Pure: no GTK, no Cairo and no core.
//!
//! Its pure seams are `panes_to_redraw`, `cursor_mark` and `rows_to_rebuild`.

use std::collections::BTreeMap;

use crate::layout::PaneId;

/// The panes of `current` to redraw, ascending: each whose sample differs from the one `painted`
/// holds for it, and each `painted` holds none for.
#[must_use]
pub fn panes_to_redraw<S: PartialEq>(
    painted: &BTreeMap<PaneId, S>,
    current: &BTreeMap<PaneId, S>,
) -> Vec<PaneId> {
    current
        .iter()
        .filter(|&(id, sample)| painted.get(id) != Some(sample))
        .map(|(&id, _)| id)
        .collect()
}

/// The cursor as a pane showing `grid` samples it: `mark` when the cursor is on that grid, else
/// `None`, so a cursor move changes the samples of the panes it leaves and enters alone.
#[must_use]
pub fn cursor_mark<M>(grid: Option<u64>, cursor_grid: u64, mark: M) -> Option<M> {
    (grid == Some(cursor_grid)).then_some(mark)
}

/// The rows of `current` to repaint over a surface painted at `painted`, ascending: every row
/// when nothing is painted, else each whose version differs from `painted`'s or that `painted`
/// lacks. Unequal rather than newer, so the rule holds whatever order versions come in.
#[must_use]
pub fn rows_to_rebuild(painted: Option<&[u64]>, current: &[u64]) -> Vec<usize> {
    let Some(painted) = painted else {
        return (0..current.len()).collect();
    };
    current
        .iter()
        .enumerate()
        .filter(|&(row, version)| painted.get(row) != Some(version))
        .map(|(row, _)| row)
        .collect()
}

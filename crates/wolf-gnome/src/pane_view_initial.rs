//! Binding the tab's first pane: to Neovim's active window, once a flush reports that window's
//! visible grid, and to no other window.
//!
//! Its pure seam is `pick_initial_window`.

use std::rc::Rc;

use wolf_core::Snapshot;

use super::{PaneInner, PaneWidgets};

/// The lowest grid id that is an editor WINDOW grid. Grid 1 is the outer/global
/// grid (cmdline + messages); window content lives on grids `>= 2`.
const MIN_WINDOW_GRID: u64 = 2;

impl PaneInner {
    /// Creates the first pane (reusing [`super::FIRST_PANE_ID`], the tree root) once the
    /// active window's grid (`>= 2`) appears. No-op once any pane exists.
    pub(super) fn ensure_initial_pane(self: &Rc<Self>) {
        if !self.panes.borrow().is_empty() {
            return;
        }
        let win_grid = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            pick_initial_window(&core.read_snapshot())
        };
        let Some((win, grid)) = win_grid else {
            return;
        };
        let id = self.alloc_pane_id();
        let area = self.make_pane_area(id);
        self.panes
            .borrow_mut()
            .insert(id, PaneWidgets::new(win, Some(grid), area));
        self.rebuild_pane_area();
        self.set_active_pane(Some(id));
    }
}

/// Picks the window to bind the first pane to: the window `active_win` names, once a
/// flush has reported its visible window grid, else `None`.
///
/// It never falls back to another window: `wolf_active_win` can arrive before the flush
/// that adds its window, and the wake that flush brings binds the active one.
fn pick_initial_window(snap: &Snapshot) -> Option<(i64, u64)> {
    let aw = snap.active_win?;
    snap.windows
        .values()
        .find(|w| w.win == aw && w.grid >= MIN_WINDOW_GRID && !w.hidden)
        .map(|w| (w.win, w.grid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wolf_core::WinInfo;

    /// One [`pick_initial_window`] row: the snapshot's active window and its window grids
    /// as `(grid, win)` pairs, and the binding the first pane must get.
    struct InitialWindowCase {
        desc: &'static str,
        active_win: Option<i64>,
        windows: &'static [(u64, i64)],
        want: Option<(i64, u64)>,
    }

    /// How many named rows the initial-window table carries — the ARRAY'S length, for the
    /// reason `NAMED_PAYLOAD_ROWS` in `pane_view_preview.rs` is.
    const NAMED_INITIAL_WINDOW_ROWS: usize = 3;

    /// The active window binds, and nothing else does while it has no grid.
    const INITIAL_WINDOW_CASES: [InitialWindowCase; NAMED_INITIAL_WINDOW_ROWS] = [
        InitialWindowCase {
            desc: "G1: the active window binds, though another window has a lower grid",
            active_win: Some(1001),
            windows: &[(2, 1000), (3, 1001)],
            want: Some((1001, 3)),
        },
        InitialWindowCase {
            desc: "G2: no active window is known yet, so nothing binds",
            active_win: None,
            windows: &[(2, 1000)],
            want: None,
        },
        InitialWindowCase {
            desc: "G3: a wolf_active_win that outran the flush adding its window binds nothing",
            active_win: Some(1001),
            windows: &[(2, 1000)],
            want: None,
        },
    ];

    /// [`pick_initial_window`] binds the first pane to Neovim's active window only, as
    /// `specs/terminal-panes.md` requires of both front-ends, and refuses every snapshot
    /// in which that window has no grid yet.
    #[test]
    fn pick_initial_window_binds_only_the_active_window() {
        let mut failures = Vec::new();
        for case in &INITIAL_WINDOW_CASES {
            let snap = Snapshot {
                active_win: case.active_win,
                windows: case
                    .windows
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
                    .collect(),
                ..Snapshot::default()
            };
            let got = pick_initial_window(&snap);
            if got != case.want {
                failures.push(format!(
                    "case {}: active_win {:?} over windows {:?} (grid, win) must bind {:?}, got \
                     {got:?}",
                    case.desc, case.active_win, case.windows, case.want
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "pick_initial_window bound a window other than Neovim's active one, so the first \
             pane would type where Neovim's focus is not:\n{}",
            failures.join("\n")
        );
    }
}

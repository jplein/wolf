//! Focus: the terminal drawer's state and the focus bridge across its edge, the window the first
//! pane binds, and a focus request held until Neovim answers it.
//!
//! The drawer lives outside the [`PaneTree`], so it needs a focus bridge of its own: Neovim emits
//! `<C-w>h/j/k/l` as a pure intent and moves nothing, and without [`focus_target`]'s answer a
//! drawer could not be left.

use crate::layout::FocusDir;
use crate::pane_model::{PaneId, PaneRect, PaneTree};
use crate::render::Snapshot;

/// The lowest grid id of an editor window; grid 1 is the outer grid.
const MIN_WINDOW_GRID: u64 = 2;

/// The bounds the focus rules resolve rectangles over. Both consumers of the rectangles,
/// [`PaneTree::neighbor`] and [`bottom_most_leaf`], are scale-invariant, so the unit square
/// answers as any pane area would.
const UNIT: f64 = 1.0;

/// Which pane is the drawer, and which editor leaf was active last.
///
/// [`DrawerState::clear`] empties both: a surviving drawer would keep a drawer open against a
/// Neovim that no longer has it, and a surviving last editor names a pane a restart replaced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawerState {
    drawer: Option<PaneId>,
    last_editor: Option<PaneId>,
}

impl DrawerState {
    /// No drawer and no editor recorded.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            drawer: None,
            last_editor: None,
        }
    }

    /// The drawer's pane, or `None` while it is closed.
    #[must_use]
    pub const fn id(self) -> Option<PaneId> {
        self.drawer
    }

    /// Whether a drawer is bound.
    #[must_use]
    pub const fn is_open(self) -> bool {
        self.drawer.is_some()
    }

    /// Whether `pane` is the bound drawer.
    #[must_use]
    pub fn is_drawer(self, pane: PaneId) -> bool {
        self.drawer == Some(pane)
    }

    /// Binds `pane` as the drawer.
    pub fn bind(&mut self, pane: PaneId) {
        self.drawer = Some(pane);
    }

    /// Unbinds the drawer and forgets the last editor.
    pub fn clear(&mut self) {
        self.drawer = None;
        self.last_editor = None;
    }

    /// Records `pane`, made active, as the last editor when it is a tree leaf (`is_leaf`) and not
    /// the drawer.
    pub fn record_active(&mut self, pane: PaneId, is_leaf: bool) {
        if is_leaf && !self.is_drawer(pane) {
            self.last_editor = Some(pane);
        }
    }

    /// The editor leaf active last, or `None` before one is recorded.
    #[must_use]
    pub const fn last_editor(self) -> Option<PaneId> {
        self.last_editor
    }
}

/// The leaf with the greatest bottom edge, `y + h`; a tie goes to the smallest `x`, then to the
/// smallest id. `None` for no rectangles.
///
/// The `==` comparisons are exact on purpose: two equal edges come from the same tiling
/// arithmetic, so they are bit-identical, and an epsilon would merge distinct rows.
#[must_use]
pub fn bottom_most_leaf(rects: &[(PaneId, PaneRect)]) -> Option<PaneId> {
    let mut best: Option<(PaneId, f64, f64)> = None;
    for &(id, r) in rects {
        let bottom = r.y + r.h;
        let better = match best {
            None => true,
            Some((best_id, best_bottom, best_x)) => {
                bottom > best_bottom
                    || (bottom == best_bottom && r.x < best_x)
                    || (bottom == best_bottom && r.x == best_x && id < best_id)
            }
        };
        if better {
            best = Some((id, bottom, r.x));
        }
    }
    best.map(|(id, _, _)| id)
}

/// Where `<C-w>k` from the drawer goes: the last editor while it is one of `leaves`, else
/// [`bottom_most_leaf`] of `rects`.
#[must_use]
pub fn drawer_up_target(
    state: DrawerState,
    leaves: &[PaneId],
    rects: &[(PaneId, PaneRect)],
) -> Option<PaneId> {
    if let Some(mru) = state.last_editor() {
        if leaves.contains(&mru) {
            return Some(mru);
        }
    }
    bottom_most_leaf(rects)
}

/// The pane a focus move from `origin` in `dir` lands on, or `None` for none.
///
/// 1. From the drawer going up: [`drawer_up_target`].
/// 2. From the drawer any other way: `None`, since the drawer is full width at the bottom.
/// 3. From a tree pane with a neighbour: that neighbour.
/// 4. From a tree pane with none, going down, with the drawer open: the drawer.
/// 5. The same with no drawer: `None`.
/// 6. From a tree pane with none, any other way: `None`. Rule 4's `Down` keeps every other edge
///    move out of the drawer.
#[must_use]
pub fn focus_target(
    tree: &PaneTree,
    origin: PaneId,
    dir: FocusDir,
    state: DrawerState,
) -> Option<PaneId> {
    if state.is_drawer(origin) {
        if dir != FocusDir::Up {
            return None;
        }
        return drawer_up_target(state, &tree.leaves(), &tree.pane_rects(UNIT, UNIT));
    }
    if let Some(target) = tree.neighbor(origin, dir, UNIT, UNIT) {
        return Some(target);
    }
    if dir == FocusDir::Down {
        return state.id();
    }
    None
}

/// The window the first pane binds, with its grid: the window `active_win` names, once a flush
/// has reported its grid, and never another, since `wolf_active_win` can arrive before the flush
/// that adds its window.
#[must_use]
pub fn pick_initial_window(snap: &Snapshot) -> Option<(i64, u64)> {
    initial_window(
        snap.active_win,
        snap.windows
            .values()
            .filter(|w| !w.hidden)
            .map(|w| (w.win, w.grid)),
    )
}

/// [`pick_initial_window`] over `(win, grid)` pairs.
pub(crate) fn initial_window(
    active_win: Option<i64>,
    mut windows: impl Iterator<Item = (i64, u64)>,
) -> Option<(i64, u64)> {
    let aw = active_win?;
    windows.find(|&(win, grid)| win == aw && grid >= MIN_WINDOW_GRID)
}

/// A focus request: the pane made active before Neovim moved to its window, held until Neovim
/// reports another window or answers the request's `FocusWin`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingFocus {
    pane: Option<PaneId>,
    from: Option<i64>,
    previous: Option<PaneId>,
    ticket: Option<u64>,
}

/// What [`PendingFocus::hold`] answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusHold {
    /// Keep the requested pane active.
    Hold,
    /// Follow Neovim's window.
    Follow,
    /// Neovim refused the request: make this pane, active before it, active again when it is
    /// still bound, then follow Neovim's window.
    Refused(Option<PaneId>),
}

impl PendingFocus {
    /// The pane a pending request made active, or `None` when nothing is pending.
    #[must_use]
    pub fn pane(self) -> Option<PaneId> {
        self.pane
    }

    /// The ticket of the pending request's `FocusWin`, or `None` when nothing is pending.
    #[must_use]
    pub fn ticket(self) -> Option<u64> {
        self.pane.and(self.ticket)
    }

    /// Records a request to make `pane`, whose window is `win`, active while Neovim's current
    /// window is `current` and `previous` is active, its `FocusWin` sent under `ticket`. It
    /// replaces any earlier request. With Neovim already on `win` nothing is pending, since no
    /// later report can read an older window.
    pub fn request(
        &mut self,
        pane: PaneId,
        win: i64,
        current: Option<i64>,
        previous: Option<PaneId>,
        ticket: u64,
    ) {
        let pending = current != Some(win);
        *self = Self {
            pane: pending.then_some(pane),
            from: current,
            previous,
            ticket: pending.then_some(ticket),
        };
    }

    /// Gives the pending request the ticket its `FocusWin` was queued under, once core knows it.
    pub(crate) fn set_ticket(&mut self, ticket: u64) {
        if self.pane.is_some() {
            self.ticket = Some(ticket);
        }
    }

    /// Whether a sync that reads `active_win` keeps the requested pane active.
    ///
    /// `refused` says Neovim refused the `FocusWin` of [`ticket`](Self::ticket). A refusal drops
    /// the request and answers [`FocusHold::Refused`] with the pane active before it. Otherwise
    /// it answers [`FocusHold::Hold`] while `active_win` is the window Neovim was on at the
    /// request and `is_bound` holds for the pane; anything else drops the request and answers
    /// [`FocusHold::Follow`], as does no request at all.
    pub fn hold(
        &mut self,
        active_win: Option<i64>,
        refused: bool,
        is_bound: impl FnOnce(PaneId) -> bool,
    ) -> FocusHold {
        let Some(pane) = self.pane else {
            return FocusHold::Follow;
        };
        if refused {
            let previous = self.previous;
            *self = Self::default();
            return FocusHold::Refused(previous);
        }
        if active_win == self.from && is_bound(pane) {
            return FocusHold::Hold;
        }
        *self = Self::default();
        FocusHold::Follow
    }
}

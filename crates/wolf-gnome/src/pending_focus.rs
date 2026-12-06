//! The pane a click or a placed file made active before Neovim's current window moved there.
//!
//! The pane view makes such a pane active at once, so keys typed before Neovim applies the
//! queued `focus_win` reach it, a terminal's session among them. A render wake that reads
//! Neovim's window from before the request would take the active pane back, so the view asks
//! [`PendingFocus::holds`] before it follows `active_win`.
//!
//! Its pure seam is `PendingFocus`.

use crate::layout::PaneId;

/// A focus request, held until Neovim reports a window other than the one it was on when the
/// request was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingFocus {
    pane: Option<PaneId>,
    from: Option<i64>,
}

impl PendingFocus {
    /// The pane the pending request made active, or `None` when nothing is pending.
    #[must_use]
    pub fn pane(self) -> Option<PaneId> {
        self.pane
    }

    /// Records a request to make `pane`, whose window is `win`, active while Neovim's current
    /// window is `current`, replacing any earlier request. With Neovim already on `win` nothing
    /// is pending, since no wake can read an older window.
    pub fn request(&mut self, pane: PaneId, win: i64, current: Option<i64>) {
        self.pane = (current != Some(win)).then_some(pane);
        self.from = current;
    }

    /// Whether a wake that reads `active_win` as Neovim's current window keeps the requested
    /// pane active rather than follow Neovim: while Neovim still reports the window it was on
    /// at the request and `is_bound` holds for the pane. Any other window is a move Neovim
    /// reported since, so the request is dropped and the wake follows Neovim.
    pub fn holds(
        &mut self,
        active_win: Option<i64>,
        is_bound: impl FnOnce(PaneId) -> bool,
    ) -> bool {
        let Some(pane) = self.pane else {
            return false;
        };
        if active_win == self.from && is_bound(pane) {
            return true;
        }
        self.pane = None;
        false
    }
}

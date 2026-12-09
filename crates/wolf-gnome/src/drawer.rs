//! The drawer divider's arithmetic: where the vertical `gtk::Paned` between the editor tree and
//! the full-width drawer sits for the drawer's share of the pane area, and the share a drag of
//! it leaves.
//!
//! The share is core's: [`wolf_core::PaneLayout`] publishes it, `PaneOp::ResizeDrawer` sets it,
//! and core keeps the drawer outside its pane tree (`specs/pane-model.md`). This module only
//! converts between the share and a paned position.
//!
//! GTK-, Pango- and Cairo-free, so it runs in the fast unit suite with no display server, as
//! [`crate::geometry`] and [`crate::editor_inset`] do.

use crate::geometry;

/// The drawer's share of the pane area: the fraction of the drawer divider's
/// `gtk::Paned` span that the drawer, its end child, takes.
///
/// Built from the share a tab's core publishes, so a drag changes its own tab alone. A new tab
/// starts at [`wolf_core::DRAWER_SHARE`].
///
/// It needs no fraction floor: [`DrawerShare::restored`] refuses a share outside `(0, 1)` and
/// every use of the share is clamped into GTK's `[min_position, max_position]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawerShare(f64);

impl DrawerShare {
    /// The share a new tab's drawer opens at, [`wolf_core::DRAWER_SHARE`].
    #[must_use]
    pub const fn new() -> Self {
        Self(wolf_core::DRAWER_SHARE)
    }

    /// A saved or published share: `share` when it is finite and strictly between 0 and 1, else
    /// [`wolf_core::DRAWER_SHARE`], so a corrupt share never reaches the paned.
    #[must_use]
    pub fn restored(share: f64) -> Self {
        if share.is_finite() && share > 0.0 && share < 1.0 {
            Self(share)
        } else {
            Self::new()
        }
    }

    /// The drawer's fraction of the span, in `[0, 1]`.
    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    /// The paned position this share puts the divider at: the editor tree's height.
    ///
    /// `min` and `max` are the paned's `min_position` and `max_position`, the clamp
    /// that holds both children at their floors; `span` is the paned's height, which
    /// the share is a proportion of. The arithmetic is
    /// [`geometry::divider_position`]'s, at the editor's fraction `1 - share`.
    #[must_use]
    pub fn position(self, min: i32, max: i32, span: i32) -> i32 {
        geometry::divider_position(min, max, span, 1.0 - self.0)
    }

    /// Records a drag that left the divider at `position` of a paned `span` high. A
    /// non-positive `span`, before the first allocation, leaves the share unchanged.
    pub fn drag_to(&mut self, position: i32, span: i32) {
        if let Some(fraction) = geometry::divider_span_fraction(position, span) {
            self.0 = 1.0 - fraction;
        }
    }
}

impl Default for DrawerShare {
    fn default() -> Self {
        Self::new()
    }
}

//! Zoom Pane: which pane is zoomed, what unzooms or re-zooms it, and where a focus move or an
//! other-pane command goes while zoomed. Nothing here reaches Neovim or the tree's weights, so
//! an unzoom shows the layout exactly as it was.

use crate::app_state::PaneRef;
use crate::pane_model::{OtherPaneTarget, PaneId};

/// What happened to the panes, for [`zoomed_after`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomEvent {
    /// Zoom Pane: zoom the active pane, or unzoom.
    Toggle,
    /// A split, from any source, so the new pane shows.
    Split,
    /// The drawer opened.
    DrawerOpen,
    /// A file opened from outside Wolf, so the pane it lands in shows.
    OpenFile,
    /// The panes changed, as after a close.
    PanesChanged,
    /// A focus move, by chord, by a focus request or by Neovim's own window change, to `target`
    /// in the unzoomed layout, or to no pane.
    FocusMove {
        /// The pane the move lands on.
        target: Option<PaneId>,
    },
    /// Toggle Terminal, with `drawer` the open drawer's pane.
    ToggleTerminal {
        /// The drawer's pane, `None` while it is closed.
        drawer: Option<PaneId>,
    },
    /// A restore re-zooms this pane.
    Restore(PaneId),
}

/// The zoomed pane after `event`, or `None` for no zoom.
///
/// `panes` is every pane shown unzoomed, the tree's leaves and the drawer, so the drawer can be
/// zoomed and a lone pane, with nothing to hide, never is. Only the zoomed pane leaving `panes`
/// unzooms on [`ZoomEvent::PanesChanged`]. A focus move unzooms when it has a target other than
/// the zoomed pane, and Toggle Terminal unzooms unless the drawer is the zoomed pane.
/// [`ZoomEvent::Restore`] ignores `zoomed` and `active`.
#[must_use]
pub fn zoomed_after(
    event: ZoomEvent,
    zoomed: Option<PaneId>,
    active: Option<PaneId>,
    panes: &[PaneId],
) -> Option<PaneId> {
    match event {
        ZoomEvent::Toggle => {
            if zoomed.is_some() {
                return None;
            }
            active.filter(|a| panes.contains(a) && panes.len() > 1)
        }
        ZoomEvent::Split | ZoomEvent::DrawerOpen | ZoomEvent::OpenFile => None,
        ZoomEvent::PanesChanged => zoomed.filter(|z| panes.contains(z)),
        ZoomEvent::FocusMove { target } => match target {
            Some(t) if Some(t) != zoomed => None,
            _ => zoomed,
        },
        ZoomEvent::ToggleTerminal { drawer } => zoomed.filter(|z| Some(*z) == drawer),
        ZoomEvent::Restore(p) => Some(p).filter(|p| panes.contains(p) && panes.len() > 1),
    }
}

/// The pane a focus move starts from: the zoomed pane while zoomed, whatever window the move was
/// made in, else `from`.
#[must_use]
pub fn focus_origin(zoomed: Option<PaneId>, from: Option<PaneId>) -> Option<PaneId> {
    zoomed.or(from)
}

/// The other-pane commands' target while `zoomed` is zoomed: a split from a tree pane, the only
/// pane shown, and nothing from the drawer.
#[must_use]
pub fn zoomed_other_pane_target(zoomed: PaneId, drawer: Option<PaneId>) -> Option<OtherPaneTarget> {
    if Some(zoomed) == drawer {
        None
    } else {
        Some(OtherPaneTarget::Split)
    }
}

/// A saved `zoomed` or `focused` reference, mapped onto a restored tab's panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreTarget {
    /// A rebuilt tree leaf.
    Pane(PaneId),
    /// The drawer, once the restore reopens it.
    Drawer,
}

/// What a restored tab zooms and focuses, from [`restore_targets`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoreTargets {
    /// The pane to re-zoom, or `None`.
    pub zoom: Option<RestoreTarget>,
    /// The pane to focus, or `None`.
    pub focus: Option<RestoreTarget>,
}

/// Maps a saved tab's `zoomed` and `focused` onto its restored panes: `Pane(i)` onto
/// `leaf_ids[i]`, where `None` is a leaf the rebuild dropped, and `Drawer` onto the drawer only
/// when it restores open. Anything else maps to `None`. The zoom wins the focus, since focusing a
/// pane the zoom hides would unzoom it.
#[must_use]
pub fn restore_targets(
    zoomed: Option<PaneRef>,
    focused: Option<PaneRef>,
    drawer_open: bool,
    leaf_ids: &[Option<PaneId>],
) -> RestoreTargets {
    let map = |r: Option<PaneRef>| match r? {
        PaneRef::Pane(i) => leaf_ids.get(i).copied().flatten().map(RestoreTarget::Pane),
        PaneRef::Drawer => drawer_open.then_some(RestoreTarget::Drawer),
    };
    let zoom = map(zoomed);
    RestoreTargets {
        zoom,
        focus: zoom.or(map(focused)),
    }
}

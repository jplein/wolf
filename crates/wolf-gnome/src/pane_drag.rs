//! A pane drag's decisions: which press arms one, when its motion starts it, what its release,
//! Escape and a cancelled gesture do, as `specs/pane-model.md#moving-a-pane` gives, and where
//! its ghost of the dragged pane's title strip lies.
//!
//! Whether a pane may be dragged and where it drops are core's [`wolf_core::may_drag_pane`] and
//! [`wolf_core::drop_target`], which the pane view asks and passes in. The view holds an armed
//! press back, so no mouse event of a drag reaches Neovim or a terminal, and delivers it, then
//! its release, when the button comes up short of the threshold, so a click does what it does
//! with no drag.

use gdk::ModifierType;
use wolf_core::{DropTarget, PaneId, PaneRect};

/// The fill over a drop target, in sRGB, drawn at [`DROP_FILL_OPACITY`].
pub const DROP_FILL_RGB: (u8, u8, u8) = (0, 136, 255);

/// The opacity of [`DROP_FILL_RGB`] over a drop target, at which the pane's text stays faintly
/// visible through it.
pub const DROP_FILL_OPACITY: f64 = 0.6;

/// The opacity of a drag's ghost, the copy of the dragged pane's title strip under the pointer,
/// at which the panes under it show through at half strength.
pub const GHOST_OPACITY: f64 = 0.5;

/// The modifiers that arm a drag anywhere in a pane: Control and Alt together. Not Super, since
/// GNOME's window manager takes a Super drag to move the whole window.
pub const DRAG_MODIFIERS: ModifierType = ModifierType::CONTROL_MASK.union(ModifierType::ALT_MASK);

/// Whether a press at pane-local `y` lands on the pane's title strip, the statusbar strip
/// `strip_height` tall along its top.
#[must_use]
pub fn on_title_strip(y: f64, strip_height: f64) -> bool {
    (0.0..strip_height).contains(&y)
}

/// Where a drag's ghost of the dragged pane's title strip lies, as [`ghost`] places it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ghost {
    /// The whole copy, the strip's size, where the pointer puts it.
    pub rect: PaneRect,
    /// The part of `rect` inside the pane area, which the view shows.
    pub visible: PaneRect,
}

/// A press, as the pane view hands it to [`PaneDrag::press`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    /// The pane pressed.
    pub pane: PaneId,
    /// The GDK button number.
    pub button: u32,
    /// Whether it landed on the pane's title strip, as [`on_title_strip`] answers.
    pub on_title_strip: bool,
    /// The modifiers held.
    pub state: ModifierType,
    /// Whether core's `may_drag_pane` allows a drag of `pane`.
    pub may_drag: bool,
    /// Where it landed, in the space the motion and core's drop target are given in.
    pub at: (f64, f64),
}

/// Where a drag stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    /// No press is held and no pane is dragged.
    #[default]
    Idle,
    /// A press on `pane` at `at` is held back, short of the threshold.
    Held {
        /// The pane pressed.
        pane: PaneId,
        /// Where the press landed.
        at: (f64, f64),
    },
    /// `pane` is dragged, over `target`, `None` for none.
    Dragging {
        /// The pane dragged.
        pane: PaneId,
        /// Core's drop target under the pointer.
        target: Option<DropTarget>,
    },
}

/// What a release does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Release {
    /// The release is no drag's, and the view handles it as it would with no drag.
    None,
    /// A held press came up short of the threshold: the view delivers it, then the release.
    Click,
    /// The drag ends over `target`, and the view sends core Move of `pane` there.
    Move {
        /// The pane dragged.
        pane: PaneId,
        /// Where it drops.
        target: DropTarget,
    },
    /// The drag ends over no target, and nothing changes.
    Cancel,
}

/// A pane drag: a primary press on a pane's title strip, or anywhere in it with
/// [`DRAG_MODIFIERS`] held, that core's `may_drag_pane` allows, moved past the threshold along
/// either axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaneDrag {
    /// Where the drag stands.
    phase: Phase,
}

impl PaneDrag {
    /// No drag.
    #[must_use]
    pub const fn new() -> Self {
        Self { phase: Phase::Idle }
    }

    /// Where the drag stands.
    #[must_use]
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether a press is held or a pane dragged, while the view sends Neovim and the terminals
    /// no mouse event.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// The target a drag is over, which the view fills; `None` for none.
    #[must_use]
    pub const fn target(&self) -> Option<DropTarget> {
        match self.phase {
            Phase::Dragging { target, .. } => target,
            Phase::Idle | Phase::Held { .. } => None,
        }
    }

    /// Answers whether `press` arms a drag, which holds it back: the primary button, on the
    /// title strip or with [`DRAG_MODIFIERS`] held, where core allows a drag. A press that arms
    /// none leaves no drag, whatever was held before it.
    pub fn press(&mut self, press: Press) -> bool {
        let armed = press.button == gdk::BUTTON_PRIMARY
            && (press.on_title_strip || press.state.contains(DRAG_MODIFIERS))
            && press.may_drag;
        self.phase = if armed {
            Phase::Held {
                pane: press.pane,
                at: press.at,
            }
        } else {
            Phase::Idle
        };
        armed
    }

    /// The pointer at `(x, y)` with the button down. A held press moved more than `threshold`
    /// along either axis from where it landed starts the drag, as GTK's own drag threshold
    /// does. Answers the pane dragged, `None` while the press is short of the threshold or none
    /// is held.
    pub fn motion(&mut self, x: f64, y: f64, threshold: f64) -> Option<PaneId> {
        match self.phase {
            Phase::Idle => None,
            Phase::Held { pane, at } => {
                if (x - at.0).abs() > threshold || (y - at.1).abs() > threshold {
                    self.phase = Phase::Dragging { pane, target: None };
                    Some(pane)
                } else {
                    None
                }
            }
            Phase::Dragging { pane, .. } => Some(pane),
        }
    }

    /// Records `target`, core's drop target under the pointer, `None` for none, while a pane is
    /// dragged.
    pub fn retarget(&mut self, target: Option<DropTarget>) {
        if let Phase::Dragging { pane, .. } = self.phase {
            self.phase = Phase::Dragging { pane, target };
        }
    }

    /// The button came up: ends the drag, answering what the release does.
    pub fn release(&mut self) -> Release {
        match std::mem::take(&mut self.phase) {
            Phase::Idle => Release::None,
            Phase::Held { .. } => Release::Click,
            Phase::Dragging {
                pane,
                target: Some(target),
            } => Release::Move { pane, target },
            Phase::Dragging { target: None, .. } => Release::Cancel,
        }
    }

    /// A key press of `keyval`. Escape cancels a held press or a drag, answering `true`, so the
    /// view takes the key and the release that follows is no drag's.
    pub fn key(&mut self, keyval: gdk::Key) -> bool {
        keyval == gdk::Key::Escape && self.cancel()
    }

    /// GTK cancelled the gesture, as a press of another button does: drops a held press or a
    /// drag with nothing delivered, answering whether there was one, so the release that
    /// follows is no drag's.
    pub fn cancel(&mut self) -> bool {
        std::mem::take(&mut self.phase) != Phase::Idle
    }
}

/// The ghost of a drag pressed at `press` on the pane whose title strip is `strip`, with the
/// pointer at `pointer`, clipped to `pane_area`: `None` while the pointer is outside `window`,
/// or the ghost wholly outside the pane area. All of them share the pane view's space.
///
/// A press on the strip keeps the point it grabbed under the pointer. A press elsewhere in the
/// pane, which only [`DRAG_MODIFIERS`] arm, keeps its offset from the strip's left edge, and so
/// the pointer's fraction of the pane's width, which the strip spans, and puts the pointer at
/// the strip's vertical middle.
#[must_use]
pub fn ghost(
    press: (f64, f64),
    strip: PaneRect,
    pointer: (f64, f64),
    pane_area: PaneRect,
    window: PaneRect,
) -> Option<Ghost> {
    if !holds(window, pointer) {
        return None;
    }
    let grab_y = if holds(strip, press) {
        press.1 - strip.y
    } else {
        strip.h / 2.0
    };
    let rect = PaneRect {
        x: pointer.0 - (press.0 - strip.x),
        y: pointer.1 - grab_y,
        w: strip.w,
        h: strip.h,
    };
    let left = rect.x.max(pane_area.x);
    let top = rect.y.max(pane_area.y);
    let right = (rect.x + rect.w).min(pane_area.x + pane_area.w);
    let bottom = (rect.y + rect.h).min(pane_area.y + pane_area.h);
    if left < right && top < bottom {
        let visible = PaneRect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        };
        Some(Ghost { rect, visible })
    } else {
        None
    }
}

/// Whether `rect` holds `point`, its left and top edges included and its right and bottom ones
/// not, as [`on_title_strip`] decides a press on the strip.
fn holds(rect: PaneRect, point: (f64, f64)) -> bool {
    (rect.x..rect.x + rect.w).contains(&point.0) && (rect.y..rect.y + rect.h).contains(&point.1)
}

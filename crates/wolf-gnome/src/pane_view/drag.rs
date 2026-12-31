//! A pane drag's glue: the press it holds back, its drop target's fill, its ghost and the move,
//! each decided by [`crate::pane_drag`].
//!
//! A press, its motion and its release reach the pressed pane's own `gtk::GestureDrag` in that
//! pane's coordinates. Each point is taken into the `container`'s space, where every pane's
//! rectangle is read and where the fill and the ghost, children of the tab page's
//! `gtk::Overlay`, are placed, as the completion popup is. GTK cancels the gesture when another
//! button is pressed or the pane area is rebuilt under it, as a restart rebuilds it, and the
//! drag then ends with nothing delivered.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use wolf_core::{DropTarget, PaneOp, PaneRect};

use crate::layout::PaneId;
use crate::pane_drag::{self, PaneDrag, Press, Release};

use super::{px, PaneInner, RGB_MAX};

/// A press [`PaneInner::hold_pane_press`] holds back, delivered as it would be with no drag
/// when it comes up as a click.
#[derive(Clone, Copy)]
pub(super) struct HeldPress {
    /// The pane pressed.
    pane: PaneId,
    /// The GDK button number.
    button: u32,
    /// Where it landed, pane-local.
    at: (f64, f64),
    /// The modifiers held at the press, which it is delivered with.
    state: gdk::ModifierType,
}

impl PaneInner {
    /// Arms a pane drag on a press of `button` at pane-local `at` on `pane_id`, with `state`
    /// held, and holds the press back; `false` when [`PaneDrag::press`] arms none, and the press
    /// is the pane's. An armed press parks keyboard focus on the command-line strip, as a click
    /// does, so that Escape reaches the pane view's key controller.
    pub(super) fn hold_pane_press(
        &self,
        pane_id: PaneId,
        button: u32,
        at: (f64, f64),
        state: gdk::ModifierType,
    ) -> bool {
        self.hide_drop_target();
        let mut drag = PaneDrag::new();
        let armed = self.container_point(pane_id, at).is_some_and(|point| {
            drag.press(Press {
                pane: pane_id,
                button,
                on_title_strip: pane_drag::on_title_strip(at.1, self.font().statusbar.height),
                state,
                may_drag: wolf_core::may_drag_pane(&self.published.borrow(), pane_id),
                at: point,
            })
        });
        self.pane_drag.set(drag);
        let held = HeldPress {
            pane: pane_id,
            button,
            at,
            state,
        };
        self.held_press.set(armed.then_some(held));
        if armed {
            self.cmdline_area.grab_focus();
        }
        armed
    }

    /// Follows a held press or a drag to the gesture's offset `(off_x, off_y)` on `pane_id`,
    /// filling the drop target core gives there and moving the ghost; `false` when none is
    /// held, so the motion is the pane's.
    pub(super) fn follow_pane_drag(
        &self,
        pane_id: PaneId,
        off_x: f64,
        off_y: f64,
        g: &gtk::GestureDrag,
    ) -> bool {
        let mut drag = self.pane_drag.get();
        if !drag.is_active() {
            return false;
        }
        let Some((start_x, start_y)) = g.start_point() else {
            return true;
        };
        let Some((x, y)) = self.container_point(pane_id, (start_x + off_x, start_y + off_y)) else {
            return true;
        };
        let threshold = f64::from(self.container.settings().gtk_dnd_drag_threshold());
        let dragged = drag.motion(x, y, threshold);
        if let Some(pane) = dragged {
            drag.retarget(self.drop_target(pane, (x, y)));
        }
        self.pane_drag.set(drag);
        if let Some(pane) = dragged {
            self.show_drop_target();
            self.show_ghost(pane, (start_x, start_y), (x, y));
        }
        true
    }

    /// Ends a held press or a drag at its release. A click delivers the held press, so the
    /// release that follows is the pane's; a drop over a target moves the dragged pane there
    /// from an idle callback, and one over none changes nothing. Answers whether the release is
    /// the drag's alone.
    pub(super) fn release_pane_drag(self: &Rc<Self>) -> bool {
        let held = self.held_press.take();
        let mut drag = self.pane_drag.get();
        let release = drag.release();
        self.pane_drag.set(drag);
        match release {
            Release::None => false,
            Release::Click => {
                if let Some(held) = held {
                    self.press_pane(held.pane, held.button, held.at, held.state);
                }
                false
            }
            Release::Move { pane, target } => {
                self.hide_drop_target();
                self.hide_ghost();
                // From an idle: a rebuild inside `drag-end` leaves the new paned without the pane
                // hosts, so no later press or wheel reaches a pane.
                let weak = Rc::downgrade(self);
                glib::idle_add_local_once(move || {
                    if let Some(inner) = weak.upgrade() {
                        inner.pane_op(PaneOp::Move {
                            pane,
                            target: target.pane,
                            edge: target.edge,
                        });
                    }
                });
                true
            }
            Release::Cancel => {
                self.hide_drop_target();
                self.hide_ghost();
                true
            }
        }
    }

    /// Cancels a held press or a drag on Escape, `keyval`, answering whether it did, so the key
    /// is taken.
    pub(super) fn cancel_pane_drag_on_key(&self, keyval: gdk::Key) -> bool {
        let mut drag = self.pane_drag.get();
        let taken = drag.key(keyval);
        self.pane_drag.set(drag);
        if taken {
            self.held_press.set(None);
            self.hide_drop_target();
            self.hide_ghost();
        }
        taken
    }

    /// Drops a held press or a drag with nothing delivered, as GTK's cancel of the gesture does.
    pub(super) fn cancel_pane_drag(&self) {
        let mut drag = self.pane_drag.get();
        drag.cancel();
        self.pane_drag.set(drag);
        self.held_press.set(None);
        self.hide_drop_target();
        self.hide_ghost();
    }

    /// Whether a press is held or a pane dragged, while the wheel and a terminal's buttonless
    /// motion send nothing.
    pub(super) fn pane_drag_active(&self) -> bool {
        self.pane_drag.get().is_active()
    }

    /// `pane_id`'s pane-local point `at` in the `container`'s space; `None` while the pane has no
    /// widgets or is not shown.
    fn container_point(&self, pane_id: PaneId, at: (f64, f64)) -> Option<(f64, f64)> {
        let bounds = self
            .panes
            .borrow()
            .get(&pane_id)?
            .area
            .compute_bounds(&self.container)?;
        Some((f64::from(bounds.x()) + at.0, f64::from(bounds.y()) + at.1))
    }

    /// Core's drop target of a drag of `pane` with the pointer at `point`, over every shown
    /// pane's rectangle in the `container`'s space.
    fn drop_target(&self, pane: PaneId, point: (f64, f64)) -> Option<DropTarget> {
        let rects: Vec<(PaneId, PaneRect)> = self
            .panes
            .borrow()
            .iter()
            .filter_map(|(id, p)| Some((*id, pane_rect(&p.area.compute_bounds(&self.container)?))))
            .collect();
        wolf_core::drop_target(&self.published.borrow(), &rects, pane, point)
    }

    /// Places the fill over the drag's target, or hides it while the drag is over none.
    fn show_drop_target(&self) {
        let Some(target) = self.pane_drag.get().target() else {
            self.hide_drop_target();
            return;
        };
        let rect = target.rect;
        self.drop_area.set_margin_start(px(rect.x));
        self.drop_area.set_margin_top(px(rect.y));
        self.drop_area.set_content_width(px(rect.w));
        self.drop_area.set_content_height(px(rect.h));
        self.drop_area.set_visible(true);
    }

    /// Hides the drop target's fill.
    fn hide_drop_target(&self) {
        self.drop_area.set_visible(false);
    }

    /// Shows the ghost of `pane`'s title strip where [`pane_drag::ghost`] places it for a press
    /// at pane-local `press` and the pointer at `pointer` in the `container`'s space, or hides
    /// it where that places none.
    fn show_ghost(&self, pane: PaneId, press: (f64, f64), pointer: (f64, f64)) {
        let bounds = self
            .panes
            .borrow()
            .get(&pane)
            .and_then(|p| p.area.compute_bounds(&self.container));
        let area = self.pane_area.compute_bounds(&self.container);
        let window = self
            .container
            .root()
            .and_then(|root| root.compute_bounds(&self.container));
        let placed = match (bounds, area, window) {
            (Some(bounds), Some(area), Some(window)) => {
                let strip = PaneRect {
                    h: self.font().statusbar.height,
                    ..pane_rect(&bounds)
                };
                let press = (strip.x + press.0, strip.y + press.1);
                pane_drag::ghost(press, strip, pointer, pane_rect(&area), pane_rect(&window))
            }
            _ => None,
        };
        let Some(ghost) = placed else {
            self.hide_ghost();
            return;
        };
        // Whole pixels outwards, which stay inside the pane area, whose edges are whole pixels.
        let (x0, y0) = (ghost.visible.x.floor(), ghost.visible.y.floor());
        let x1 = (ghost.visible.x + ghost.visible.w).ceil();
        let y1 = (ghost.visible.y + ghost.visible.h).ceil();
        self.ghost
            .set(Some((pane, (ghost.rect.x - x0, ghost.rect.y - y0))));
        self.ghost_area.set_margin_start(px(x0));
        self.ghost_area.set_margin_top(px(y0));
        self.ghost_area.set_content_width(px(x1 - x0));
        self.ghost_area.set_content_height(px(y1 - y0));
        self.ghost_area.set_visible(true);
        self.ghost_area.queue_draw();
    }

    /// Hides the ghost.
    fn hide_ghost(&self) {
        self.ghost.set(None);
        self.ghost_area.set_visible(false);
    }

    /// Paints the ghost: the dragged pane's title strip, its top-left corner where the last
    /// motion placed it, at [`pane_drag::GHOST_OPACITY`]; nothing while no ghost is shown.
    pub(super) fn draw_ghost(&self, cr: &cairo::Context) {
        let Some((pane, (x, y))) = self.ghost.get() else {
            return;
        };
        cr.push_group();
        cr.translate(x, y);
        self.draw_strip_copy(cr, pane);
        cr.pop_group_to_source()
            .expect("cairo pop failed after the ghost");
        cr.paint_with_alpha(pane_drag::GHOST_OPACITY)
            .expect("cairo ghost paint failed");
    }
}

/// `bounds` as a [`PaneRect`].
fn pane_rect(bounds: &gtk::graphene::Rect) -> PaneRect {
    PaneRect {
        x: f64::from(bounds.x()),
        y: f64::from(bounds.y()),
        w: f64::from(bounds.width()),
        h: f64::from(bounds.height()),
    }
}

/// Paints the drop target's fill over a `width` by `height` area: [`pane_drag::DROP_FILL_RGB`]
/// at [`pane_drag::DROP_FILL_OPACITY`].
pub(super) fn paint_drop_fill(cr: &cairo::Context, width: f64, height: f64) {
    let (r, g, b) = pane_drag::DROP_FILL_RGB;
    cr.set_source_rgba(
        f64::from(r) / RGB_MAX,
        f64::from(g) / RGB_MAX,
        f64::from(b) / RGB_MAX,
        pane_drag::DROP_FILL_OPACITY,
    );
    cr.rectangle(0.0, 0.0, width, height);
    cr.fill().expect("cairo drop target fill failed");
}

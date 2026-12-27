//! A pane's scrollbar as a control: a press on its strip, a thumb drag paced to the frame clock,
//! the hover and the fade, each decided by [`crate::scrollbar`].
//!
//! A press on a bar's strip, a drag of its thumb and the pointer's motion on the strip are the
//! bar's: they focus no pane and reach no grid or session. The pane view keeps one fade for
//! every pane's bar, as a wheel scroll over any pane shows them all.
//!
//! Neither the drag nor the fade polls. A held thumb's tick runs from its press to its release,
//! and an overlay bar's fade waits on a one-shot timer armed by its last activity, then ticks
//! only until the bar is hidden, held or shown again.

use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use wolf_core::TerminalId;

use crate::layout::PaneId;
use crate::scrollbar::{
    self, ScrollbarDrag, ScrollbarGeometry, ScrollbarPress, SCROLLBAR_FADE_DELAY_US,
};

use super::PaneInner;

/// What a pane's scrollbar scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrollbarTarget {
    /// Neovim window `win`, through `scroll_to_row`.
    Window(i64),
    /// Terminal session `id`, through `terminal_scroll_to`.
    Session(TerminalId),
}

/// A thumb a press on a scrollbar holds: its pane, what the bar scrolls and the drag.
#[derive(Clone, Copy, Debug)]
pub(super) struct HeldThumb {
    pane: PaneId,
    target: ScrollbarTarget,
    drag: ScrollbarDrag,
}

impl PaneInner {
    /// Pane `pane_id`'s scrollbar at its current allocation and what it scrolls; `None` where
    /// none draws: a pane hosting a page, whose web view scrolls itself, an editor pane with no
    /// grid in the snapshot, or a document that fits.
    fn scrollbar_of(&self, pane_id: PaneId) -> Option<(ScrollbarGeometry, ScrollbarTarget)> {
        let (win, grid, session, width, rect) = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            if p.page.borrow().is_some() {
                return None;
            }
            let rect = self.pane_grid_rect(&p.area, self.pane_cap(p.full_width.get()));
            (
                p.win,
                p.grid.get(),
                p.terminal.get(),
                f64::from(p.area.width()),
                rect,
            )
        };
        let core_ref = self.core.borrow();
        let core = core_ref.as_ref()?;
        let (rows, target) = if let Some(id) = session {
            let frame = core.terminal_frame(id)?;
            (
                scrollbar::terminal_rows(frame.scrollbar),
                ScrollbarTarget::Session(id),
            )
        } else {
            let snap = core.read_snapshot();
            let rows = grid
                .filter(|g| snap.grids.contains_key(g))
                .and_then(|_| snap.scroll_rows.get(&win).copied());
            drop(snap);
            (rows?, ScrollbarTarget::Window(win))
        };
        ScrollbarGeometry::new(width, rect, rows).map(|bar| (bar, target))
    }

    /// Pane `pane_id`'s scrollbar and what it scrolls, when pane-local `at` is on its strip.
    fn scrollbar_at(
        &self,
        pane_id: PaneId,
        at: (f64, f64),
    ) -> Option<(ScrollbarGeometry, ScrollbarTarget)> {
        self.scrollbar_of(pane_id)
            .filter(|(bar, _)| bar.is_on_strip(at.0, at.1))
    }

    /// A press of `button` at pane-local `at` on pane `pane_id`'s scrollbar strip, which no pane
    /// sees: for the primary button a page or a jump by GTK's
    /// `gtk-primary-button-warps-slider`, read now, or a held thumb. `false` off the strip.
    pub(super) fn press_scrollbar(
        self: &Rc<Self>,
        pane_id: PaneId,
        button: u32,
        at: (f64, f64),
    ) -> bool {
        let Some((bar, target)) = self.scrollbar_at(pane_id, at) else {
            return false;
        };
        if button != gdk::BUTTON_PRIMARY {
            return true;
        }
        let warps = self
            .container
            .settings()
            .is_gtk_primary_button_warps_slider();
        match bar.press(at.1, warps) {
            Some(ScrollbarPress::Drag { grab }) => {
                self.hold_thumb(pane_id, target, ScrollbarDrag::new(grab, None));
            }
            Some(ScrollbarPress::Jump { row, grab }) => {
                self.scroll_bar_target(target, row);
                self.hold_thumb(pane_id, target, ScrollbarDrag::new(grab, Some(row)));
            }
            Some(ScrollbarPress::Page { row }) => self.scroll_bar_target(target, row),
            None => {}
        }
        self.scrollbar_activity();
        true
    }

    /// Moves a held thumb's top to its grab above the gesture's point, `off_y` below where it
    /// started, for the next frame to ask for; `false` when no thumb is held, so the motion is
    /// not the bar's.
    pub(super) fn drag_scrollbar(&self, off_y: f64, g: &gtk::GestureDrag) -> bool {
        let Some(mut held) = self.held_thumb.get() else {
            return false;
        };
        let Some((_, start_y)) = g.start_point() else {
            return true;
        };
        let top = start_y + off_y - held.drag.grab();
        if let Some(row) = self
            .scrollbar_of(held.pane)
            .and_then(|(bar, _)| bar.row(top))
        {
            held.drag.move_to(row);
            self.held_thumb.set(Some(held));
        }
        true
    }

    /// Ends a held thumb's drag at its release, asking for the row its last move left waiting;
    /// `false` when no thumb is held.
    pub(super) fn release_scrollbar(self: &Rc<Self>) -> bool {
        if self.held_thumb.get().is_none() {
            return false;
        }
        self.scrollbar_frame();
        self.end_scrollbar_drag();
        self.scrollbar_activity();
        true
    }

    /// Drops a held thumb with nothing more asked for, as its release, GTK's cancel of the
    /// gesture and a restart do. Answers whether a thumb was held.
    pub(super) fn end_scrollbar_drag(&self) -> bool {
        if let Some(tick) = self.scrollbar_drag_tick.take() {
            tick.remove();
        }
        self.held_thumb.take().is_some()
    }

    /// Follows the pointer to pane-local `at` on pane `pane_id`, `None` once it leaves the pane,
    /// onto or off a scrollbar's strip: on one an overlay bar shows, and off it the bars fade as
    /// after a scroll. Answers whether the pointer is on the strip.
    pub(super) fn hover_scrollbar(
        self: &Rc<Self>,
        pane_id: PaneId,
        at: Option<(f64, f64)>,
    ) -> bool {
        let hovered = at.is_some_and(|at| self.scrollbar_at(pane_id, at).is_some());
        if hovered != self.scrollbar_hovered.get() {
            self.scrollbar_hovered.set(hovered);
            if hovered {
                self.queue_scrollbars();
            } else {
                self.scrollbar_activity();
            }
        }
        hovered
    }

    /// The bars' opacity now, by [`scrollbar::scrollbar_alpha`] under GTK's
    /// `gtk-overlay-scrolling` and `gtk-enable-animations`, read now.
    pub(super) fn scrollbar_alpha(&self) -> f64 {
        let settings = self.container.settings();
        let elapsed = self
            .scrollbar_active_at
            .get()
            .map_or(i64::MAX, |at| glib::monotonic_time().saturating_sub(at));
        scrollbar::scrollbar_alpha(
            settings.is_gtk_overlay_scrolling(),
            self.scrollbar_held(),
            elapsed,
            settings.is_gtk_enable_animations(),
        )
    }

    /// Marks the bars' activity, a wheel scroll, a press on a bar, a thumb's release, GTK's cancel
    /// of a held thumb or the pointer leaving a bar, which shows an overlay bar, and arms its fade
    /// for the delay after it unless a bar is held.
    pub(super) fn scrollbar_activity(self: &Rc<Self>) {
        let shown = self.scrollbar_alpha() >= 1.0;
        self.scrollbar_active_at.set(Some(glib::monotonic_time()));
        if !shown {
            self.queue_scrollbars();
        }
        if let Some(timer) = self.scrollbar_fade_timer.take() {
            timer.remove();
        }
        if let Some(tick) = self.scrollbar_fade_tick.take() {
            tick.remove();
        }
        if !self.container.settings().is_gtk_overlay_scrolling() || self.scrollbar_held() {
            return;
        }
        let weak = Rc::downgrade(self);
        let delay = Duration::from_micros(SCROLLBAR_FADE_DELAY_US.unsigned_abs());
        let timer = glib::timeout_add_local_once(delay, move || {
            if let Some(inner) = weak.upgrade() {
                // Fired, so forgotten rather than removed: removing a fired source is a GLib critical.
                inner.scrollbar_fade_timer.set(None);
                inner.fade_scrollbars();
            }
        });
        self.scrollbar_fade_timer.set(Some(timer));
    }

    /// Whether the pointer is on a scrollbar's strip or holds a thumb, which keeps an overlay
    /// bar shown.
    fn scrollbar_held(&self) -> bool {
        self.scrollbar_hovered.get() || self.held_thumb.get().is_some()
    }

    /// The fade's delay ended: repaints the panes at each frame while the bars fade out, until
    /// they are hidden or held, or at once when GTK's `gtk-enable-animations` is unset.
    fn fade_scrollbars(self: &Rc<Self>) {
        self.queue_scrollbars();
        if !self.container.settings().is_gtk_enable_animations() {
            return;
        }
        let weak = Rc::downgrade(self);
        let tick = self.container.add_tick_callback(move |_, _| {
            let Some(inner) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            inner.queue_scrollbars();
            if inner.scrollbar_alpha() > 0.0 && !inner.scrollbar_held() {
                return glib::ControlFlow::Continue;
            }
            inner.scrollbar_fade_tick.set(None);
            glib::ControlFlow::Break
        });
        self.scrollbar_fade_tick.set(Some(tick));
    }

    /// Queues a redraw of every pane area, whose bars a fade or a hover changes.
    fn queue_scrollbars(&self) {
        for p in self.panes.borrow().values() {
            p.area.queue_draw();
        }
    }

    /// Holds pane `pane`'s thumb for `drag`, and asks for its waiting row at each tick of the
    /// frame clock until the release.
    fn hold_thumb(self: &Rc<Self>, pane: PaneId, target: ScrollbarTarget, drag: ScrollbarDrag) {
        self.end_scrollbar_drag();
        self.held_thumb.set(Some(HeldThumb { pane, target, drag }));
        let weak = Rc::downgrade(self);
        let tick = self.container.add_tick_callback(move |_, _| {
            let Some(inner) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            inner.scrollbar_frame();
            glib::ControlFlow::Continue
        });
        self.scrollbar_drag_tick.set(Some(tick));
    }

    /// A frame of a thumb drag: asks for the row its last move left waiting, if one does.
    fn scrollbar_frame(&self) {
        let Some(mut held) = self.held_thumb.get() else {
            return;
        };
        let Some(row) = held.drag.frame() else {
            return;
        };
        self.held_thumb.set(Some(held));
        self.scroll_bar_target(held.target, row);
    }

    /// Asks core to make `row` the first visible row of what `target` names.
    fn scroll_bar_target(&self, target: ScrollbarTarget, row: u64) {
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        match target {
            ScrollbarTarget::Window(win) => core.scroll_to_row(win, row),
            ScrollbarTarget::Session(id) => core.terminal_scroll_to(id, row),
        }
    }
}

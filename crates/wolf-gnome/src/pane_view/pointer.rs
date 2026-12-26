//! A pane area's mouse and wheel input, forwarded to Neovim at the cell under the pointer or
//! to a terminal pane's session at its cell pixels.
//!
//! ## Mouse and scroll
//!
//! Each pane area carries THREE pointer controllers, all of them thin glue over the
//! pure [`crate::mouse`] and [`crate::cell_at`] seams:
//!
//! 1. A `gtk::GestureDrag` (every button; an editor pane acts on the primary alone)
//!    for the whole press -> drag -> release sequence. ONE gesture, not a
//!    `GestureClick` plus something else: a gesture takes an implicit grab on the
//!    sequence and keeps delivering after the
//!    pointer leaves the widget, which is what makes drag-past-the-edge selection
//!    work (`EventControllerMotion` stops at the widget edge). Press calls
//!    [`PaneInner::on_pane_clicked`] FIRST and only then `send_mouse(Press)` — the
//!    `FocusWin` core's `PaneOp::Focus` queues and `send_mouse` ride the SAME ordered
//!    input channel, so that
//!    ordering is guaranteed by construction. The press also PINS the target grid in
//!    `drag_grid`, and every subsequent drag/release event targets that pinned grid,
//!    so a drag that wanders into another pane still edits the pane it started in —
//!    and it pins the GDK BUTTON NUMBER in `drag_button` the same way, replayed for
//!    every later callback of the sequence. The MODIFIERS, by contrast, are re-read
//!    LIVE each time; see [`PaneInner::send_pane_mouse`] for why the two are
//!    treated differently. Drag is forwarded UNCONDITIONALLY on every callback (no
//!    throttling, no "changed cell" dedupe).
//! 2. A `gtk::EventControllerScroll` with `VERTICAL` only (not `DISCRETE`, so the
//!    accumulation stays in our own tested seam; not `BOTH_AXES`, because horizontal
//!    scroll is not handled). It keeps ONE [`crate::mouse::PaneScroll`] per pane —
//!    the carried remainder AND the grid it belongs to, as one pure value, so the
//!    reset-on-grid-change rule is unit-tested instead of living in this file — and
//!    emits that many discrete `ScrollEvent`s. **Scrolling never changes focus** —
//!    no `focus_win`, no `PaneOp::Focus`, no `grab_focus`.
//! 3. A `gtk::EventControllerMotion` that records the last widget-local pointer
//!    position for the scroll handler, because GTK's `scroll` signal carries no
//!    coordinates and the scroll handler needs a cell. It also follows the pointer
//!    onto and off a scrollbar's strip ([`PaneInner::hover_scrollbar`]), its `leave`
//!    ending the hover.
//!
//! Over a pane whose page forwards no pointer, an edit-in-place pane's, none of the three sends
//! Neovim anything ([`crate::page_host::PageKind::forwards_pointer`]): a primary press on the
//! strip focuses the pane and goes no further, so it places no cursor, and no wheel scrolls the
//! grid. A click on the page reaches Neovim through core alone (`specs/edit-in-place.md#clicks`).
//!
//! Over a terminal pane all three send to its session instead: the press, drag and
//! release of the primary, middle and secondary buttons, at the session's cell pixels
//! ([`crate::terminal::geometry::pointer_pixels`]); one `terminal_scroll` per wheel
//! event carrying the whole step count; and, while the program tracks the mouse and the
//! tab holds the focus, buttonless motion. Only the primary press focuses the pane.
//!
//! A press that arms a pane drag ([`crate::pane_drag`]) sends nothing: `drag.rs` holds it back,
//! and when it comes up as a click delivers it, with the modifiers of its press, then its
//! release. While a press is held or a pane dragged, the wheel and a terminal pane's buttonless
//! motion send nothing either.
//!
//! A press on a pane's scrollbar strip, a drag of its thumb and the pointer's motion on the strip
//! are the bar's ([`super::scrollbar_control`]). The bar's press is tried before a pane drag's,
//! so a Ctrl+Alt press on the strip arms no drag, and every other wheel event shows the bars.
//!
//! A primary press on a preview's theme label or its chevron opens the pane's theme menu
//! ([`super::theme_label`]), tried after the bar's press and before a pane drag's, so it arms no
//! drag, with Ctrl+Alt held or not, and focuses no pane.
//!
//! While the picker or the empty state is up, the pointer picks the overlay child
//! rather than a pane `DrawingArea`, so none of these controllers run — no
//! `is_open()` guard is needed here (do not add one).

use std::rc::Rc;

use adw::prelude::*;

use wolf_core::{
    MouseAction, MouseButton, MouseEvent, ScrollEvent, TerminalId, TerminalMouseEvent,
    TerminalMouseKind, TerminalScrollEvent,
};

use crate::cell_at;
use crate::editor_inset::{self, GridRect};
use crate::layout::PaneId;
use crate::mouse;
use crate::terminal::geometry as terminal_geometry;
use crate::terminal::input as terminal_input;

use super::PaneInner;

/// A mouse/scroll target: a grid id, that grid's LIVE dimensions read from the
/// snapshot at the moment the event is handled, and the pane-local rectangle the
/// grid paints into.
///
/// The four fields travel together everywhere (`cell_at` needs the dims, the
/// translation needs the rect, the `MouseEvent`/`ScrollEvent` needs the id), so
/// they are one value — which also keeps `send_pane_mouse` under clippy's
/// argument-count threshold without an `#[allow]`.
#[derive(Clone, Copy)]
struct GridTarget {
    /// The Neovim grid the event targets. Always a WINDOW grid (`>= 2`).
    grid: u64,
    /// That grid's live column count.
    cols: u16,
    /// That grid's live row count.
    rows: u16,
    /// The pane-local rectangle this grid paints into, derived from the pane's
    /// CURRENT allocation. Pointer coordinates arrive pane-local and are
    /// translated through [`editor_inset::grid_local`] before [`cell_at`], so a
    /// click in the statusbar strip or a padding gutter still names a real cell.
    grid_rect: GridRect,
}

impl PaneInner {
    /// Whether a press, drag or wheel on pane `pane_id`'s area reaches Neovim: unless the pane
    /// hosts a page whose [`crate::page_host::PageKind::forwards_pointer`] says no.
    fn forwards_pointer(&self, pane_id: PaneId) -> bool {
        self.panes.borrow().get(&pane_id).is_none_or(|p| {
            p.page
                .borrow()
                .as_ref()
                .is_none_or(|page| page.kind.forwards_pointer())
        })
    }

    /// The pane's bound grid plus that grid's LIVE dimensions from the snapshot.
    ///
    /// `None` when the pane is unbound, or its grid is not (yet) in the snapshot —
    /// in which case no mouse or scroll event is sent at all, because there is no
    /// grid to name and no dimensions to clamp against.
    ///
    /// The snapshot guard is dropped before this returns; nothing here calls into
    /// [`wolf_core::WolfCore`] while holding it.
    fn grid_and_dims(&self, pane_id: PaneId) -> Option<GridTarget> {
        let (grid, rect) = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            (
                p.grid.get()?,
                self.pane_grid_rect(&p.area, self.pane_cap(p.full_width.get())),
            )
        };
        self.dims_for_grid(grid, rect)
    }

    /// The LIVE dimensions of `grid`, paired with the pane rectangle `rect` the
    /// event's coordinates are relative to, as a [`GridTarget`].
    ///
    /// Used by the drag/release path, which must NOT re-resolve the pane's current
    /// grid: the drag targets the grid PINNED at press, so following a rebind
    /// mid-drag would silently retarget the selection. `rect` is the caller's
    /// because it belongs to the pane the gesture started in, whatever grid is
    /// pinned.
    ///
    /// `usize -> u16` goes through `try_from`, never `as`: a grid wider than
    /// `u16::MAX` is impossible in practice, but saturating is the only honest
    /// answer if it ever happened, and a wrapping cast would produce a cell inside
    /// a grid that does not exist.
    fn dims_for_grid(&self, grid: u64, rect: GridRect) -> Option<GridTarget> {
        let core_ref = self.core.borrow();
        let core = core_ref.as_ref()?;
        let snap = core.read_snapshot();
        let g = snap.grid(grid)?;
        Some(GridTarget {
            grid,
            cols: u16::try_from(g.cols).unwrap_or(u16::MAX),
            rows: u16::try_from(g.rows).unwrap_or(u16::MAX),
            grid_rect: rect,
        })
    }

    /// The gesture's press at pane-local `(x, y)`: the scrollbar's on its strip
    /// ([`Self::press_scrollbar`]), a preview's theme menu on its label
    /// ([`Self::open_theme_menu`]), held back when it arms a pane drag
    /// ([`Self::hold_pane_press`]), else the pane's at once ([`Self::press_pane`]).
    pub(super) fn on_pane_press(
        self: &Rc<Self>,
        pane_id: PaneId,
        x: f64,
        y: f64,
        g: &gtk::GestureDrag,
    ) {
        // The press is the ONE callback that reads the live button; every later
        // one reuses this number (see `send_pane_mouse`).
        let button = g.current_button();
        let state = g.current_event_state();
        if self.press_scrollbar(pane_id, button, (x, y)) {
            return;
        }
        if self.open_theme_menu(pane_id, button, (x, y)) {
            return;
        }
        if self.hold_pane_press(pane_id, button, (x, y), state) {
            return;
        }
        self.press_pane(pane_id, button, (x, y), state);
    }

    /// Press: FOCUS FIRST, then the mouse event, then pin the drag grid + button.
    ///
    /// The ordering is guaranteed rather than hoped for: `focus_win` and `send_mouse`
    /// are enqueued on the SAME ordered input channel, so nvim sees the focus change
    /// before the press.
    ///
    /// The gesture takes every button, for terminal panes ([`Self::on_terminal_press`]); an
    /// editor pane returns at once on any button but the primary, before focusing anything
    /// and without pinning, so it stays primary-only.
    ///
    /// `at` is pane-local, and `state` the modifiers the press is sent with: the gesture's own,
    /// or those of a press a pane drag held back.
    pub(super) fn press_pane(
        self: &Rc<Self>,
        pane_id: PaneId,
        button: u32,
        at: (f64, f64),
        state: gdk::ModifierType,
    ) {
        if let Some(session) = self.pane_terminal(pane_id) {
            self.on_terminal_press(pane_id, session, button, at, state);
            return;
        }
        if button != gdk::BUTTON_PRIMARY {
            return;
        }
        // Reusing the existing handler verbatim is what preserves focus-on-click.
        self.on_pane_clicked(pane_id);
        if !self.forwards_pointer(pane_id) {
            return;
        }
        let Some(target) = self.grid_and_dims(pane_id) else {
            return;
        };
        self.send_pane_mouse(target, MouseAction::Press, button, at.0, at.1, state);
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.drag_grid.set(Some(target.grid));
            p.drag_button.set(Some(button));
        }
    }

    /// Drag: forwarded UNCONDITIONALLY on every callback — no throttling and no
    /// "only when the cell changed" dedupe.
    pub(super) fn on_pane_drag(
        &self,
        pane_id: PaneId,
        off_x: f64,
        off_y: f64,
        g: &gtk::GestureDrag,
    ) {
        if self.drag_scrollbar(off_y, g) || self.follow_pane_drag(pane_id, off_x, off_y, g) {
            return;
        }
        if let Some((session, button, x, y)) = self.terminal_drag_point(pane_id, off_x, off_y, g) {
            let button = terminal_input::mouse_button(button);
            let state = g.current_event_state();
            let kind = TerminalMouseKind::Motion;
            self.send_terminal_mouse(pane_id, session, kind, button, (x, y), state);
            return;
        }
        let Some((target, button, x, y)) = self.drag_point(pane_id, off_x, off_y, g) else {
            return;
        };
        let state = g.current_event_state();
        self.send_pane_mouse(target, MouseAction::Drag, button, x, y, state);
    }

    /// Release at the current point, then unpin the drag grid and button. A held thumb's release
    /// is the scrollbar's ([`Self::release_scrollbar`]), and a pane drag's its own
    /// ([`Self::release_pane_drag`]), but for a held press that comes up as a click, which is
    /// delivered first and whose release then goes on as any other.
    pub(super) fn on_pane_release(
        self: &Rc<Self>,
        pane_id: PaneId,
        off_x: f64,
        off_y: f64,
        g: &gtk::GestureDrag,
    ) {
        if self.release_scrollbar() || self.release_pane_drag() {
            return;
        }
        if let Some((session, button, x, y)) = self.terminal_drag_point(pane_id, off_x, off_y, g) {
            let button = terminal_input::mouse_button(button);
            let state = g.current_event_state();
            let kind = TerminalMouseKind::Release;
            self.send_terminal_mouse(pane_id, session, kind, button, (x, y), state);
        } else if let Some((target, button, x, y)) = self.drag_point(pane_id, off_x, off_y, g) {
            let state = g.current_event_state();
            self.send_pane_mouse(target, MouseAction::Release, button, x, y, state);
        }
        // Unpin even when the send was skipped, so a failed lookup cannot strand a
        // stale grid (or button) into the NEXT drag.
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.drag_grid.set(None);
            p.drag_button.set(None);
            p.drag_terminal.set(None);
        }
    }

    /// A press on terminal pane `pane_id` showing `session`: the primary button also focuses
    /// the pane, then primary, middle and secondary each send a press, with the modifiers of
    /// `state`, and pin the session and the button for the drag. Core decides between the
    /// program's mouse tracking and a selection.
    fn on_terminal_press(
        self: &Rc<Self>,
        pane_id: PaneId,
        session: TerminalId,
        button: u32,
        at: (f64, f64),
        state: gdk::ModifierType,
    ) {
        let Some(mouse_button) = terminal_input::mouse_button(button) else {
            return;
        };
        if button == gdk::BUTTON_PRIMARY {
            self.on_pane_clicked(pane_id);
        }
        let kind = TerminalMouseKind::Press;
        self.send_terminal_mouse(pane_id, session, kind, Some(mouse_button), at, state);
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.drag_terminal.set(Some(session));
            p.drag_button.set(Some(button));
        }
    }

    /// The absolute pane-local point of a terminal drag update or end, with the session and
    /// the button pinned at press; `None` when no terminal press pinned them.
    fn terminal_drag_point(
        &self,
        pane_id: PaneId,
        off_x: f64,
        off_y: f64,
        g: &gtk::GestureDrag,
    ) -> Option<(TerminalId, u32, f64, f64)> {
        let (session, button) = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            (p.drag_terminal.get()?, p.drag_button.get()?)
        };
        let (start_x, start_y) = g.start_point()?;
        Some((session, button, start_x + off_x, start_y + off_y))
    }

    /// Pane-local point `x`, `y` of `pane_id` as the pixels `session` divides by its cell
    /// size: the size last sent to it, else the measured cell's.
    fn terminal_point(
        &self,
        pane_id: PaneId,
        session: TerminalId,
        x: f64,
        y: f64,
    ) -> Option<(f32, f32)> {
        let rect = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            self.pane_grid_rect(&p.area, self.pane_cap(p.full_width.get()))
        };
        let (cell_w, cell_h) = (self.metrics.cell_w, self.metrics.cell_h);
        let size = self
            .sent_terminal_sizes
            .borrow()
            .get(&session)
            .copied()
            .unwrap_or_else(|| terminal_geometry::size(1, 1, cell_w, cell_h));
        Some(terminal_geometry::pointer_pixels(
            x, y, rect, cell_w, cell_h, size,
        ))
    }

    /// Sends `session` a mouse event of `kind` at pane-local `at`, with the modifiers of
    /// `state`.
    fn send_terminal_mouse(
        &self,
        pane_id: PaneId,
        session: TerminalId,
        kind: TerminalMouseKind,
        button: Option<MouseButton>,
        at: (f64, f64),
        state: gdk::ModifierType,
    ) {
        let Some((x, y)) = self.terminal_point(pane_id, session, at.0, at.1) else {
            return;
        };
        let mods = terminal_input::pointer_mods(state);
        if let Some(core) = self.core.borrow().as_ref() {
            core.terminal_mouse(
                session,
                TerminalMouseEvent {
                    kind,
                    button,
                    x,
                    y,
                    shift: mods.shift,
                    ctrl: mods.ctrl,
                    alt: mods.alt,
                },
            );
        }
    }

    /// Reconstructs the absolute widget-local point of a drag update/end and pairs
    /// it with the grid AND button PINNED at press.
    ///
    /// `GestureDrag`'s update/end callbacks carry OFFSETS FROM THE START POINT, not
    /// absolute coordinates, so the point is `start_point() + offset`. That
    /// reconstructed point routinely lands OUTSIDE the widget — negative, or past
    /// the right/bottom edge — and nothing here rejects it: [`cell_at`] clamps it to
    /// the nearest edge cell, which is exactly what makes drag-past-the-edge
    /// selection extend to the last row/column instead of stalling.
    ///
    /// Returns `None` when the gesture is no longer active (no start point) or the
    /// sequence never pinned a grid/button.
    fn drag_point(
        &self,
        pane_id: PaneId,
        off_x: f64,
        off_y: f64,
        g: &gtk::GestureDrag,
    ) -> Option<(GridTarget, u32, f64, f64)> {
        let (start_x, start_y) = g.start_point()?;
        let (grid, button, rect) = {
            let panes = self.panes.borrow();
            let p = panes.get(&pane_id)?;
            (
                p.drag_grid.get()?,
                p.drag_button.get()?,
                // Gesture coordinates are local to `pane_id`'s own area whatever grid is pinned, so the rect
                // and its cap are this pane's.
                self.pane_grid_rect(&p.area, self.pane_cap(p.full_width.get())),
            )
        };
        // The PINNED grid's dims, re-read live — NOT `grid_and_dims(pane_id)`, which
        // would follow a rebind and retarget the drag mid-sequence.
        let target = self.dims_for_grid(grid, rect)?;
        Some((target, button, start_x + off_x, start_y + off_y))
    }

    /// Encodes button + modifiers via the pure [`mouse::mouse_input`] seam, maps the
    /// widget-local point to a grid cell via [`cell_at`], and sends the event.
    ///
    /// A button the seam refuses (anything but the primary) sends nothing at all.
    ///
    /// **The BUTTON is pinned at press; the MODIFIERS are not, and that asymmetry is
    /// deliberate.** `button` is the number [`Self::on_pane_press`] captured and
    /// stashed in `drag_button`, replayed for every drag/release callback of the
    /// sequence rather than re-read from the gesture. The GTK 4.22.4 source says
    /// `current_button()` is still valid inside `drag-end` (the button is cleared only
    /// AFTER the signal emission), but nothing in this repo's harness can execute that
    /// path (`crates/wolf-gnome/tests/README.md`, "Deliberate test gaps"), and if it
    /// ever reported `0` the seam would refuse it, the `Release` would be dropped
    /// silently, and nvim would be stranded mid-drag in visual mode. Pinning costs one
    /// `Cell` and removes that failure mode entirely. The MODIFIERS, by contrast, are
    /// `state`, which each callback re-reads LIVE, so a modifier pressed or released
    /// mid-drag takes effect at once; only a press a pane drag held back is sent with the
    /// modifiers of its press. Both still go through the one pure seam, which is why the pinned
    /// value is the raw GDK NUMBER rather than an already-translated
    /// `wolf_core::MouseButton`: the seam stays the single place that decides which
    /// buttons are forwarded and how the modifier bits map.
    fn send_pane_mouse(
        &self,
        target: GridTarget,
        action: MouseAction,
        button: u32,
        x: f64,
        y: f64,
        state: gdk::ModifierType,
    ) {
        let Some(input) = mouse::mouse_input(button, state) else {
            return;
        };
        // GTK gives pane-local coordinates, `cell_at` wants grid-local; a press in the strip or a gutter
        // goes negative and clamps to the nearest edge cell.
        let (gx, gy) = editor_inset::grid_local(x, y, target.grid_rect);
        let (row, col) = cell_at(
            gx,
            gy,
            self.metrics.cell_w,
            self.metrics.cell_h,
            target.cols,
            target.rows,
        );
        if let Some(core) = self.core.borrow().as_ref() {
            core.send_mouse(MouseEvent {
                button: input.button,
                action,
                grid: target.grid,
                row,
                col,
                ctrl: input.ctrl,
                shift: input.shift,
                alt: input.alt,
            });
        }
    }

    /// Scroll: pick the threshold from the reported unit, hand the delta to this
    /// pane's [`crate::mouse::PaneScroll`], and emit that many discrete `ScrollEvent`s.
    ///
    /// The reset-the-carry-on-a-grid-change rule is NOT here: it lives inside
    /// [`crate::mouse::PaneScroll::steps_for`], where it is decidable from its arguments and
    /// unit-tested headlessly. That move was made when pointer input had no
    /// end-to-end coverage on Linux at all, so a rule left in this file was a rule
    /// nothing verified. This method IS covered end to end now —
    /// `smoke_headless/pointer.rs`'s `wheel_scroll_moves_the_viewport_under_cage` drives it
    /// from a real `wl_pointer.axis` frame and pins one detent to exactly one line
    /// — but the rule stays in `PaneScroll`: discriminating a per-grid carry would
    /// need two panes and a pointer that scrolls across both, which no smoke does,
    /// and a rule decidable from its arguments is far better pinned headlessly.
    ///
    /// **This method NEVER changes focus** — no `focus_win`, no `PaneOp::Focus`,
    /// no `grab_focus`. Scrolling a background pane must leave the keyboard exactly
    /// where it was. While a pane drag holds a press or drags a pane, it sends nothing; any other
    /// wheel event shows the panes' scrollbars ([`Self::scrollbar_activity`]).
    pub(super) fn on_pane_scroll(
        self: &Rc<Self>,
        pane_id: PaneId,
        dy: f64,
        unit: gdk::ScrollUnit,
        state: gdk::ModifierType,
    ) {
        if self.pane_drag_active() {
            return;
        }
        self.scrollbar_activity();
        if let Some(session) = self.pane_terminal(pane_id) {
            self.on_terminal_scroll(pane_id, session, dy, unit, state);
            return;
        }
        let Some(target) = self
            .grid_and_dims(pane_id)
            .filter(|_| self.forwards_pointer(pane_id))
        else {
            return;
        };
        let threshold = mouse::scroll_threshold(unit, self.metrics.cell_h);

        // One scoped borrow, dropped before the core: `PaneScroll` is `Copy`, so get/modify/set.
        let Some((steps, pointer)) = ({
            let panes = self.panes.borrow();
            panes.get(&pane_id).map(|p| {
                let mut scroll = p.scroll.get();
                let steps = scroll.steps_for(target.grid, dy, threshold);
                p.scroll.set(scroll);
                (steps, p.pointer.get())
            })
        }) else {
            return;
        };

        let Some((direction, count)) = mouse::scroll_steps(steps) else {
            return;
        };
        // `scroll` carries no coordinates, so the cell comes from the motion controller's recorded
        // position, translated to grid-local as the mouse path's is.
        let (px, py) = pointer;
        let (gx, gy) = editor_inset::grid_local(px, py, target.grid_rect);
        let (row, col) = cell_at(
            gx,
            gy,
            self.metrics.cell_w,
            self.metrics.cell_h,
            target.cols,
            target.rows,
        );
        if let Some(core) = self.core.borrow().as_ref() {
            for _ in 0..count {
                core.send_scroll(ScrollEvent {
                    direction,
                    grid: target.grid,
                    row,
                    col,
                });
            }
        }
    }

    /// A wheel over terminal pane `pane_id`: the steps [`Self::on_pane_scroll`]'s accumulator
    /// yields, as ONE `terminal_scroll` carrying the count, at the recorded pointer. Like the
    /// editor's scroll, it never changes focus.
    fn on_terminal_scroll(
        &self,
        pane_id: PaneId,
        session: TerminalId,
        dy: f64,
        unit: gdk::ScrollUnit,
        state: gdk::ModifierType,
    ) {
        let threshold = mouse::scroll_threshold(unit, self.metrics.cell_h);
        let Some((steps, pointer)) = ({
            let panes = self.panes.borrow();
            panes.get(&pane_id).map(|p| {
                let mut scroll = p.scroll.get();
                // The carry's identity token: the placeholder's grid, as for an editor pane.
                let token = p.grid.get().unwrap_or(session.0);
                let steps = scroll.steps_for(token, dy, threshold);
                p.scroll.set(scroll);
                (steps, p.pointer.get())
            })
        }) else {
            return;
        };
        let Some((direction, count)) = mouse::scroll_steps(steps) else {
            return;
        };
        let Some((x, y)) = self.terminal_point(pane_id, session, pointer.0, pointer.1) else {
            return;
        };
        let mods = terminal_input::pointer_mods(state);
        if let Some(core) = self.core.borrow().as_ref() {
            core.terminal_scroll(
                session,
                TerminalScrollEvent {
                    direction,
                    lines: u16::try_from(count).unwrap_or(u16::MAX),
                    x,
                    y,
                    shift: mods.shift,
                    ctrl: mods.ctrl,
                    alt: mods.alt,
                },
            );
        }
    }

    /// Records the last widget-local pointer position for the scroll handler, follows it onto or
    /// off the pane's scrollbar strip ([`Self::hover_scrollbar`]), and over a terminal pane, off
    /// that strip with no drag pinned and no pane drag active, sends the motion as
    /// [`terminal_input::sends_motion`] answers.
    pub(super) fn record_pointer(
        self: &Rc<Self>,
        pane_id: PaneId,
        x: f64,
        y: f64,
        state: gdk::ModifierType,
    ) {
        let on_strip = self.hover_scrollbar(pane_id, Some((x, y)));
        let session = {
            let panes = self.panes.borrow();
            let Some(p) = panes.get(&pane_id) else {
                return;
            };
            p.pointer.set((x, y));
            if on_strip || p.drag_terminal.get().is_some() || self.pane_drag_active() {
                return;
            }
            p.terminal.get()
        };
        let Some(session) = session else {
            return;
        };
        let tracking = self
            .core
            .borrow()
            .as_ref()
            .and_then(|core| core.terminal_frame(session))
            .is_some_and(|frame| frame.mouse_tracking);
        if terminal_input::sends_motion(tracking, self.tab_focused.get()) {
            let kind = TerminalMouseKind::Motion;
            self.send_terminal_mouse(pane_id, session, kind, None, (x, y), state);
        }
    }
}

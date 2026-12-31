//! The pane view's terminal glue: which sessions a tab shows, the size each is sent, where its
//! focus is reported, and the test-only session [`SMOKE_TERMINAL_ENV`] opens.

use std::collections::{BTreeMap, HashMap};

use adw::prelude::*;
use wolf_core::{TerminalId, TerminalTarget};

use crate::layout::PaneId;
use crate::terminal::geometry as terminal_geometry;
use crate::terminal::input as terminal_input;
use crate::terminal::SMOKE_TERMINAL_ENV;
use crate::wake_pass;

use super::PaneInner;

impl PaneInner {
    /// Marks every live session shown or not, by [`wake_pass::shown_sessions`] over this tab's
    /// panes, its zoom and [`Self::tab_selected`].
    pub(super) fn sync_terminal_shown(&self) {
        let panes: BTreeMap<PaneId, Option<TerminalId>> = self
            .panes
            .borrow()
            .iter()
            .map(|(id, p)| (*id, p.terminal.get()))
            .collect();
        let shown = wake_pass::shown_sessions(
            self.tab_selected.get(),
            self.published.borrow().zoomed,
            &panes,
        );
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        for id in core.live_terminals() {
            core.set_terminal_shown(id, shown.contains(&id));
        }
    }

    /// Opens the [`SMOKE_TERMINAL_ENV`] session in the active pane's window, once, on the
    /// first wake that has a pane. Test-only: nothing else sets `pending_terminal`.
    ///
    /// `WolfCore::open_terminal` is a blocking RPC, reachable only through this hook. It
    /// returns with the binding already in `Snapshot::win_buffers`, so the session is this
    /// pane's before the wake paints, and before any readiness file can be written.
    pub(super) fn open_pending_terminal(&self) {
        if self.pending_terminal.borrow().is_none() {
            return;
        }
        let win = self
            .active_pane()
            .and_then(|id| self.panes.borrow().get(&id).map(|p| p.win));
        let Some(win) = win else {
            return;
        };
        let Some(command) = self.pending_terminal.borrow_mut().take() else {
            return;
        };
        let program = command.program.display().to_string();
        let opened = self
            .core
            .borrow()
            .as_ref()
            .and_then(|core| core.open_terminal(TerminalTarget::Window(win), Some(command)));
        if opened.is_none() {
            stderr_line!(
                "wolf-gnome: {SMOKE_TERMINAL_ENV} could not open a session running {program}"
            );
        }
    }

    /// Sizes every session this tab shows from the content area of the pane that sizes it,
    /// sending `resize_terminal` only when the size differs from the one sent last or, for a
    /// running session, from the frame's.
    ///
    /// A session shown in several panes is sized by [`terminal_geometry::sizer`]'s pick: the
    /// active pane, else the previous sizer. Each tab's wakes size the sessions that tab
    /// shows, and an unallocated pane, such as a background tab's, sends nothing.
    pub(super) fn sync_terminal_sizes(&self) {
        let mut showing: BTreeMap<TerminalId, Vec<PaneId>> = BTreeMap::new();
        let mut areas: HashMap<PaneId, (i32, i32, bool)> = HashMap::new();
        for (id, p) in self.panes.borrow().iter() {
            if let Some(session) = p.terminal.get() {
                showing.entry(session).or_default().push(*id);
                areas.insert(*id, (p.area.width(), p.area.height(), p.full_width.get()));
            }
        }
        self.terminal_sizers
            .borrow_mut()
            .retain(|session, _| showing.contains_key(session));
        self.sent_terminal_sizes
            .borrow_mut()
            .retain(|session, _| showing.contains_key(session));
        let core_ref = self.core.borrow();
        let Some(core) = core_ref.as_ref() else {
            return;
        };
        for (session, panes) in showing {
            let previous = self.terminal_sizers.borrow().get(&session).copied();
            let Some(sizer) = terminal_geometry::sizer(&panes, self.active_pane(), previous) else {
                continue;
            };
            self.terminal_sizers.borrow_mut().insert(session, sizer);
            let Some(&(width, height, full_width)) = areas.get(&sizer) else {
                continue;
            };
            if width <= 0 || height <= 0 {
                continue;
            }
            let (cols, rows) = self.pane_grid_size(width, height, self.pane_cap(full_width));
            let cell = self.metrics();
            let size = terminal_geometry::size(cols, rows, cell.cell_w, cell.cell_h);
            let sent = self.sent_terminal_sizes.borrow().get(&session).copied();
            let stale = core
                .terminal_frame(session)
                .is_some_and(|f| f.exited.is_none() && (f.cols, f.rows) != (size.cols, size.rows));
            if sent != Some(size) || stale {
                core.resize_terminal(
                    session,
                    size.cols,
                    size.rows,
                    size.cell_w_px,
                    size.cell_h_px,
                );
                self.sent_terminal_sizes.borrow_mut().insert(session, size);
            }
        }
    }

    /// The session the active pane shows, if it is a terminal pane.
    pub(super) fn active_terminal(&self) -> Option<TerminalId> {
        let id = self.active_pane()?;
        self.panes.borrow().get(&id)?.terminal.get()
    }

    /// The session pane `pane_id` shows, if it is a terminal pane.
    pub(super) fn pane_terminal(&self, pane_id: PaneId) -> Option<TerminalId> {
        self.panes.borrow().get(&pane_id)?.terminal.get()
    }

    /// Reports the focused session changing to the active pane's when `focused`, else to
    /// none: the loss of the session reported last, then the gain. Keeps `focused` for
    /// [`Self::draw_pane`]'s cursor and for the focus an edit-in-place page is presented with,
    /// and when it changes redraws the panes and presents each page's frame again
    /// ([`Self::present_page_frames`]), since a window's activation brings no wake.
    pub(super) fn sync_terminal_focus(&self, focused: bool) {
        if self.tab_focused.replace(focused) != focused {
            self.queue_redraw();
            self.present_page_frames();
        }
        let current = if focused {
            self.active_terminal()
        } else {
            None
        };
        let previous = self.reported_focus.replace(current);
        let reports = terminal_input::focus_reports(previous, current);
        if reports.is_empty() {
            return;
        }
        if let Some(core) = self.core.borrow().as_ref() {
            for report in reports {
                core.terminal_focus(report.session, report.gained);
            }
        }
    }
}

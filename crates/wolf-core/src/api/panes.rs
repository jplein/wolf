//! [`WolfCore`]'s pane methods: they advance the pane model on the caller's thread, carry out
//! the effects it returns, and publish its layout.
//!
//! `specs/pane-model.md` is the contract. Each step reads one owned [`View`] of core, with the
//! report count read before the snapshot, and runs the model with no lock held. No model borrow
//! is held while an effect runs: a blocking effect's answer can go back into the model. A theme
//! effect reads or writes `wolf.sqlite` on the caller's thread, as a palette activation's
//! `CommandMru::record` does. After each step that publishes, core captures the pane the focus
//! left and saves its tab (`crate::api::saved_tab`).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use crate::api::WolfCore;
use crate::app_state::{self, TabContent};
use crate::input::InputEvent;
use crate::layout::SplitOrientation;
use crate::liveness::Liveness;
use crate::open_channel::OpenWait;
use crate::pane_model::{
    EditMode, FileOpen, OtherSide, PaneEffect, PaneLayout, PaneOp, View, Waiter,
};
use crate::pump::Queued;
use crate::terminal::TerminalTarget;

impl WolfCore {
    /// Applies what Neovim reported since the last call to the pane model, carries out what it
    /// causes, and publishes the layout. Returns whether the published layout changed. Then it
    /// captures the view of a pane the focus left, which reads its cursor from the snapshot, and
    /// saves the tab.
    ///
    /// A front-end that reads [`pane_layout`](Self::pane_layout) calls this on each wake, and
    /// never [`drain_intents`](Self::drain_intents): both take the same intents. It may block on
    /// Neovim while it restores a saved tab, or splits the whole tab for a placed file or
    /// previews one. A call made while one runs returns `false` at once.
    pub fn sync_panes(&self) -> bool {
        if self.pane_busy.replace(true) {
            return false;
        }
        // The count first, under the drain's lock: the snapshot then holds every report it counts.
        let (intents, reports) = {
            let mut log = self.intents.lock();
            let intents = log.drain_stamped();
            (intents, log.reports())
        };
        let before = self.pane_layout.borrow().active;
        let view = self.pane_view(reports);
        let effects = self.pane_model.borrow_mut().sync(&view, intents);
        self.perform_pane_effects(effects);
        self.settle_modes(&view);
        let changed = self.publish_panes();
        self.capture_left(before);
        self.save_tab();
        self.pane_busy.set(false);
        changed
    }

    /// The pane layout last published: `version` `0` and no pane before the first
    /// [`sync_panes`](Self::sync_panes) binds one.
    #[must_use]
    pub fn pane_layout(&self) -> Arc<PaneLayout> {
        if !self.pane_busy.get() {
            self.pane_model
                .borrow_mut()
                .check_restart(self.restart_generation());
            self.publish_panes();
        }
        self.pane_layout.borrow().clone()
    }

    /// Applies a layout operation and publishes the layout. A split or a close is Neovim's to
    /// make, and reaches the layout on a later [`sync_panes`](Self::sync_panes); every other
    /// operation is in the layout when this returns.
    ///
    /// The view of a pane the focus left is captured, and the tab saved, as on `sync_panes`.
    pub fn pane_op(&self, op: PaneOp) {
        let before = self.pane_layout.borrow().active;
        let view = self.pane_view_now();
        let effects = self.pane_model.borrow_mut().op(op, &view);
        self.perform_pane_effects(effects);
        self.publish_panes();
        self.capture_left(before);
        self.save_tab();
    }

    /// Restores the saved tab `content`, as `app_state::restored_tab` rewrites it, on the first
    /// [`sync_panes`](Self::sync_panes) with exactly one pane bound, replacing an earlier request.
    /// The layout's `restore` phase says where it stands.
    ///
    /// The restored leaves start with the views `content` saved, once the rebuild is done, and
    /// each edit leaf with the mode it was saved in. Hand it the tab as saved: the rewrite turns a
    /// preview whose source is missing into an edit pane, which is plain. It fires the wake, so
    /// the sync that rebuilds comes even when Neovim has nothing to flush.
    pub fn restore_panes(&self, content: &TabContent) {
        let started = content
            .terminals
            .as_ref()
            .map_or(0, |terminals| terminals.started);
        self.terminals.restore_started(started);
        {
            let mut model = self.pane_model.borrow_mut();
            model.check_restart(self.restart_generation());
            model.request_restore(content);
        }
        self.note_restored_root(app_state::restored_tab(content).root);
        self.publish_panes();
        self.save_tab();
        (self.wake)();
    }

    /// Opens `path`, at `(line, col)` when `at` is given, in the pane
    /// `specs/cli-and-file-open.md` §5.2 chooses, and hands `wait` to the tab once it is placed.
    /// With no `wait`, an active preview pane previews it through
    /// [`preview_file`](Self::preview_file), dropping `at`, and when that answers `0` the file
    /// opens there as in an editor pane.
    ///
    /// Opens are placed in order, now or on a later [`sync_panes`](Self::sync_panes), once a pane
    /// is bound, no saved tab waits to be rebuilt, Neovim is `Alive` and every pane's window has
    /// been reported. `path` is in the form the panes report, [`OpenTarget::File`]'s.
    ///
    /// [`OpenTarget::File`]: crate::OpenTarget::File
    pub fn place_file(&self, path: PathBuf, at: Option<(u64, u64)>, wait: Option<OpenWait>) {
        let before = self.pane_layout.borrow().active;
        let view = self.pane_view_now();
        let open = FileOpen {
            path,
            at,
            wait: wait.map(Waiter),
        };
        let effects = self.pane_model.borrow_mut().place_file(open, &view);
        self.perform_pane_effects(effects);
        self.publish_panes();
        self.capture_left(before);
        self.save_tab();
    }

    /// The window Preview or Edit in Another Pane binds into from the active pane, preferring
    /// `side`: `Some(0)` to split, as with a lone pane or while zoomed, and `None` from the drawer
    /// or with no pane.
    #[must_use]
    pub fn other_pane_window(&self, side: OtherSide) -> Option<i64> {
        self.pane_model
            .borrow_mut()
            .check_restart(self.restart_generation());
        self.publish_panes();
        self.pane_model.borrow().other_pane_window(side)
    }

    /// Edit in Place: makes the active pane an edit pane that edits in place. A plain edit pane
    /// whose buffer is Markdown, by [`Snapshot::is_markdown_active`], takes the mode where it
    /// stands; a preview pane edits its source, as [`edit_source`](Self::edit_source) makes it
    /// do, and takes the mode once a report shows it an edit pane; any other pane is left as it
    /// is. Publishes the layout, saves the tab, which holds each edit pane's mode, and answers
    /// whether it made the pane edit in place or bound the preview's source into it.
    ///
    /// Each pane's mode is settled over a fresh view first, so a pane Neovim has just made an
    /// edit pane counts as one. `specs/pane-model.md#the-edit-in-place-command` is the contract.
    ///
    /// [`Snapshot::is_markdown_active`]: crate::render::Snapshot::is_markdown_active
    pub fn edit_in_place(&self) -> bool {
        let changed = match self.active_pane_mode() {
            Some((win, mode)) => {
                let (markdown, previewing) = {
                    let snap = self.read_snapshot();
                    (snap.is_markdown_active(), snap.previews.contains_key(&win))
                };
                match mode {
                    Some(EditMode::Plain) if markdown => self
                        .pane_model
                        .borrow_mut()
                        .set_active_mode(EditMode::InPlace),
                    None if previewing => self.edit_preview_in_place(),
                    _ => false,
                }
            }
            None => false,
        };
        self.apply_modes();
        changed
    }

    /// Edit in Place's part over the active preview pane: asks the pane to edit in place, then
    /// binds its source as Edit does, and drops the ask when Edit answers `0`. Answers whether
    /// Edit bound the source.
    fn edit_preview_in_place(&self) -> bool {
        self.pane_model.borrow_mut().ask_active_in_place(true);
        let bound = self.edit_preview_source() != 0;
        if !bound {
            self.pane_model.borrow_mut().ask_active_in_place(false);
        }
        bound
    }

    /// Edit in Another Pane's part in the model, once its helper bound the document: the pane of
    /// the window the helper focused, which its `wolf_sync_windows` barrier puts in the snapshot,
    /// is made plain. That is the pane bound into, at once, or on the split path the active pane
    /// it ran from, when the model applies the split. Publishes the layout and saves the tab.
    pub(super) fn land_plain(&self) {
        let landing = self.snapshot.read().active_win;
        let origin = self.pane_model.borrow().active_mode().map(|(win, _)| win);
        if let Some(win) = landing {
            let mut model = self.pane_model.borrow_mut();
            if Some(win) == origin {
                model.plain_after_split(win);
            } else {
                model.set_mode_of(win, EditMode::Plain);
            }
        }
        self.apply_modes();
    }

    /// Edit's part over a pane that edits in place: makes the active pane, when it edits in
    /// place, a plain edit pane where it stands, publishes the layout and saves the tab, and
    /// answers the number of the buffer its window shows; `None` when it does not edit in place.
    pub(super) fn edit_plain(&self) -> Option<i64> {
        let (win, mode) = self.active_pane_mode()?;
        if mode != Some(EditMode::InPlace) {
            return None;
        }
        self.pane_model
            .borrow_mut()
            .set_active_mode(EditMode::Plain);
        self.apply_modes();
        let bufnr = self.read_snapshot().win_buffers.get(&win).map(|b| b.bufnr);
        Some(bufnr.unwrap_or(0))
    }

    /// The active pane's window and mode, each tree pane's mode settled over a fresh view first.
    fn active_pane_mode(&self) -> Option<(i64, Option<EditMode>)> {
        let view = self.pane_view_now();
        self.pane_model.borrow_mut().check_restart(view.generation);
        self.settle_modes(&view);
        self.pane_model.borrow().active_mode()
    }

    /// Settles each tree pane's mode over a fresh view, publishes the layout and saves the tab,
    /// which holds each edit pane's mode.
    fn apply_modes(&self) {
        let view = self.pane_view_now();
        self.settle_modes(&view);
        self.publish_panes();
        self.save_tab();
    }

    /// Settles each tree pane's mode over `view`.
    fn settle_modes(&self, view: &View) {
        self.pane_model.borrow_mut().settle_modes(view);
    }

    /// The view of a step that drains no intent: the report count, then the snapshot.
    fn pane_view_now(&self) -> View {
        let reports = self.intents.lock().reports();
        self.pane_view(reports)
    }

    /// One owned view of core, `reports` read before the snapshot.
    fn pane_view(&self, reports: u64) -> View {
        let generation = self.restart_generation();
        let alive = self.liveness() == Liveness::Alive;
        let live_terminals = self.live_terminals();
        let refused = self.focus_ledger.lock().refused();
        let snap = self.snapshot.read();
        View {
            active_win: snap.active_win,
            cursor_grid: snap.cursor.grid,
            windows: snap
                .windows
                .values()
                .filter(|w| !w.hidden)
                .map(|w| (w.win, w.grid))
                .collect(),
            grids: snap.grids.keys().copied().collect(),
            reported: snap.full_width.keys().copied().collect(),
            buffers: snap.win_buffers.clone(),
            previews: snap
                .previews
                .iter()
                .map(|(win, preview)| (*win, preview.source_path.clone()))
                .collect(),
            in_place: snap.in_place.keys().copied().collect(),
            reports,
            generation,
            alive,
            live_terminals,
            refused,
        }
    }

    /// Carries out `effects` in order. The answer of a rebuild or a whole-tab split goes back
    /// into the model, and what that returns runs next, ahead of the rest.
    fn perform_pane_effects(&self, effects: Vec<PaneEffect>) {
        let mut queue: VecDeque<PaneEffect> = effects.into();
        while let Some(effect) = queue.pop_front() {
            let next = match effect {
                PaneEffect::FocusWin { win, watched } => {
                    let ticket = self.queue_focus_win(win, watched);
                    if let Some(ticket) = ticket.filter(|_| watched) {
                        self.pane_model.borrow_mut().watch_sent(ticket);
                    }
                    Vec::new()
                }
                PaneEffect::Input(event) => {
                    self.send_input(event);
                    Vec::new()
                }
                PaneEffect::ToggleTerminal => {
                    self.toggle_terminal();
                    Vec::new()
                }
                PaneEffect::BindTerminal(id) => {
                    let target = TerminalTarget::Split {
                        win: 0,
                        orientation: SplitOrientation::Vertical,
                    };
                    if !self.queue_bind_terminal(id, target) {
                        tracing::warn!("terminal {} ended before the restart could show it", id.0);
                    }
                    Vec::new()
                }
                PaneEffect::Wait { path, wait } => {
                    self.wait_on(&path, wait.0);
                    Vec::new()
                }
                PaneEffect::Rebuild { spec } => {
                    let handles = self.rebuild_leaves(&spec);
                    let view = self.pane_view_now();
                    self.pane_model.borrow_mut().rebuilt(&handles, &view)
                }
                PaneEffect::ReopenDrawer { focus_win, label } => {
                    let started = self.toggle_drawer(label);
                    let ticket = focus_win
                        .filter(|_| started)
                        .and_then(|win| self.queue_focus_win(win, true));
                    self.pane_model.borrow_mut().restore_drawer(started, ticket);
                    Vec::new()
                }
                PaneEffect::SplitLeft { path } => {
                    let win = self.open_split_left(&path);
                    let view = self.pane_view_now();
                    self.pane_model.borrow_mut().split_left_done(win, &view)
                }
                PaneEffect::ReadDefaultTheme => {
                    let theme = self.preview_theme.read_default();
                    let view = self.pane_view_now();
                    self.pane_model.borrow_mut().theme_new_pages(theme, &view);
                    Vec::new()
                }
                PaneEffect::WriteDefaultTheme(theme) => {
                    self.preview_theme.write_default(theme);
                    Vec::new()
                }
                PaneEffect::Preview {
                    win,
                    path,
                    fallback,
                } => {
                    let previewed = path
                        .to_str()
                        .is_some_and(|p| self.preview_file(win, p) != 0);
                    if !previewed {
                        self.send_input(fallback);
                    }
                    Vec::new()
                }
            };
            for effect in next.into_iter().rev() {
                queue.push_front(effect);
            }
        }
    }

    /// Queues a `FocusWin` of `win`, watched when `watch`, and returns its ticket.
    fn queue_focus_win(&self, win: i64, watch: bool) -> Option<u64> {
        self.enqueue_focus(
            self.restart_generation(),
            Queued::Input(InputEvent::FocusWin { win }),
            watch,
        )
    }

    /// Publishes the model's layout when it changed, with the next `version`, and tells Neovim
    /// the in-place windows when they changed. Returns whether the layout changed.
    fn publish_panes(&self) -> bool {
        let changed = {
            let mut layout = self.pane_model.borrow().layout();
            let mut published = self.pane_layout.borrow_mut();
            layout.version = published.version;
            let changed = layout != **published;
            if changed {
                layout.version += 1;
                *published = Arc::new(layout);
            }
            changed
        };
        self.tell_in_place();
        changed
    }

    /// Sends Neovim the windows of the panes that edit in place when they, or the model's restart
    /// generation, differ from what it last sent. The generation is compared too because a
    /// restarted Neovim starts with no list and reuses the dead one's window handles, so an
    /// unchanged list must still reach it.
    fn tell_in_place(&self) {
        let told = {
            let model = self.pane_model.borrow();
            (model.generation(), model.in_place_wins())
        };
        if *self.in_place_told.borrow() == told {
            return;
        }
        self.send_input(InputEvent::SetInPlace {
            wins: told.1.clone(),
        });
        *self.in_place_told.borrow_mut() = told;
    }
}

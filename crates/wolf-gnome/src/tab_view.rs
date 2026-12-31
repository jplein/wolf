//! The GTK GLUE for NATIVE TABS: an [`adw::TabBar`] over an [`adw::TabView`],
//! where every tab owns its own core, a [`TabCore`]
//! (`specs/application-state.md#8-one-neovim-per-tab`).
//!
//! Every decision this module acts on is [`mod@crate::tabs_ui`]'s — what closing
//! a tab does, the title and tooltip a tab shows, and which tab's Neovim holds the
//! UI focus.
//! This file is the widget work of carrying those answers out.
//!
//! ## What is per TAB and what is per WINDOW
//!
//! Per tab: the core, its wake channel and drain, its liveness and restart
//! budget, its drawer session (which lives in the core), the pane view (its
//! `DrawingArea`s, its cmdline strip, its toast and its completion popup, and the
//! drawer's divider share), the tab's own empty-state page and its stylesheet, and its
//! [`crate::persistence::StateHandle`], which records the tab's sidebar page and search
//! fields. A tab carries all of it when it moves to another window.
//!
//! Per window: the header bar, the `win.` action namespace, the three transient
//! overlays, the crash/stall overlay and **the file-tree sidebar**. Each of them acts on the SELECTED tab's core, resolved at
//! call time through [`TabsHandle::selected_core`] or [`TabsHandle::core_source`].
//! The sidebar's placement is a measured constraint rather than a preference; see
//! `notes/wolf-gnome/window-structure.md`.
//!
//! ## The bar autohides, and that is load-bearing
//!
//! [`adw::TabBar::set_autohide`] is left at its default of `true`. At one page the
//! bar sits in its row below the header bar under either `gtk-titlebar-style`
//! ([`crate::tab_bar_slot`]), so a one-tab window is byte-identical in geometry to
//! one with no tab layer at all. The cage smokes' `PANE_ORIGIN_Y_EXPECTED` is only
//! correct while the bar is hidden; turning autohide off shifts the pane origin by
//! the bar's height and breaks the pointer smokes loudly through their shared
//! origin assertion, which is the guard.
//!
//! ## The close signal is a VETO, not a notification
//!
//! `close-page` asks whether the page may close and the handler MUST answer, with
//! [`adw::TabView::close_page_finish`], and return [`glib::Propagation::Stop`]. An
//! unanswered veto leaves the page on screen forever with no error and no message.
//!
//! Before it answers yes, the handler asks [`crate::tabs_ui::close_page_now`]. An
//! unconfirmed close of a live tab is refused and asks the tab's Neovim, after
//! selecting the page, since commands drain from the selected tab only and its
//! message must show; its drained `close_tab` confirms the tab and closes it. The last
//! page's close is answered with a REFUSAL, confirms the tab, since its own check has
//! passed, and is routed into the window's own close, whose check then skips it —
//! see [`crate::tabs_ui::close_outcome`].
//!
//! ## Restore
//!
//! `window::build` opens every planned tab before it builds any other widget,
//! each with its own Neovim and its saved tab, as saved, handed to core's
//! `WolfCore::restore_panes` through
//! [`crate::pane_view::PaneHandle::request_layout_rebuild`]. Core's pane model rebuilds each
//! on its own tab's first sync with a pane, against that tab's own Neovim, so a background tab
//! is restored like the selected one. A tab restored empty hands core nothing.
//!
//! ## Tab recency
//!
//! The view keeps its tabs' [`TabRecency`]: a real selection change moves the
//! selected tab to the front, and a tab that closes or moves away is forgotten.
//! [`TabsHandle::seed_recency`] reseeds it after a restore, because opening each
//! planned tab selects it in turn.
//!
//! ## Moving between windows
//!
//! libadwaita moves a page between any two views of the process, by a drop on another
//! window's bar or through [`TabsHandle::move_tab`]. Every view's `page-detached` asks
//! [`crate::tabs_ui::page_detached`] whether its tab is leaving rather than closing: a
//! departing tab is forgotten by this window and held by the process's [`SharedTabs`], which
//! also mints every tab's id, so a moved tab keeps its id in the window it joins. The view it
//! lands in takes it on `page-attached` ([`crate::tabs_ui::page_attached`]) and becomes its
//! owner, and the tab's drain follows its owner, so its wakes reach that window's shell.
//!
//! A window whose last tab has moved away closes from an idle once the transfer is over
//! ([`crate::tabs_ui::emptied_window_closes`]), without asking, since none of its tabs closed;
//! see `notes/wolf-gnome/the-coordinator-and-its-windows.md#moving-a-tab-between-windows`.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use adw::prelude::*;
use gtk::glib;

use wolf_core::app_state::Tab;
use wolf_core::session::remote::{Remote, Remotes};
use wolf_core::session::SessionEnder;
#[cfg(doc)]
use wolf_core::WolfCore;
use wolf_core::{
    AppStateStore, CloseTabAnswer, CoreConfig, Liveness, PaneOp, SessionId, TerminalId,
    UnsavedAnswer, WakeFn, WolfConfig,
};

use crate::appearance;
use crate::drawer::DrawerShare;
use crate::font_size_ui::FontSizeChange;
use crate::liveness_ui::{self, liveness_ui_of, LivenessUi};
use crate::overlay_list::FocusTarget;
use crate::pane_mode_ui::PaneMode;
use crate::pane_view::{self, PaneHandle};
use crate::persistence::{self, StateHandle, StateParts};
use crate::search_panel::SearchFields;
use crate::session_ui::{self, SessionLink, TabSession, WakeAction};
use crate::shell;
use crate::sidebar::SidebarPage;
use crate::stacking::TabRecency;
use crate::state_seam;
use crate::tab_core::{self, NotStarted, TabCore};
use crate::tabs_ui::{self, Attached, ClosePage, Detached, TabClose, TabId, TabUnsaved};
use crate::titlebar_background::{empty_state_background, EmptyStateStyle};
use crate::wake_pass::{self, WakePass};
use crate::CellMetrics;

/// Initial grid size handed to each tab's core; the authoritative size is
/// recomputed from the real widget allocation on the first resize.
const INITIAL_COLS: u16 = 80;
/// Initial grid rows (see [`INITIAL_COLS`]).
const INITIAL_ROWS: u16 = 24;

/// Wake channel capacity, per tab. One slot is enough: it coalesces a burst of
/// flushes into a single queued redraw (a dropped "full" send just means a redraw
/// is already pending).
const WAKE_CHANNEL_CAP: usize = 1;

/// One tab's core: `None` once [`TabHandle::shutdown`] has taken it out.
pub type CoreCell = Rc<RefCell<Option<TabCore>>>;

/// Resolves the core a window-level widget acts on — the SELECTED tab's — at call
/// time. A closure rather than a cell for [`FocusTarget`]'s reason: a value bound
/// once goes stale at the first tab switch. `None` means no tab is selected.
pub type CoreSource = Rc<dyn Fn() -> Option<CoreCell>>;

/// Opens a file the picker, the sidebar or the open dialog chose, at a `(line, col)` when
/// given, in the selected tab when its terminal drawer is the active pane, and answers whether
/// it did. On `false` the caller sends its own `InputEvent::Open`.
pub type FileOpener = Rc<dyn Fn(&Path, Option<(u64, u64)>) -> bool>;

/// Runs `f` on the core `source` resolves, or answers `None` when there is none.
///
/// The cell's borrow lives for this call alone, so a caller never holds it across
/// another core call — the borrow discipline `notes/crates-wolf-gnome-src-decisions.md#threading-and-the-wake`
/// records.
pub fn with_core<R>(source: &CoreSource, f: impl FnOnce(&TabCore) -> R) -> Option<R> {
    let cell = source()?;
    let core_ref = cell.borrow();
    let result = core_ref.as_ref().map(f);
    result
}

/// What [`build`] needs, as one struct rather than positional parameters (the
/// [`StateParts`] / [`crate::shell::ShellParts`] precedent).
pub struct TabsParts<'a> {
    /// The cell metrics the app launched with, which each new tab's pane view opens at.
    pub metrics: &'a Rc<CellMetrics>,
    /// The user configuration, whose appearance each tab's Neovim is started
    /// under ([`crate::appearance::apply_at_launch`]).
    pub config: &'a WolfConfig,
    /// The process's tab ids and tabs in transit, which the coordinator owns.
    pub shared: &'a Rc<SharedTabs>,
    /// The process's application-state store, which the coordinator owns, and which each tab's
    /// core posts its tab to; `None` with no state directory.
    pub store: Option<AppStateStore>,
    /// The process's channels to other machines, which the coordinator owns and a tab of another
    /// machine attaches through; `None` with no state directory.
    pub remotes: Option<Arc<Remotes>>,
}

/// What [`TabsHandle::open_tab`] needs for ONE tab.
pub struct TabParts {
    /// The directory this tab's Neovim starts in, and the directory it persists
    /// until Neovim reports a live one: the tab's planned cwd
    /// ([`crate::state_seam::TabPlan::cwd`]).
    pub cwd: PathBuf,
    /// Whether the tab opens in the empty state, which hides its panes behind its
    /// own status page.
    pub empty: bool,
    /// The user's sidebar PREFERENCE for this tab, which is what it persists.
    pub sidebar_shown: bool,
    /// The tab as it was SAVED, or `None` for a tab the user opened.
    ///
    /// Two consumers, and both are needed. The pane view realizes its root on this
    /// tab's first wake with a window grid, unless the tab is empty. And
    /// [`crate::persistence`] hands it to core as the SEED the tab writes until its core
    /// captures its own — which for a tab whose realization bound no pane is never. The tab
    /// keeps that tab's ID.
    pub saved: Option<Tab>,
    /// The sidebar page the tab shows when selected.
    pub sidebar_page: SidebarPage,
    /// The search panel's fields the tab records.
    pub search: SearchFields,
    /// The tab's drawer share: its saved one, or a new one.
    pub drawer_share: DrawerShare,
    /// Whether the sidebar showed in the tab New Tab was invoked from, when New Tab made
    /// this empty tab, and `None` for every other tab. A folder opened into this tab with
    /// no project state takes it ([`crate::open_folder::plan`]).
    pub new_tab_sidebar: Option<bool>,
    /// The session a folder tab attaches to ([`crate::session_ui::core_start`]).
    pub session: TabSession,
    /// The tab's ID when it replaces a tab on the same session, which keeps that tab's; `None`
    /// takes the saved tab's, else a fresh one.
    pub tab_id: Option<wolf_core::TabId>,
    /// The machine of the session the tab attaches to, by the name given to `ssh`; `None` for
    /// this machine ([`crate::state_seam::TabPlan::machine`]).
    pub machine: Option<String>,
}

/// One tab's restart state, read and written by [`crate::shell`]'s restart path.
///
/// Per tab because liveness is: a crash restarts its own tab.
#[derive(Default)]
pub struct TabRestart {
    /// FRONT-END re-entrancy guard for the restart. Needed in addition to the
    /// core's own CAS, whose `Ok(false)` would otherwise read as "no respawn
    /// happened".
    pub restarting: Cell<bool>,
    /// Whether a deferred automatic restart is already pending, so a burst of
    /// `Dead` wakes schedules exactly one.
    pub scheduled: Cell<bool>,
}

/// One tab's shared state.
struct TabInner {
    /// This tab's identity, unique in the process.
    id: TabId,
    /// This tab's ID (`specs/cli-and-file-open.md` §3), by which the window state and the window
    /// and tab commands name it: the saved tab's ID, else a fresh one. Kept across a crash
    /// restart.
    wolf_tab_id: wolf_core::TabId,
    /// The view that holds this page or last held it, so a tab can answer whether it is
    /// the selected one without the registry above it. An arrival replaces it.
    view: RefCell<adw::TabView>,
    /// The tab layer whose registry holds this tab, which its drain dispatches to, or
    /// `Weak::new()` while the tab is in transit. An arrival replaces it.
    owner: RefCell<Weak<TabsInner>>,
    /// This tab's page.
    page: adw::TabPage,
    /// This tab's own core.
    core: CoreCell,
    /// The sending half of this tab's wake channel. The core's wake closure holds a
    /// clone; [`TabHandle::shutdown`] closes the channel, which ends the drain.
    wake: async_channel::Sender<()>,
    /// This tab's restart state.
    restart: TabRestart,
    /// This tab's pane view — its `DrawingArea`s, cmdline strip, toast and popup.
    panes: PaneHandle,
    /// This tab's record of what its core is told about the tab it saves.
    state: StateHandle,
    /// This tab's empty-state page, an overlay child above its panes.
    empty_state: gtk::Widget,
    /// The empty-state page's own provider, which gives it this tab's `Normal` background.
    empty_style: EmptyStateStyle,
    /// [`TabParts::new_tab_sidebar`], kept in memory only.
    new_tab_sidebar: Option<bool>,
    /// Set by [`TabHandle::confirm_close`]: the `close-page` veto closes this tab without
    /// asking its Neovim.
    close_confirmed: Cell<bool>,
    /// Set by [`TabHandle::set_close_unchecked`]: this tab's next shutdown kills its Neovim,
    /// so its swap files survive.
    close_unchecked: Cell<bool>,
    /// What this tab's Neovim last answered Close Tab's ask, until
    /// [`TabHandle::take_close_answer`] takes it.
    close_answer: Cell<Option<CloseTabAnswer>>,
    /// The snapshot `generation` this tab's last full pass read, before its sync; `None` before
    /// the first.
    painted_generation: Cell<Option<u64>>,
    /// Set by [`TabHandle::wake`]: the next wake runs the full pass.
    wake_requested: Cell<bool>,
    /// The pane mode this tab's wakes last read, which the header bar's pane mode group shows
    /// while the tab is selected; `None` before the first and while the group shows none.
    pane_mode: Cell<Option<PaneMode>>,
    /// The state of this tab's connection to its session, kept between wakes.
    link: Cell<SessionLink>,
    /// Whether an End Session of this tab waits for its server's answer, so a second does
    /// nothing.
    ending: Cell<bool>,
}

/// A cloneable handle to ONE tab.
#[derive(Clone)]
pub struct TabHandle {
    inner: Rc<TabInner>,
}

/// A handle to one tab that does not keep it alive, for a deferred callback such as
/// the restart timer.
#[derive(Clone)]
pub struct WeakTab {
    inner: Weak<TabInner>,
}

impl WeakTab {
    /// The tab, or `None` once it has closed.
    #[must_use]
    pub fn upgrade(&self) -> Option<TabHandle> {
        self.inner.upgrade().map(|inner| TabHandle { inner })
    }
}

impl TabHandle {
    /// This tab's identity, unique in the process and kept across a move.
    #[must_use]
    pub fn id(&self) -> TabId {
        self.inner.id
    }

    /// This tab's ID, by which the window state and the `wolf` command's window and tab commands
    /// name it outside the process, where [`TabHandle::id`] means nothing.
    #[must_use]
    pub fn wolf_tab_id(&self) -> wolf_core::TabId {
        self.inner.wolf_tab_id
    }

    /// This tab's page, for the [`adw::TabView`] calls that name one.
    #[must_use]
    pub fn page(&self) -> &adw::TabPage {
        &self.inner.page
    }

    /// This tab's own core.
    #[must_use]
    pub fn core(&self) -> &CoreCell {
        &self.inner.core
    }

    /// This tab's core's [`Liveness`], or `None` once the core has been taken out.
    /// A lock-free atomic read, never an RPC.
    #[must_use]
    pub fn liveness(&self) -> Option<Liveness> {
        self.inner
            .core
            .borrow()
            .as_ref()
            .map(|core| core.liveness())
    }

    /// This tab's core's [`LivenessUi`]: the overlay of its session's link while that is not
    /// live ([`liveness_ui::link_ui`]), else from its liveness and, for a dead Neovim, its answer
    /// to [`WolfCore::may_auto_restart`]. `None` once the core has been taken out.
    #[must_use]
    pub fn liveness_ui(&self) -> Option<LivenessUi> {
        let core_ref = self.inner.core.borrow();
        let core = core_ref.as_ref()?;
        liveness_ui::link_ui(self.link()).or_else(|| Some(liveness_ui_of(&**core)))
    }

    /// The session this tab attached to, or `None` for a core in a server of the app's, and once
    /// the core has been taken out.
    #[must_use]
    pub fn session(&self) -> Option<SessionId> {
        self.inner.core.borrow().as_ref().and_then(TabCore::session)
    }

    /// The machine of this tab's session, by the name given to `ssh`: `None` for this machine,
    /// and once the core has been taken out.
    #[must_use]
    pub fn machine(&self) -> Option<String> {
        self.inner
            .core
            .borrow()
            .as_ref()
            .and_then(|core| core.machine().map(str::to_owned))
    }

    /// The session ID this tab's terminals carry in `WOLF_SESSION_ID`: its server's when it is
    /// attached, else the one it was given at its start. `None` once the core has been taken out.
    #[must_use]
    pub fn terminal_session_id(&self) -> Option<SessionId> {
        self.inner
            .core
            .borrow()
            .as_ref()
            .and_then(|core| core.session_id())
    }

    /// Whether closing this tab detaches from a session that goes on, so it asks nothing;
    /// `false` once the core has been taken out.
    #[must_use]
    pub fn detaches(&self) -> bool {
        self.inner
            .core
            .borrow()
            .as_ref()
            .is_some_and(TabCore::detaches)
    }

    /// What this wake does for the tab's session, by [`session_ui::wake_action`];
    /// [`WakeAction::Live`] once the core has been taken out.
    #[must_use]
    pub fn session_wake(&self) -> WakeAction {
        let core_ref = self.inner.core.borrow();
        core_ref.as_ref().map_or(WakeAction::Live, |core| {
            session_ui::wake_action(core.ended(), core.connection_lost())
        })
    }

    /// The state of this tab's connection to its session.
    #[must_use]
    pub fn link(&self) -> SessionLink {
        self.inner.link.get()
    }

    /// Sets the state of this tab's connection to its session.
    pub fn set_link(&self, link: SessionLink) {
        self.inner.link.set(link);
    }

    /// The ender an End Session of this tab waits on off the main loop ([`TabCore::ender`]),
    /// marking that end waiting until [`TabHandle::end_answered`]; `None` while one waits, and
    /// with no core.
    #[must_use]
    pub fn begin_end(&self) -> Option<SessionEnder> {
        if self.inner.ending.get() {
            return None;
        }
        let ender = self.inner.core.borrow().as_ref().map(TabCore::ender)?;
        self.inner.ending.set(true);
        Some(ender)
    }

    /// Marks this tab's End Session answered, so another may begin.
    pub fn end_answered(&self) {
        self.inner.ending.set(false);
    }

    /// Marks this tab's next close as confirmed, so the `close-page` veto closes it
    /// without asking its Neovim: a drained `close_tab`, which is Neovim's own verdict,
    /// or a programmatic close.
    pub fn confirm_close(&self) {
        self.inner.close_confirmed.set(true);
    }

    /// Whether [`TabHandle::confirm_close`] has confirmed this tab's close.
    #[must_use]
    pub fn close_confirmed(&self) -> bool {
        self.inner.close_confirmed.get()
    }

    /// Marks whether this tab closes without its Neovim's check, so that
    /// [`TabHandle::shutdown`] kills its Neovim rather than asking it to quit.
    pub fn set_close_unchecked(&self, unchecked: bool) {
        self.inner.close_unchecked.set(unchecked);
    }

    /// This tab's answer for Close Window and Quit, through [`tabs_ui::tab_unsaved`].
    ///
    /// An unconfirmed tab's answer also marks it: an unreachable one closes unchecked, as
    /// [`TabHandle::set_close_unchecked`]. A confirmed tab keeps its mark, since the last
    /// tab's own close confirms a tab that may have just closed unchecked.
    #[must_use]
    pub fn unsaved_answer(&self) -> TabUnsaved {
        let confirmed = self.close_confirmed();
        let answer = tabs_ui::tab_unsaved(confirmed, self.detaches(), self.liveness(), || {
            self.request_unsaved()
        });
        if !confirmed {
            self.inner
                .close_unchecked
                .set(answer == TabUnsaved::Unreachable);
        }
        answer
    }

    /// Asks this tab's Neovim for Close Tab's check through
    /// [`WolfCore::request_close_tab`], blocking up to core's RPC timeout.
    /// [`CloseTabAnswer::NoAnswer`] when the core is gone. The answer is also kept for
    /// [`TabHandle::take_close_answer`].
    ///
    /// The core is borrowed in its own statement, so no borrow outlives the ask.
    #[must_use]
    pub fn request_close_tab(&self) -> CloseTabAnswer {
        let answer = self
            .inner
            .core
            .borrow()
            .as_ref()
            .map(|core| core.request_close_tab());
        let answer = answer.unwrap_or(CloseTabAnswer::NoAnswer);
        self.inner.close_answer.set(Some(answer));
        answer
    }

    /// What this tab's Neovim last answered [`TabHandle::request_close_tab`], cleared as it is
    /// read; `None` when it has not been asked since the last read.
    pub fn take_close_answer(&self) -> Option<CloseTabAnswer> {
        self.inner.close_answer.take()
    }

    /// Asks this tab's Neovim, silently, whether it holds a modified buffer, through
    /// [`WolfCore::request_unsaved`], blocking up to core's RPC timeout.
    /// [`UnsavedAnswer::NoAnswer`] when the core is gone.
    ///
    /// The core is borrowed in its own statement, so no borrow outlives the ask.
    #[must_use]
    pub fn request_unsaved(&self) -> UnsavedAnswer {
        let answer = self
            .inner
            .core
            .borrow()
            .as_ref()
            .map(|core| core.request_unsaved());
        answer.unwrap_or(UnsavedAnswer::NoAnswer)
    }

    /// Has this tab's Neovim echo E37 or E162 for its first modified buffer, through
    /// [`WolfCore::show_unsaved`]. A no-op when the core is gone.
    pub fn show_unsaved(&self) {
        let core = self.inner.core.borrow();
        if let Some(core) = core.as_ref() {
            let _ = core.show_unsaved();
        }
    }

    /// This tab's restart state.
    #[must_use]
    pub fn restart(&self) -> &TabRestart {
        &self.inner.restart
    }

    /// A handle that does not keep this tab alive.
    #[must_use]
    pub fn downgrade(&self) -> WeakTab {
        WeakTab {
            inner: Rc::downgrade(&self.inner),
        }
    }

    /// Queues one wake on this tab's own channel, so its drain runs once more, and asks it to
    /// run the full pass ([`TabHandle::wake_pass`]). A full channel already holds one, and a
    /// closed one belongs to a closed tab.
    pub fn wake(&self) {
        self.inner.wake_requested.set(true);
        let _ = self.inner.wake.try_send(());
    }

    /// What this wake of the tab runs, by [`wake_pass::wake_pass`], recording the generation a
    /// full pass reads, as it stood before the sync. It advances core's pane model once, through
    /// `WolfCore::sync_panes`, so the full pass reads the layout this sync published, and a
    /// snapshot write during the sync leaves the next wake a full pass. A [`TabHandle::wake`] or
    /// a layout change the sync reports asks for the full pass. [`WakePass::Skip`] when the core
    /// is gone.
    #[must_use]
    pub fn wake_pass(&self) -> WakePass {
        let requested = self.inner.wake_requested.replace(false);
        // Own statement: the core borrow drops before the pane view is asked.
        let read = self.inner.core.borrow().as_ref().map(|core| {
            let generation = core.read_snapshot().generation;
            (generation, core.sync_panes())
        });
        let Some((generation, layout_changed)) = read else {
            return WakePass::Skip;
        };
        let work_queued = requested || layout_changed;
        let pass = wake_pass::wake_pass(
            generation,
            self.inner.painted_generation.get(),
            work_queued,
            self.is_selected(),
        );
        if pass == WakePass::Full {
            self.inner.painted_generation.set(Some(generation));
        }
        pass
    }

    /// The snapshot generation this tab's last full pass read before its sync, or `None` before
    /// the first: the `since` of the header bar's pane mode reading.
    #[must_use]
    pub fn painted_generation(&self) -> Option<u64> {
        self.inner.painted_generation.get()
    }

    /// The pane mode this tab's wakes last read ([`crate::pane_mode_ui::reading`]), `None` before
    /// the first and while the header bar's group shows none for it.
    #[must_use]
    pub fn pane_mode(&self) -> Option<PaneMode> {
        self.inner.pane_mode.get()
    }

    /// Records the pane mode a wake read for this tab.
    pub fn set_pane_mode(&self, mode: Option<PaneMode>) {
        self.inner.pane_mode.set(mode);
    }

    /// Where this tab sits in the tab BAR, counting from zero.
    ///
    /// [`adw::TabView`] owns this number and moves it when the user DRAGS a tab along
    /// the bar — `AdwTabBar` offers no property that turns dragging off — so it is the
    /// only authority for the order the user arranged. [`TabsHandle::entries`] is
    /// insertion order and does not track it. Read by
    /// `window::WindowHandle::window_entry`, which pairs it with the tab's
    /// [`TabHandle::wolf_tab_id`] and sorts through
    /// [`crate::state_seam::ordered_tab_states`] so the saved order is the one the user
    /// sees.
    ///
    /// `AdwTabView:shortcuts` keeps its default, which carries a
    /// `Ctrl+Shift+Page_Up` / `Ctrl+Shift+Page_Down` reorder chord — but whether that
    /// chord reaches libadwaita is unconfirmed, and no rule here rests on it:
    /// `window::wire_keys` installs a bubble-phase key controller on the toplevel and
    /// `input::named_key` maps `Page_Up` / `Page_Down` whatever the modifiers hold,
    /// answering `Propagation::Stop`, so it very likely reaches Neovim instead.
    #[must_use]
    pub fn page_position(&self) -> i32 {
        self.inner.view.borrow().page_position(&self.inner.page)
    }

    /// This tab's pane view.
    #[must_use]
    pub fn panes(&self) -> &PaneHandle {
        &self.inner.panes
    }

    /// This tab's cmdline strip — the focus-return target every overlay resolves
    /// through [`TabsHandle::focus_target`].
    #[must_use]
    pub fn focus_area(&self) -> gtk::DrawingArea {
        self.inner.panes.cmdline_widget()
    }

    /// Whether GTK currently shows this tab.
    #[must_use]
    pub fn is_selected(&self) -> bool {
        self.inner.view.borrow().selected_page().as_ref() == Some(&self.inner.page)
    }

    /// Shows or hides this tab's empty state and keeps its persisted directory in
    /// step.
    ///
    /// The widget half is per tab because the empty state is opaque and full-bleed
    /// over a tab's own panes; the sidebar, its header-bar toggle group and the
    /// `win.` actions the empty state also drives are per window and follow the
    /// selected tab through [`crate::shell::AppShell::apply_selected_tab`].
    pub fn set_empty(&self, empty: bool) {
        self.inner.empty_state.set_visible(empty);
        self.inner.state.set_empty(empty);
    }

    /// Hides this tab's empty-state page so a file opened from outside Wolf shows, and leaves
    /// the tab empty for persistence: it is still on no folder.
    pub fn hide_empty_state(&self) {
        self.inner.empty_state.set_visible(false);
    }

    /// Whether this tab is in the empty state.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.state.is_empty()
    }

    /// Records the window's sidebar page and search panel fields as this tab's; see
    /// [`crate::persistence::StateHandle::record_sidebar`].
    pub fn record_sidebar(&self, page: SidebarPage, search: SearchFields) {
        self.inner.state.record_sidebar(page, search);
    }

    /// The sidebar page this tab records, which selecting it shows.
    #[must_use]
    pub fn sidebar_page(&self) -> SidebarPage {
        self.inner.state.sidebar_page()
    }

    /// The search panel fields this tab records.
    #[must_use]
    pub fn search_fields(&self) -> SearchFields {
        self.inner.state.search_fields()
    }

    /// Asks this tab's core to capture every pane's cursor and top line, or preview scroll,
    /// and save the tab (`WolfCore::capture_views`). A no-op once the core is gone.
    pub fn capture_viewports(&self) {
        let core_ref = self.inner.core.borrow();
        if let Some(core) = core_ref.as_ref() {
            core.capture_views();
        }
    }

    /// Records the user's sidebar PREFERENCE for this tab.
    pub fn set_sidebar_shown(&self, shown: bool) {
        self.inner.state.set_sidebar_shown(shown);
    }

    /// The user's sidebar preference for this tab.
    #[must_use]
    pub fn sidebar_shown(&self) -> bool {
        self.inner.state.sidebar_shown()
    }

    /// [`TabParts::new_tab_sidebar`] as this tab was opened with it.
    #[must_use]
    pub fn new_tab_sidebar(&self) -> Option<bool> {
        self.inner.new_tab_sidebar
    }

    /// The cwd this tab's core was launched with.
    #[must_use]
    pub fn launch_cwd(&self) -> PathBuf {
        self.inner.state.launch_cwd().to_path_buf()
    }

    /// This tab's live directory, `""` while it is empty; see
    /// [`crate::persistence::StateHandle::live_directory`].
    #[must_use]
    pub fn live_directory(&self) -> String {
        self.inner.state.live_directory()
    }

    /// Refreshes this tab from its own core: its panes, its empty state's background
    /// (`TabHandle::refresh_empty_state`), and then its title and tooltip
    /// ([`TabHandle::refresh_label`]). `home` is the shell's captured home directory.
    ///
    /// It runs on each painting wake whose [`TabHandle::wake_pass`] is [`WakePass::Full`],
    /// selected or not (`AppShell::on_tab_wake`), and after a respawn. It first tells the pane
    /// view whether the tab is selected, which decides whether its sessions are shown.
    pub fn refresh(&self, home: &str) {
        self.inner.panes.set_tab_selected(self.is_selected());
        self.inner.panes.on_render_wake();
        self.refresh_empty_state();
        self.refresh_label(home);
    }

    /// Applies this tab's own `Normal` background to its empty state, through
    /// [`empty_state_background`].
    ///
    /// `Normal` is `resolve(0)`'s background, the one `PaneView::draw_pane` fills the grid
    /// from, so the view matches the grid. The snapshot guard and the core borrow are dropped
    /// before the provider is touched. With no core the view keeps its last colour.
    fn refresh_empty_state(&self) {
        let wanted = {
            let core_ref = self.inner.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            let snap = core.read_snapshot();
            empty_state_background(snap.highlights.resolve(0).bg)
        };
        self.inner.empty_style.apply(wanted);
    }

    /// Sets this tab's title and tooltip from its own Neovim's working directory
    /// through [`tabs_ui::tab_label`], so a `:cd` in a background tab retitles that
    /// tab alone.
    ///
    /// Both are compared before they are set, so a steady-state frame costs string
    /// compares rather than a property notification on every wake — the same reason
    /// [`crate::shell::AppShell`] caches the window title.
    pub fn refresh_label(&self, home: &str) {
        // Own statement: the cell borrow drops before the widget calls; `live_cwd` is no RPC.
        let (live, machine) = {
            let core_ref = self.inner.core.borrow();
            let core = core_ref.as_ref();
            (
                core.and_then(|core| core.live_cwd()),
                core.and_then(|core| core.machine().map(str::to_owned)),
            )
        };
        let label = tabs_ui::tab_label(self.is_empty(), live.as_deref(), home, machine.as_deref());
        let page = &self.inner.page;
        if page.title() != label.title {
            page.set_title(&label.title);
        }
        // libadwaita treats an unset and an empty tooltip alike, falling back to the title.
        let tooltip = label.tooltip.unwrap_or_default();
        if page.tooltip().unwrap_or_default() != tooltip {
            page.set_tooltip(&tooltip);
        }
    }

    /// Closes this tab's core: closes the wake channel, which ends the drain, uninstalls the
    /// empty state's provider ([`EmptyStateStyle::uninstall`]), then takes the core out and
    /// closes it through [`TabCore::close`]. That detaches from a session that goes on, and
    /// otherwise kills its Neovim for a tab marked by [`TabHandle::set_close_unchecked`], so its
    /// swap files survive, and shuts it down for any other. Idempotent.
    ///
    /// The core is taken in a statement of its own, so the cell's borrow is released
    /// before the close consumes the core and blocks on its teardown.
    pub fn shutdown(&self) {
        self.inner.wake.close();
        self.inner.empty_style.uninstall();
        let taken = self.inner.core.borrow_mut().take();
        if let Some(core) = taken {
            core.close(self.inner.close_unchecked.get());
        }
    }
}

/// A callback the shell registers, cloned out of its `RefCell` before it is called.
type TabCallback = Rc<dyn Fn(&TabHandle)>;

/// The process-scoped half of the tab layer, which the coordinator owns: the counter every
/// tab's [`TabId`] is minted from, and the tabs between two windows' views.
///
/// A tab in transit belongs to no window's registry, so the process holds it until a view
/// takes it on `page-attached`. See the module docs.
#[derive(Default)]
pub struct SharedTabs {
    /// The id the next opened tab gets.
    next_id: Cell<u64>,
    /// The tabs that have left one view and not yet landed in another.
    in_transit: RefCell<Vec<TabHandle>>,
}

impl SharedTabs {
    /// The next tab id, never handed out before in this process.
    pub fn mint(&self) -> TabId {
        let id = TabId(self.next_id.get());
        self.next_id.set(id.0 + 1);
        id
    }

    /// Holds `tab`, which has left its window's view, until a view takes it.
    pub fn depart(&self, tab: TabHandle) {
        self.in_transit.borrow_mut().push(tab);
    }

    /// Removes and returns the tab in transit that owns `page`, or `None` when none does.
    pub fn take(&self, page: &adw::TabPage) -> Option<TabHandle> {
        let mut in_transit = self.in_transit.borrow_mut();
        let index = in_transit.iter().position(|tab| tab.page() == page)?;
        Some(in_transit.remove(index))
    }

    /// Whether any tab is in transit.
    #[must_use]
    pub fn is_moving(&self) -> bool {
        !self.in_transit.borrow().is_empty()
    }

    /// Takes every tab in transit out and kills its Neovim. The tab was never asked about
    /// unsaved changes, so its Neovim is killed rather than asked to quit, and its swap files
    /// survive.
    ///
    /// A backstop: Quit and the last window's close are refused while a tab is in transit
    /// ([`tabs_ui::close_waits_for_move`]).
    pub fn kill_all(&self) {
        let tabs = std::mem::take(&mut *self.in_transit.borrow_mut());
        for tab in tabs {
            tab.set_close_unchecked(true);
            tab.shutdown();
        }
    }
}

/// The selection callback, with the tab the selection left, if it is still open.
type SelectedCallback = Rc<dyn Fn(Option<&TabHandle>)>;

/// The tab layer's shared state. Single GTK main thread, so `Cell` / `RefCell`
/// suffice.
struct TabsInner {
    /// The view holding every page.
    view: adw::TabView,
    /// The bar, below the header bar or inside it ([`crate::tab_bar_slot`]). Held here so a
    /// move between the two never drops it.
    bar: adw::TabBar,
    /// The cell metrics the app launched with, which each new tab's pane view opens at.
    metrics: Rc<CellMetrics>,
    /// The user configuration, for each new tab's appearance.
    config: WolfConfig,
    /// Every live tab, in INSERTION order — see [`TabsHandle::entries`], which is
    /// where the divergence from page order and its one affected consumer are stated.
    entries: RefCell<Vec<TabHandle>>,
    /// The process's tab ids and tabs in transit.
    shared: Rc<SharedTabs>,
    /// The store each new tab's core posts its tab to.
    store: Option<AppStateStore>,
    /// The channels a new tab of another machine attaches through.
    remotes: Option<Arc<Remotes>>,
    /// Set by [`TabsHandle::shutdown_all`]: the window is closing, and no tab may
    /// open over it.
    closing: Cell<bool>,
    /// The tab whose Neovim was last told it holds the UI focus, or `None`.
    ui_focused: Cell<Option<TabId>>,
    /// The tab last shown, so a selection change can name the tab it left.
    shown: Cell<Option<TabId>>,
    /// The tabs, most recently selected first.
    recency: RefCell<TabRecency>,
    /// What to run after a real selection change, set by
    /// [`TabsHandle::connect_selected`]. An `Rc` rather than a `Box` so it can be
    /// cloned out of the `RefCell` before it is called — the callback re-enters this
    /// module through the overlays it closes.
    on_selected: RefCell<Option<SelectedCallback>>,
    /// The body of every tab's drain, set by [`TabsHandle::connect_wake`].
    on_wake: RefCell<Option<TabCallback>>,
    /// What runs when a tab leaves this window, set by [`TabsHandle::connect_leaving`].
    on_leaving: RefCell<Option<TabCallback>>,
    /// What runs when a tab arrives from another window, set by
    /// [`TabsHandle::connect_arrived`].
    on_arrived: RefCell<Option<TabCallback>>,
}

impl TabsInner {
    /// The selected tab, or `None` before the first page exists.
    fn selected(&self) -> Option<TabHandle> {
        let page = self.view.selected_page()?;
        self.entry_for(&page)
    }

    /// The tab owning `page`, or `None` for a page already deregistered.
    fn entry_for(&self, page: &adw::TabPage) -> Option<TabHandle> {
        self.entries
            .borrow()
            .iter()
            .find(|entry| &entry.inner.page == page)
            .cloned()
    }

    /// Drops `page`'s entry from the registry. Idempotent.
    fn deregister(&self, page: &adw::TabPage) {
        self.entries
            .borrow_mut()
            .retain(|entry| &entry.inner.page != page);
    }

    /// The open channel to `machine`, connecting one when there is none.
    ///
    /// # Errors
    ///
    /// Why there is none: no state directory, or what `ssh` or the machine's broker said.
    fn remote(&self, machine: &str) -> Result<Arc<Remote>, String> {
        let remotes = self
            .remotes
            .as_ref()
            .ok_or_else(|| "no state directory for the channel to the machine".to_owned())?;
        remotes.get(machine).map_err(|err| err.to_string())
    }

    /// Opens one tab at page `position`, appended when `None`; see [`TabsHandle::open_tab`].
    fn open_tab(
        self: &Rc<Self>,
        mut parts: TabParts,
        position: Option<i32>,
    ) -> Result<TabHandle, NotStarted> {
        if self.closing.get() {
            return Err(NotStarted::new(
                "new tab not opened: the window is closing".to_owned(),
            ));
        }

        // Created before the core, so the startup flush's wake is queued rather than lost.
        // See notes/crates-wolf-gnome-src-decisions.md#threading-and-the-wake
        let (wake_tx, wake_rx) = async_channel::bounded::<()>(WAKE_CHANNEL_CAP);
        let wake: WakeFn = {
            let wake_tx = wake_tx.clone();
            Arc::new(move || {
                let _ = wake_tx.try_send(());
            })
        };
        let config = CoreConfig {
            init_lua: crate::app::init_lua_path(),
            cols: INITIAL_COLS,
            rows: INITIAL_ROWS,
            cwd: parts.cwd.clone(),
            terminfo_dir: wolf_core::terminfo_dir_from_env(),
        };
        let wolf_tab_id = parts
            .tab_id
            .or_else(|| parts.saved.as_ref().map(|saved| saved.id))
            .unwrap_or_else(wolf_core::TabId::random);
        let remote = match &parts.machine {
            Some(machine) => match self.remote(machine) {
                Ok(remote) => Some(remote),
                Err(err) => {
                    let dir = crate::title::located(&parts.cwd.to_string_lossy(), Some(machine));
                    let message = session_ui::session_not_opened(&dir, &err);
                    return Err(NotStarted::new(message));
                }
            },
            None => None,
        };
        let how = session_ui::core_start(tab_core::attaches_sessions(), parts.empty, parts.session);
        let started = tab_core::start(how, config, wake, wolf_tab_id, remote)?;
        let core = started.core;
        // Before anything else touches the core, so no terminal session starts without it.
        let session = self
            .store
            .as_ref()
            .map_or_else(wolf_core::SessionId::random, |store| {
                store.session_of(wolf_tab_id)
            });
        core.set_session_id(session);
        if let Some(store) = &self.store {
            match (core.session(), core.machine()) {
                (Some(session), Some(machine)) => {
                    store.serve_remote_tab(wolf_tab_id, session, machine);
                }
                (Some(session), None) => store.serve_tab(wolf_tab_id, session),
                (None, _) => {}
            }
            core.save_tab_to(store.clone(), wolf_tab_id);
        }
        // The session's server holds the tab: the tab takes its sidebar and seeds nothing.
        if started.restored {
            if let Some(tab) = core.saved_tab() {
                let plan = state_seam::saved_tab_plan(&tab, parts.cwd.clone(), false);
                parts.sidebar_shown = plan.sidebar_visible;
                parts.sidebar_page = plan.sidebar_page;
                parts.search = plan.search;
            }
            parts.saved = None;
        }
        let core: CoreCell = Rc::new(RefCell::new(Some(core)));
        // Before any widget, so the tab's panes first paint under the resolved scheme.
        appearance::apply_at_launch(&self.config, &core);

        let panes = pane_view::build(&core, &self.metrics);
        // Core's restore carries a non-empty saved tab's share; this keeps an empty one's.
        if !started.restored && parts.drawer_share != DrawerShare::new() {
            if let Some(core) = core.borrow().as_ref() {
                core.pane_op(PaneOp::ResizeDrawer(parts.drawer_share.get()));
            }
        }
        // Core rebuilds it at this tab's first sync with a pane, with no arity guard. A lone empty
        // edit pane rebuilds nothing but still takes the saved focus, zoom and drawer.
        if let Some(saved) = parts.saved.as_ref().filter(|_| !parts.empty) {
            panes.request_layout_rebuild(&saved.content);
        }

        // Stacking per `window::build`: a pane drag's fill and ghost, empty state, toast, popup.
        // The transient and crash overlays are window-overlay children, so they paint above all of these.
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&panes.widget()));
        let empty_state = shell::build_empty_state();
        let empty_style = EmptyStateStyle::install(wolf_tab_id, &empty_state);
        overlay.add_overlay(&panes.drop_widget());
        overlay.add_overlay(&panes.ghost_widget());
        overlay.add_overlay(&empty_state);
        overlay.add_overlay(&panes.toast_widget());
        overlay.add_overlay(&panes.pum_widget());

        let state = persistence::build(StateParts {
            core: &core,
            launch_cwd: parts.cwd,
            empty: parts.empty,
            sidebar_shown: parts.sidebar_shown,
            saved: parts.saved,
            sidebar_page: parts.sidebar_page,
            search: parts.search,
        });

        let id = self.shared.mint();
        let page = match position {
            Some(position) => self.view.insert(&overlay, position),
            None => self.view.append(&overlay),
        };
        let entry = TabHandle {
            inner: Rc::new(TabInner {
                id,
                wolf_tab_id,
                view: RefCell::new(self.view.clone()),
                owner: RefCell::new(Rc::downgrade(self)),
                page: page.clone(),
                core,
                wake: wake_tx,
                restart: TabRestart::default(),
                panes,
                state,
                empty_state,
                empty_style,
                new_tab_sidebar: parts.new_tab_sidebar,
                close_confirmed: Cell::new(false),
                close_unchecked: Cell::new(false),
                close_answer: Cell::new(None),
                painted_generation: Cell::new(None),
                wake_requested: Cell::new(false),
                pane_mode: Cell::new(None),
                link: Cell::new(SessionLink::Live),
                ending: Cell::new(false),
            }),
        };
        // The real title arrives with this tab's first refresh; until then the bar
        // draws the fallback rather than libadwaita's empty string.
        page.set_title(crate::title::WINDOW_TITLE_FALLBACK);
        entry.set_empty(parts.empty);

        self.entries.borrow_mut().push(entry.clone());
        // Tab 0's `append` selected its page before it was registered, so no notify recorded it.
        if self.view.selected_page().as_ref() == Some(&page) {
            self.shown.set(Some(id));
        }
        spawn_drain(entry.downgrade(), wake_rx);
        // AFTER registration. `append` already selects the FIRST page, so this is a
        // no-op for tab 0 and the switch for every later one.
        self.view.set_selected_page(&page);
        Ok(entry)
    }

    /// Reacts to a REAL selection change: runs the shell's callback with the tab the
    /// selection left, when it is still registered, then parks focus on the newly
    /// shown tab's strip.
    ///
    /// `connect_selected_page_notify` fires only on an actual change, so nothing
    /// here needs a same-page guard. A closed tab is deregistered before its page
    /// goes, so the selection it causes names no tab it left.
    fn on_selected_changed(&self) {
        let Some(entry) = self.selected() else {
            return;
        };
        self.recency.borrow_mut().select(entry.id());
        let previous = self
            .shown
            .replace(Some(entry.id()))
            .filter(|id| *id != entry.id())
            .and_then(|id| {
                self.entries
                    .borrow()
                    .iter()
                    .find(|tab| tab.id() == id)
                    .cloned()
            });
        // Cloned out in its own statement: the callback closes overlays, whose
        // focus-return resolves back through this module.
        let callback = self.on_selected.borrow().clone();
        if let Some(callback) = callback {
            callback(previous.as_ref());
        }
        // AFTER the overlays close, so their own focus-return cannot land on top of
        // this one. The strip belongs to the page GTK has just mapped.
        entry.focus_area().grab_focus();
    }

    /// Answers the `close-page` VETO. See the module docs: every arm must call
    /// [`adw::TabView::close_page_finish`] and return [`glib::Propagation::Stop`].
    fn on_close_page(&self, page: &adw::TabPage) -> glib::Propagation {
        // No borrow outlives the ask: the arms below take the core with `borrow_mut`.
        if let Some(entry) = self.entry_for(page) {
            let decision = tabs_ui::close_page_now(
                entry.close_confirmed(),
                entry.detaches(),
                entry.liveness(),
                || {
                    // Commands drain from the selected tab only, and its refusal must show.
                    if !entry.is_selected() {
                        self.view.set_selected_page(page);
                    }
                    entry.request_close_tab()
                },
            );
            match decision {
                ClosePage::Keep => {
                    self.view.close_page_finish(page, false);
                    return glib::Propagation::Stop;
                }
                ClosePage::CloseUnchecked => entry.set_close_unchecked(true),
                ClosePage::Close => {}
            }
        }
        // Bound in its own statement: the arms below take `borrow_mut`.
        let live_pages = self.entries.borrow().len();
        match tabs_ui::close_outcome(live_pages) {
            TabClose::CloseTab => {
                let entry = self.entry_for(page);
                if let Some(entry) = entry.as_ref() {
                    // Before the shutdown, so a session still running on this core is dropped first.
                    let callback = self.on_leaving.borrow().clone();
                    if let Some(callback) = callback {
                        callback(entry);
                    }
                }
                self.deregister(page);
                self.view.close_page_finish(page, true);
                if let Some(entry) = entry {
                    self.recency.borrow_mut().remove(entry.id());
                    entry.shutdown();
                }
                // The survivor's drain re-derives the title, the bars and the drawer divider.
                if let Some(selected) = self.selected() {
                    selected.wake();
                }
            }
            TabClose::CloseWindow => {
                // Refused, so the page survives until the toplevel tears it down.
                self.view.close_page_finish(page, false);
                // Spares this tab the window's check: it passed its own, or gave no answer and
                // closes unchecked.
                if let Some(entry) = self.entry_for(page) {
                    entry.confirm_close();
                }
                // No core borrow is held: `close()` runs the `close-request` handler synchronously, and that
                // takes every tab's core out with a `borrow_mut`.
                match self
                    .view
                    .root()
                    .and_then(|root| root.downcast::<gtk::Window>().ok())
                {
                    Some(window) => {
                        window.close();
                        // A close refused while a tab is in flight leaves this tab asked at its next close.
                        if !self.closing.get() {
                            if let Some(entry) = self.entry_for(page) {
                                entry.inner.close_confirmed.set(false);
                            }
                        }
                    }
                    None => stderr_line!(
                        "wolf-gnome: last tab closed but the tab view has no toplevel to close; \
                         the tab keeps its captive Neovim"
                    ),
                }
            }
        }
        glib::Propagation::Stop
    }

    /// Answers `page-detached` through [`tabs_ui::page_detached`]: a departing tab is
    /// forgotten here and handed to [`SharedTabs`]. See the module docs.
    fn on_page_detached(&self, page: &adw::TabPage) {
        let entry = self.entry_for(page);
        if tabs_ui::page_detached(entry.is_some(), self.closing.get()) != Detached::Departed {
            return;
        }
        let Some(entry) = entry else {
            return;
        };
        // Cloned out in its own statement: the shell's callback reads this layer.
        let callback = self.on_leaving.borrow().clone();
        if let Some(callback) = callback {
            callback(&entry);
        }
        self.deregister(page);
        self.recency.borrow_mut().remove(entry.id());
        if self.shown.get() == Some(entry.id()) {
            self.shown.set(None);
        }
        if self.ui_focused.get() == Some(entry.id()) {
            if let Some(core) = entry.core().borrow().as_ref() {
                core.set_ui_focus(false);
            }
            self.ui_focused.set(None);
        }
        entry.panes().sync_terminal_focus(false);
        *entry.inner.owner.borrow_mut() = Weak::new();
        self.shared.depart(entry);
    }

    /// Answers `page-attached` through [`tabs_ui::page_attached`]: a tab in transit is
    /// registered here and wakes, or is shut down when this window is closing. Recency and
    /// `shown` follow on the selection notify that comes next.
    fn on_page_attached(self: &Rc<Self>, page: &adw::TabPage) {
        let tab = self.shared.take(page);
        match tabs_ui::page_attached(tab.is_some(), self.closing.get()) {
            Attached::Opened => {}
            Attached::ShutDown => {
                if let Some(tab) = tab {
                    tab.set_close_unchecked(true);
                    tab.shutdown();
                }
            }
            Attached::Arrived => {
                let Some(tab) = tab else {
                    return;
                };
                *tab.inner.view.borrow_mut() = self.view.clone();
                *tab.inner.owner.borrow_mut() = Rc::downgrade(self);
                self.entries.borrow_mut().push(tab.clone());
                let callback = self.on_arrived.borrow().clone();
                if let Some(callback) = callback {
                    callback(&tab);
                }
                tab.wake();
                // The selection's grab is redone once the transfer is over: GTK keeps a focus move
                // pending from it, which takes the focus off the strip at the window's next paint.
                let weak = tab.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(tab) = weak.upgrade().filter(TabHandle::is_selected) {
                        tab.focus_area().grab_focus();
                    }
                });
            }
        }
    }

    /// Whether this window has emptied and closes: [`tabs_ui::emptied_window_closes`] over
    /// its registry, its view's transfer and its own close.
    fn emptied(&self) -> bool {
        // Bound in its own statement, so no borrow is held across the view's read.
        let tabs = self.entries.borrow().len();
        tabs_ui::emptied_window_closes(tabs, self.view.is_transferring_page(), self.closing.get())
    }

    /// Closes the window whose last tab has moved away, as the `TabClose::CloseWindow` arm
    /// does. It asks nothing, since its close handler finds no tab to ask.
    fn close_emptied_window(&self) {
        match self
            .view
            .root()
            .and_then(|root| root.downcast::<gtk::Window>().ok())
        {
            Some(window) => window.close(),
            None => stderr_line!(
                "wolf-gnome: the window's last tab moved away but its tab view has no toplevel \
                 to close"
            ),
        }
    }
}

/// Spawns one tab's drain: each received wake runs the [`TabsHandle::connect_wake`]
/// callback of the tab layer that owns the tab at that moment, until the channel closes
/// or the tab is gone.
///
/// The handle is `Weak`: the tab layer owns the tab, and a strong reference from a future
/// the main loop owns would keep a closed tab's pane view alive. A wake while the tab is
/// in transit is consumed and runs nothing. The loop never ends because a window went
/// away, or a tab whose first window closed would stop painting.
fn spawn_drain(tab: WeakTab, wake_rx: async_channel::Receiver<()>) {
    glib::spawn_future_local(async move {
        while wake_rx.recv().await.is_ok() {
            let Some(tab) = tab.upgrade() else {
                break;
            };
            // Bound in its own statement: the callback below may move the tab again.
            let owner = tab.inner.owner.borrow().upgrade();
            let Some(tabs) = owner else {
                continue;
            };
            // Cloned out in its own statement: the callback re-enters this module.
            let callback = tabs.on_wake.borrow().clone();
            if let Some(callback) = callback {
                callback(&tab);
            }
        }
    });
}

/// A cloneable handle to the window's tab layer.
#[derive(Clone)]
pub struct TabsHandle {
    inner: Rc<TabsInner>,
}

/// Builds the [`adw::TabView`] + [`adw::TabBar`] pair and connects the two signals
/// that make the tab layer behave: the selection notify and the `close-page` veto.
///
/// No page exists yet: `window::build` opens the planned tabs next, and
/// [`TabsHandle::open_tab`] is callable from any point after this. It needs no
/// window of its own — [`StateParts`] carries none, and the size that reaches
/// the saved window state is read at commit time by
/// `window::WindowHandle::window_entry`.
#[must_use]
pub fn build(parts: TabsParts<'_>) -> TabsHandle {
    let view = adw::TabView::new();
    let bar = adw::TabBar::new();
    bar.set_view(Some(&view));
    // Left at libadwaita's default of `true`, and stated rather than assumed: see
    // the module docs on why a one-tab window's geometry must not move.
    bar.set_autohide(true);

    let handle = TabsHandle {
        inner: Rc::new(TabsInner {
            view: view.clone(),
            bar,
            metrics: parts.metrics.clone(),
            config: parts.config.clone(),
            entries: RefCell::new(Vec::new()),
            shared: parts.shared.clone(),
            store: parts.store,
            remotes: parts.remotes,
            closing: Cell::new(false),
            ui_focused: Cell::new(None),
            shown: Cell::new(None),
            recency: RefCell::new(TabRecency::default()),
            on_selected: RefCell::new(None),
            on_wake: RefCell::new(None),
            on_leaving: RefCell::new(None),
            on_arrived: RefCell::new(None),
        }),
    };

    // Both handlers hold a `Weak`: the view is owned by `TabsInner`, so a strong reference from a
    // handler the view owns would leak every tab's pane view.
    {
        let weak = Rc::downgrade(&handle.inner);
        view.connect_selected_page_notify(move |_view| {
            if let Some(tabs) = upgrade(&weak) {
                tabs.inner.on_selected_changed();
            }
        });
    }
    {
        let weak = Rc::downgrade(&handle.inner);
        view.connect_close_page(move |view, page| {
            let Some(tabs) = upgrade(&weak) else {
                // Nothing left to decide with. Refuse rather than confirm: confirming would tear a page down
                // with its Neovim still running.
                view.close_page_finish(page, false);
                return glib::Propagation::Stop;
            };
            tabs.inner.on_close_page(page)
        });
    }
    {
        let weak = Rc::downgrade(&handle.inner);
        view.connect_page_detached(move |_view, page, _position| {
            if let Some(tabs) = upgrade(&weak) {
                tabs.inner.on_page_detached(page);
            }
        });
    }
    {
        let weak = Rc::downgrade(&handle.inner);
        view.connect_page_attached(move |_view, page, _position| {
            if let Some(tabs) = upgrade(&weak) {
                tabs.inner.on_page_attached(page);
            }
        });
    }
    {
        let weak = Rc::downgrade(&handle.inner);
        view.connect_page_reordered(move |_view, _page, _position| {
            // A reorder wakes no tab, so this wake commits the window state, which `list-tabs` reads.
            if let Some(selected) = upgrade(&weak).and_then(|tabs| tabs.inner.selected()) {
                selected.wake();
            }
        });
    }
    {
        let weak = Rc::downgrade(&handle.inner);
        view.connect_is_transferring_page_notify(move |_view| {
            if !upgrade(&weak).is_some_and(|tabs| tabs.inner.emptied()) {
                return;
            }
            // From an idle: this fires inside `transfer_page` and libadwaita's drop path, which
            // still touch this view afterwards.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(tabs) = upgrade(&weak).filter(|tabs| tabs.inner.emptied()) {
                    tabs.inner.close_emptied_window();
                }
            });
        });
    }

    handle
}

impl TabsHandle {
    /// The tab view, for placement as the window overlay's main child.
    #[must_use]
    pub fn view_widget(&self) -> gtk::Widget {
        self.inner.view.clone().upcast::<gtk::Widget>()
    }

    /// The tab bar, which [`crate::tab_bar_slot::TabBarSlot`] places below the header bar
    /// or inside it.
    #[must_use]
    pub fn bar_widget(&self) -> gtk::Widget {
        self.inner.bar.clone().upcast::<gtk::Widget>()
    }

    /// How many pages the view holds, the count `notify::n-pages` reports.
    #[must_use]
    pub fn n_pages(&self) -> usize {
        usize::try_from(self.inner.view.n_pages()).unwrap_or(0)
    }

    /// Runs `f` on each change of [`TabsHandle::n_pages`]. The view owns `f`, so it must hold
    /// only weak references to anything that owns the view.
    pub fn connect_n_pages(&self, f: impl Fn() + 'static) {
        self.inner.view.connect_n_pages_notify(move |_view| f());
    }

    /// Opens one tab: starts its own [`TabCore`] in [`TabParts::cwd`], then builds
    /// a fresh pane view inside a fresh page, with its own empty-state overlay, its
    /// own persistence glue and its own wake drain, SELECTED.
    ///
    /// [`NotStarted`] when the core fails to start, or when the window is closing
    /// ([`TabsHandle::shutdown_all`]); the caller refuses with it, or restarts a session of
    /// another version.
    ///
    /// The entry is registered BEFORE the page is selected, so the selection notify
    /// this triggers finds the tab it is about to switch to rather than nothing.
    ///
    /// # Errors
    ///
    /// Why the tab did not open.
    pub fn open_tab(&self, parts: TabParts) -> Result<TabHandle, NotStarted> {
        self.inner.open_tab(parts, None)
    }

    /// Replaces `old` with a tab opened from `parts` at `old`'s page position, SELECTED,
    /// then closes `old` through the ordinary `close-page` path, confirmed since a
    /// replacement is not a user's close, which shuts its Neovim down. [`NotStarted`], with
    /// `old` untouched, when the new tab's core fails to start.
    ///
    /// The new tab opens FIRST: closing a window's last page closes the window.
    /// No core borrow may be held across this call, since the close takes `old`'s
    /// core out with a `borrow_mut`.
    ///
    /// # Errors
    ///
    /// Why the new tab did not open.
    pub fn replace(&self, old: &TabHandle, parts: TabParts) -> Result<TabHandle, NotStarted> {
        let opened = self.inner.open_tab(parts, Some(old.page_position()))?;
        old.confirm_close();
        self.inner.view.close_page(old.page());
        Ok(opened)
    }

    /// Closes `tab` through the `close-page` veto, as the bar's close button does. Unless
    /// [`TabHandle::confirm_close`] confirmed it, a live tab's Neovim is asked first and
    /// the close is refused, to come back as a drained `close_tab`. A closing tab of
    /// several shuts its Neovim down, and the last tab's close closes the window. No core
    /// borrow may be held across this call, since the ask borrows the tab's core and
    /// either close takes a core out with a `borrow_mut`.
    pub fn close(&self, tab: &TabHandle) {
        self.inner.view.close_page(tab.page());
    }

    /// Selects `tab`'s page, which fires the selection callback as a click would.
    pub fn select(&self, tab: &TabHandle) {
        self.inner.view.set_selected_page(tab.page());
    }

    /// The tabs in the bar's page order, which [`TabsHandle::entries`] is not.
    #[must_use]
    pub fn in_page_order(&self) -> Vec<TabHandle> {
        let mut tabs = self.entries();
        tabs.sort_by_key(TabHandle::page_position);
        tabs
    }

    /// The tab Close Window shows: the first in page order whose Neovim holds a modified
    /// buffer or waits on the user, through [`tabs_ui::window_close`], or `None` when the
    /// window may close. Each tab is asked in turn through [`TabHandle::unsaved_answer`], and
    /// none after the one shown.
    ///
    /// No core borrow may be held across this call, since each ask borrows a tab's core.
    #[must_use]
    pub fn unsaved_tab(&self) -> Option<TabHandle> {
        let tabs = self.in_page_order();
        let answers = tabs.iter().map(TabHandle::unsaved_answer);
        match tabs_ui::window_close(answers) {
            tabs_ui::WindowClose::Show(index) => tabs.get(index).cloned(),
            tabs_ui::WindowClose::CloseAll => None,
        }
    }

    /// Shows a refused Close Window's or Quit's `tab`: selects it first, so its E37 or
    /// E162 shows in the tab it names, and then has its Neovim echo the message.
    pub fn show_unsaved(&self, tab: &TabHandle) {
        self.select(tab);
        tab.show_unsaved();
    }

    /// Reseeds the tab recency with the selected tab first and the rest in page
    /// order, as a restored window's recency starts.
    pub fn seed_recency(&self) {
        let mut tabs: Vec<(i32, TabId)> = self
            .entries()
            .iter()
            .map(|tab| (tab.page_position(), tab.id()))
            .collect();
        tabs.sort_by_key(|(position, _)| *position);
        let ids: Vec<TabId> = tabs.into_iter().map(|(_, id)| id).collect();
        let selected = self.selected().map(|tab| tab.id());
        let active = ids.iter().position(|&id| Some(id) == selected).unwrap_or(0);
        *self.inner.recency.borrow_mut() = TabRecency::seeded(&ids, active);
    }

    /// The tabs, most recently selected first.
    #[must_use]
    pub fn recency(&self) -> TabRecency {
        self.inner.recency.borrow().clone()
    }

    /// The selected tab, or `None` before the first page exists.
    ///
    /// The FOCUS, overlay and core answer: which tab's cmdline strip an overlay
    /// returns focus to, which tab a window-level toggle applies to, and which tab's
    /// core a window-level widget acts on. It has nothing to do with persistence — a
    /// window names EVERY tab, by [`TabHandle::wolf_tab_id`], and reaches them by
    /// [`TabsHandle::entries`].
    #[must_use]
    pub fn selected(&self) -> Option<TabHandle> {
        self.inner.selected()
    }

    /// The selected tab's core, or `None` before the first page exists.
    #[must_use]
    pub fn selected_core(&self) -> Option<CoreCell> {
        self.selected().map(|tab| tab.core().clone())
    }

    /// [`TabsHandle::selected_core`] as a [`CoreSource`], for the window-level
    /// widgets. The `Weak` is upgraded per call, so a widget outliving the tab layer
    /// resolves no core rather than keeping it alive.
    #[must_use]
    pub fn core_source(&self) -> CoreSource {
        let weak = Rc::downgrade(&self.inner);
        Rc::new(move || upgrade(&weak).and_then(|tabs| tabs.selected_core()))
    }

    /// The [`FileOpener`] for the window-level widgets. With the drawer active, Neovim's
    /// current window is the drawer's, which an `InputEvent::Open` would edit in, so the file
    /// goes where `specs/cli-and-file-open.md` §5.2 places it instead. The `Weak` is upgraded
    /// per call, as [`TabsHandle::core_source`]'s is.
    #[must_use]
    pub fn drawer_opener(&self) -> FileOpener {
        let weak = Rc::downgrade(&self.inner);
        Rc::new(move |path, at| {
            let Some(tab) = upgrade(&weak).and_then(|tabs| tabs.selected()) else {
                return false;
            };
            if !tab.panes().drawer_is_active() {
                return false;
            }
            tab.panes().open_picked(path.to_path_buf(), at);
            tab.wake();
            true
        })
    }

    /// Every live tab, in INSERTION order, for the shell's per-tab fan-outs.
    ///
    /// A `Vec` [`TabsInner::open_tab`] pushes each new page onto, with nothing
    /// reconciling it against [`adw::TabView`]'s page positions — so it diverges from
    /// the bar the first time the user reorders a tab. Most callers are
    /// order-insensitive fan-outs (wake each tab, count them), so this is left alone
    /// deliberately rather than sorted for the others.
    ///
    /// The callers that need the user's arrangement pair each entry with
    /// [`TabHandle::page_position`] and sort: `window::WindowHandle::window_entry`,
    /// through [`crate::state_seam::ordered_tab_states`], because
    /// [`crate::state_seam`]'s `restore_plans` replays a saved window's tabs
    /// positionally, and [`TabsHandle::seed_recency`].
    #[must_use]
    pub fn entries(&self) -> Vec<TabHandle> {
        self.inner.entries.borrow().clone()
    }

    /// How many tabs are live.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.entries.borrow().len()
    }

    /// Whether no tab is registered: before the first tab opens or arrives, and after the
    /// last one moves away.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.entries.borrow().is_empty()
    }

    /// Resolves the focus-return target for the transient overlays and the
    /// sidebar's two pages: the SELECTED tab's cmdline strip, read at CLOSE time.
    ///
    /// See [`FocusTarget`] for why this is a closure. The `Weak` is upgraded per
    /// call, so an overlay outliving the tab layer grabs nothing rather than
    /// panicking.
    #[must_use]
    pub fn focus_target(&self) -> FocusTarget {
        let weak = Rc::downgrade(&self.inner);
        Rc::new(move || {
            upgrade(&weak)
                .and_then(|tabs| tabs.selected())
                .map(|entry| entry.focus_area())
        })
    }

    /// Registers what runs after a real selection change, with the tab the selection
    /// left when it is still open — the shell records the window's sidebar into that
    /// tab and captures its panes, closes its transient overlays and wakes the newly
    /// selected tab there.
    pub fn connect_selected(&self, f: impl Fn(Option<&TabHandle>) + 'static) {
        *self.inner.on_selected.borrow_mut() = Some(Rc::new(f));
    }

    /// Registers the body of every tab's drain: what runs, with that tab, for each
    /// wake its core fires. A wake that arrives before this is set is dropped, which
    /// is why `window::build` wakes every tab once after registering it.
    pub fn connect_wake(&self, f: impl Fn(&TabHandle) + 'static) {
        *self.inner.on_wake.borrow_mut() = Some(Rc::new(f));
    }

    /// Registers what runs when a tab leaves this window, closed or moved away, before its
    /// Neovim can be shut down — the shell drops the sidebar sessions running on that tab's
    /// core there.
    pub fn connect_leaving(&self, f: impl Fn(&TabHandle) + 'static) {
        *self.inner.on_leaving.borrow_mut() = Some(Rc::new(f));
    }

    /// Registers what runs when a tab arrives from another window, once it is registered
    /// here and before it is selected.
    pub fn connect_arrived(&self, f: impl Fn(&TabHandle) + 'static) {
        *self.inner.on_arrived.borrow_mut() = Some(Rc::new(f));
    }

    /// Answers this view's `create-window`, which libadwaita emits for a tab dropped outside
    /// every bar, with the tab layer of a window `f` builds to receive it, or `None` to
    /// refuse. The view owns `f`, so it must hold only weak references to anything that owns
    /// the view.
    pub fn connect_create_window(&self, f: impl Fn() -> Option<TabsHandle> + 'static) {
        self.inner
            .view
            .connect_create_window(move |_view| f().map(|tabs| tabs.inner.view.clone()));
    }

    /// Steps the selected tab's font size by `change` ([`PaneHandle::change_font_size`]) at the
    /// configured family and line height. No other tab's size changes.
    pub fn change_font_size(&self, change: FontSizeChange) {
        if let Some(tab) = self.selected() {
            tab.panes().change_font_size(change, &self.inner.config);
        }
    }

    /// Moves `tab` the way a drop does: onto the end of `to`'s bar, or, with `None`, to the
    /// front of the view this view's `create-window` answers. Answers `false` when nothing
    /// moved: `tab` is not this window's, the new window was refused, or `to` is this window.
    ///
    /// No core borrow may be held across this call, since the departure and the arrival
    /// borrow the tab's core.
    pub fn move_tab(&self, tab: &TabHandle, to: Option<&TabsHandle>) -> bool {
        if self.inner.entry_for(tab.page()).is_none() {
            return false;
        }
        let (dest, position) = match to {
            Some(dest) => (dest.inner.view.clone(), dest.inner.view.n_pages()),
            None => {
                let created = self
                    .inner
                    .view
                    .emit_by_name::<Option<adw::TabView>>("create-window", &[]);
                let Some(created) = created else {
                    return false;
                };
                (created, 0)
            }
        };
        if dest == self.inner.view {
            return false;
        }
        self.inner.view.transfer_page(tab.page(), &dest, position);
        true
    }

    /// The terminal session the selected tab's active pane shows, or `None` for an editor
    /// pane or no tab: where the window's keys, committed text, Copy and Paste go.
    #[must_use]
    pub fn active_terminal(&self) -> Option<TerminalId> {
        self.selected()
            .and_then(|entry| entry.panes().active_terminal())
    }

    /// Reports terminal focus for every tab: the selected tab's active session holds it while
    /// `window_active`, and no other session does. The other tabs report first, so a tab
    /// switch sends the loss before the gain.
    pub fn sync_terminal_focus(&self, window_active: bool) {
        let entries = self.entries();
        for entry in entries.iter().filter(|entry| !entry.is_selected()) {
            entry.panes().sync_terminal_focus(false);
        }
        for entry in entries.iter().filter(|entry| entry.is_selected()) {
            entry.panes().sync_terminal_focus(window_active);
        }
    }

    /// Reports the UI focus to the tabs' Neovims: the selected tab's holds it while
    /// `window_active`, and no other does ([`crate::tabs_ui::focused_tab`]). Each
    /// edge [`crate::tabs_ui::focus_edges`] answers is sent to its tab's core, so a
    /// tab gaining the focus runs `:checktime`; an edge for a closed tab is skipped. The tab
    /// [`crate::tabs_ui::claimant`] names claims its session's driver.
    pub fn sync_ui_focus(&self, window_active: bool) {
        let selected = self.selected().map(|tab| tab.id());
        let next = tabs_ui::focused_tab(window_active, selected);
        let previous = self.inner.ui_focused.get();
        let entries = self.entries();
        for edge in tabs_ui::focus_edges(previous, next) {
            let Some(tab) = entries.iter().find(|tab| tab.id() == edge.tab) else {
                continue;
            };
            if let Some(core) = tab.core().borrow().as_ref() {
                core.set_ui_focus(edge.gained);
            }
        }
        let claimant = tabs_ui::claimant(previous, next)
            .and_then(|claimant| entries.iter().find(|tab| tab.id() == claimant));
        if let Some(tab) = claimant {
            if let Some(core) = tab.core().borrow().as_ref() {
                core.take_driver();
            }
        }
        self.inner.ui_focused.set(next);
    }

    /// Shuts every tab's Neovim down, for the window's close handler, and refuses
    /// every later [`TabsHandle::open_tab`].
    pub fn shutdown_all(&self) {
        self.inner.closing.set(true);
        for entry in self.entries() {
            entry.shutdown();
        }
    }
}

/// Upgrades a signal handler's `Weak<TabsInner>` back into a [`TabsHandle`].
///
/// Every closure this module installs holds a `Weak`, never an `Rc`; see [`build`].
fn upgrade(weak: &Weak<TabsInner>) -> Option<TabsHandle> {
    weak.upgrade().map(|inner| TabsHandle { inner })
}

#[cfg(test)]
mod tests {
    use super::WAKE_CHANNEL_CAP;

    // Pins the transport half of the wake bridge's safety argument against an `async-channel` change.
    // See notes/crates/wolf-gnome/src/tab_view.rs.md#wake-bridge-tests

    #[test]
    fn a_dropped_wake_implies_a_pending_wake() {
        let (wake_tx, wake_rx) = async_channel::bounded::<()>(WAKE_CHANNEL_CAP);

        for slot in 0..WAKE_CHANNEL_CAP {
            assert!(
                wake_tx.try_send(()).is_ok(),
                "filling the wake channel: send {slot} of {WAKE_CHANNEL_CAP} must be accepted, \
                 or the capacity is not what the drain loop was designed against"
            );
        }

        let overflow = wake_tx.try_send(());
        assert!(
            // Matched through a reference so `overflow` survives for the message.
            matches!(&overflow, Err(async_channel::TrySendError::Full(_))),
            "a send into a FULL wake channel must be refused with Full (the receiver is still \
             alive here, so a Closed would mean something else entirely); got {overflow:?}"
        );

        // The load-bearing implication: the wake that was just dropped left a
        // queued one behind it, so a handler run is still guaranteed to follow.
        assert!(
            wake_rx.try_recv().is_ok(),
            "a DROPPED wake must imply a PENDING wake: the send above was refused because the \
             queue was full, so an unconsumed item must still be there for the drain loop to \
             pop. If this ever fails, a death wake can be lost with no handler run after it, and \
             the crash overlay needs a periodic liveness poll to appear at all."
        );
    }

    #[test]
    fn consuming_a_wake_frees_the_slot_before_the_handler_runs() {
        let (wake_tx, wake_rx) = async_channel::bounded::<()>(WAKE_CHANNEL_CAP);

        for slot in 0..WAKE_CHANNEL_CAP {
            assert!(
                wake_tx.try_send(()).is_ok(),
                "filling the wake channel: send {slot} of {WAKE_CHANNEL_CAP} must be accepted"
            );
        }
        assert!(
            wake_tx.try_send(()).is_err(),
            "precondition: the wake channel must be full before the receive below can show \
             anything"
        );

        assert!(
            wake_rx.try_recv().is_ok(),
            "the queued wake must be receivable"
        );

        // `recv()` resolves over `try_recv`, popping the item before the future resolves, so a wake fired
        // during a handler run (the `mark_dead` case) is accepted, not dropped.
        assert!(
            wake_tx.try_send(()).is_ok(),
            "consuming a wake must free its slot BEFORE the handlers run: a death wake fired \
             while the drain loop is mid-handler must be accepted, not dropped"
        );
    }

    #[test]
    fn wake_channel_capacity_is_at_least_one() {
        assert_ne!(
            WAKE_CHANNEL_CAP, 0,
            "the wake channel capacity must be at least 1: async_channel::bounded panics on a \
             capacity of 0, and a zero-capacity channel would drop every wake fired while the \
             drain loop was not already parked in recv()"
        );

        let (wake_tx, wake_rx) = async_channel::bounded::<()>(WAKE_CHANNEL_CAP);
        assert!(
            wake_tx.try_send(()).is_ok(),
            "at least one wake must fit in the channel while nothing is draining it — that is \
             what makes a wake fired from a tokio worker reach the GTK main loop at all"
        );
        assert!(
            wake_rx.try_recv().is_ok(),
            "and the drain loop must be able to pop it"
        );
    }
}

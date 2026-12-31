//! The PROCESS-scoped layer above `wolf-gnome`'s windows: the one state store,
//! the one config read, the launch cell measurement, the ordered registry of live
//! windows, and the `app.`-namespace actions.
//!
//! Its pure seam is `next_free_id`.
//!
//! Everything a window needs is window-scoped and lives in [`crate::window`];
//! what lives here is only what a SECOND copy of would be wrong rather than
//! merely wasteful:
//!
//! - **The [`AppStateStore`].** A second store over the same `wolf.sqlite`
//!   keeps its own unchanged-tree baseline, and each of its writes replaces the
//!   whole window state the other wrote — so one window's entire session is lost
//!   with no panic and no error.
//! - **The stacking order** ([`StackingOrder`]). Wayland lets a client query
//!   neither which window is in front nor which is minimized, so the order is kept
//!   here from every window's focus changes and Wolf's own Minimize, seeded at
//!   launch from the saved window state.
//! - **The config.** One file, one read. N reads are N chances for two windows
//!   to disagree about the font mid-session.
//! - **The launch [`CellMetrics`].** The cell each new tab opens at and Reset Font Size returns
//!   a tab to, deterministic given the config. A tab's own size is its pane view's.
//! - **The `app.`-namespace actions.** `gio::ActionMap::add_action` REPLACES an
//!   existing entry, so installing them per window leaves the last window's
//!   closure holding the whole application's Quit — and closing that window
//!   would silently kill Ctrl+Shift+Q for every window still open. They are
//!   installed exactly once, here, and every window's shell installs `win.` rows
//!   only.
//! - **The launch plan.** A launch restores a SESSION, not a window:
//!   [`crate::state_seam::restore_plans`] answers with one plan per saved window.
//! - **The test-only readiness probe** ([`Coordinator::check_ready`]), process-scoped
//!   because its condition spans every window the launch restores.
//! - **The open channel's [`OpenListener`]** ([`Coordinator::listen`]). There is one socket
//!   per state directory and a second bind is refused as in use, and a request spans
//!   windows: its tab ID names a tab of any window, and a file goes to its project's tab. A
//!   `close-tab` command whose tab closes later is held here until it has, in whichever
//!   window that happens.
//! - **The tab ids and the tabs in transit** ([`SharedTabs`]). A moved tab keeps its id in
//!   the window it joins, so ids minted per window could collide there; and a tab between
//!   two windows mid-drag belongs to neither, so the process holds it.
//! - **The channels to other machines** ([`Remotes`]). Open Remote Folder, a reconnect and
//!   Start Again span windows, and every caller shares a machine's one broker channel
//!   (`specs/sessions.md#the-broker`): a second `Remotes` would open a second channel to a
//!   machine, whose failure the first never sees.
//! - **The recent folders** ([`RecentDirs`]), every machine's, which the palette's Open Recent
//!   rows read and Open Remote Folder records.
//!
//! ## Ownership, and why the direction is forced
//!
//! [`Coordinator`] is a cloneable `Rc<CoordinatorInner>` holding STRONG
//! [`WindowHandle`]s, and every window-side closure holds a
//! `Weak<CoordinatorInner>` it upgrades per use ([`upgrade`]). The reverse — a
//! window closure owning the coordinator — is a cycle through the whole graph:
//! the coordinator owns the handle, the handle owns the window, and the window
//! owns the closures. Nothing would ever be dropped.
//!
//! ## The state protocol
//!
//! Each tab's core captures its tab and posts it to the store under its tab ID
//! (`wolf_core::saved_tab`). Each window submits a `WindowEntry` naming its tabs by those
//! IDs, with its tab recency ([`crate::window::WindowHandle::window_entry`]), and the
//! coordinator orders them by the stacking order and submits them; the store joins the
//! windows with the posted tabs (`wolf_core::app_state::join_windows`).
//!
//! **"Nothing to write writes nothing" holds at every level.** A core whose tab cannot be
//! read posts what it last captured, else its seed; a tab whose core has posted nothing is
//! left out by the join, and so is a window left with no tab; and a submit of no window at
//! all ([`crate::state_seam::window_state`]'s `None`), or one the join leaves with none,
//! writes nothing, which is what stops a launch that never bound a pane from overwriting a
//! good save with an empty one.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use wolf_core::app_state::{ProjectState, TabEntry, WindowEntry};
use wolf_core::session::remote::Remotes;
use wolf_core::session::{registry, SessionListing};
use wolf_core::{
    AppStateStore, ErrorCode, OpenListener, OpenWait, PaletteWindow, Queued, RecentDirs,
    RecentFolder, SessionId, TakenCommand, TakenRequest, WakeFn, WolfConfig,
};

use crate::actions;
use crate::app;
use crate::command_action::{ui_action_for, UiAction};
use crate::open_folder::{self, Step};
use crate::open_request::{self, RemoteRoute, Route, TabRef};
use crate::ready_seam::{self, Blocker, ReadyStep, WindowReadiness};
use crate::refusal;
use crate::remote_ui::{self, RemoteFolder};
use crate::session_ui::{self, PickerActivation, PickerRow, SessionLink, TabSession};
use crate::stacking::StackingOrder;
use crate::state_seam::{self, CloseCommit, RestorePlan, TabPlan};
use crate::tab_core::{self, NotStarted, RemoteOpened};
use crate::tab_view::{CoreCell, SharedTabs, TabHandle, TabParts};
use crate::tabs_ui;
use crate::title;
use crate::window::{self, Built, WindowContent, WindowHandle, WindowParts};
use crate::window_command::{
    self, remote_not_opened, Attach, CloseTabReply, CommandWindow, LocalAttach, RemoteAttach,
    Target, CLOSE_REFUSED, NEW_TAB_NOT_OPENED, NEW_WINDOW_NOT_OPENED,
};
use crate::workspace;
use crate::CellMetrics;

/// How long the close and quit paths block waiting for the writer thread to land
/// the final window state, mirroring `wolf-ffi`'s shutdown flush.
///
/// The writer coalesces briefly and each write is one small SQLite transaction,
/// so two seconds is generous; it exists to bound the quit path against a wedged
/// filesystem, not to be reached.
const STATE_FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// The test-only environment variable that, set and non-empty, installs the
/// [`SMOKE_TAB_MOVE_ACTION`] action ([`Coordinator::install_smoke_tab_move`]).
pub const SMOKE_TAB_MOVE_ENV: &str = "WOLF_SMOKE_TAB_MOVE";

/// The `app.` action that moves the frontmost window's selected tab, taking one string
/// parameter: [`SMOKE_TAB_MOVE_TO_NEXT`] or [`SMOKE_TAB_MOVE_TO_NEW`].
pub const SMOKE_TAB_MOVE_ACTION: &str = "smoke-move-tab";

/// [`SMOKE_TAB_MOVE_ACTION`]'s parameter that moves the tab onto the bar of the window after
/// the frontmost in the stacking order.
pub const SMOKE_TAB_MOVE_TO_NEXT: &str = "next";

/// [`SMOKE_TAB_MOVE_ACTION`]'s parameter that moves the tab into a new window.
pub const SMOKE_TAB_MOVE_TO_NEW: &str = "new";

/// The start of the stderr line [`SMOKE_TAB_MOVE_ACTION`] writes once it has run, followed by
/// `moved <target>` or `refused <target>`, where `<target>` is its parameter.
pub const SMOKE_TAB_MOVE_PREFIX: &str = "wolf-smoke-tab-move: ";

/// The test-only environment variable that, set and non-empty, installs the
/// [`SMOKE_PAGE_SCRIPT_ACTION`] action ([`Coordinator::install_smoke_page_script`]).
pub const SMOKE_PAGE_SCRIPT_ENV: &str = "WOLF_SMOKE_PAGE_SCRIPT";

/// The `app.` action that runs a script in the page of the active pane of the frontmost window's
/// selected tab, taking one string parameter: the path of a file holding the script.
pub const SMOKE_PAGE_SCRIPT_ACTION: &str = "smoke-page-script";

/// The start of the stderr line [`SMOKE_PAGE_SCRIPT_ACTION`] writes, followed by `win=<win>
/// answer=<answer>`, the script's value as a string running to the end of the line, once it has
/// run, `win=<win> failed=<error>` when it throws, or `none` when no page or file could run it.
pub const SMOKE_PAGE_SCRIPT_PREFIX: &str = "wolf-smoke-page-script: ";

/// What a launch window that is no longer registered contributes to the readiness
/// predicate: no core, so [`ready_seam::Blocker::CoreNotAlive`].
const MISSING_WINDOW: WindowReadiness = WindowReadiness {
    liveness: None,
    panes: None,
    first_paint: None,
    has_keyboard: false,
    has_focus_widget: false,
};

/// A live window's identity, minted by the coordinator and never reused while
/// the window it names is alive.
///
/// `u16` because it is also the raise target `wolf_core::PaletteWindow::index`
/// carries, so the palette needs no second numbering.
pub type WindowId = u16;

/// The coordinator's shared state. Single GTK main thread, so `Cell` / `RefCell`
/// suffice; no APPLICATION state in this crate lives in a `static`, an `OnceLock`
/// or a `thread_local!`, which is what makes two `WolfCore`s in one process
/// independent. [`mod@crate::frame_metrics`] is the one carve-out — diagnostic
/// counters no application behaviour reads; see
/// `notes/wolf-gnome/frame-time-instrumentation.md`.
pub struct CoordinatorInner {
    /// The ONE state store, or `None` when no state directory could be resolved
    /// (state is then neither saved nor restored).
    store: Option<AppStateStore>,
    /// The user configuration, read once at `activate`.
    config: WolfConfig,
    /// The cell metrics measured from [`CoordinatorInner::config`] at the launch size, which every
    /// new tab opens at.
    metrics: Rc<CellMetrics>,
    /// The live windows, in the order they were opened. [`CoordinatorInner::stacking`]
    /// orders them for the save.
    windows: RefCell<Vec<WindowHandle>>,
    /// The window stacking order, kept from focus changes and Wolf's own Minimize.
    stacking: RefCell<StackingOrder>,
    /// The next id to mint; see [`Coordinator::mint_id`].
    next_id: Cell<WindowId>,
    /// Latched by [`Coordinator::quit`] BEFORE any window is closed, so each
    /// window's close handler reads it and skips its own commit.
    shutting_down: Cell<bool>,
    /// The readiness probe, `None` unless `WOLF_READY_FILE` names a file.
    ready: RefCell<Option<ReadyProbe>>,
    /// The open channel's listener, from [`Coordinator::listen`] until the quit or the last
    /// window's close takes it out; `None` before, after, or when it could not bind.
    listener: RefCell<Option<OpenListener>>,
    /// The tab ids and the tabs between two windows, shared by every window's tab layer.
    shared_tabs: Rc<SharedTabs>,
    /// The `close-tab` commands whose tab's Neovim closes it later, in the order they came.
    held_closes: RefCell<Vec<HeldClose>>,
    /// The saved tabs the launch could not open, one window per restored window, which every
    /// commit submits with the live windows ([`state_seam::unopened_window`]).
    orphans: RefCell<Vec<WindowEntry>>,
    /// The channels to other machines, one per machine, or `None` with no state directory.
    remotes: Option<Arc<Remotes>>,
    /// The recent folders of every machine, disabled with no state directory.
    recent: RecentDirs,
}

/// A `close-tab` command whose tab's Neovim answered Close Tab's ask with `Closing`, held until
/// no live window holds the tab ([`Coordinator::carry_out`]).
struct HeldClose {
    /// The window the tab was in when the command came.
    window: wolf_core::WindowId,
    /// The tab.
    tab: wolf_core::TabId,
    /// The command, answered `done` once the tab has closed.
    command: TakenCommand,
}

/// The test-only readiness probe's state; see [`Coordinator::check_ready`].
struct ReadyProbe {
    /// Where the pid is written.
    path: PathBuf,
    /// The windows the launch opened, set once [`Coordinator::restore_session`] has
    /// opened them all; `None` until then, which keeps a check during the launch
    /// from judging a partial set.
    launch: Option<Vec<WindowId>>,
    /// The blocker last reported on stderr.
    last: Option<Blocker>,
    /// Whether the file has been written (or the write failed). Never re-armed.
    fired: bool,
    /// The next first-paint ordinal to hand out.
    next_paint: u32,
}

/// A cloneable handle to the process-scoped coordinator.
#[derive(Clone)]
pub struct Coordinator {
    inner: Rc<CoordinatorInner>,
}

/// Builds the coordinator: opens the state store, reads the config, and measures
/// the cell.
///
/// Builds no window by itself — call [`Coordinator::install_app_actions`] and
/// then [`Coordinator::restore_session`].
#[must_use]
pub fn build() -> Coordinator {
    // The config is read once per process; see notes/crates-wolf-gnome-src-decisions.md#typography.
    let config = app::load_config();
    // The launch cell, measured before any window so that a resize before the first draw has one.
    let metrics = Rc::new(app::measure_metrics(&config, app::launch_font_pt(&config)));
    let state = wolf_core::state_dir();
    let remotes = state
        .clone()
        .map(|dir| Arc::new(Remotes::new(dir, config.remote_wolf.clone())));
    let recent = state.map_or_else(RecentDirs::disabled, |dir| RecentDirs::open(&dir));
    Coordinator {
        inner: Rc::new(CoordinatorInner {
            store: app::open_state_store(),
            config,
            metrics,
            windows: RefCell::new(Vec::new()),
            stacking: RefCell::new(StackingOrder::default()),
            next_id: Cell::new(0),
            shutting_down: Cell::new(false),
            ready: RefCell::new(app::ready_file_path().map(|path| ReadyProbe {
                path,
                launch: None,
                last: None,
                fired: false,
                next_paint: 0,
            })),
            listener: RefCell::new(None),
            shared_tabs: Rc::new(SharedTabs::default()),
            held_closes: RefCell::new(Vec::new()),
            orphans: RefCell::new(Vec::new()),
            remotes,
            recent,
        }),
    }
}

/// The first id at or after `next` that no live window holds: monotonic, wrapping,
/// and skipping.
///
/// The skip is two lines and removes a whole class of bug: after 65 536 windows the
/// counter wraps, and a reused id would make [`Coordinator::on_window_closing`]
/// deregister a DIFFERENT window than the one that closed, and
/// [`Coordinator::raise`] present it.
///
/// Pure, and separated from [`Coordinator::mint_id`]'s registry read for exactly
/// that reason: reaching the wrap through the coordinator would mean opening 65 536
/// windows, so the arithmetic is only testable as a function of `(next, live)`.
///
/// `live` is expected to be small — one Neovim process per entry — and is scanned
/// linearly. It must never hold every one of the 65 536 ids, which would make this
/// loop forever; a window costs a process and a tokio runtime, so that state is not
/// reachable.
#[must_use]
pub fn next_free_id(next: WindowId, live: &[WindowId]) -> WindowId {
    let mut id = next;
    while live.contains(&id) {
        id = id.wrapping_add(1);
    }
    id
}

/// A file a request opens once its folder lands, with the request's wait
/// ([`Coordinator::open_folder`], [`Coordinator::open_remote_folder`]).
pub struct RequestFile {
    /// The file, a path of the folder's machine.
    pub file: PathBuf,
    /// The request's `wolf --wait`, if any.
    pub wait: Option<OpenWait>,
}

/// What a folder route carries to where its folder lands: a request's file and activation
/// token, and whether the route has restarted the folder's session already.
#[derive(Default)]
pub struct Landing {
    /// The file to open once the folder lands.
    pub file: Option<RequestFile>,
    /// The request's activation token, which each raise passes on.
    pub token: Option<String>,
    /// Whether the route restarted the session of another version, so it does not again.
    pub restarted: bool,
}

/// A session of another version a route restarts ([`Coordinator::restart_session`]).
#[derive(Debug, Clone)]
pub struct RestartTarget {
    /// The session.
    pub session: SessionId,
    /// Its machine, `None` for this one.
    pub machine: Option<String>,
    /// Its folder, as the route's refusals name it ([`title::located`]).
    pub folder: String,
}

/// The restart a route asks for after `err`, when it names a session of another version that
/// the route has not `restarted`, of `machine` and in the folder `cwd`.
fn restart_target(
    err: &NotStarted,
    restarted: bool,
    machine: Option<&str>,
    cwd: &Path,
) -> Option<RestartTarget> {
    if !session_ui::restarts(err.other_version.is_some(), restarted) {
        return None;
    }
    Some(RestartTarget {
        session: err.other_version?,
        machine: machine.map(str::to_owned),
        folder: title::located(&cwd.to_string_lossy(), machine),
    })
}

/// What [`Coordinator::reattach`] did with a lost tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reattached {
    /// A tab on the session replaced it.
    Replaced,
    /// A broker's start or a restart runs off the main thread, and the tab is replaced or told
    /// why not once it answers.
    Pending,
    /// No tab replaced it.
    Failed,
}

/// A restored tab whose session's server speaks another version, which the launch restarts
/// once its windows show ([`Coordinator::restore_session`]).
struct LaunchRestart {
    /// The session.
    session: SessionId,
    /// The tab as the launch planned it.
    tab: TabPlan,
    /// Its saved window's ID.
    window: Option<wolf_core::WindowId>,
    /// Its saved window's size.
    window_size: Option<(i32, i32)>,
}

/// Why a route whose session restarted opens no tab once the application has gone.
const QUITTING: &str = "the application is quitting";

/// The refusal of a folder route whose tab closed before the folder landed, for `dir` on
/// `machine`.
fn folder_closed(dir: &str, machine: Option<&str>) -> NotStarted {
    let dir = title::located(dir, machine);
    NotStarted::new(session_ui::session_not_opened(&dir, "its tab has closed"))
}

/// Writes this process's pid to `path` through `<path>.tmp` and a rename, so a
/// reader sees either no file or the whole pid.
fn write_ready_file(path: &Path) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, ready_seam::ready_file_contents(std::process::id()))?;
    std::fs::rename(&tmp, path)
}

/// Runs `work` on a thread of its own and hands its answer to `then` on the main loop, for a
/// call that waits on `ssh` or a session's server, as `AppShell::open_session_picker` lists the
/// sessions.
pub(crate) fn off_main<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(T) + 'static,
) {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(work());
    });
    glib::spawn_future_local(async move {
        if let Ok(answer) = rx.recv().await {
            then(answer);
        }
    });
}

/// Upgrades a closure's `Weak<CoordinatorInner>` back into a [`Coordinator`].
///
/// Every window-side closure holds a `Weak`, never an `Rc`; see the module docs
/// on why that direction is forced.
#[must_use]
pub fn upgrade(weak: &Weak<CoordinatorInner>) -> Option<Coordinator> {
    weak.upgrade().map(|inner| Coordinator { inner })
}

impl Coordinator {
    /// A `Weak` reference for a window-side closure to hold.
    #[must_use]
    pub fn weak(&self) -> Weak<CoordinatorInner> {
        Rc::downgrade(&self.inner)
    }

    /// Installs the `app.`-namespace actions on the application, exactly ONCE
    /// per process.
    ///
    /// The mirror of [`crate::shell::AppShell::install_actions`], which installs
    /// the `win.` rows: same table, same "an unimplemented row is never
    /// installed" rule, opposite namespace. Splitting them is not tidiness — see
    /// the module docs for what a per-window `app.` install costs.
    ///
    /// Must run BEFORE the first window is built, so the menu and the chord
    /// controller resolve `app.quit` from the moment a window exists.
    pub fn install_app_actions(&self, app: &adw::Application) {
        for binding in actions::ACTION_TABLE {
            let Some(("app", name)) = binding.action.split_once('.') else {
                continue;
            };
            // A row resolves through its command, as the `win.` half does; one classifying to `Deferred` or
            // `NoGnomeEquivalent` is never installed, so the menu never shows an item that does nothing.
            let Some(command) = binding.command else {
                stderr_line!(
                    "wolf-gnome: app-scoped action {:?} carries no command; not installed",
                    binding.action
                );
                continue;
            };
            let ui_action = ui_action_for(command);
            if matches!(
                ui_action,
                UiAction::Deferred(_) | UiAction::NoGnomeEquivalent(_)
            ) {
                continue;
            }

            let action = gio::SimpleAction::new(name, None);
            let coordinator = self.clone();
            // The application's action map owns this closure and outlives every window, so a strong
            // coordinator reference here makes no cycle.
            let app_for_action = app.clone();
            action.connect_activate(move |_action, _parameter| {
                coordinator.perform(ui_action, &app_for_action);
            });
            app.add_action(&action);
        }
    }

    /// Performs one `app.`-scoped [`UiAction`].
    ///
    /// Deliberately NOT exhaustive over [`UiAction`]: the arms here are the ones
    /// an `app.`-namespace row can reach, and every other variant is a `win.`
    /// row's, performed by [`crate::shell::AppShell::perform`] against a
    /// particular window. An unexpected variant is printed rather than dropped,
    /// for the same reason that one's `Deferred` arm is.
    fn perform(&self, action: UiAction, app: &adw::Application) {
        match action {
            UiAction::NewWindow => {
                self.open_new_window(app);
            }
            UiAction::QuitApplication => self.quit(app.upcast_ref()),
            other => {
                stderr_line!(
                    "wolf-gnome: app-scoped ui action not performed: {other:?} needs a window and \
                     belongs in the win. namespace"
                );
            }
        }
    }

    /// Installs the test-only [`SMOKE_TAB_MOVE_ACTION`] on the application, which
    /// [`crate::app`] calls only when [`SMOKE_TAB_MOVE_ENV`] arms it. It has no accelerator
    /// and no menu row.
    ///
    /// The action moves the selected tab of the frontmost window of the stacking order the
    /// way a drop does ([`WindowHandle::move_selected_tab`]): onto the bar of the window after
    /// it for [`SMOKE_TAB_MOVE_TO_NEXT`], into a new window for [`SMOKE_TAB_MOVE_TO_NEW`].
    /// It then writes one [`SMOKE_TAB_MOVE_PREFIX`] line to stderr, `moved <target>` or
    /// `refused <target>`.
    pub fn install_smoke_tab_move(&self, app: &adw::Application) {
        let action = gio::SimpleAction::new(SMOKE_TAB_MOVE_ACTION, Some(glib::VariantTy::STRING));
        // The application's action map owns this closure, as in `install_app_actions`.
        let coordinator = self.clone();
        action.connect_activate(move |_action, parameter| {
            let target = parameter.and_then(|p| p.str()).unwrap_or_default();
            coordinator.smoke_move_tab(target);
        });
        app.add_action(&action);
    }

    /// Carries out one [`SMOKE_TAB_MOVE_ACTION`]; see [`Coordinator::install_smoke_tab_move`].
    fn smoke_move_tab(&self, target: &str) {
        let handles = self.handles();
        let ids: Vec<WindowId> = handles.iter().map(WindowHandle::id).collect();
        // Bound in its own statement: the move opens and closes windows, which borrow it.
        let order = self.inner.stacking.borrow().order(&ids);
        let at = |index: usize| {
            order
                .get(index)
                .and_then(|id| handles.iter().find(|handle| handle.id() == *id))
        };
        let moved = match (at(0), target) {
            (Some(front), SMOKE_TAB_MOVE_TO_NEXT) => {
                at(1).is_some_and(|next| front.move_selected_tab(Some(next)))
            }
            (Some(front), SMOKE_TAB_MOVE_TO_NEW) => front.move_selected_tab(None),
            _ => false,
        };
        let verdict = if moved { "moved" } else { "refused" };
        let line = format!("{SMOKE_TAB_MOVE_PREFIX}{verdict} {target}\n");
        let _ = std::io::stderr().write_all(line.as_bytes());
    }

    /// Installs the test-only [`SMOKE_PAGE_SCRIPT_ACTION`] on the application, which
    /// [`crate::app`] calls only when [`SMOKE_PAGE_SCRIPT_ENV`] arms it. It has no accelerator
    /// and no menu row.
    ///
    /// The action reads the script from the file its parameter names and runs it in the page of
    /// the active pane of the frontmost window's selected tab
    /// ([`crate::pane_view::PaneHandle::run_smoke_page_script`]), which writes one
    /// [`SMOKE_PAGE_SCRIPT_PREFIX`] line to stderr.
    pub fn install_smoke_page_script(&self, app: &adw::Application) {
        let action =
            gio::SimpleAction::new(SMOKE_PAGE_SCRIPT_ACTION, Some(glib::VariantTy::STRING));
        // The application's action map owns this closure, as in `install_app_actions`.
        let coordinator = self.clone();
        action.connect_activate(move |_action, parameter| {
            let path = parameter.and_then(|p| p.str()).unwrap_or_default();
            coordinator.smoke_page_script(path);
        });
        app.add_action(&action);
    }

    /// Carries out one [`SMOKE_PAGE_SCRIPT_ACTION`]; see
    /// [`Coordinator::install_smoke_page_script`].
    fn smoke_page_script(&self, path: &str) {
        let handles = self.handles();
        let ids: Vec<WindowId> = handles.iter().map(WindowHandle::id).collect();
        let order = self.inner.stacking.borrow().order(&ids);
        let tab = order
            .first()
            .and_then(|id| handles.iter().find(|handle| handle.id() == *id))
            .and_then(WindowHandle::selected_tab);
        match (tab, std::fs::read_to_string(path)) {
            (Some(tab), Ok(script)) => tab.panes().run_smoke_page_script(&script),
            _ => stderr_line!("{SMOKE_PAGE_SCRIPT_PREFIX}none"),
        }
    }

    /// Restores the whole saved SESSION: every saved window, or exactly one
    /// empty-state window when there is nothing to restore.
    ///
    /// The plans are frontmost first, and every window is built and registered
    /// BACKMOST first, unpresented, so no commit sees part of the session. The
    /// stacking order is seeded from the plans before any window is presented.
    ///
    /// The windows then map backmost first, each presented only once the one behind
    /// it has painted ([`state_seam::present_after`], [`WindowHandle::show_after`]). A
    /// Wayland client cannot raise itself, a compositor may focus each toplevel as it
    /// maps, and windows presented in one burst map in no promised order, so only a
    /// chain maps the frontmost last and keeps the others in their saved order.
    /// Minimized windows are presented at once, outside the chain.
    ///
    /// A window opens when at least one of its tabs' cores starts; one where none
    /// does is skipped and does not abort the others. A saved tab of another machine attaches to
    /// its session there ([`state_seam::on_machine`]). Each machine's broker is reached once,
    /// on the main thread, before any window is built: the tabs of a machine it cannot reach
    /// are left out and carried with their references for the next launch, and a toast names
    /// the machine. When no window opens and a saved window was planned, the empty state opens
    /// in a window of its own ([`state_seam::opens_empty_state`]); only when that fails too
    /// does the application have no window and exit.
    ///
    /// A tab that did not open is refused in the frontmost tab once the windows show, but one
    /// whose session's server speaks another version, which is carried as the others are and
    /// then restarted one at a time ([`Coordinator::restart_launch_tabs`]).
    pub fn restore_session(&self, app: &adw::Application) {
        // Canonicalized so `launch_decision`'s comparisons hold: `Path` equality resolves no symlinks.
        let process_cwd = std::env::current_dir()
            .ok()
            .map(|cwd| std::fs::canonicalize(&cwd).unwrap_or(cwd));
        let home = workspace::home_dir();
        // `None` for no saved state and for one that cannot be read; reading never rewrites it.
        let saved = self
            .inner
            .store
            .as_ref()
            .and_then(AppStateStore::window_state);
        let mut plans = state_seam::restore_plans(
            saved.as_ref(),
            process_cwd.as_deref(),
            home.as_deref(),
            Path::is_dir,
        );
        let attaches = tab_core::attaches_sessions();
        if let Some(store) = &self.inner.store {
            for tab in plans.iter_mut().flat_map(|plan| &mut plan.tabs) {
                let Some(saved) = tab.saved.as_ref().map(|saved| saved.id) else {
                    continue;
                };
                if let Some(machine) = store.tab_machine(saved) {
                    state_seam::on_machine(tab, &machine, store.tab_session(saved));
                } else if !tab.empty {
                    tab.session = session_ui::launch_session(attaches, store.tab_session(saved));
                }
            }
        }
        let unreached: BTreeSet<String> = state_seam::plan_machines(&plans)
            .into_iter()
            .filter(|machine| {
                self.inner
                    .remotes
                    .as_ref()
                    .is_none_or(|remotes| remotes.get(machine).is_err())
            })
            .collect();

        // Backmost first; the frontmost plan, index 0, is built last.
        let mut built: Vec<(WindowHandle, bool)> = Vec::new();
        let mut orphans = Vec::new();
        let mut refusals = Vec::new();
        let mut restarts = VecDeque::new();
        for plan in plans.iter().rev() {
            let handle = state_seam::without_machines(plan, &unreached).and_then(|reached| {
                let Built { window, not_opened } =
                    self.open_window(app.upcast_ref(), WindowContent::Planned(&reached), false);
                for (index, err) in not_opened {
                    match (err.other_version, reached.tabs.get(index)) {
                        (Some(session), Some(tab)) => restarts.push_back(LaunchRestart {
                            session,
                            tab: tab.clone(),
                            window: reached.saved_id,
                            window_size: reached.window_size,
                        }),
                        _ => refusals.push(err.message),
                    }
                }
                window
            });
            let opened: Vec<wolf_core::TabId> = handle
                .as_ref()
                .map(|handle| {
                    handle
                        .wolf_tab_ids()
                        .into_iter()
                        .map(|(id, _)| id)
                        .collect()
                })
                .unwrap_or_default();
            if let Some(orphan) = state_seam::unopened_window(plan, &opened) {
                orphans.push(orphan);
            }
            if let Some(handle) = handle {
                built.push((handle, plan.minimized));
            }
        }
        // Frontmost first, the plans' order, which a commit keeps among the orphans.
        orphans.reverse();
        if let Some(store) = &self.inner.store {
            let carried = orphans.iter().flat_map(|window| &window.tabs);
            for tab in carried {
                if let TabEntry::Saved(saved) = tab {
                    if let Some(session) = store.tab_session(saved.id) {
                        store.serve_tab(saved.id, session);
                    }
                }
            }
        }
        *self.inner.orphans.borrow_mut() = orphans;
        if built.is_empty() && state_seam::opens_empty_state(&plans, 0) {
            let empty = state_seam::restore_plans(None, None, home.as_deref(), Path::is_dir);
            if let Some(plan) = empty.first() {
                let handle = self
                    .open_window(app.upcast_ref(), WindowContent::Planned(plan), false)
                    .window;
                built.extend(handle.map(|handle| (handle, false)));
            }
        }
        let seeded: Vec<(WindowId, bool)> = built
            .iter()
            .rev()
            .map(|(handle, minimized)| (handle.id(), *minimized))
            .collect();
        *self.inner.stacking.borrow_mut() = StackingOrder::seeded(&seeded);
        let minimized: Vec<bool> = built.iter().map(|(_, minimized)| *minimized).collect();
        for ((handle, _), behind) in built.iter().zip(state_seam::present_after(&minimized)) {
            match behind {
                None => handle.show_after(&[]),
                Some(behind) => handle.show_after(&[built[behind].0.clone()]),
            }
        }
        let unreached: Vec<String> = unreached.into_iter().collect();
        if let Some(toast) = remote_ui::machines_not_reached(&unreached) {
            refusal::refuse(self.frontmost_core().as_ref(), &toast);
        }
        for message in refusals {
            refusal::refuse(self.frontmost_core().as_ref(), &message);
        }
        let opened: Vec<WindowId> = seeded.iter().map(|(id, _)| *id).collect();
        if opened.is_empty() {
            stderr_line!(
                "wolf-gnome: no window could be opened for any of the {} restored plans; exiting",
                plans.len()
            );
        }
        self.arm_ready(opened);
        self.check_ready();
        self.restart_launch_tabs(app.upcast_ref(), restarts, HashMap::new());
    }

    /// Restarts the session of each of `pending`'s tabs in turn, the next once the previous
    /// landed or was refused, so each prompt names one folder
    /// (`specs/application-state.md#5-restoring-at-launch`). A restarted tab opens in the window
    /// of its saved window's ID while that is open, else in a window `moved` names for that ID,
    /// else in a new one, and leaves the carried orphans ([`state_seam::without_tab`]); a refusal
    /// shows in the frontmost tab and leaves its orphan for the next launch.
    fn restart_launch_tabs(
        &self,
        app: &gtk::Application,
        mut pending: VecDeque<LaunchRestart>,
        mut moved: HashMap<wolf_core::WindowId, wolf_core::WindowId>,
    ) {
        let Some(next) = pending.pop_front() else {
            return;
        };
        let target = RestartTarget {
            session: next.session,
            machine: next.tab.machine.clone(),
            folder: title::located(&next.tab.cwd.to_string_lossy(), next.tab.machine.as_deref()),
        };
        let app = app.downgrade();
        self.restart_session(target, None, move |coordinator, refused| {
            let Some(app) = app.upgrade() else {
                return;
            };
            match refused {
                None => coordinator.land_launch_tab(&app, &next, &mut moved),
                Some(text) => refusal::refuse(coordinator.frontmost_core().as_ref(), &text),
            }
            coordinator.restart_launch_tabs(&app, pending, moved);
        });
    }

    /// Opens `restart`'s tab once its session restarted; see
    /// [`Coordinator::restart_launch_tabs`].
    fn land_launch_tab(
        &self,
        app: &gtk::Application,
        restart: &LaunchRestart,
        moved: &mut HashMap<wolf_core::WindowId, wolf_core::WindowId>,
    ) {
        let window = restart
            .window
            .and_then(|id| self.wolf_handle(*moved.get(&id).unwrap_or(&id)));
        let opened = match window {
            Some(handle) => handle.open_tab(&restart.tab),
            None => {
                let plan = RestorePlan {
                    saved_id: None,
                    window_size: restart.window_size,
                    active_tab: 0,
                    minimized: false,
                    tabs: vec![restart.tab.clone()],
                };
                self.open_window(app, WindowContent::Planned(&plan), true)
                    .into_result()
                    .and_then(|handle| {
                        if let Some(saved) = restart.window {
                            moved.insert(saved, handle.wolf_window_id());
                        }
                        handle.selected_tab().ok_or_else(|| {
                            NotStarted::new("the restored tab's window holds no tab".to_owned())
                        })
                    })
            }
        };
        match opened {
            Ok(_) => {
                if let Some(saved) = restart.tab.saved.as_ref().map(|saved| saved.id) {
                    let orphans = state_seam::without_tab(&self.inner.orphans.borrow(), saved);
                    *self.inner.orphans.borrow_mut() = orphans;
                }
                self.commit_tree();
            }
            Err(err) => refusal::refuse(self.frontmost_core().as_ref(), &err.message),
        }
    }

    /// Restarts `target`'s session, unforced and off the main thread, and acts on the answer
    /// through [`session_ui::restart_step`]: `then` gets `None` once the session started again,
    /// so the route attaches its tab, and the refusal's text otherwise. A refusal for unsaved
    /// work asks first, through a dialog modal to `parent`, else to the frontmost window, whose
    /// Restart Session restarts it forced (`specs/sessions.md#versions`).
    pub fn restart_session(
        &self,
        target: RestartTarget,
        parent: Option<gtk::Window>,
        then: impl FnOnce(&Coordinator, Option<String>) + 'static,
    ) {
        let remotes = self.remotes();
        let weak = self.weak();
        let (machine, session) = (target.machine.clone(), target.session);
        off_main(
            move || {
                tab_core::restart_session(remotes.as_deref(), machine.as_deref(), session, false)
            },
            move |answer| {
                if let Some(coordinator) = upgrade(&weak) {
                    coordinator.restart_answered(target, parent, false, &answer, then);
                }
            },
        );
    }

    /// Acts on `answer`, the answer to a restart of `target`'s session, `forced` or not; see
    /// [`Coordinator::restart_session`].
    fn restart_answered(
        &self,
        target: RestartTarget,
        parent: Option<gtk::Window>,
        forced: bool,
        answer: &Result<wolf_core::session::protocol::EndReply, String>,
        then: impl FnOnce(&Coordinator, Option<String>) + 'static,
    ) {
        let prompt = match session_ui::restart_step(answer, forced, &target.folder) {
            session_ui::RestartStep::Attach => return then(self, None),
            session_ui::RestartStep::Refuse(text) => return then(self, Some(text)),
            session_ui::RestartStep::Prompt(prompt) => prompt,
        };
        let dialog = gtk::AlertDialog::builder()
            .message(prompt.message.as_str())
            .detail(prompt.detail.as_str())
            .buttons(session_ui::RESTART_SESSION_BUTTONS)
            .cancel_button(0)
            .default_button(0)
            .modal(true)
            .build();
        let parent = parent.or_else(|| self.stacked().first().map(WindowHandle::gtk_window));
        let weak = self.weak();
        let anchor = parent.clone();
        dialog.choose(anchor.as_ref(), None::<&gio::Cancellable>, move |choice| {
            let Some(coordinator) = upgrade(&weak) else {
                return;
            };
            if !matches!(choice, Ok(1)) {
                return then(
                    &coordinator,
                    Some(session_ui::restart_cancelled(&target.folder)),
                );
            }
            let remotes = coordinator.remotes();
            let (machine, session) = (target.machine.clone(), target.session);
            off_main(
                move || {
                    tab_core::restart_session(remotes.as_deref(), machine.as_deref(), session, true)
                },
                move |answer| {
                    if let Some(coordinator) = upgrade(&weak) {
                        coordinator.restart_answered(target, parent, true, &answer, then);
                    }
                },
            );
        });
    }

    /// Opens a FRESH, EMPTY window: one tab, with a Neovim of its own.
    ///
    /// The plan is built from no saved state AND no process cwd, which by
    /// construction is the empty state at `$HOME` with no layout, regardless of the
    /// originating window's directory
    /// (`notes/wolf-gnome/the-coordinator-and-its-windows.md`). It takes the active
    /// window's normal size and nothing else of a window
    /// (`specs/application-state.md` §7), else the default size. Passing the
    /// process cwd (or the invoking window's) here would inherit a project. New Tab
    /// builds its tab from the same call (`crate::shell::AppShell::new_tab`).
    ///
    /// **Both `None`s are the behaviour, not an omission to be helpfully filled
    /// in.** `restore_plans(Some(saved), ..)` would reopen the saved session, and
    /// `restore_plans(None, Some(process_cwd), ..)` would root the new window in
    /// whatever directory the application happens to have been launched from —
    /// which on a desktop launcher is `$HOME` and from a terminal is the first
    /// window's project, so the wrong behaviour would look right exactly half the
    /// time it was tried by hand.
    ///
    /// Takes any [`gtk::Application`] — `adw::Application` from the `app.`-action
    /// closure and `activate`, the plain one `GtkWindowExt::application()` answers
    /// from [`crate::shell::AppShell`] — so no caller has to downcast to reach it.
    ///
    /// Answers the new window, or `None` when none opened.
    pub fn open_new_window(&self, app: &impl IsA<gtk::Application>) -> Option<WindowHandle> {
        let home = workspace::home_dir();
        let plans = state_seam::restore_plans(None, None, home.as_deref(), Path::is_dir);
        // `restore_plans` never returns an empty vec, so an empty one is a broken invariant, not a
        // condition to handle silently.
        let Some(mut plan) = plans.into_iter().next() else {
            stderr_line!(
                "wolf-gnome: restore_plans returned no plan for a new window; none opened"
            );
            return None;
        };
        plan.window_size = state_seam::new_window_size(plan.window_size, self.active_size());
        let opened = self.open_window(app.upcast_ref(), WindowContent::Planned(&plan), true);
        match opened.into_result() {
            Ok(handle) => Some(handle),
            Err(err) => {
                refusal::refuse(self.frontmost_core().as_ref(), &err.message);
                None
            }
        }
    }

    /// Open Folder from the `current` tab, for every entry point: applies
    /// `specs/application-state.md` §6 to `directory`, which is canonical, and opens `landing`'s
    /// file, if any, in the tab that ends on `directory`.
    ///
    /// Here rather than in a window because it spans windows. [`open_folder::step`]
    /// decides over every window's live tabs in stacking order: a focus selects the
    /// tab §4's rule picks and raises its window; a fill replaces `current`, when it is
    /// empty, with a tab from `directory`'s project state, or with the sidebar New Tab captured
    /// for `current` when there is none, and raises its window; otherwise a
    /// new window opens from it. `current` is the menu's window and its selected tab, or a request's
    /// current tab, which can be a background tab. The project state is read, and so marked
    /// used, only by the last two. Then the core of the tab that ends on `directory` records
    /// it in the recent directories, since that tab's Neovim starts there and core records
    /// no launch directory.
    ///
    /// A tab that did not open is refused in `current`'s tab, else the frontmost, which drops
    /// the file's wait, ending it with `1`; when its session's server speaks another version,
    /// the session is restarted first ([`Coordinator::restart_session`]) and the route runs again.
    ///
    /// `landing`'s token is a request's activation token, which each raise passes on
    /// ([`WindowHandle::raise`]); a new window is raised again only to pass one on.
    pub fn open_folder(
        &self,
        app: &gtk::Application,
        current: Option<TabRef>,
        directory: PathBuf,
        landing: Landing,
    ) {
        let token = landing.token.as_deref();
        let handles = self.handles();
        let windows: Vec<_> = handles.iter().map(WindowHandle::live_window).collect();
        let invoking = current.and_then(|(window, tab)| {
            handles
                .iter()
                .find(|handle| handle.id() == window)
                .map(|handle| (handle, tab))
        });
        let current_empty = invoking.is_some_and(|(handle, tab)| handle.tab_is_empty(tab));
        let step = {
            let stacking = self.inner.stacking.borrow();
            open_folder::step(
                &directory.to_string_lossy(),
                None,
                &windows,
                &stacking,
                current_empty,
            )
        };
        let landed = match step {
            Step::Focus { window, tab } => handles
                .iter()
                .find(|handle| handle.id() == window)
                .and_then(|handle| handle.focus_tab(tab, token).map(|tab| (window, tab)))
                .ok_or_else(|| folder_closed(&directory.to_string_lossy(), None)),
            Step::FillCurrent => {
                let captured = invoking.and_then(|(handle, tab)| handle.new_tab_sidebar(tab));
                let project = self.project_state(&directory);
                let plan = open_folder::plan(&directory, project.as_ref(), captured);
                match invoking {
                    Some((handle, tab)) => handle.fill_tab(tab, &plan).map(|filled| {
                        handle.raise(token);
                        (handle.id(), filled)
                    }),
                    None => Err(folder_closed(&directory.to_string_lossy(), None)),
                }
            }
            Step::NewWindow => {
                let mut plan =
                    open_folder::plan(&directory, self.project_state(&directory).as_ref(), None);
                plan.window_size =
                    state_seam::new_window_size(plan.window_size, self.active_size());
                self.open_window(app, WindowContent::Planned(&plan), true)
                    .into_result()
                    .and_then(|handle| {
                        if token.is_some() {
                            handle.raise(token);
                        }
                        let selected = handle
                            .selected_tab()
                            .ok_or_else(|| folder_closed(&directory.to_string_lossy(), None))?;
                        Ok((handle.id(), selected))
                    })
            }
        };
        let (window, tab) = match landed {
            Ok(landed) => landed,
            Err(err) => {
                let parent = invoking.map(|(handle, _)| handle.gtk_window());
                let Some(target) = restart_target(&err, landing.restarted, None, &directory) else {
                    refusal::refuse(self.current_core(current).as_ref(), &err.message);
                    return;
                };
                let app = app.downgrade();
                self.restart_session(target, parent, move |coordinator, refused| {
                    let Some(app) = app.upgrade() else {
                        return;
                    };
                    match refused {
                        None => {
                            let landing = Landing {
                                restarted: true,
                                ..landing
                            };
                            coordinator.open_folder(&app, current, directory, landing);
                        }
                        Some(text) => {
                            refusal::refuse(coordinator.current_core(current).as_ref(), &text);
                        }
                    }
                });
                return;
            }
        };
        {
            let core_ref = tab.core().borrow();
            if let Some(core) = core_ref.as_ref() {
                core.record_recent_dir(&directory);
            }
        }
        if let Some(RequestFile { file, wait }) = landing.file {
            self.open_file((window, tab.id()), file, wait, token);
        }
    }

    /// Listens on the open channel in `wolf_core::state_dir()`, once, for the `wolf` command
    /// (`specs/cli-and-file-open.md` §2), and handles each request it takes on the main loop.
    ///
    /// Called in the first `activate`, just BEFORE [`Coordinator::restore_session`]. The
    /// drain task runs only once `activate` returns, so a cold launch still restores the
    /// session before it handles the request that launched it (§2), while the `wolf` that
    /// launched it gets its reply before any window maps. The connection thread answers
    /// `Taken` on its own, so bound first, the launching `wolf` connects as soon as the app
    /// runs. Bound after the restore, `OpenClient::connect_or_launch` would retry for the
    /// whole restore within `wolf`'s `LAUNCH_TIMEOUT`, and a long restore would make it
    /// exit 2.
    ///
    /// No state directory, or a failed bind, prints one line and the app runs without the
    /// channel. The listener's wake `try_send`s on a one-slot channel, as a tab's wake does,
    /// and a main-loop task drains the listener on each message.
    pub fn listen(&self, app: &adw::Application) {
        let Some(state) = wolf_core::state_dir() else {
            stderr_line!(
                "wolf-gnome: no state directory, so the wolf command cannot reach this app"
            );
            return;
        };
        let (wake_tx, wake_rx) = async_channel::bounded::<()>(1);
        let wake: WakeFn = Arc::new(move || {
            let _ = wake_tx.try_send(());
        });
        match OpenListener::bind(&state, wake) {
            Ok(listener) => {
                if let Some(store) = &self.inner.store {
                    listener.answer_windows_from(store.clone());
                }
                listener.take_window_commands();
                *self.inner.listener.borrow_mut() = Some(listener);
            }
            Err(err) => {
                stderr_line!("wolf-gnome: the wolf command cannot reach this app: {err}");
                return;
            }
        }
        let coordinator = self.weak();
        let app = app.downgrade();
        // Ends when the listener is dropped, which drops the wake and closes the channel.
        glib::spawn_future_local(async move {
            while wake_rx.recv().await.is_ok() {
                let (Some(coordinator), Some(app)) = (upgrade(&coordinator), app.upgrade()) else {
                    break;
                };
                coordinator.handle_open_requests(app.upcast_ref());
            }
        });
    }

    /// Handles every request and command the listener has taken, in arrival order: an open
    /// request through [`Coordinator::handle_open_request`], a command through
    /// [`Coordinator::carry_out`]. What is drained while the application quits is dropped,
    /// which ends a wait with `1` and answers a command `unreachable`.
    fn handle_open_requests(&self, app: &gtk::Application) {
        let queued = match self.inner.listener.borrow().as_ref() {
            Some(listener) => listener.drain_queued(),
            None => return,
        };
        if self.inner.shutting_down.get() {
            return;
        }
        for item in queued {
            match item {
                Queued::Open(taken) => self.handle_open_request(app, taken),
                Queued::Command(taken) => self.carry_out(app, taken, false),
            }
        }
    }

    /// Routes `taken`'s request through [`open_request::route`] over the live windows, the session
    /// each tab's terminals carry and the stacking order, and acts on the route. A wait travels
    /// with its file to the tab that opens it, and is dropped, ending with `1`, when none does.
    /// Each raise passes on the request's activation token. A request naming another machine
    /// routes through [`open_request::remote_route`] and lands as Open Remote Folder does
    /// ([`Coordinator::open_remote_folder`]).
    fn handle_open_request(&self, app: &gtk::Application, taken: TakenRequest) {
        let TakenRequest {
            request,
            wait,
            activation_token,
        } = taken;
        let token = activation_token.as_deref();
        let target = request.target();
        let handles = self.handles();
        let windows: Vec<_> = handles.iter().map(WindowHandle::live_window).collect();
        if let Some(machine) = request.machine {
            let route = {
                let stacking = self.inner.stacking.borrow();
                open_request::remote_route(&target, &machine, &windows, &stacking)
            };
            let path = |path: PathBuf| path.to_string_lossy().into_owned();
            match route {
                None => {}
                Some(RemoteRoute::OpenFolder { directory, current }) => {
                    let folder = RemoteFolder {
                        machine,
                        path: path(directory),
                    };
                    let landing = Landing {
                        token: activation_token,
                        ..Landing::default()
                    };
                    self.open_remote_folder(app, current, folder, landing);
                }
                Some(RemoteRoute::OpenFile {
                    file,
                    folder,
                    current,
                }) => {
                    let folder = RemoteFolder {
                        machine,
                        path: path(folder),
                    };
                    let landing = Landing {
                        file: Some(RequestFile { file, wait }),
                        token: activation_token,
                        restarted: false,
                    };
                    self.open_remote_folder(app, current, folder, landing);
                }
            }
            return;
        }
        let sessions: HashMap<TabRef, wolf_core::SessionId> = handles
            .iter()
            .flat_map(|handle| {
                let window = handle.id();
                handle
                    .tab_sessions()
                    .into_iter()
                    .map(move |(tab, session)| ((window, tab), session))
            })
            .collect();
        let route = {
            let stacking = self.inner.stacking.borrow();
            open_request::route(&target, request.session_id, &windows, &sessions, &stacking)
        };
        match route {
            Route::Activate { current } => {
                if let Some(current) = current {
                    self.activate_tab(current, token);
                }
            }
            Route::OpenFolder { directory, current } => {
                let landing = Landing {
                    token: activation_token,
                    ..Landing::default()
                };
                self.open_folder(app, current, directory, landing);
            }
            Route::OpenFile { file, tab } => self.open_file(tab, file, wait, token),
            Route::OpenFileInProject {
                file,
                project,
                current,
            } => {
                let landing = Landing {
                    file: Some(RequestFile { file, wait }),
                    token: activation_token,
                    restarted: false,
                };
                self.open_folder(app, current, project, landing);
            }
        }
    }

    /// Selects `tab` and raises its window with `token` ([`WindowHandle::focus_tab`]).
    fn activate_tab(&self, (window, tab): TabRef, token: Option<&str>) {
        if let Some(handle) = self.handle(window) {
            handle.focus_tab(tab, token);
        }
    }

    /// Opens `file` in `tab` with its `wolf --wait`, if any, and raises its window with `token`
    /// ([`WindowHandle::open_file`]).
    fn open_file(
        &self,
        (window, tab): TabRef,
        file: PathBuf,
        wait: Option<OpenWait>,
        token: Option<&str>,
    ) {
        let opened = self
            .handle(window)
            .is_some_and(|handle| handle.open_file(tab, file.clone(), wait, token));
        if !opened {
            stderr_line!(
                "wolf-gnome: {} not opened: its tab has closed",
                file.display()
            );
        }
    }

    /// Carries out a `new-`, `close-` or `focus-` command of the `wolf` command
    /// (`specs/wolf-command.md` §3) on what [`window_command::target`] picks, as New Window, New
    /// Tab, Close Window, Close Tab and a tab's selection do, and answers it once the windows it
    /// changed are submitted. A new tab with `--session` attaches as the session picker does,
    /// and one with `--dir` opens as Open Folder's steps 2 and 3 do; neither focuses a tab
    /// already on the session. One naming another machine goes to
    /// [`Coordinator::carry_out_remote`]. Each raise passes on the command's activation token.
    /// A tab whose session's server speaks another version restarts it, unless `restarted`, and
    /// the command is carried out again ([`Coordinator::restart_command`]).
    fn carry_out(&self, app: &gtk::Application, taken: TakenCommand, restarted: bool) {
        let token = taken.activation_token.clone();
        let token = token.as_deref();
        let windows: Vec<CommandWindow> = self
            .handles()
            .iter()
            .map(WindowHandle::command_window)
            .collect();
        let frontmost = self.stacked().first().map(WindowHandle::wolf_window_id);
        match window_command::target(&taken.command, &windows, frontmost) {
            Target::NotFound(message) => taken.fail(ErrorCode::NotFound, message),
            Target::NewWindow(Attach::Remote(remote)) => {
                self.carry_out_remote(app, taken, None, remote)
            }
            Target::NewTab(window, Attach::Remote(remote)) => {
                self.carry_out_remote(app, taken, Some(window), remote)
            }
            Target::NewWindow(Attach::Local(attach)) => {
                let plan = match self.attach_plan(&attach) {
                    Ok(plan) => plan,
                    Err((code, message)) => return taken.fail(code, message),
                };
                let not_opened = || NotStarted::new(NEW_WINDOW_NOT_OPENED.to_owned());
                let opened = match &plan {
                    None => self.open_new_window(app).ok_or_else(not_opened),
                    Some(plan) => {
                        let mut plan = plan.clone();
                        plan.window_size =
                            state_seam::new_window_size(plan.window_size, self.active_size());
                        self.open_window(app, WindowContent::Planned(&plan), true)
                            .into_result()
                    }
                };
                let landed = opened
                    .and_then(|handle| Ok((handle.selected_tab().ok_or_else(not_opened)?, handle)));
                match landed {
                    Ok((tab, handle)) => {
                        handle.raise(token);
                        self.answer_new(taken, handle.wolf_window_id(), &tab);
                    }
                    Err(err) => {
                        self.restart_command(app, taken, plan.as_ref(), None, &err, restarted)
                    }
                }
            }
            Target::NewTab(window, Attach::Local(attach)) => {
                let plan = match self.attach_plan(&attach) {
                    Ok(plan) => plan,
                    Err((code, message)) => return taken.fail(code, message),
                };
                let handle = self.wolf_handle(window);
                let not_opened = || NotStarted::new(NEW_TAB_NOT_OPENED.to_owned());
                let opened = match (&handle, &plan) {
                    (None, _) => Err(not_opened()),
                    (Some(handle), None) => handle.new_tab().ok_or_else(not_opened),
                    (Some(handle), Some(plan)) => match plan.tabs.first() {
                        Some(tab) => handle.open_tab(tab),
                        None => Err(not_opened()),
                    },
                };
                match opened {
                    Ok(tab) => {
                        if let Some(handle) = &handle {
                            handle.raise(token);
                        }
                        self.answer_new(taken, window, &tab);
                    }
                    Err(err) => {
                        let parent = handle.as_ref().map(WindowHandle::gtk_window);
                        self.restart_command(app, taken, plan.as_ref(), parent, &err, restarted);
                    }
                }
            }
            Target::CloseWindow(window) => self.close_window_command(taken, window, token),
            Target::FocusWindow(window) => {
                if let Some(handle) = self.wolf_handle(window) {
                    handle.raise(token);
                }
                self.commit_tree();
                taken.done(None, Some(window), None);
            }
            Target::CloseTab(window, tab) => self.close_tab_command(taken, window, tab, token),
            Target::FocusTab {
                window,
                tab,
                focus_window,
            } => {
                if let Some((handle, entry)) = self.wolf_tab(tab) {
                    if focus_window {
                        handle.focus_tab(entry.id(), token);
                    } else {
                        handle.select_tab(entry.id());
                    }
                }
                self.commit_tree();
                taken.done(None, Some(window), Some(tab));
            }
        }
    }

    /// Answers `taken`, a `new-window` or `new-tab` of this machine whose tab of `plan` did not
    /// open for `err`: `refused` with its message, unless its session's server speaks another
    /// version and the command has not `restarted` it. That session is restarted
    /// ([`Coordinator::restart_session`]), its prompt modal to `parent`, and the command carried
    /// out again, or answered `refused` with why not.
    fn restart_command(
        &self,
        app: &gtk::Application,
        taken: TakenCommand,
        plan: Option<&RestorePlan>,
        parent: Option<gtk::Window>,
        err: &NotStarted,
        restarted: bool,
    ) {
        let cwd = plan
            .and_then(|plan| plan.tabs.first())
            .map(|tab| tab.cwd.as_path());
        let Some(target) = cwd.and_then(|cwd| restart_target(err, restarted, None, cwd)) else {
            return taken.fail(ErrorCode::Refused, err.message.clone());
        };
        let app = app.downgrade();
        self.restart_session(target, parent, move |coordinator, refused| match refused {
            None => match app.upgrade() {
                Some(app) => coordinator.carry_out(&app, taken, true),
                None => taken.fail(ErrorCode::Refused, QUITTING.to_owned()),
            },
            Some(text) => taken.fail(ErrorCode::Refused, text),
        });
    }

    /// The plan of the window a `new-window` or `new-tab` opens for `attach`, `None` for an empty
    /// tab: a tab attached to the session `attach` names, started when it is saved, as the
    /// session picker plans it, or Open Folder's plan of the directory it names, never its
    /// focus step. An `Err` holds the code and message of the answer: `refused` for a session a
    /// tab runs inside the app, and `not-found` for one neither running nor saved.
    fn attach_plan(
        &self,
        attach: &LocalAttach,
    ) -> Result<Option<RestorePlan>, (ErrorCode, String)> {
        let tab = match attach {
            LocalAttach::Empty => return Ok(None),
            LocalAttach::Dir(dir) => {
                let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
                let project = self.project_state(&dir);
                return Ok(Some(open_folder::plan(&dir, project.as_ref(), None)));
            }
            LocalAttach::Session(id) => {
                if self.runs_inside(*id) {
                    return Err((ErrorCode::Refused, window_command::runs_inside(*id)));
                }
                let listing = wolf_core::state_dir()
                    .and_then(|state| wolf_core::session::find_session(&state, *id))
                    .ok_or_else(|| (ErrorCode::NotFound, format!("no session has ID {id}")))?;
                let mut tab = state_seam::fresh_tab_plan(PathBuf::from(&listing.dir), false);
                tab.session = session_ui::picker_session(&listing);
                tab
            }
        };
        Ok(Some(RestorePlan {
            saved_id: None,
            window_size: None,
            active_tab: 0,
            minimized: false,
            tabs: vec![tab],
        }))
    }

    /// Whether `session` runs inside the app, in a folder tab no session server serves
    /// ([`AppStateStore::runs_inside`]); `false` without a store.
    fn runs_inside(&self, session: SessionId) -> bool {
        self.inner
            .store
            .as_ref()
            .is_some_and(|store| store.runs_inside(session))
    }

    /// A `new-window`, `window` `None`, or a `new-tab` in `window`, whose `remote` is of another
    /// machine: that machine's broker finds the session, starting a saved one, or checks the
    /// directory and finds or starts its session, off the main thread
    /// ([`tab_core::find_remote_session`], [`tab_core::open_remote_folder`]); then
    /// [`Coordinator::land_remote_command`] opens its tab. Later queued items may run meanwhile.
    fn carry_out_remote(
        &self,
        app: &gtk::Application,
        taken: TakenCommand,
        window: Option<wolf_core::WindowId>,
        remote: RemoteAttach,
    ) {
        let remotes = self.remotes();
        let weak = self.weak();
        let app = app.downgrade();
        let work = remote.clone();
        off_main(
            move || {
                let refused = |err: String| (ErrorCode::Refused, remote_not_opened(&work, &err));
                let remotes = remotes.ok_or_else(|| refused("no state directory".to_owned()))?;
                match &work {
                    RemoteAttach::Session { machine, session } => {
                        tab_core::find_remote_session(&remotes, machine, *session)
                            .map_err(refused)?
                            .map(|dir| RemoteOpened {
                                dir,
                                session: *session,
                            })
                            .ok_or_else(|| {
                                let message = format!("no session has ID {session} on {machine}");
                                (ErrorCode::NotFound, message)
                            })
                    }
                    RemoteAttach::Dir { machine, dir } => {
                        tab_core::open_remote_folder(&remotes, machine, &dir.to_string_lossy())
                            .map_err(refused)
                    }
                }
            },
            move |found| {
                if let (Some(coordinator), Some(app)) = (upgrade(&weak), app.upgrade()) {
                    coordinator.land_remote_command(&app, taken, window, &remote, found, false);
                }
            },
        );
    }

    /// Opens the tab of [`Coordinator::carry_out_remote`]'s command once the broker has `found`
    /// its session and directory, raises it with the command's token and answers the command.
    /// `found` is otherwise the code and message of the answer: `refused` for a broker error,
    /// `not-found` for a session the broker lists nowhere. A window gone meanwhile or a tab that
    /// did not open answers `refused`. A tab whose session's server speaks another version
    /// restarts it, unless `restarted`, and lands again.
    fn land_remote_command(
        &self,
        app: &gtk::Application,
        taken: TakenCommand,
        window: Option<wolf_core::WindowId>,
        remote: &RemoteAttach,
        found: Result<RemoteOpened, (ErrorCode, String)>,
        restarted: bool,
    ) {
        let opened = match found {
            Ok(opened) => opened,
            Err((code, message)) => return taken.fail(code, message),
        };
        let machine = remote.machine();
        let token = taken.activation_token.clone();
        let token = token.as_deref();
        let mut plan = open_folder::remote_plan(&opened.dir, machine, opened.session);
        let not_landed = || NotStarted::new(remote_not_opened(remote, "its window has closed"));
        let parent = window
            .and_then(|window| self.wolf_handle(window))
            .map(|handle| handle.gtk_window());
        let landed = match window {
            None => {
                plan.window_size =
                    state_seam::new_window_size(plan.window_size, self.active_size());
                self.open_window(app, WindowContent::Planned(&plan), true)
                    .into_result()
                    .and_then(|handle| Ok((handle.selected_tab().ok_or_else(not_landed)?, handle)))
            }
            Some(window) => match (self.wolf_handle(window), plan.tabs.first()) {
                (Some(handle), Some(tab)) => handle.open_tab(tab).map(|tab| (tab, handle)),
                _ => Err(not_landed()),
            },
        };
        let err = match landed {
            Ok((tab, handle)) => {
                handle.raise(token);
                return self.answer_new(taken, handle.wolf_window_id(), &tab);
            }
            Err(err) => err,
        };
        let cwd = PathBuf::from(&opened.dir);
        let Some(target) = restart_target(&err, restarted, Some(machine), &cwd) else {
            return taken.fail(ErrorCode::Refused, err.message);
        };
        let app = app.downgrade();
        let remote = remote.clone();
        self.restart_session(target, parent, move |coordinator, refused| match refused {
            None => match app.upgrade() {
                Some(app) => {
                    let found = Ok(opened);
                    coordinator.land_remote_command(&app, taken, window, &remote, found, true);
                }
                None => taken.fail(ErrorCode::Refused, remote_not_opened(&remote, QUITTING)),
            },
            Some(text) => taken.fail(ErrorCode::Refused, text),
        });
    }

    /// Answers a `new-window` or `new-tab` whose tab `tab` opened in `window`, once the windows
    /// are submitted, with the session the tab attached, `None` for a tab served inside the app.
    fn answer_new(&self, taken: TakenCommand, window: wolf_core::WindowId, tab: &TabHandle) {
        self.commit_tree();
        taken.done(tab.session(), Some(window), Some(tab.wolf_tab_id()));
    }

    /// `close-window`: Close Window on `window`. GTK runs the `close-request` handler inside
    /// `close()`, and it deregisters the window unless the close is refused, so a window still
    /// registered afterwards was refused, and is raised with `token`.
    fn close_window_command(
        &self,
        taken: TakenCommand,
        window: wolf_core::WindowId,
        token: Option<&str>,
    ) {
        if let Some(handle) = self.wolf_handle(window) {
            handle.close();
        }
        let refused = self.wolf_handle(window).is_some();
        if refused {
            if let Some(handle) = self.wolf_handle(window) {
                handle.raise(token);
            }
            taken.fail(ErrorCode::Refused, CLOSE_REFUSED.to_owned());
        } else {
            self.commit_tree();
            taken.done(None, Some(window), None);
        }
    }

    /// `close-tab`: Close Tab on `tab` of `window`, answered by [`window_command::close_tab_reply`].
    /// The command is held before the close, since a tab whose Neovim answers `Closing` closes
    /// later through a drained `close_tab`, and [`Coordinator::settle_closes`] answers it then.
    fn close_tab_command(
        &self,
        taken: TakenCommand,
        window: wolf_core::WindowId,
        tab: wolf_core::TabId,
        token: Option<&str>,
    ) {
        let Some((handle, entry)) = self.wolf_tab(tab) else {
            taken.fail(ErrorCode::NotFound, format!("no tab has ID {tab}"));
            return;
        };
        let held = HeldClose {
            window,
            tab,
            command: taken,
        };
        self.inner.held_closes.borrow_mut().push(held);
        let _ = entry.take_close_answer();
        handle.close_tab(&entry);
        let open = self.wolf_tab(tab).is_some();
        match window_command::close_tab_reply(open, entry.take_close_answer()) {
            CloseTabReply::Closed => self.commit_tree(),
            CloseTabReply::Closing => {}
            CloseTabReply::Refused => {
                if let Some(held) = self.take_held(tab) {
                    handle.raise(token);
                    held.command
                        .fail(ErrorCode::Refused, CLOSE_REFUSED.to_owned());
                }
            }
        }
    }

    /// The last held close of `tab`, taken out of the held closes.
    fn take_held(&self, tab: wolf_core::TabId) -> Option<HeldClose> {
        let mut held = self.inner.held_closes.borrow_mut();
        let at = held.iter().rposition(|held| held.tab == tab)?;
        Some(held.remove(at))
    }

    /// Answers `done` to every held close whose tab no live window holds. While a tab moves
    /// between windows it answers none: the moving tab is in no window, but has not closed.
    fn settle_closes(&self) {
        if self.inner.shared_tabs.is_moving() {
            return;
        }
        let live: Vec<wolf_core::TabId> = self
            .handles()
            .iter()
            .flat_map(WindowHandle::wolf_tab_ids)
            .map(|(id, _)| id)
            .collect();
        let gone = |held: &HeldClose| !live.contains(&held.tab);
        let settled: Vec<HeldClose> = {
            let mut held = self.inner.held_closes.borrow_mut();
            let (settled, kept) = held.drain(..).partition(gone);
            *held = kept;
            settled
        };
        for held in settled {
            held.command.done(None, Some(held.window), Some(held.tab));
        }
    }

    /// The live window `id`, or `None` when none holds it.
    fn handle(&self, id: WindowId) -> Option<WindowHandle> {
        self.handles().into_iter().find(|handle| handle.id() == id)
    }

    /// The live window whose ID is `id`, or `None` when none has it.
    fn wolf_handle(&self, id: wolf_core::WindowId) -> Option<WindowHandle> {
        self.handles()
            .into_iter()
            .find(|handle| handle.wolf_window_id() == id)
    }

    /// The live window holding the tab whose ID is `id`, with that tab, or `None` when none
    /// holds it.
    fn wolf_tab(&self, id: wolf_core::TabId) -> Option<(WindowHandle, TabHandle)> {
        self.handles().into_iter().find_map(|handle| {
            let tab = handle.wolf_tab(id)?;
            Some((handle, tab))
        })
    }

    /// The live window holding `tab`, or `None` when none holds it.
    fn window_of(&self, tab: &TabHandle) -> Option<WindowHandle> {
        self.wolf_tab(tab.wolf_tab_id())
            .filter(|(_, found)| found.id() == tab.id())
            .map(|(handle, _)| handle)
    }

    /// Reattaches `tab`, whose connection was lost, for attempt `attempt`, from 0: shows the
    /// server gone when no server runs its session, else replaces it with a tab attached to the
    /// running one, and tries again after [`session_ui::retry_delay`] when that fails. It stops
    /// at [`session_ui::ATTEMPT_LIMIT`] attempts and shows the reconnect failed, which offers
    /// Start Again. A tab of another machine asks that machine's broker off the main thread,
    /// and tries again while the machine cannot be reached. A server of another version is no
    /// dropped link: [`Coordinator::reattach`] restarts its session once, and no attempt follows.
    /// Nothing once no window holds the tab.
    pub fn reconnect(&self, tab: &TabHandle, attempt: u32) {
        if self.window_of(tab).is_none() {
            return;
        }
        if session_ui::gives_up(attempt) {
            tab.set_link(SessionLink::ReconnectFailed);
            tab.wake();
            return;
        }
        if let (Some(machine), Some(session)) = (tab.machine(), tab.session()) {
            let remotes = self.remotes();
            let weak = self.weak();
            let weak_tab = tab.downgrade();
            off_main(
                move || {
                    remotes
                        .and_then(|remotes| tab_core::remote_running(&remotes, &machine, session))
                },
                move |running| {
                    let (Some(coordinator), Some(tab)) = (upgrade(&weak), weak_tab.upgrade())
                    else {
                        return;
                    };
                    match running {
                        Some(false) => {
                            tab.set_link(SessionLink::ServerGone);
                            tab.wake();
                        }
                        Some(true)
                            if coordinator.reattach(&tab, false, false) != Reattached::Failed => {}
                        _ => coordinator.retry_reconnect(&tab, attempt),
                    }
                },
            );
            return;
        }
        let running = tab.session().is_some_and(|session| {
            wolf_core::state_dir().is_some_and(|state| registry::running(&state, session))
        });
        if !running {
            tab.set_link(SessionLink::ServerGone);
            tab.wake();
            return;
        }
        if self.reattach(tab, false, false) != Reattached::Failed {
            return;
        }
        self.retry_reconnect(tab, attempt);
    }

    /// Runs [`Coordinator::reconnect`]'s next attempt after `attempt` once
    /// [`session_ui::retry_delay`] has passed, while the coordinator and `tab` live.
    fn retry_reconnect(&self, tab: &TabHandle, attempt: u32) {
        let weak = self.weak();
        let weak_tab = tab.downgrade();
        glib::timeout_add_local_once(session_ui::retry_delay(attempt + 1), move || {
            if let (Some(coordinator), Some(tab)) = (upgrade(&weak), weak_tab.upgrade()) {
                coordinator.reconnect(&tab, attempt + 1);
            }
        });
    }

    /// Replaces `tab` in its window with a tab on the same session under the same
    /// tab ID: attached to the running server, or, when `cold_start`, to one started
    /// under the session's ID. A tab with no session takes a fresh empty tab. The searches and
    /// pickers that ran on the old client start again. A tab that did not open is refused in
    /// `tab`, whose lost link shows no toast, and answers [`Reattached::Failed`].
    ///
    /// A cold start of a tab of another machine has that machine's broker start the session
    /// off the main thread, answers [`Reattached::Pending`], and replaces the tab once the
    /// broker answers, or refuses with the broker's or `ssh`'s words.
    ///
    /// A server of another version, unless `restarted`, has its session restarted
    /// ([`Coordinator::restart_session`]) and answers [`Reattached::Pending`]: the tab then
    /// reattaches once, showing the reconnect failed when that fails, or shows
    /// [`SessionLink::OtherVersion`] when the restart opened nothing, logging why.
    pub fn reattach(&self, tab: &TabHandle, cold_start: bool, restarted: bool) -> Reattached {
        let Some(handle) = self.window_of(tab) else {
            return Reattached::Failed;
        };
        if cold_start {
            if let (Some(machine), Some(session)) = (tab.machine(), tab.session()) {
                self.start_again_remote(tab, machine, session);
                return Reattached::Pending;
            }
        }
        let parts = match tab.session() {
            Some(id) => TabParts {
                cwd: tab.launch_cwd(),
                empty: false,
                sidebar_shown: tab.sidebar_shown(),
                saved: None,
                sidebar_page: tab.sidebar_page(),
                search: tab.search_fields(),
                drawer_share: crate::drawer::DrawerShare::new(),
                new_tab_sidebar: tab.new_tab_sidebar(),
                session: if cold_start {
                    TabSession::Start(id)
                } else {
                    TabSession::Running(id)
                },
                tab_id: Some(tab.wolf_tab_id()),
                machine: tab.machine(),
            },
            None => {
                let home = workspace::home_dir();
                let plans = state_seam::restore_plans(None, None, home.as_deref(), Path::is_dir);
                let Some(fresh) = plans.into_iter().next().and_then(|plan| {
                    let mut tabs = plan.tabs;
                    (!tabs.is_empty()).then(|| tabs.remove(0))
                }) else {
                    return Reattached::Failed;
                };
                let mut parts = window::tab_parts(&fresh);
                parts.new_tab_sidebar = tab.new_tab_sidebar();
                parts.tab_id = Some(tab.wolf_tab_id());
                parts
            }
        };
        let cwd = parts.cwd.clone();
        let err = match handle.replace_tab(tab.id(), parts) {
            Ok(_) => return Reattached::Replaced,
            Err(err) => err,
        };
        let machine = tab.machine();
        let Some(target) = restart_target(&err, restarted, machine.as_deref(), &cwd) else {
            refusal::refuse(Some(tab.core()), &err.message);
            return Reattached::Failed;
        };
        let weak_tab = tab.downgrade();
        self.restart_session(
            target,
            Some(handle.gtk_window()),
            move |coordinator, refused| {
                let Some(tab) = weak_tab.upgrade() else {
                    return;
                };
                match refused {
                    None => {
                        if coordinator.reattach(&tab, false, true) == Reattached::Failed {
                            tab.set_link(SessionLink::ReconnectFailed);
                            tab.wake();
                        }
                    }
                    Some(text) => {
                        tab.set_link(SessionLink::OtherVersion);
                        tab.wake();
                        refusal::refuse(Some(tab.core()), &text);
                    }
                }
            },
        );
        Reattached::Pending
    }

    /// Start Again on `tab`, of `machine`, whose session is `session`: the machine's broker
    /// starts the session in the tab's folder when no server runs it there, off the main
    /// thread, and the tab then reattaches to it.
    fn start_again_remote(&self, tab: &TabHandle, machine: String, session: SessionId) {
        let dir = tab.launch_cwd().to_string_lossy().into_owned();
        let remotes = self.remotes();
        let weak = self.weak();
        let weak_tab = tab.downgrade();
        let (work_machine, work_dir) = (machine.clone(), dir.clone());
        off_main(
            move || {
                let remotes = remotes.ok_or_else(|| "no state directory".to_owned())?;
                tab_core::ensure_remote(&remotes, &work_machine, session, &work_dir)
            },
            move |ensured| {
                let (Some(coordinator), Some(tab)) = (upgrade(&weak), weak_tab.upgrade()) else {
                    return;
                };
                match ensured {
                    Ok(()) => {
                        coordinator.reattach(&tab, false, false);
                    }
                    Err(err) => refusal::refuse(
                        Some(tab.core()),
                        &session_ui::session_not_opened(
                            &title::located(&dir, Some(&machine)),
                            &err,
                        ),
                    ),
                }
            },
        );
    }

    /// Open Remote Folder from the `current` tab: `folder`'s machine's broker checks its path
    /// and finds or starts its session off the main thread
    /// ([`tab_core::open_remote_folder`]), then the folder lands as Open Folder's does
    /// ([`Coordinator::open_folder`]), over the tabs of that machine alone
    /// ([`open_folder::step`]). A fill or a new window opens a fresh tab
    /// ([`open_folder::remote_plan`]), and a landed tab records the folder in the recent
    /// folders and opens `landing`'s file, a request's, if any. A failure is refused in
    /// `current`'s tab, else the frontmost, and drops the file's wait, which ends with `1`; a
    /// session whose server speaks another version is restarted first, as Open Folder's is.
    ///
    /// `landing`'s token is a request's activation token, which each raise passes on, the
    /// file's included ([`WindowHandle::raise`]); a new window is raised again only to pass one on.
    pub fn open_remote_folder(
        &self,
        app: &gtk::Application,
        current: Option<TabRef>,
        folder: RemoteFolder,
        landing: Landing,
    ) {
        let remotes = self.remotes();
        let weak = self.weak();
        let app = app.downgrade();
        let (machine, path) = (folder.machine.clone(), folder.path.clone());
        off_main(
            move || {
                let remotes = remotes.ok_or_else(|| "no state directory".to_owned())?;
                tab_core::open_remote_folder(&remotes, &machine, &path)
            },
            move |opened| {
                if let (Some(coordinator), Some(app)) = (upgrade(&weak), app.upgrade()) {
                    coordinator.land_remote_folder(&app, current, folder, opened, landing);
                }
            },
        );
    }

    /// Lands what Open Remote Folder `opened` for `folder`; see
    /// [`Coordinator::open_remote_folder`].
    fn land_remote_folder(
        &self,
        app: &gtk::Application,
        current: Option<TabRef>,
        folder: RemoteFolder,
        opened: Result<RemoteOpened, String>,
        landing: Landing,
    ) {
        let token = landing.token.as_deref();
        let opened = match opened {
            Ok(opened) => opened,
            Err(err) => {
                let message =
                    remote_ui::remote_folder_not_opened(&folder.machine, &folder.path, &err);
                refusal::refuse(self.current_core(current).as_ref(), &message);
                return;
            }
        };
        let machine = folder.machine.as_str();
        let handles = self.handles();
        let windows: Vec<_> = handles.iter().map(WindowHandle::live_window).collect();
        let invoking = current.and_then(|(window, tab)| {
            handles
                .iter()
                .find(|handle| handle.id() == window)
                .map(|handle| (handle, tab))
        });
        let current_empty = invoking.is_some_and(|(handle, tab)| handle.tab_is_empty(tab));
        let step = {
            let stacking = self.inner.stacking.borrow();
            open_folder::step(
                &opened.dir,
                Some(machine),
                &windows,
                &stacking,
                current_empty,
            )
        };
        let plan = || open_folder::remote_plan(&opened.dir, machine, opened.session);
        let closed = || folder_closed(&opened.dir, Some(machine));
        let landed = match step {
            Step::Focus { window, tab } => handles
                .iter()
                .find(|handle| handle.id() == window)
                .and_then(|handle| Some((window, handle.focus_tab(tab, token)?)))
                .ok_or_else(closed),
            Step::FillCurrent => match invoking {
                Some((handle, tab)) => handle.fill_tab(tab, &plan()).map(|filled| {
                    handle.raise(token);
                    (handle.id(), filled)
                }),
                None => Err(closed()),
            },
            Step::NewWindow => {
                let mut plan = plan();
                plan.window_size =
                    state_seam::new_window_size(plan.window_size, self.active_size());
                self.open_window(app, WindowContent::Planned(&plan), true)
                    .into_result()
                    .and_then(|handle| {
                        if token.is_some() {
                            handle.raise(token);
                        }
                        Ok((handle.id(), handle.selected_tab().ok_or_else(closed)?))
                    })
            }
        };
        let (window, tab) = match landed {
            Ok(landed) => landed,
            Err(err) => {
                let parent = invoking.map(|(handle, _)| handle.gtk_window());
                let cwd = PathBuf::from(&opened.dir);
                let Some(target) = restart_target(&err, landing.restarted, Some(machine), &cwd)
                else {
                    refusal::refuse(self.current_core(current).as_ref(), &err.message);
                    return;
                };
                let app = app.downgrade();
                self.restart_session(target, parent, move |coordinator, refused| {
                    let Some(app) = app.upgrade() else {
                        return;
                    };
                    match refused {
                        None => {
                            let landing = Landing {
                                restarted: true,
                                ..landing
                            };
                            coordinator.land_remote_folder(
                                &app,
                                current,
                                folder,
                                Ok(opened),
                                landing,
                            );
                        }
                        Some(text) => {
                            refusal::refuse(coordinator.current_core(current).as_ref(), &text);
                        }
                    }
                });
                return;
            }
        };
        self.inner.recent.record_remote(machine, &opened.dir);
        if let Some(RequestFile { file, wait }) = landing.file {
            self.open_file((window, tab.id()), file, wait, token);
        }
    }

    /// The core of the tab `current` names, else the frontmost window's, for a refusal.
    fn current_core(&self, current: Option<TabRef>) -> Option<CoreCell> {
        current
            .and_then(|(window, tab)| {
                self.handle(window)?
                    .tabs_in_page_order()
                    .into_iter()
                    .find(|candidate| candidate.id() == tab)
            })
            .map(|tab| tab.core().clone())
            .or_else(|| self.frontmost_core())
    }

    /// The picker's choice of `row` from the window `current` names, with its selected tab:
    /// raises the tab showing the session, else opens a tab attached to it, filling `current`
    /// when that is empty and otherwise in a new window, as Open Folder does. A tab that did
    /// not open is refused in `current`'s tab, else the frontmost; one whose session's server
    /// speaks another version, unless `restarted`, restarts it and the choice runs again.
    pub fn open_session(
        &self,
        app: &gtk::Application,
        current: Option<TabRef>,
        row: &PickerRow,
        restarted: bool,
    ) {
        let handles = self.handles();
        let open: Vec<(wolf_core::SessionId, (WindowId, crate::tabs_ui::TabId))> = handles
            .iter()
            .flat_map(|handle| {
                handle
                    .open_sessions()
                    .into_iter()
                    .map(move |(session, tab)| (session, (handle.id(), tab)))
            })
            .collect();
        let listing: SessionListing = match session_ui::picker_activation(row, &open) {
            PickerActivation::Raise((window, tab)) => {
                if let Some(handle) = handles.iter().find(|handle| handle.id() == window) {
                    handle.focus_tab(tab, None);
                }
                return;
            }
            PickerActivation::Open(listing) => listing,
        };
        let mut tab = state_seam::fresh_tab_plan(PathBuf::from(&listing.dir), false);
        tab.session = session_ui::picker_session(&listing);
        let mut plan = RestorePlan {
            saved_id: None,
            window_size: None,
            active_tab: 0,
            minimized: false,
            tabs: vec![tab],
        };
        let invoking = current.and_then(|(window, tab)| {
            handles
                .iter()
                .find(|handle| handle.id() == window)
                .map(|handle| (handle, tab))
        });
        let opened = match invoking.filter(|(handle, tab)| handle.tab_is_empty(*tab)) {
            Some((handle, tab)) => handle.fill_tab(tab, &plan).map(|_| handle.raise(None)),
            None => {
                plan.window_size = state_seam::new_window_size(None, self.active_size());
                self.open_window(app, WindowContent::Planned(&plan), true)
                    .into_result()
                    .map(|_| ())
            }
        };
        let Err(err) = opened else {
            return;
        };
        let cwd = PathBuf::from(&listing.dir);
        let Some(target) = restart_target(&err, restarted, None, &cwd) else {
            refusal::refuse(self.current_core(current).as_ref(), &err.message);
            return;
        };
        let parent = invoking.map(|(handle, _)| handle.gtk_window());
        let (app, row) = (app.downgrade(), row.clone());
        self.restart_session(target, parent, move |coordinator, refused| match refused {
            None => {
                if let Some(app) = app.upgrade() {
                    coordinator.open_session(&app, current, &row, true);
                }
            }
            Some(text) => refusal::refuse(coordinator.current_core(current).as_ref(), &text),
        });
    }

    /// `directory`'s project state, which the store marks used; `None` without a store.
    fn project_state(&self, directory: &Path) -> Option<ProjectState> {
        self.inner
            .store
            .as_ref()
            .and_then(|store| store.project_state(&directory.to_string_lossy()))
    }

    /// Opens a window built to receive a tab dropped outside every bar, presented and
    /// holding no tab, which libadwaita's `create-window` answers with. It takes New Window's
    /// size (`specs/application-state.md` §7). `None` while the application quits.
    pub fn open_receiving_window(&self, app: &gtk::Application) -> Option<WindowHandle> {
        if self.inner.shutting_down.get() {
            return None;
        }
        let window_size = state_seam::new_window_size(None, self.active_size());
        self.open_window(app, WindowContent::Receiving { window_size }, true)
            .window
    }

    /// The tab ids and the tabs in transit, which every window's tab layer shares.
    #[must_use]
    pub fn shared_tabs(&self) -> Rc<SharedTabs> {
        Rc::clone(&self.inner.shared_tabs)
    }

    /// The state store, which each tab's core posts its tab to; `None` with no state
    /// directory.
    #[must_use]
    pub fn store(&self) -> Option<AppStateStore> {
        self.inner.store.clone()
    }

    /// The channels to other machines, which a tab of another machine attaches through; `None`
    /// with no state directory.
    #[must_use]
    pub fn remotes(&self) -> Option<Arc<Remotes>> {
        self.inner.remotes.clone()
    }

    /// The recent folders of every machine, newest first, which the palette's Open Recent rows
    /// offer.
    #[must_use]
    pub fn recent_folders(&self) -> Vec<RecentFolder> {
        self.inner.recent.folders()
    }

    /// Builds one window holding `content` and registers it, presenting it when `present`
    /// holds. Answers the window, `None` when it did not open, and each planned tab that did not
    /// open ([`Built`]), which the caller refuses or restarts.
    fn open_window(
        &self,
        app: &gtk::Application,
        content: WindowContent<'_>,
        present: bool,
    ) -> Built {
        let id = self.mint_id();
        window::build(WindowParts {
            app,
            coordinator: self,
            id,
            content,
            config: &self.inner.config,
            metrics: &self.inner.metrics,
            present,
        })
    }

    /// Whether the readiness probe is armed and has not fired.
    ///
    /// [`crate::window::build`] reads it once, to decide whether to wire the
    /// readiness triggers at all: a window opened after the file was written (a
    /// mid-run New Window) or in a process without `WOLF_READY_FILE` wires none.
    #[must_use]
    pub fn ready_pending(&self) -> bool {
        self.inner
            .ready
            .borrow()
            .as_ref()
            .is_some_and(|probe| !probe.fired)
    }

    /// The next first-paint ordinal: `0` for the first window to paint, then `1`, …
    ///
    /// The ordinal is the map order, which is what picks the window the compositor
    /// focuses; see [`crate::ready_seam`].
    pub fn next_paint_ordinal(&self) -> u32 {
        let mut ready = self.inner.ready.borrow_mut();
        let Some(probe) = ready.as_mut() else {
            return 0;
        };
        let ordinal = probe.next_paint;
        probe.next_paint = probe.next_paint.saturating_add(1);
        ordinal
    }

    /// Hands the probe the windows the launch opened. Before this, no check judges
    /// anything, so a window built first cannot be found ready alone.
    fn arm_ready(&self, launch: Vec<WindowId>) {
        if let Some(probe) = self.inner.ready.borrow_mut().as_mut() {
            probe.launch = Some(launch);
        }
    }

    /// Evaluates the readiness predicate once and acts on it: writes the pid to the
    /// readiness file when every launch window accepts input, or reports a changed
    /// blocker on stderr.
    ///
    /// Called at the end of every wake, when the seat gains a device, and after every
    /// frame-clock paint — wired only while the probe is pending — and once at the
    /// end of [`Coordinator::restore_session`]. A no-op when the probe is absent,
    /// not yet armed, or has fired.
    ///
    /// Stderr is written with a discarded `write_all` rather than `eprintln!`, which
    /// panics on a closed stderr: a diagnostic must never take the application down.
    /// The file is written to `<path>.tmp` and renamed into place, so the harness
    /// never reads a partial pid.
    pub fn check_ready(&self) {
        let (path, launch) = {
            let ready = self.inner.ready.borrow();
            match ready.as_ref() {
                Some(ReadyProbe {
                    path,
                    launch: Some(launch),
                    fired: false,
                    ..
                }) => (path.clone(), launch.clone()),
                _ => return,
            }
        };
        let handles = self.handles();
        let windows: Vec<WindowReadiness> = launch
            .iter()
            .map(|id| {
                handles
                    .iter()
                    .find(|handle| handle.id() == *id)
                    .map_or(MISSING_WINDOW, WindowHandle::readiness)
            })
            .collect();
        let now = ready_seam::launch_readiness(&windows);
        let step = {
            let mut ready = self.inner.ready.borrow_mut();
            let Some(probe) = ready.as_mut() else {
                return;
            };
            let step = ready_seam::next_step(probe.last, now);
            match step {
                ReadyStep::Report(blocker) => probe.last = Some(blocker),
                ReadyStep::Write => probe.fired = true,
                ReadyStep::Wait => {}
            }
            step
        };
        match step {
            ReadyStep::Report(blocker) => {
                let line = format!(
                    "{}waiting on {}\n",
                    ready_seam::LINE_PREFIX,
                    blocker.label()
                );
                let _ = std::io::stderr().write_all(line.as_bytes());
            }
            ReadyStep::Write => {
                let line = match write_ready_file(&path) {
                    Ok(()) => format!("{}wrote {}\n", ready_seam::LINE_PREFIX, path.display()),
                    Err(err) => format!(
                        "{}could not write {}: {err}\n",
                        ready_seam::LINE_PREFIX,
                        path.display()
                    ),
                };
                let _ = std::io::stderr().write_all(line.as_bytes());
            }
            ReadyStep::Wait => {}
        }
    }

    /// Registers a freshly built window. Called by [`crate::window::build`]
    /// BEFORE that window's first command drain, so nothing the drain reaches
    /// can act on a coordinator that does not yet know the window exists.
    pub fn register(&self, handle: &WindowHandle) {
        self.inner.windows.borrow_mut().push(handle.clone());
    }

    /// The next window id, minted through [`next_free_id`] and recorded.
    fn mint_id(&self) -> WindowId {
        let live: Vec<WindowId> = self
            .inner
            .windows
            .borrow()
            .iter()
            .map(WindowHandle::id)
            .collect();
        let id = next_free_id(self.inner.next_id.get(), &live);
        self.inner.next_id.set(id.wrapping_add(1));
        id
    }

    /// Commits the tree on `waking`'s render wake: records that window's sidebar into its
    /// selected tab, then submits every window.
    ///
    /// No RPC and O(N) assembly, and `AppStateStore::submit` still no-ops on an identical
    /// tree — so "a commit on every wake is affordable" holds.
    pub fn commit(&self, waking: WindowId) {
        self.record_sidebar(waking);
        self.commit_tree();
    }

    /// `id` gained focus: it moves to the front of the stacking order, and the
    /// window state is committed unless the application is quitting.
    pub fn on_window_focused(&self, id: WindowId) {
        self.inner.stacking.borrow_mut().focus(id);
        if !self.inner.shutting_down.get() {
            self.commit_tree();
        }
    }

    /// Tells the store which window holds the keyboard: the one whose `GtkWindow` is active.
    pub fn report_focus(&self) {
        let focused = self
            .handles()
            .iter()
            .find(|handle| handle.is_active())
            .map(WindowHandle::wolf_window_id);
        if let Some(store) = &self.inner.store {
            store.set_focused(focused);
        }
    }

    /// `id` is being minimized by Wolf's own Minimize, the only minimize Wayland
    /// lets the client see: it moves behind every window that is not, and the
    /// window state is committed unless the application is quitting.
    pub fn on_window_minimized(&self, id: WindowId) {
        self.inner.stacking.borrow_mut().minimize(id);
        if !self.inner.shutting_down.get() {
            self.commit_tree();
        }
    }

    /// Handles one window's `close-request`, BEFORE its core is torn down.
    ///
    /// The decision is [`state_seam::close_commit`]'s and the glue is this
    /// `match`; each arm's reason lives with the rule rather than here. The
    /// deregistration is last, so `KeepSubtree` really does commit a tree that
    /// still holds the closing window.
    ///
    /// `KeepSubtree` first captures the window's pane cursors and scrolls
    /// (`specs/application-state.md` §4's window-closing moment). The other two arms
    /// write nothing of this window that survives, so they capture nothing.
    pub fn on_window_closing(&self, id: WindowId) {
        let others = self
            .inner
            .windows
            .borrow()
            .iter()
            .filter(|handle| handle.id() != id)
            .count();
        if others == 0 {
            // The app exits with its last window, so no `wolf` may get `Taken` from it.
            drop(self.inner.listener.borrow_mut().take());
        }
        match state_seam::close_commit(self.inner.shutting_down.get(), others) {
            CloseCommit::Skip => {}
            CloseCommit::KeepSubtree => {
                // Captured while the cores are alive: a core taken out captures nothing.
                if let Some(handle) = self.handles().into_iter().find(|h| h.id() == id) {
                    handle.capture_viewports();
                }
                self.record_sidebar(id);
                self.commit_tree();
                self.flush();
            }
            CloseCommit::DropSubtree => {
                // Deregistered before assembling. Another window is live here, so the set is never empty; an empty
                // set commits nothing (`state_seam::window_state`), leaving the closed window saved.
                self.deregister(id);
                self.commit_tree();
                self.flush();
            }
        }
        if others == 0 {
            // A tab in flight goes with the app, unasked; the close is refused while one is, so this
            // is a backstop that kills its Neovim, leaving its swap files.
            self.inner.shared_tabs.kill_all();
        }
        self.deregister(id);
    }

    /// Whether [`Coordinator::quit`] has latched: its check passed and the windows are
    /// closing, so a window's `close-request` does not ask its tabs again.
    #[must_use]
    pub fn is_quitting(&self) -> bool {
        self.inner.shutting_down.get()
    }

    /// Quits: commits the WHOLE tree once, while every core and every pane is
    /// still alive, and only then closes the windows.
    ///
    /// While a tab moves between windows nothing quits, and nothing is shown
    /// ([`tabs_ui::close_waits_for_move`]): the tab is in no window, so nothing could ask it.
    /// Then it asks every tab of every window, the windows frontmost first and each
    /// window's tabs in page order ([`tabs_ui::quit`]). When one holds unsaved changes or
    /// waits on the user, that tab is selected and shows E37 or E162 unless it waits, its
    /// window is presented (best-effort), and nothing quits: nothing is latched, committed or
    /// closed.
    ///
    /// Every step of the order after the check is load-bearing. `shutting_down` is latched first so
    /// each window's close handler answers [`CloseCommit::Skip`] and does not
    /// re-commit a tree that shrinks by one window per close. The open channel's
    /// listener goes next, so no `wolf` gets `Taken` from an app that is exiting. Every
    /// window's cores capture their panes then, before any Neovim exits
    /// (`specs/application-state.md` §4). The commit runs BEFORE any window is closed,
    /// because a core that has gone posts nothing more. The flush runs before the closes so
    /// a wedged writer cannot lose the tree that was just assembled.
    ///
    /// Every window the APPLICATION holds is closed, not merely every window the
    /// coordinator registered: a transient toplevel such as the About window is
    /// the application's too, and leaving one up would keep the process alive
    /// after a Quit.
    ///
    /// Every window still waiting on the restore's present chain has its present
    /// cancelled first ([`WindowHandle::cancel_present`]): closing an unrealized
    /// window does nothing, so it would keep its Neovims and map later.
    ///
    /// Deliberately not `gio::Application::quit()`, which bypasses
    /// `close-request` and leaves every captive Neovim orphaned.
    pub fn quit(&self, app: &gtk::Application) {
        if tabs_ui::close_waits_for_move(self.inner.shared_tabs.is_moving(), true) {
            return;
        }
        if let Some((window, tab)) = self.unsaved_tab() {
            window.show_unsaved(&tab);
            return;
        }
        self.inner.shutting_down.set(true);
        drop(self.inner.listener.borrow_mut().take());
        for handle in self.handles() {
            handle.capture_viewports();
        }
        for handle in self.handles() {
            handle.record_selected_sidebar();
        }
        self.commit_tree();
        self.flush();
        for handle in self.handles() {
            handle.cancel_present();
        }
        for window in app.windows() {
            window.close();
        }
        // A backstop: no close above reaches a tab in flight, which the check refuses, so kill any.
        self.inner.shared_tabs.kill_all();
    }

    /// Whether the close of window `id` waits for a tab moving between windows: it does
    /// while one is, when `id` is the last window ([`tabs_ui::close_waits_for_move`]).
    #[must_use]
    pub fn close_waits_for_move(&self, id: WindowId) -> bool {
        let last = self
            .inner
            .windows
            .borrow()
            .iter()
            .all(|handle| handle.id() == id);
        tabs_ui::close_waits_for_move(self.inner.shared_tabs.is_moving(), last)
    }

    /// How many windows are live.
    #[must_use]
    pub fn window_count(&self) -> usize {
        self.inner.windows.borrow().len()
    }

    /// Every live window EXCEPT `exclude`, as the palette's Switch to Window rows.
    ///
    /// `exclude` is the window whose palette is opening: a row raising the window
    /// the user is already looking at does nothing, and it would rank against the
    /// query like any other.
    ///
    /// Each entry's `cwd` is that window's [`WindowHandle::display_cwd`] — the
    /// directory its selected tab's core saves — so a window is offered under
    /// the directory it would be RESTORED at, and an empty-state window carries
    /// `""`, which core renders as "Switch to Window: Untitled". One rule with two
    /// consumers, rather than a second notion of where a window is.
    ///
    /// `index` is this crate's [`WindowId`], which is what
    /// [`Coordinator::raise`] takes back — the palette does no numbering of its
    /// own.
    #[must_use]
    pub fn palette_windows(&self, exclude: WindowId) -> Vec<PaletteWindow> {
        self.handles()
            .iter()
            .filter(|handle| handle.id() != exclude)
            .map(|handle| PaletteWindow {
                index: handle.id(),
                cwd: handle.display_cwd(),
            })
            .collect()
    }

    /// Presents the window with `id`.
    ///
    /// **Best-effort on Wayland**, and that is a property of the platform rather
    /// than of this call: a Wayland client cannot raise itself, so `present()` is a
    /// request the compositor may decline. `cage` declines it — it shows a single
    /// toplevel and keeps the newest on top — so under the smoke harness this
    /// raises nothing, and no test can observe it. On a session compositor
    /// xdg-activation normally carries it.
    ///
    /// A silent no-op when no live window holds `id`, which is ordinary rather than
    /// an error: the palette snapshots the window list when it OPENS, so a window
    /// closed between that snapshot and the Enter leaves a row behind it.
    pub fn raise(&self, id: WindowId) {
        if let Some(handle) = self.handles().into_iter().find(|handle| handle.id() == id) {
            handle.present();
        }
    }

    /// The active window's normal size (`specs/application-state.md` §7), read
    /// before a new window registers; `None` with no window to take it from.
    fn active_size(&self) -> Option<(i32, i32)> {
        let windows: Vec<_> = self
            .handles()
            .iter()
            .map(|handle| (handle.id(), handle.normal_size()))
            .collect();
        state_seam::active_size(&windows, &self.inner.stacking.borrow())
    }

    /// The tab a refused Quit shows: the first unsaved or waiting one, the windows in stacking
    /// order and each window's tabs in page order, or `None` when the app may quit.
    fn unsaved_tab(&self) -> Option<(WindowHandle, TabHandle)> {
        let handles = self.handles();
        let ids: Vec<WindowId> = handles.iter().map(WindowHandle::id).collect();
        // Bound in its own statement, so no borrow is held across the asks.
        let order = self.inner.stacking.borrow().order(&ids);
        let windows: Vec<(WindowHandle, Vec<TabHandle>)> = order
            .iter()
            .filter_map(|id| handles.iter().find(|h| h.id() == *id))
            .map(|h| (h.clone(), h.tabs_in_page_order()))
            .collect();
        let answers = windows
            .iter()
            .map(|(_, tabs)| tabs.iter().map(TabHandle::unsaved_answer));
        match tabs_ui::quit(answers) {
            tabs_ui::Quit::Show { window, tab } => {
                let (handle, tabs) = windows.get(window)?;
                Some((handle.clone(), tabs.get(tab)?.clone()))
            }
            tabs_ui::Quit::QuitAll => None,
        }
    }

    /// The selected tab's core of the first window, in the stacking order
    /// [`Self::unsaved_tab`] asks windows in, that has one: where a refusal no tab owns shows.
    fn frontmost_core(&self) -> Option<CoreCell> {
        self.stacked()
            .iter()
            .find_map(WindowHandle::selected_tab)
            .map(|tab| tab.core().clone())
    }

    /// Every live window's handle in the stacking order, frontmost first.
    fn stacked(&self) -> Vec<WindowHandle> {
        let handles = self.handles();
        let ids: Vec<WindowId> = handles.iter().map(WindowHandle::id).collect();
        // Bound in its own statement, so no borrow is held across the reads.
        let order = self.inner.stacking.borrow().order(&ids);
        order
            .iter()
            .filter_map(|id| handles.iter().find(|h| h.id() == *id))
            .cloned()
            .collect()
    }

    /// Every live window's handle, cloned out so no `RefCell` borrow is held
    /// across a call that could re-enter the registry (a close handler does).
    fn handles(&self) -> Vec<WindowHandle> {
        self.inner.windows.borrow().clone()
    }

    /// Records one window's sidebar into its selected tab, if it is still registered.
    fn record_sidebar(&self, id: WindowId) {
        if let Some(handle) = self.handles().into_iter().find(|handle| handle.id() == id) {
            handle.record_selected_sidebar();
        }
    }

    /// Assembles the windows to submit from every window's entry, in stacking order, with
    /// each window's tab recency.
    fn assemble(&self) -> Option<(Vec<WindowEntry>, Vec<Vec<usize>>)> {
        let windows = self
            .handles()
            .iter()
            .filter_map(|handle| {
                let (window, recency) = handle.window_entry()?;
                Some((handle.id(), window, recency))
            })
            .collect();
        state_seam::window_state(windows, &self.inner.stacking.borrow()).map(
            |(windows, recency)| {
                state_seam::with_orphans(windows, recency, &self.inner.orphans.borrow())
            },
        )
    }

    /// Submits the assembled windows to the store, or submits nothing at all, as while a
    /// tab is between two windows: it is in neither, so the windows submitted before the
    /// move stand until it lands, joined with the tab's newer posts. Then answers each held
    /// `close-tab` whose tab has closed ([`Coordinator::settle_closes`]), with or without a
    /// store.
    fn commit_tree(&self) {
        if self.inner.shared_tabs.is_moving() {
            return;
        }
        if let Some(store) = &self.inner.store {
            if let Some((windows, recency)) = self.assemble() {
                store.submit(windows, recency);
            }
        }
        self.settle_closes();
    }

    /// Blocks until the writer thread has landed everything submitted so far.
    fn flush(&self) {
        let Some(store) = &self.inner.store else {
            return;
        };
        if !store.flush(STATE_FLUSH_TIMEOUT) {
            stderr_line!(
                "wolf-gnome: timed out after {STATE_FLUSH_TIMEOUT:?} waiting for the window state \
                 to be written; the last session may not have been saved"
            );
        }
    }

    /// Drops a window from the registry, then answers each held `close-tab` whose tab went
    /// with it. Idempotent: `on_window_closing`'s `DropSubtree` arm deregisters before
    /// assembling, and the tail deregisters again.
    fn deregister(&self, id: WindowId) {
        self.inner
            .windows
            .borrow_mut()
            .retain(|handle| handle.id() != id);
        self.inner.stacking.borrow_mut().remove(id);
        self.report_focus();
        self.settle_closes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One [`next_free_id`] row: the counter's current value, the ids live at that
    /// moment, and the id that must be minted.
    struct IdCase {
        desc: &'static str,
        next: WindowId,
        live: &'static [WindowId],
        want: WindowId,
    }

    /// [`next_free_id`] over the shapes the registry can present it with,
    /// INCLUDING the wrap that no test could otherwise reach.
    ///
    /// The wrap is why the arithmetic is a free function at all: reaching it
    /// through [`Coordinator::mint_id`] would mean opening 65 536 windows, each
    /// costing a Neovim process and a tokio runtime, so the only place the rule is
    /// decidable is as a function of `(next, live)`. That is the same reason
    /// `state_seam`'s decisions are pure functions rather than methods on the
    /// widgets that consume them.
    ///
    /// **What a wrong answer costs.** The id is the registry key: an id handed out
    /// while a live window still holds it makes
    /// [`Coordinator::on_window_closing`] deregister a DIFFERENT window than the
    /// one that closed — so the closing window stays in the tree that
    /// [`Coordinator::assemble`] writes to the store, and the surviving one is
    /// dropped from it — and it makes [`Coordinator::raise`] present the wrong
    /// window for a palette row the user picked by its directory.
    ///
    /// The rows whose `want` differs from their `next` pin the skip over live ids,
    /// and nothing else does: no other test calls [`next_free_id`] or
    /// [`Coordinator::mint_id`], and none opens enough windows for `mint_id` to
    /// collide.
    ///
    /// The rows whose `want` EQUALS their `next` are the opposite guard: an
    /// implementation that incremented unconditionally would pass every other row
    /// here while making the id sequence a function of how often a window was
    /// opened rather than of which ids are free.
    ///
    /// One of them carries a NON-CONTIGUOUS registry — live ids strictly ABOVE the
    /// counter — and it is there for a defect the others cannot see. Every other row
    /// presents `live` ids that are either below `next` or start exactly at it, so
    /// an implementation that scanned `live` for ANY member `>= next` (rather than
    /// for `id` itself) would answer identically on all of them. It would not here:
    /// it would skip past two ids nothing holds and hand out `8` where `5` is free.
    /// The cost is not the wasted number — it is that the id would stop being "the
    /// first free one", which is the property the wrap rows below depend on to mean
    /// anything.
    #[test]
    fn next_free_id_table() {
        const CASES: &[IdCase] = &[
            IdCase {
                desc: "a fresh counter with no window open mints 0",
                next: 0,
                live: &[],
                want: 0,
            },
            IdCase {
                desc: "an id no live window holds is minted unchanged",
                next: 1,
                live: &[0],
                want: 1,
            },
            IdCase {
                desc: "an id a live window still holds is skipped",
                next: 0,
                live: &[0],
                want: 1,
            },
            IdCase {
                desc: "a RUN of live ids is skipped in one go",
                next: 5,
                live: &[5, 6],
                want: 7,
            },
            IdCase {
                desc: "live ids ABOVE the counter are not skipped past: the gap is free",
                next: 5,
                live: &[6, 7],
                want: 5,
            },
            IdCase {
                desc: "the counter WRAPS at u16::MAX rather than saturating",
                next: WindowId::MAX,
                live: &[WindowId::MAX],
                want: 0,
            },
            IdCase {
                desc: "the wrap keeps skipping: past u16::MAX, 0 is live too",
                next: WindowId::MAX,
                live: &[WindowId::MAX, 0],
                want: 1,
            },
        ];

        assert!(
            CASES.iter().any(|case| case.want != case.next),
            "no row expects an id DIFFERENT from the counter it was asked for, so \
             `next_free_id` could be `|next, _| next` — the live-id skip deleted outright — and \
             this table would still pass. The skip is the whole reason this function exists."
        );
        assert!(
            CASES.iter().any(|case| case.want == case.next),
            "no row expects the counter's OWN value, so an implementation that incremented \
             unconditionally would pass this table while making the minted id a function of how \
             many windows have ever been opened rather than of which ids are free."
        );
        assert!(
            CASES
                .iter()
                .any(|case| case.want == case.next && case.live.iter().any(|id| *id > case.next)),
            "no row presents a live id STRICTLY ABOVE the counter while still expecting the \
             counter's own value, so an implementation that scanned `live` for any member `>= \
             next` — rather than for `id` itself — would satisfy every row here. The distinction \
             is what `next_free_id` means: the FIRST free id at or after the counter, not the \
             first id past everything live."
        );

        for case in CASES {
            assert_eq!(
                next_free_id(case.next, case.live),
                case.want,
                "case: {} — next_free_id({}, {:?}) is not {}. The id is the REGISTRY KEY: an id \
                 a live window already holds makes `on_window_closing` deregister the wrong \
                 window (so the closing window stays in the saved window state and the surviving \
                 window's is dropped) and makes `raise` present the wrong window for a palette \
                 row the user picked by its directory. An id that is free but skipped costs \
                 nothing but means the counter no longer describes what it claims to.",
                case.desc,
                case.next,
                case.live,
                case.want
            );
        }
    }
}

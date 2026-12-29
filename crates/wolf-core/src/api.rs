//! The in-process core, [`WolfCore`], which satisfies [`CoreApi`].
//!
//! [`WolfCore`] owns the tokio runtime, the captive Neovim process, and the
//! shared render-state snapshot. Its API is intentionally FFI-shaped (plain
//! structs, handles, a single wake callback) so the same surface serves both the
//! GTK front-end (direct crate) and the macOS front-end (through swift-bridge), and a
//! [`SessionClient`](crate::SessionClient) serves it through a session server.
//!
//! Output is a snapshot the front-end reads on its UI thread after a wake; input
//! is plain calls that core hands to the tokio side to issue RPC. There is one
//! wake callback, fired on `flush` and on a terminal session's publish; no per-event
//! callbacks cross the boundary.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::app_state::{Sidebar, Tab, TabContent, TerminalLabel};
use crate::app_state_store::AppStateStore;
use crate::buffer_picker::BufInfo;
use crate::command::Command;
use crate::command_mru::CommandMru;
use crate::core_api::CoreApi;
use crate::db::Table;
use crate::files::{self, FileSearch, FileSearchState};
use crate::highlight_cache::HighlightCache;
use crate::ids::{SessionId, TabId};
use crate::input::{InputEvent, KeyEvent, MouseEvent, ScrollEvent};
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::liveness::{self, Liveness};
use crate::markdown::PreviewTheme;
use crate::mru::{FileEntry, MruStore};
use crate::nav_history::{HistoryStep, MenuRow, MAX_MENU_ROWS};
use crate::nvim::{self, DurableDirs, NvimConfig, NvimError, NvimProcess};
use crate::open_channel::{OpenWait, WaitRegistry};
use crate::pane_model::{EditInPlaceToggle, OtherSide, PaneId, PaneLayout, PaneModel, PaneOp};
use crate::pane_status::PaneStatus;
use crate::preview::asset::{
    asset_mime, asset_path_for, asset_root, resolve_asset, PreviewAsset, PREVIEW_ASSET_MAX_BYTES,
};
use crate::preview::PreviewRenderer;
use crate::preview_theme::PreviewThemeStore;
use crate::pump::{Pump, PumpTarget, Queued, QueuedInput, Turn};
use crate::recency::RecencyWriter;
use crate::recent_dirs::RecentDirs;
use crate::redraw::{Effects, RedrawHandler};
use crate::render::{OwnedSnapshotReadGuard, PreviewBody, SharedSnapshot, Snapshot, TabFiles};
use crate::restart_budget::RestartBudget;
use crate::search::{self, SearchOptions, SearchSession, SearchState};
use crate::session::SessionError;
use crate::settings::SettingsStore;
use crate::shared::{
    CommandQueue, EndRequest, IntentLog, IntentQueue, NavHistoryCell, SharedFocusLedger,
    TrackedCwd, WakeFn,
};
use crate::state::{
    backup_dir, migrate_legacy_swap_dir, parsers_user_dir, runtime_user_dir, seed_runtime_user_dir,
    spell_dir, state_dir, swap_dir_for,
};
use crate::terminal::{
    self, RegistryParts, TerminalCommand, TerminalFrame, TerminalId, TerminalInfo,
    TerminalMouseEvent, TerminalRegistry, TerminalScrollEvent, TerminalTarget,
};

/// Default budget for a single interactive synchronous nvim RPC issued through
/// [`WolfCore::block_on_rpc`] or [`WolfCore::block_on_queued`]. An RPC that
/// exceeds this elapses to [`NvimError::Timeout`], converting an unbounded
/// main-thread hang into a bounded stall that degrades to each call site's
/// documented fallback.
///
/// Matches `SHUTDOWN_TIMEOUT`. Overridable at [`WolfCore::start`] via the
/// `WOLF_RPC_TIMEOUT_MS` env var (invalid / unset / zero → this default).
const RPC_TIMEOUT_DEFAULT: Duration = Duration::from_secs(5);

/// Worker threads of each core's tokio runtime: each tab owns a core, so tokio's default of a
/// worker per CPU core multiplies by the tabs, and nothing in core holds a worker for long.
/// See notes/wolf-core/threading.md#threading-and-locking
const RUNTIME_WORKER_THREADS: usize = 2;

/// The name of every thread of a core's tokio runtime, its blocking pool's included. Within the
/// 15 bytes of a thread name Linux keeps.
pub const RUNTIME_THREAD_NAME: &str = "wolf-core-rt";

/// The soft `RLIMIT_NOFILE` [`WolfCore::start`] raises to: macOS's `OPEN_MAX`, the ceiling
/// setrlimit(2) gives for `RLIMIT_NOFILE` there.
/// See notes/crates-wolf-core-src-decisions.md#the-descriptor-limit
const DESCRIPTOR_SOFT_LIMIT: libc::rlim_t = 10_240;

mod panes;
mod saved_tab;

/// Configuration to start a [`WolfCore`].
#[derive(Clone, Debug)]
pub struct CoreConfig {
    /// Path to the in-repo `runtime/nvim/init.lua`.
    pub init_lua: PathBuf,
    /// Initial grid width in columns.
    pub cols: u16,
    /// Initial grid height in rows.
    pub rows: u16,
    /// Working directory: the FALLBACK search root (and the FALLBACK `directory`
    /// scope for MRU records, until nvim first reports its cwd). The captive Neovim
    /// is also launched here. The picker's LIVE search root is the out-of-band
    /// tracked `live_cwd()`; this configured cwd is used only before nvim first
    /// reports its cwd.
    pub cwd: PathBuf,
    /// The directory of Wolf's compiled terminfo database, which a session's shell gets
    /// verbatim as `TERMINFO`, so it must be absolute. A session runs as `xterm-ghostty` only
    /// when it holds that entry, else as `xterm-256color`; see
    /// [`terminfo_dir_from_env`](crate::terminfo_dir_from_env).
    pub terminfo_dir: Option<PathBuf>,
}

/// Errors from starting or driving the core.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// Failed to build the tokio runtime.
    #[error("failed to build tokio runtime: {0}")]
    Runtime(#[source] std::io::Error),
    /// An error from the captive Neovim layer.
    #[error(transparent)]
    Nvim(#[from] NvimError),
    /// An error of a session server or its connection.
    #[error(transparent)]
    Session(#[from] SessionError),
}

/// A read guard over the current render-state [`Snapshot`].
///
/// The front-end holds this for the duration of a paint, then drops it. It
/// `Deref`s to [`Snapshot`]. The guard owns an `Arc` clone of the underlying
/// lock, so its lifetime is independent of the [`WolfCore`] it came from.
pub struct SnapshotReadGuard {
    guard: OwnedSnapshotReadGuard,
}

impl SnapshotReadGuard {
    /// A guard over the snapshot `guard` reads.
    pub(crate) fn new(guard: OwnedSnapshotReadGuard) -> Self {
        Self { guard }
    }
}

impl std::ops::Deref for SnapshotReadGuard {
    type Target = Snapshot;

    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

/// A window's cursor and first visible line, as [`WolfCore::window_cursor`] reads
/// them for the application state's capture.
///
/// `cursor.line` is 1-based, `cursor.col` is a 0-based byte column, and `top_line`
/// is 1-based: the units of a saved edit pane's `cursor` and `top_line`
/// (`specs/application-state.md#pane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WindowCursor {
    /// The cursor position.
    pub cursor: crate::app_state::Cursor,
    /// The first visible line.
    pub top_line: u32,
}

/// What the tab's Neovim answers [`WolfCore::request_close_tab`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CloseTabAnswer {
    /// The request failed, timed out or got no boolean back, or Neovim was not
    /// [`Liveness::Alive`] and was not asked: the neutral fallback, on which the front-end
    /// closes the tab unchecked, since a wedged tab must stay closable and its swap files keep
    /// its edits recoverable.
    NoAnswer,
    /// The tab has unsaved changes: Neovim showed E37 or E162 and nothing closes.
    Refused,
    /// Nothing is unsaved: Neovim notified `close_tab`, whose drain closes the tab. No
    /// `wolf --wait` ends here: the tab's shutdown ends each with `1`.
    Closing,
    /// Neovim waits on the user, on a half-typed command or at a prompt, so nothing was asked
    /// and nothing closes: the front-end keeps the tab and raises it.
    Waiting,
}

/// What the tab's Neovim answers [`WolfCore::request_unsaved`], Close Window's and
/// Quit's silent ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UnsavedAnswer {
    /// The request failed, timed out or got no boolean back, or Neovim was not
    /// [`Liveness::Alive`] and was not asked. The front-ends count the tab as clean, since a
    /// wedged tab must never keep its window or the app open.
    NoAnswer,
    /// The tab holds a modified buffer, shown or hidden.
    Unsaved,
    /// Nothing is unsaved.
    Clean,
    /// Neovim waits on the user, on a half-typed command or at a prompt, so nothing was asked:
    /// the front-ends refuse the close and raise the tab, as on [`Unsaved`](Self::Unsaved).
    Waiting,
}

/// The live core: tokio runtime + captive Neovim + shared snapshot.
pub struct WolfCore {
    runtime: Runtime,
    /// The captive Neovim process. Behind a [`RefCell`] because
    /// [`restart_nvim`](WolfCore::restart_nvim) swaps in a fresh process by value
    /// through `&self` (the bridge only ever hands the front-end a `&self`).
    /// `WolfCore` is `!Send`, main-thread only, so the `RefCell` is never contended
    /// across threads; every borrow is bound to a LOCAL so no guard crosses an
    /// `.await` (satisfies `clippy::await_holding_refcell_ref`).
    nvim: RefCell<NvimProcess>,
    snapshot: SharedSnapshot,
    /// The drainable layout-intent queue. The redraw handler pushes parsed
    /// `wolf_layout` intents here; the pane model takes them through
    /// [`WolfCore::sync_panes`], and [`WolfCore::drain_intents`] hands them to a caller that
    /// does not sync.
    intents: IntentQueue,
    /// The drainable command queue. The redraw handler pushes user-triggered
    /// `wolf_command` commands (`:Wolf<Pascal>` Ex-commands / `require('wolf')`
    /// Lua calls) here; the front-end consumes them via
    /// [`WolfCore::drain_commands`] on wake.
    commands: CommandQueue,
    /// The session end a `wolf_end_session` notification asked for, which a session server takes
    /// on its wake.
    end_request: EndRequest,
    /// Ordered input queue. Every input event is enqueued here and applied by a
    /// single consumer task, the input pump, in FIFO order, so keystrokes never
    /// reorder (which would garble typed text). [`WolfCore::send_input`] gives the
    /// exceptions to the order. Each event carries the restart generation it was
    /// sent under, or the one [`WolfCore::send_input_pinned`] was given, so the pump
    /// can drop typing, and refuse a [`SaveBufferAs`](InputEvent::SaveBufferAs), that
    /// predates a restart.
    input_tx: UnboundedSender<QueuedInput>,
    /// The always-on GLOBAL recent-files MRU (`file_mru` in `<state_dir>/wolf.sqlite`).
    /// Constructed once at [`WolfCore::start`] from [`state_dir`] (or
    /// [`MruStore::disabled`] when it cannot be resolved). Every row carries the
    /// project `directory` it was recorded under; both the picker seed (read) and
    /// the input pump's record (write) pass nvim's LIVE cwd as that directory, so
    /// the recent list follows `:cd`/`:lcd`/`:tcd`. Cloned (cheaply, it is
    /// `Arc`-backed) into the core's [`RecencyWriter`], which makes the pump's records.
    mru: MruStore,
    /// The captive Neovim's live working directory, tracked out-of-band via the
    /// `wolf_cwd` notification (the `WolfDir` `DirChanged` autocmd). Read
    /// synchronously by the input pump to scope the MRU record (the `directory`
    /// column) when recording an opened file (`block_on(getcwd)` is impossible
    /// there — the pump runs on a tokio worker thread). `None` until nvim first
    /// reports its cwd; the pump then falls back to [`cwd`](Self::cwd).
    tracked_cwd: TrackedCwd,
    /// The always-on GLOBAL recent-directories MRU (`folder_mru` in `<state_dir>/wolf.sqlite`).
    /// Constructed once at [`WolfCore::start`] from [`state_dir`] (or
    /// [`RecentDirs::disabled`] when it cannot be resolved) and cloned into the
    /// core's [`RecencyWriter`], which records each `wolf_cwd` directory change the
    /// redraw handler hands it. Read back via [`WolfCore::recent_dirs`].
    recent_dirs: RecentDirs,
    /// Every pane's navigation history (back/forward), keyed by nvim WINDOW handle.
    /// Created once at [`WolfCore::start`] and cloned into the redraw handler, whose effects
    /// fold a target per window into it after each `wolf_windows` that changes the windows,
    /// and prune a closed window's stack at `win_close`. Read by
    /// [`history_can_back`](Self::history_can_back),
    /// [`history_can_forward`](Self::history_can_forward) and
    /// [`history_entries`](Self::history_entries), and moved by the input pump at a queued
    /// move's turn.
    ///
    /// LOCK DISCIPLINE: this mutex is NEVER held across an RPC and NEVER held while the snapshot
    /// lock is held, on either side: the redraw handler's effects take it after the snapshot
    /// write lock drops.
    nav_history: NavHistoryCell,
    /// The always-on GLOBAL command-palette MRU (`command_mru` in `<state_dir>/wolf.sqlite`).
    /// Constructed once at [`WolfCore::start`] from [`state_dir`] (or
    /// [`CommandMru::disabled`] when it cannot be resolved). Unlike
    /// [`recent_dirs`](Self::recent_dirs) it is NOT wired into the redraw handler —
    /// nothing auto-records into it; only an explicit palette activation records via
    /// the handle handed out by [`WolfCore::command_mru`].
    command_mru: CommandMru,
    /// The default preview theme (`preview_theme` in `<state_dir>/wolf.sqlite`), read when a pane
    /// first shows a page and written when Set Theme sets a pane's theme. Read anew each time,
    /// since a session server of another process may have set it.
    preview_theme: PreviewThemeStore,
    /// The durable settings (`settings` in `<state_dir>/wolf.sqlite`), on the recency stores'
    /// connection, or [`SettingsStore::disabled`] when [`state_dir`] cannot be resolved. Read
    /// each time the pane model needs the edit-in-place setting, never cached.
    settings: SettingsStore,
    /// The configured working directory: the file picker's FALLBACK search root
    /// and the FALLBACK `directory` scope for MRU records/reads. The live search
    /// root (and MRU directory scope) is the tracked
    /// [`live_cwd`](Self::live_cwd) (see [`WolfCore::start_file_search`]); this path
    /// is used only before nvim first reports its cwd.
    cwd: PathBuf,
    /// The per-RPC timeout budget for interactive synchronous nvim calls routed
    /// through [`block_on_rpc`](Self::block_on_rpc) or
    /// [`block_on_queued`](Self::block_on_queued), whose turn and call share the
    /// budget. Resolved ONCE at [`WolfCore::start`] from `WOLF_RPC_TIMEOUT_MS`
    /// (falling back to [`RPC_TIMEOUT_DEFAULT`]), so every guarded call site shares
    /// one bound.
    rpc_timeout: Duration,
    /// The captive nvim's liveness state (`Alive` / `NotResponding` / `Dead`),
    /// backed by an atomic. The supervisor marks `Dead` on an unexpected death;
    /// the blocking queries and the input pump each escalate a call, or a query's
    /// wait for its turn, that outlasts [`rpc_timeout`](Self::rpc_timeout) to
    /// `NotResponding`, the pump only while no Neovim prompt is showing, and clear it
    /// back to `Alive` once nvim answers;
    /// [`restart_nvim`](WolfCore::restart_nvim) resets it to `Alive`. Read cheaply
    /// (no RPC) by [`liveness`](WolfCore::liveness).
    liveness: Arc<AtomicU8>,
    /// A clone of the same front-end wake fired on liveness transitions, so the
    /// front-end can re-read [`liveness`](WolfCore::liveness) and paint/recover.
    wake: WakeFn,
    /// The current RPC handle and restart generation, shared with the input pump.
    /// The pump reads a clone per batch; [`restart_nvim`](WolfCore::restart_nvim)
    /// swaps in the fresh nvim's handle and bumps the generation, so the pump keeps
    /// working after a respawn (a fixed captured handle would go stale), can tell
    /// which queued typing predates it, and ignores the stall or the answer of a
    /// call sent to a handle the restart replaced.
    shared_handle: Arc<RwLock<PumpTarget>>,
    /// The redraw handler (it is `Clone`, carrying the SAME snapshot / intents /
    /// commands / tracked-cwd / recent-dirs / wake). Stored so a restart clones a
    /// fresh handler for the respawned nvim's io loop.
    handler: RedrawHandler,
    /// The nvim launch config, reused VERBATIM by a restart (same hermetic XDG
    /// `state_root`, same durable `swap_dir`, same cwd + initial grid size).
    nvim_cfg: NvimConfig,
    /// Reentrancy guard for [`restart_nvim`](WolfCore::restart_nvim): a concurrent
    /// or nested restart request is a no-op while one is in flight.
    restarting: AtomicBool,
    /// The automatic-restart limit: [`may_auto_restart`](WolfCore::may_auto_restart) answers
    /// from it, and [`restart_nvim`](WolfCore::restart_nvim) records each attempt.
    restart_budget: Mutex<RestartBudget>,
    /// The live file-search session registry (see [`files::SearchRegistry`]).
    /// Created once at [`WolfCore::start`] and cloned into the redraw handler,
    /// which routes each `wolf_fs_changed` notification into it;
    /// [`start_file_search`](WolfCore::start_file_search) registers every new
    /// session so the debounced rescan keeps long-lived sessions (the tree
    /// sidebar) tracking files created, renamed or deleted through the captive
    /// nvim or, through the registry's filesystem watcher, by any other process.
    search_registry: Arc<files::SearchRegistry>,
    /// The terminal sessions. They live beside the Neovim process, never in the snapshot,
    /// so a crash or [`restart_nvim`](WolfCore::restart_nvim) leaves them running.
    terminals: Arc<TerminalRegistry>,
    /// The `wolf --wait` commands waiting on this tab's buffers, shared with the redraw handler
    /// and the supervisor. Dropped with the core, so a lost wait answers `1`.
    waits: WaitRegistry,
    /// The `FocusWin` tickets, shared with the input pump, which answers them.
    focus_ledger: SharedFocusLedger,
    /// The pane model. A borrow is never held while one of its effects runs, since a blocking
    /// effect's answer goes back into it.
    pane_model: RefCell<PaneModel>,
    /// The pane layout last published.
    pane_layout: RefCell<Arc<PaneLayout>>,
    /// Whether a `sync_panes` runs, so a nested one returns at once.
    pane_busy: Cell<bool>,
    /// The model's restart generation and in-place windows last sent to Neovim as an
    /// [`InputEvent::SetInPlace`]; `(0, [])` is what a fresh Neovim holds.
    in_place_told: RefCell<(u64, Vec<i64>)>,
    /// The tab this core captures and posts. A borrow is never held across an RPC.
    saved: RefCell<saved_tab::SavedTabState>,
}

/// The process's canonicalized home directory, resolved at most once.
///
/// Mirrors [`crate::pane_status::pane_status`]'s expectation of a canonical home
/// so `strip_prefix` lines up with the canonical buffer path: takes
/// [`dirs::home_dir`], then [`std::fs::canonicalize`] with a graceful fallback to
/// the raw (uncanonicalized) home path when canonicalize fails, and `None` when
/// there is no home directory. Home is immutable for the process lifetime, so the
/// result (including the `realpath` syscall) is cached in a `OnceLock` rather than
/// recomputed on every per-pane repaint.
pub(crate) fn canonical_home() -> Option<&'static Path> {
    static HOME: OnceLock<Option<PathBuf>> = OnceLock::new();
    HOME.get_or_init(|| dirs::home_dir().map(|h| std::fs::canonicalize(&h).unwrap_or(h)))
        .as_deref()
}

/// A terminal leaf of a rebuild-layout document: its DFS leaf index (the index of its window
/// handle), its non-empty `path`, and the number and name it was saved with.
type TerminalLeaf = (usize, Option<PathBuf>, Option<TerminalLabel>);

/// The terminal leaves of a rebuild-layout document. Empty for a document that does not
/// parse, which `wolf_rebuild_layout` realizes as no windows.
fn terminal_leaves(spec_json: &str) -> Vec<TerminalLeaf> {
    fn walk(node: &serde_json::Value, index: &mut usize, found: &mut Vec<TerminalLeaf>) {
        if node.get("leaf").and_then(serde_json::Value::as_bool) == Some(true) {
            if node.get("terminal").and_then(serde_json::Value::as_bool) == Some(true) {
                let path = node
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from);
                let number = node.get("number").and_then(serde_json::Value::as_u64);
                let name = node
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                let label = number.map(|number| TerminalLabel { number, name });
                found.push((*index, path, label));
            }
            *index += 1;
            return;
        }
        let children = node.get("children").and_then(serde_json::Value::as_array);
        for child in children.into_iter().flatten() {
            walk(child, index, found);
        }
    }

    let mut found = Vec::new();
    if let Ok(spec) = serde_json::from_str::<serde_json::Value>(spec_json) {
        walk(&spec, &mut 0, &mut found);
    }
    found
}

/// The soft `RLIMIT_NOFILE` to raise to from `soft` under `hard`: [`DESCRIPTOR_SOFT_LIMIT`], or
/// `hard` when that is lower, and `None` when `soft` is already there or above.
fn raised_descriptor_limit(soft: libc::rlim_t, hard: libc::rlim_t) -> Option<libc::rlim_t> {
    let target = DESCRIPTOR_SOFT_LIMIT.min(hard);
    (soft < target).then_some(target)
}

/// Raises the process's soft `RLIMIT_NOFILE` by [`raised_descriptor_limit`], once per process,
/// leaving the hard limit as it is. A failed `setrlimit` is logged and otherwise ignored.
/// See notes/crates-wolf-core-src-decisions.md#the-descriptor-limit
fn raise_descriptor_limit() {
    static RAISED: std::sync::Once = std::sync::Once::new();
    RAISED.call_once(|| {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: `getrlimit` writes only the `rlimit` it is given, which lives for the call.
        if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
            return;
        }
        let Some(soft) = raised_descriptor_limit(limit.rlim_cur, limit.rlim_max) else {
            return;
        };
        let raised = libc::rlimit {
            rlim_cur: soft,
            rlim_max: limit.rlim_max,
        };
        // SAFETY: `setrlimit` only reads the `rlimit` it is given, which lives for the call.
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) } != 0 {
            tracing::warn!(
                "could not raise the descriptor limit to {soft}: {}",
                std::io::Error::last_os_error()
            );
        }
    });
}

/// `MruStore`, `RecentDirs`, `CommandMru`, `PreviewThemeStore` and `SettingsStore` on one
/// `wolf.sqlite` connection, or disabled stores when [`state_dir`] cannot be resolved.
/// See notes/wolf-core/layout-and-state.md#one-connection-for-a-cores-stores
pub(crate) fn open_stores() -> (
    MruStore,
    RecentDirs,
    CommandMru,
    PreviewThemeStore,
    SettingsStore,
) {
    let Some(dir) = state_dir() else {
        return (
            MruStore::disabled(),
            RecentDirs::disabled(),
            CommandMru::disabled(),
            PreviewThemeStore::disabled(),
            SettingsStore::disabled(),
        );
    };
    let table = Table::open_all(
        &dir,
        &[
            &crate::mru::TABLE,
            &crate::recent_dirs::TABLE,
            &crate::command_mru::TABLE,
            &crate::preview_theme::TABLE,
            &crate::settings::TABLE,
        ],
    );
    (
        MruStore::with_table(table.clone()),
        RecentDirs::with_table(table.clone()),
        CommandMru::with_table(table.clone()),
        PreviewThemeStore::with_table(table.clone()),
        SettingsStore::with_table(table),
    )
}

impl WolfCore {
    /// Starts the core: builds a multi-thread tokio runtime of `RUNTIME_WORKER_THREADS` workers,
    /// spawns the captive Neovim, wires `wake` into the redraw handler, and attaches as an
    /// `ext_linegrid` + `ext_multigrid` UI at the configured size.
    ///
    /// `start` ignores `SIGPIPE` for the whole process, as Rust's runtime does before `main`.
    /// Without that, a host that keeps the default, such as the Swift app, is killed by the first
    /// write to a dead Neovim's stdin, before the supervisor can mark it [`Liveness::Dead`].
    /// Children spawned through `std::process::Command` start with the default again. `start`
    /// also raises the soft descriptor limit once per process ([`DESCRIPTOR_SOFT_LIMIT`]).
    ///
    /// A Neovim that does not finish its attach and setup within
    /// [`NvimConfig::start_timeout`] is killed, and `start` fails with
    /// [`NvimError::StartTimeout`].
    /// See notes/wolf-core/threading.md#liveness-and-restart
    pub fn start(cfg: CoreConfig, wake: WakeFn) -> Result<Self, CoreError> {
        // SAFETY: setting a disposition to `SIG_IGN` installs no handler.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
        raise_descriptor_limit();

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(RUNTIME_WORKER_THREADS)
            .thread_name(RUNTIME_THREAD_NAME)
            .enable_all()
            .build()
            .map_err(CoreError::Runtime)?;

        let cwd = cfg.cwd.clone();

        // An invalid, unset or zero `WOLF_RPC_TIMEOUT_MS` falls back to the default; `> 0` avoids
        // an instant `Duration::ZERO` timeout.
        let rpc_timeout = std::env::var("WOLF_RPC_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .map(Duration::from_millis)
            .unwrap_or(RPC_TIMEOUT_DEFAULT);

        let tracked_cwd: TrackedCwd = Arc::new(RwLock::new(None));

        let snapshot = SharedSnapshot::new(cfg.cols as usize, cfg.rows as usize);
        let intents: IntentQueue = Arc::new(Mutex::new(IntentLog::default()));
        let commands: CommandQueue = Arc::new(Mutex::new(VecDeque::new()));
        let end_request: EndRequest = Arc::new(Mutex::new(None));
        let nav_history: NavHistoryCell =
            Arc::new(Mutex::new(crate::nav_history::NavHistory::default()));

        crate::state::keep_state_private();
        // The pump hands opens to `recency` and the redraw handler cwd changes; only palette
        // activation records into `command_mru`, on its caller's thread.
        let (mru, recent_dirs, command_mru, preview_theme, settings) = open_stores();
        let recency = RecencyWriter::spawn(runtime.handle(), mru.clone(), recent_dirs.clone());

        // Routed `wolf_fs_changed` by the redraw handler; owns `wolf-fs-watch` and `wolf-repo-poll`.
        // Built on this runtime's handle so rescan walks share the traversal's blocking pool.
        let search_registry = files::SearchRegistry::new(runtime.handle().clone());

        // Built before the handler, which pushes the editor's colours and the drawer's terminal in.
        let terminals = TerminalRegistry::new(RegistryParts {
            wake: wake.clone(),
            runtime: runtime.handle().clone(),
            snapshot: snapshot.clone_handle(),
            intents: intents.clone(),
            search_registry: search_registry.clone(),
            tracked_cwd: tracked_cwd.clone(),
            fallback_cwd: cwd.clone(),
            terminfo_dir: cfg.terminfo_dir.clone(),
        });

        let waits = WaitRegistry::default();
        // One cache, which the handler drops on a colour change and the renderer renders with.
        let highlight_cache = HighlightCache::default();
        let previews = PreviewRenderer::new(
            snapshot.clone_handle(),
            highlight_cache.clone(),
            wake.clone(),
            runtime.handle().clone(),
            rpc_timeout,
        );
        let handler = RedrawHandler::new(Effects {
            snapshot: snapshot.clone_handle(),
            intents: intents.clone(),
            commands: commands.clone(),
            end_request: end_request.clone(),
            cwd: tracked_cwd.clone(),
            recency: recency.clone(),
            nav_history: nav_history.clone(),
            search_registry: search_registry.clone(),
            terminals: terminals.clone(),
            waits: waits.clone(),
            wake: wake.clone(),
            highlight_cache,
            previews: previews.clone(),
        });

        // Liveness transitions do not bump `seq`, so the front-end observes them through the raw
        // wake, not a flush.
        let liveness: Arc<AtomicU8> = Arc::new(AtomicU8::new(Liveness::Alive.to_u8()));

        // Stable across respawns. Canonicalize so the hash matches a caller passing a canonical
        // cwd; `None` falls back to an ephemeral swap dir.
        let canonical_cwd = std::fs::canonicalize(&cwd).unwrap_or_else(|_| cwd.clone());
        // Before spawn creates the swap dir, which would leave a legacy one unmoved.
        migrate_legacy_swap_dir(&canonical_cwd);
        let swap_dir = swap_dir_for(&canonical_cwd);

        // Seeded here, not in spawn, so the respawn path adds no failure surface; a seed failure
        // only warns.
        let spell_dir = spell_dir();
        let backup_dir = backup_dir();
        let runtime_user_dir = runtime_user_dir();
        let parsers_user_dir = parsers_user_dir();
        if let Some(dir) = &runtime_user_dir {
            if let Err(e) = seed_runtime_user_dir(dir) {
                tracing::warn!(
                    "wolf-core: could not seed runtime_user dir {}: {e}",
                    dir.display()
                );
            }
        }

        let dirs = DurableDirs {
            swap_dir,
            spell_dir,
            backup_dir,
            runtime_user_dir,
            parsers_user_dir,
        };
        let nvim_cfg = NvimConfig::from_env(cfg.init_lua, cwd.clone(), dirs, cfg.cols, cfg.rows)
            .map_err(CoreError::Nvim)?;

        let nvim = runtime.block_on(nvim::launch(
            &nvim_cfg,
            handler.clone(),
            liveness.clone(),
            wake.clone(),
        ))?;

        // The single FIFO input consumer fuses consecutive `Key` events into one `nvim_input`.
        // See notes/wolf-core/threading.md#threading-and-locking
        let (input_tx, input_rx) = mpsc::unbounded_channel::<QueuedInput>();
        // A restart swaps the respawned nvim's handle in here, and the pump reads it per batch.
        let shared_handle = Arc::new(RwLock::new(PumpTarget {
            nvim: nvim.handle(),
            generation: 0,
        }));
        terminals.attach_rpc(shared_handle.clone());
        previews.attach_rpc(shared_handle.clone());
        let focus_ledger = SharedFocusLedger::default();
        let pump = Pump {
            rx: input_rx,
            shared_handle: shared_handle.clone(),
            recency,
            tracked_cwd: tracked_cwd.clone(),
            fallback_cwd: cwd.clone(),
            snapshot: snapshot.clone_handle(),
            liveness: liveness.clone(),
            wake: wake.clone(),
            rpc_timeout,
            focus_ledger: focus_ledger.clone(),
            nav_history: nav_history.clone(),
            page_gesture: Default::default(),
            previews: previews.clone(),
        };
        runtime.spawn(pump.run());

        Ok(Self {
            runtime,
            nvim: RefCell::new(nvim),
            snapshot,
            intents,
            commands,
            end_request,
            input_tx,
            mru,
            tracked_cwd,
            recent_dirs,
            nav_history,
            command_mru,
            preview_theme,
            settings,
            cwd,
            rpc_timeout,
            liveness,
            wake,
            shared_handle,
            handler,
            nvim_cfg,
            restarting: AtomicBool::new(false),
            restart_budget: Mutex::new(RestartBudget::default()),
            search_registry,
            terminals,
            waits,
            focus_ledger,
            pane_model: RefCell::new(PaneModel::new(0)),
            pane_layout: RefCell::new(Arc::default()),
            pane_busy: Cell::new(false),
            in_place_told: RefCell::new((0, Vec::new())),
            saved: RefCell::new(saved_tab::SavedTabState::default()),
        })
    }

    /// The redraw handler's fold, which a session server takes for an attach.
    pub(crate) fn fold(&self) -> Arc<tokio::sync::Mutex<crate::redraw::RedrawFold>> {
        self.handler.fold().clone()
    }

    /// A handle to the published snapshot.
    pub(crate) fn snapshot_handle(&self) -> SharedSnapshot {
        self.snapshot.clone_handle()
    }

    /// The terminal registry.
    pub(crate) fn terminal_registry(&self) -> Arc<TerminalRegistry> {
        self.terminals.clone()
    }

    /// The cell holding Neovim's tracked working directory.
    pub(crate) fn tracked_cwd_cell(&self) -> TrackedCwd {
        self.tracked_cwd.clone()
    }

    /// A copy of every pane's navigation history.
    pub(crate) fn nav_history_copy(&self) -> crate::nav_history::NavHistory {
        self.nav_history.lock().clone()
    }

    /// Reads the current render-state snapshot (for painting on the UI thread).
    #[must_use]
    pub fn read_snapshot(&self) -> SnapshotReadGuard {
        SnapshotReadGuard {
            guard: self.snapshot.read_arc(),
        }
    }

    /// Forwards an input event to Neovim without blocking the caller.
    ///
    /// The event is enqueued on the ordered input channel and applied by the
    /// single consumer task in FIFO order; errors are logged (the front-end gets
    /// no synchronous result, matching the FFI-shaped contract).
    ///
    /// The exceptions to the order: while a call waits on input, such as a Neovim
    /// prompt it raised, a [`Key`](InputEvent::Key), [`Mouse`](InputEvent::Mouse)
    /// or [`Scroll`](InputEvent::Scroll) may pass the state events and pastes held
    /// behind the call, so the key that answers the prompt reaches Neovim. When the
    /// waiting call is itself a [`Paste`](InputEvent::Paste), the key lands before
    /// it too. In a narrow race a released key also lands before a call that is not
    /// waiting on input (specs/command-lifecycle.md#7-the-editor-affecting-path-back-into-nvim).
    ///
    /// The event is stamped with the current restart generation. Typing
    /// ([`Key`](InputEvent::Key), [`Paste`](InputEvent::Paste),
    /// [`Mouse`](InputEvent::Mouse), [`Scroll`](InputEvent::Scroll) or
    /// [`PageMouse`](InputEvent::PageMouse)) still queued when a
    /// [`restart_nvim`](Self::restart_nvim) swaps in the fresh nvim is dropped, never delivered
    /// to it, and a [`SaveBufferAs`](InputEvent::SaveBufferAs) is refused as
    /// [`send_input_pinned`](Self::send_input_pinned) says; other state input still applies.
    pub fn send_input(&self, event: InputEvent) {
        self.enqueue(Queued::Input(event));
    }

    /// Queues `event` as [`send_input`](Self::send_input) does, stamped with `generation` rather
    /// than the current restart generation.
    ///
    /// `generation` is [`restart_generation`](Self::restart_generation) as read when the
    /// front-end pinned the event's target, as a save dialog pins its buffer number when it
    /// opens. A restart renumbers buffers, so when one has swapped in a fresh nvim since, a
    /// [`SaveBufferAs`](InputEvent::SaveBufferAs) writes nothing and the message toast shows
    /// [`SAVE_AS_AFTER_RESTART`](crate::SAVE_AS_AFTER_RESTART). Typing is dropped as for
    /// `send_input`, and other state input still applies.
    pub fn send_input_pinned(&self, generation: u64, event: InputEvent) {
        self.enqueue_at(generation, Queued::Input(event));
    }

    /// The restart generation: `0` at [`start`](Self::start), and one more after each
    /// [`restart_nvim`](Self::restart_nvim) that respawns. A front-end reads it with a buffer
    /// number it pins, for [`send_input_pinned`](Self::send_input_pinned).
    #[must_use]
    pub fn restart_generation(&self) -> u64 {
        self.shared_handle.read().generation
    }

    /// Stamps `event` with the current restart generation and queues it for the input pump.
    /// Returns whether the pump took it.
    fn enqueue(&self, event: Queued) -> bool {
        self.enqueue_at(self.restart_generation(), event)
    }

    /// Stamps `event` with `generation` and queues it for the input pump. Returns whether the
    /// pump took it.
    fn enqueue_at(&self, generation: u64, event: Queued) -> bool {
        if matches!(event, Queued::Input(InputEvent::FocusWin { .. })) {
            return self.enqueue_focus(generation, event, false).is_some();
        }
        self.send_queued(generation, event)
    }

    /// Queues a `FocusWin` `event` as [`enqueue_at`](Self::enqueue_at) does and issues its
    /// ticket, watched when `watch`. Returns the ticket, or `None` when the pump is gone.
    ///
    /// The ledger's lock is held across the send, so the pump answers no ticket before its watch
    /// is set.
    fn enqueue_focus(&self, generation: u64, event: Queued, watch: bool) -> Option<u64> {
        let mut ledger = self.focus_ledger.lock();
        self.send_queued(generation, event)
            .then(|| ledger.issue(watch))
    }

    /// Hands `event`, stamped with `generation`, to the input pump. Returns whether the pump took
    /// it.
    fn send_queued(&self, generation: u64, event: Queued) -> bool {
        if self
            .input_tx
            .send(QueuedInput { generation, event })
            .is_err()
        {
            tracing::warn!("input dropped: core input pump is gone");
            return false;
        }
        true
    }

    /// Hands `wait` to this tab: the command ends when the buffer showing `path` closes, with
    /// the status `specs/cli-and-file-open.md` §6 gives.
    ///
    /// Queued like [`send_input`](Self::send_input), so the registration lands behind an
    /// [`Open`](InputEvent::Open) or [`focus_win`](Self::focus_win) sent before it. `path` is
    /// the form the file was opened under, [`OpenTarget::File`](crate::OpenTarget::File)'s. With
    /// no buffer showing `path` by then, or with Neovim [`Dead`](Liveness::Dead), the wait ends
    /// with `1`.
    pub fn wait_on(&self, path: &Path, wait: OpenWait) {
        let id = self.waits.insert(wait);
        // Checked after the insert: the supervisor marks `Dead` before it ends every wait.
        if self.liveness() == Liveness::Dead {
            self.waits.end(id, 1);
            return;
        }
        self.send_input(InputEvent::RegisterWait {
            path: path.to_owned(),
            id,
        });
    }

    /// Shows `message` in the message toast as an error and keeps it in `:messages`.
    ///
    /// Queued like [`send_input`](Self::send_input), so it lands behind input queued before
    /// it. A front-end uses it to say why it refused what the user asked.
    pub fn echo_error(&self, message: &str) {
        self.send_input(InputEvent::EchoError {
            message: message.to_string(),
        });
    }

    /// Copies the current visual-mode selection to text, or `None` if there is
    /// nothing to copy.
    ///
    /// Yanks the selection (see [`crate::nvim::NvimProcess::yank_visual_selection`]) as a
    /// [`query`](Self::query), so the yank takes the selection the last key made. Its fallback, a
    /// `None` result (not in visual mode) and an empty selection all map to `None`, so the
    /// front-end only writes real text to the clipboard.
    #[must_use]
    pub fn copy_visual_selection(&self) -> Option<String> {
        let nvim = self.nvim.borrow();
        self.query("yank_visual_selection", None, nvim.yank_visual_selection())
            .filter(|text| !text.is_empty())
    }

    /// Pastes `text` into the active document (fire-and-forget via
    /// [`InputEvent::Paste`]).
    pub fn paste(&self, text: String) {
        self.send_input(InputEvent::Paste { text });
    }

    /// Opens `path` AND jumps the cursor to `line`/`col` (fire-and-forget via
    /// [`InputEvent::OpenAt`]).
    ///
    /// Used by the sidebar search panel when a matching line is clicked. `line`
    /// is 1-based (ripgrep's `line_number`); `col` is a 0-based byte offset
    /// (ripgrep's first-submatch start). The core's input pump records the open
    /// into the global MRU, exactly like [`InputEvent::Open`].
    pub fn open_at(&self, path: PathBuf, line: u64, col: u64) {
        self.send_input(InputEvent::OpenAt { path, line, col });
    }

    /// Reads the captive nvim's global `ignorecase` option (a one-shot seed for
    /// the sidebar search panel's "case sensitive" toggle).
    ///
    /// A [`query`](Self::query), so it reads the option after input queued before it, such as a
    /// typed `:set ic`. Its fallback is `false`, so the toggle defaults to case-sensitive.
    #[must_use]
    pub fn ignorecase(&self) -> bool {
        let nvim = self.nvim.borrow();
        self.query("ignorecase", false, nvim.ignorecase())
    }

    /// Sets the global `background` option (fire-and-forget via
    /// [`InputEvent::SetBackground`]).
    ///
    /// `dark: true` selects `background=dark`, `false` selects `background=light`.
    /// Both front-ends call this with the resolved appearance at launch and, in
    /// `auto` mode, live when the OS toggles. Enqueued on the ordered input
    /// channel, so it applies in FIFO order relative to pending keystrokes.
    pub fn set_background(&self, dark: bool) {
        self.send_input(InputEvent::SetBackground { dark });
    }

    /// Snapshots the captive nvim's listed buffers (for seeding the buffer picker).
    ///
    /// Queries `getbufinfo({'buflisted': 1})` (see [`crate::nvim::NvimProcess::list_buffers`]) as
    /// a [`query`](Self::query), so it lists what input queued before it, such as an
    /// [`Open`](InputEvent::Open), did. Its fallback is an empty list: the picker shows no
    /// candidates rather than failing.
    #[must_use]
    pub fn list_buffers(&self) -> Vec<BufInfo> {
        let nvim = self.nvim.borrow();
        self.query("list_buffers", Vec::new(), nvim.list_buffers())
    }

    /// The body core last pushed for the Markdown SOURCE buffer `source_bufnr`, or `None`
    /// before it pushed one or once neither a preview nor an edit-in-place window shows the
    /// source.
    ///
    /// Reads the snapshot and reaches no Neovim. Core renders such a source's body on its own
    /// runtime when the source changes, and fires the wake after each publish.
    #[must_use]
    pub fn preview_body(&self, source_bufnr: i64) -> Option<PreviewBody> {
        self.snapshot
            .read()
            .preview_bodies
            .get(&source_bufnr)
            .cloned()
    }

    /// The whole preview page around the body core last pushed for `source_bufnr`, in `theme`
    /// ([`crate::markdown::preview_page`]), with `root_style` on its `<html>` tag, or the empty
    /// string when no body is pushed.
    ///
    /// A front-end passes its pane's [`PaneBinding::theme`](crate::PaneBinding::theme), loads the
    /// page for a full load, and swaps later bodies into it while that theme holds. Reaches no
    /// Neovim.
    #[must_use]
    pub fn preview_page(&self, source_bufnr: i64, theme: PreviewTheme, root_style: &str) -> String {
        preview_page_of(self.preview_body(source_bufnr).as_ref(), theme, root_style)
    }

    /// The image `uri`, a [`PREVIEW_SCHEME`](crate::preview::PREVIEW_SCHEME) URI a preview page
    /// in window `win` asked for, or `None` when the guard refuses it.
    ///
    /// Served only for a window showing a preview or an edit-in-place page, from the root
    /// [`asset_root`] names for its source, under [`resolve_asset`]'s guard, an image type of at
    /// most [`PREVIEW_ASSET_MAX_BYTES`] (`specs/preview-trust.md#5-the-image-url-scheme`). Reads
    /// the file on the caller's thread and reaches no Neovim.
    #[must_use]
    pub fn preview_asset(&self, win: i64, uri: &str) -> Option<PreviewAsset> {
        let source = preview_source(&self.snapshot.read(), win)?;
        preview_asset_of(&source, uri)
    }

    /// Previews the active source buffer in place — the active pane becomes the
    /// preview pane — and returns the preview scratch buffer's number (`0` on error
    /// or when the active buffer is not Markdown).
    ///
    /// Runs the `wolf_open_preview` helper (see [`crate::nvim::NvimProcess::open_preview`]) as a
    /// [`query`](Self::query) whose fallback is `0`. The bind never creates a pane; the
    /// front-end learns the source↔preview mapping on the next wake (via the `wolf_windows`
    /// notification), so no synchronous window handle is needed.
    #[must_use]
    pub fn open_preview(&self) -> i64 {
        let nvim = self.nvim.borrow();
        self.query("open_preview", 0, nvim.open_preview())
    }

    /// Asks the tab's Neovim whether Close Tab may close it, running `:qa`'s check
    /// through the `wolf_close_tab` helper (see
    /// [`crate::nvim::NvimProcess::close_tab`]).
    ///
    /// Blocks through [`block_on_queued`](Self::block_on_queued), behind input queued before it, so a
    /// wedged Neovim costs [`rpc_timeout`](Self::rpc_timeout) and is marked
    /// [`Liveness::NotResponding`]. [`CloseTabAnswer::Closing`] means Neovim has
    /// notified `close_tab`, so the tab closes on that command's drain, not on this
    /// answer. [`CloseTabAnswer::Refused`] means it showed E37 or E162, and
    /// [`CloseTabAnswer::NoAnswer`], logged, means the caller closes the tab
    /// unchecked. While Neovim waits on the user it answers [`CloseTabAnswer::Waiting`] at
    /// once, unasked, and a Neovim that is not [`Liveness::Alive`] is not asked: the answer is
    /// [`CloseTabAnswer::NoAnswer`] at once.
    #[must_use]
    pub fn request_close_tab(&self) -> CloseTabAnswer {
        if !self.may_ask("close_tab") {
            return CloseTabAnswer::NoAnswer;
        }
        let asked = {
            let nvim = self.nvim.borrow();
            self.block_on_queued("close_tab", nvim.close_tab())
        };
        match asked {
            Ok(true) => CloseTabAnswer::Closing,
            Ok(false) => CloseTabAnswer::Refused,
            Err(NvimError::WaitingOnUser(_)) => CloseTabAnswer::Waiting,
            Err(e) => {
                tracing::warn!("request_close_tab failed: {e}");
                CloseTabAnswer::NoAnswer
            }
        }
    }

    /// Asks the tab's Neovim whether it holds a modified buffer, through the silent
    /// `wolf_has_unsaved` helper (see [`crate::nvim::NvimProcess::has_unsaved`]).
    ///
    /// Close Window and Quit ask every tab whose Neovim ends with it this way and then show one,
    /// through [`show_unsaved`](Self::show_unsaved), once it is selected: an echo here would show
    /// in every unsaved tab, background ones included. A session server asks it for an `end`
    /// without force. Blocks through
    /// [`block_on_queued`](Self::block_on_queued), behind input queued before it, so it counts the last
    /// edit; an error, a timeout or a non-boolean is
    /// [`UnsavedAnswer::NoAnswer`], logged. While Neovim waits on the user it answers
    /// [`UnsavedAnswer::Waiting`] at once, unasked, and a Neovim that is not
    /// [`Liveness::Alive`] is not asked: the answer is [`UnsavedAnswer::NoAnswer`] at once.
    #[must_use]
    pub fn request_unsaved(&self) -> UnsavedAnswer {
        if !self.may_ask("has_unsaved") {
            return UnsavedAnswer::NoAnswer;
        }
        let asked = {
            let nvim = self.nvim.borrow();
            self.block_on_queued("has_unsaved", nvim.has_unsaved())
        };
        match asked {
            Ok(true) => UnsavedAnswer::Unsaved,
            Ok(false) => UnsavedAnswer::Clean,
            Err(NvimError::WaitingOnUser(_)) => UnsavedAnswer::Waiting,
            Err(e) => {
                tracing::warn!("request_unsaved failed: {e}");
                UnsavedAnswer::NoAnswer
            }
        }
    }

    /// Echoes E37 or E162 for the tab's first modified buffer, through the
    /// `wolf_refuse_unsaved` helper (see [`crate::nvim::NvimProcess::refuse_unsaved`]).
    ///
    /// `true` when it echoed; `false` when nothing is unsaved, or on an error, logged. While
    /// Neovim waits on the user it answers `false` at once, unsent. It notifies nothing and ends
    /// no `wolf --wait`.
    pub fn show_unsaved(&self) -> bool {
        let shown = {
            let nvim = self.nvim.borrow();
            self.block_on_queued("refuse_unsaved", nvim.refuse_unsaved())
        };
        shown.unwrap_or_else(|e| {
            tracing::warn!("show_unsaved failed: {e}");
            false
        })
    }

    /// Navigates from the active PREVIEW pane back to its source file in place —
    /// the active pane becomes an edit pane — and returns the source buffer's
    /// number (`0` on error or when the active buffer is not a preview pane).
    ///
    /// Runs the `wolf_edit_source` helper (see [`crate::nvim::NvimProcess::edit_source`]) as a
    /// [`query`](Self::query) whose fallback is `0`. The bind never creates a pane; the
    /// front-end learns the updated snapshot on the next wake (via the `wolf_windows` /
    /// `wolf_current_file` notifications), so no synchronous window handle is needed.
    ///
    /// From an edit pane that edits in place it makes the pane a plain edit pane where it stands,
    /// and returns `1`.
    #[must_use]
    pub fn edit_source(&self) -> i64 {
        if let Some((win, Some(crate::pane_model::EditMode::InPlace))) = self.active_pane_mode() {
            self.want_plain(win);
            self.apply_modes();
            return 1;
        }
        let nvim = self.nvim.borrow();
        self.query("edit_source", 0, nvim.edit_source())
    }

    /// Repoints the preview window `win` at the Markdown file at absolute `path`
    /// (a linked file the user clicked in the preview), replacing that pane's preview
    /// with the linked file's, and returns the linked file's SOURCE bufnr.
    ///
    /// Runs the `wolf_preview_file` helper (see [`crate::nvim::NvimProcess::preview_file`]) as a
    /// [`query`](Self::query) whose fallback is `0`. `path` is ABSOLUTE — resolved by the
    /// front-end from WebKit's `file://` URL; no relative resolution happens here. Returns the
    /// linked file's source bufnr (`> 0`) on success; `0` when `path` is empty, unreadable, or
    /// not Markdown, or on the fallback.
    ///
    /// `0` means CORE DECLINED and carries no instruction about what to do next: it
    /// does not distinguish a missing file from a readable non-Markdown one, so a
    /// caller that wants that distinction must make it itself. What follows a `0` is
    /// each front-end's own policy and the two deliberately differ — macOS opens a
    /// text file in the clicked pane and reveals anything else in Finder, GNOME
    /// refuses, saying why in the message toast. Neither is this function's contract.
    #[must_use]
    pub fn preview_file(&self, win: i64, path: &str) -> i64 {
        let nvim = self.nvim.borrow();
        self.query("preview_file", 0, nvim.preview_file(win, path))
    }

    /// Previews the already-open buffer `bufnr` in window `win` (`0` = the current
    /// window), replacing that pane's buffer with the source's preview scratch, and
    /// returns the source bufnr — the preview-mode buffer-picker activation path.
    ///
    /// Runs the `wolf_preview_buffer` helper (see [`crate::nvim::NvimProcess::preview_buffer`])
    /// as a [`query`](Self::query) whose fallback is `0`. Returns the source bufnr (`> 0`) on
    /// success; `0` when `bufnr` is invalid, unnamed, or not Markdown, or on the fallback. The
    /// front-end falls back to a plain buffer switch on `0` (the pane converts to edit mode).
    #[must_use]
    pub fn preview_buffer(&self, win: i64, bufnr: i64) -> i64 {
        let nvim = self.nvim.borrow();
        self.query("preview_buffer", 0, nvim.preview_buffer(win, bufnr))
    }

    /// Previews the active pane's Markdown file in ANOTHER pane — binding the
    /// preview scratch into `target_win` when it is a usable other pane, else
    /// splitting a new pane to the right — and returns the SOURCE bufnr (`0` on
    /// error or when the active buffer is not Markdown).
    ///
    /// Runs the `wolf_preview_in_other` helper (see
    /// [`crate::nvim::NvimProcess::preview_in_other`]) as a [`query`](Self::query) whose
    /// fallback is `0`. The helper gates before any split, so a rejected call never changes the
    /// layout; a split surfaces as an ordinary vertical Split layout intent on the next wake.
    /// Focus stays in the source-editing pane.
    #[must_use]
    pub fn preview_in_other(&self, target_win: i64) -> i64 {
        let nvim = self.nvim.borrow();
        self.query("preview_in_other", 0, nvim.preview_in_other(target_win))
    }

    /// Edits the active preview pane's SOURCE file in ANOTHER pane — binding the
    /// source into `target_win` when it is a usable other pane, else splitting
    /// (the scratch keeps the new right window, the source lands in the
    /// original) — and returns the bufnr bound into that pane (`0` on error or
    /// when the active pane is not a preview).
    ///
    /// Runs the `wolf_edit_in_other` helper (see [`crate::nvim::NvimProcess::edit_in_other`])
    /// as a [`query`](Self::query) whose fallback is `0`. The helper gates before any split and
    /// FOCUSES the pane now editing the source.
    ///
    /// From an edit pane, as one that edits in place, the pane's own buffer is bound into
    /// `target_win`, or the pane is split and the original edits. Either way the pane now editing
    /// is a plain edit pane, whatever mode it had.
    #[must_use]
    pub fn edit_in_other(&self, target_win: i64) -> i64 {
        let from = self.read_snapshot().active_win;
        let splits = target_win == 0 || self.is_terminal_pane_win(target_win);
        let bound = {
            let nvim = self.nvim.borrow();
            self.query("edit_in_other", 0, nvim.edit_in_other(target_win))
        };
        if bound != 0 {
            // No settle here: the pane a split made takes the original's mode at the next sync.
            match (splits, from) {
                (true, Some(win)) => self.want_plain(win),
                (true, None) => {}
                (false, _) => self.want_plain(target_win),
            }
        }
        bound
    }

    /// Splits the whole tab vertically, `path` in a new editor window on the left and
    /// everything the tab held on the right, and returns the new window's handle, which is
    /// current; `0` on error. This is the whole-tab split of
    /// `specs/cli-and-file-open.md#52-choosing-the-pane`. A missing `path` opens as a new
    /// buffer for it.
    ///
    /// A [`query`](Self::query) whose fallback is `0`. No [`LayoutIntent::Split`] is emitted, so
    /// core's pane model binds the window it is handed. A split Neovim refuses returns `0` too,
    /// its error shown as a toast.
    #[must_use]
    pub fn open_split_left(&self, path: &Path) -> i64 {
        let nvim = self.nvim.borrow();
        let text = path.to_string_lossy();
        self.query("open_split_left", 0, nvim.open_split_left(&text))
    }

    /// Whether pane `win` has an older entry to go Back to.
    ///
    /// A cheap, LOCK-FREE-of-the-snapshot read of the sibling navigation-history
    /// cell (a brief mutex, no RPC) — same cost class as [`Self::cwd`]. `false` for
    /// an unknown window, a never-navigated pane, or a terminal pane (which is
    /// EXCLUDED from history entirely).
    #[must_use]
    pub fn history_can_back(&self, win: i64) -> bool {
        self.nav_history.lock().can_back(win)
    }

    /// Whether pane `win` has a newer entry to go Forward to. See
    /// [`history_can_back`](Self::history_can_back).
    #[must_use]
    pub fn history_can_forward(&self, win: i64) -> bool {
        self.nav_history.lock().can_forward(win)
    }

    /// Queues a move of pane `win` one entry BACK in its navigation history (fire-and-forget).
    ///
    /// The input pump makes the move at its turn, behind input queued before it and ahead of
    /// input queued after it: it moves the history cursor, arming the pane's feedback-loop
    /// `expected` so the resulting `wolf_windows` emit is absorbed rather than pushed, and binds
    /// the entry. When the nvim-side helper reports failure (a `:bwipeout`ed buffer, a deleted or
    /// non-Markdown preview source) the cursor is REVERTED — see [`crate::nav_history`].
    ///
    /// A no-op at the bottom of the stack and for an unknown window. The move is never timed out:
    /// behind a stalled Neovim it lands once Neovim answers. While Neovim waits on the user it
    /// waits like any queued state event.
    pub fn history_back(&self, win: i64) {
        self.queue_history(win, HistoryStep::Back);
    }

    /// Queues a move of pane `win` one entry FORWARD in its navigation history (fire-and-forget).
    /// Mirrors [`history_back`](Self::history_back) exactly.
    pub fn history_forward(&self, win: i64) {
        self.queue_history(win, HistoryStep::Forward);
    }

    /// Queues a move of pane `win` to the STACK index `index` (a [`MenuRow::index`] handed back
    /// from [`history_entries`](Self::history_entries)), fire-and-forget.
    ///
    /// A no-op for an out-of-range index and for the CURSOR'S OWN index, so clicking the
    /// checkmarked History-menu row does nothing. Otherwise identical to
    /// [`history_back`](Self::history_back).
    pub fn history_jump(&self, win: i64, index: usize) {
        self.queue_history(win, HistoryStep::Jump(index));
    }

    /// Renders pane `win`'s History-menu rows: NEWEST-FIRST, capped at
    /// [`MAX_MENU_ROWS`] DISTINCT targets, with finished disambiguated display
    /// strings (home already abbreviated to `~`) and at most one `is_current` row.
    ///
    /// Each [`MenuRow::index`] is a real STACK index, usable verbatim with
    /// [`history_jump`](Self::history_jump). Empty for an unknown window, a
    /// never-navigated pane, or a terminal pane. A brief mutex, no RPC.
    #[must_use]
    pub fn history_entries(&self, win: i64) -> Vec<MenuRow> {
        self.nav_history
            .lock()
            .menu_rows(win, MAX_MENU_ROWS, canonical_home())
    }

    /// The scroll recorded with pane `win`'s current history entry when that entry is the preview
    /// of `source`: the one its page last reported before the pane left the entry, or the one a
    /// pushed preview took from an earlier entry of it ([`crate::nav_history`]).
    ///
    /// A front-end restores it once the page has rendered when its pane arrives at the preview.
    /// `None` for no such scroll, another entry or an unknown window. A brief mutex, no RPC.
    #[must_use]
    pub fn history_preview_scroll(&self, win: i64, source: &Path) -> Option<f64> {
        self.nav_history.lock().preview_scroll(win, source)
    }

    /// Queues history move `step` of pane `win` for the input pump.
    fn queue_history(&self, win: i64, step: HistoryStep) {
        self.enqueue(Queued::History { win, step });
    }

    /// Returns whether the buffer currently being edited is a Markdown file.
    ///
    /// A cheap, synchronous main-thread read of [`Snapshot::is_markdown_active`]
    /// (`current_filetype == "markdown"`, fed out-of-band via `wolf_current_file`).
    /// The front-end gates the Preview command on this (the Copy/visual-mode
    /// precedent).
    #[must_use]
    pub fn is_markdown_active(&self) -> bool {
        self.read_snapshot().is_markdown_active()
    }

    /// Returns whether the buffer currently being edited is a PREVIEW buffer.
    ///
    /// A cheap, synchronous main-thread read of [`Snapshot::is_preview_active`]
    /// (`current_is_preview`, fed out-of-band via `wolf_current_file`'s 3rd arg).
    /// The front-end gates the Edit command on this (mirrors `is_markdown_active`).
    #[must_use]
    pub fn is_preview_active(&self) -> bool {
        self.read_snapshot().is_preview_active()
    }

    /// Returns whether the buffer currently being edited is in FULL-WIDTH mode.
    ///
    /// A cheap, synchronous main-thread read of [`Snapshot::is_full_width_active`]
    /// (`current_is_full_width`, fed out-of-band via `wolf_current_file`'s 4th arg).
    /// The front-end drives the View-menu "Use full width for content" checkmark on
    /// this (mirrors `is_preview_active`).
    #[must_use]
    pub fn is_full_width_active(&self) -> bool {
        self.read_snapshot().is_full_width_active()
    }

    /// Returns whether the window with handle `win` is in FULL-WIDTH mode.
    ///
    /// A cheap, synchronous main-thread read of [`Snapshot::full_width_for_win`]
    /// (the per-window `full_width` map, fed out-of-band via `wolf_windows`). The
    /// front-end threads this into a pane's geometry, where `false` caps the grid at
    /// `PaneContainerView.maxGridCols` on macOS and `editor_inset::MAX_GRID_COLS` on GTK.
    #[must_use]
    pub fn full_width_for_win(&self, win: i64) -> bool {
        self.read_snapshot().full_width_for_win(win)
    }

    /// Realizes the saved pane-split tree described by `spec_json` in the current
    /// tabpage's single starting window (via `:split`/`:vsplit` + `:edit`) and
    /// returns the resulting window handles in the depth-first order of the saved tree's
    /// leaves, which the caller zips with its rebuilt leaves.
    ///
    /// Blocks briefly on the captive nvim via
    /// [`block_on_rpc`](Self::block_on_rpc) (bounded by
    /// [`rpc_timeout`](Self::rpc_timeout)) to run the `wolf_rebuild_layout` helper, which
    /// reaches Neovim at once, ahead of queued input (notes/wolf-core/threading.md#threading-and-locking).
    /// nvim produces only the window COUNT + TOPOLOGY + per-window BUFFER, plus the
    /// cursor and top line an edit leaf carries as `cursor` and `top_line`, with the
    /// line clamped to the buffer; sizes come from the front-end's weights. An RPC
    /// error (including a
    /// [`NvimError::Timeout`] on a wedged nvim) is logged and returns `vec![]`.
    ///
    /// When it returns, [`Snapshot::win_buffers`] and [`Snapshot::previews`] already
    /// report every returned window: the helper ends with `wolf_sync_windows`'s emit and a
    /// `wolf_barrier` request core answers only once that emit is applied. Neovim's current
    /// window and [`Snapshot::active_win`] are then the first zoomed leaf's window, else the
    /// focused leaf's, when the document marks one.
    ///
    /// `init.lua` opens nothing in a terminal leaf's window. Once the handles return, core
    /// starts a session of the user's shell for each terminal leaf, numbered and named as the
    /// leaf says, in the leaf's `path` when that is an existing directory and else in the
    /// tab's cwd, and binds
    /// it into that window, blocking as [`open_terminal`](Self::open_terminal) does. A
    /// window target moves no focus and emits no intent, so the returned handles still zip
    /// onto the front-end's leaves; a leaf whose session cannot start keeps an empty window.
    ///
    /// A leaf Neovim could not make, as behind a split it refused for want of room, leaves the
    /// whole answer empty, so the handles zip onto every leaf or none. Core's pane model takes
    /// the rebuild's every window instead
    /// (specs/pane-model.md#restoring-a-saved-tab).
    #[must_use]
    pub fn rebuild_layout(&self, spec_json: &str) -> Vec<i64> {
        let handles = self.rebuild_leaves(spec_json);
        if handles.contains(&0) {
            return Vec::new();
        }
        handles
    }

    /// [`rebuild_layout`](Self::rebuild_layout)'s call: one handle per leaf, `0` for a leaf
    /// Neovim could not make, or no handle at all on an RPC error. A terminal leaf with a window
    /// gets its session.
    fn rebuild_leaves(&self, spec_json: &str) -> Vec<i64> {
        let handles = {
            let nvim = self.nvim.borrow();
            match self.block_on_rpc("rebuild_layout", nvim.rebuild_layout(spec_json)) {
                Ok(handles) => handles,
                Err(e) => {
                    tracing::warn!("rebuild_layout failed: {e}");
                    return Vec::new();
                }
            }
        };
        for (index, path, label) in terminal_leaves(spec_json) {
            let Some(&win) = handles.get(index).filter(|win| **win != 0) else {
                continue;
            };
            let open = terminal::spawn_and_bind(
                self.terminals.clone(),
                self.nvim.borrow().handle(),
                None,
                path.filter(|dir| dir.is_dir()),
                TerminalTarget::Window(win),
                label,
            );
            if let Err(e) = self.block_on_rpc("terminal_bind", open) {
                tracing::warn!("a terminal leaf could not show its terminal: {e}");
            }
        }
        handles
    }

    /// Reads window `win`'s cursor and top line from the snapshot's viewport, for the capture of
    /// `specs/application-state.md#cursor-and-scroll-capture`.
    ///
    /// Any window the snapshot holds answers with its own values, not the current window's: the
    /// cursor's 1-based line and 0-based byte column and the 1-based top line, as `win_viewport`
    /// reports them. `None` for `win <= 0` and for a window the snapshot does not hold, which
    /// includes every window of another tabpage. It never sends a request and never waits on
    /// Neovim, and it lags Neovim by a flush.
    #[must_use]
    pub fn window_cursor(&self, win: i64) -> Option<WindowCursor> {
        window_cursor_in(&self.snapshot.read(), win)
    }

    /// Switches window `win` to buffer `bufnr` (fire-and-forget via
    /// [`InputEvent::SwitchBuffer`]).
    ///
    /// Enqueued on the same ordered input channel as keystrokes so it never races
    /// ahead of or behind pending input; applied via the init.lua
    /// `wolf_switch_buffer` helper (window-scoped `nvim_win_set_buf` + per-pane
    /// view restoration).
    pub fn switch_buffer(&self, win: i64, bufnr: i64) {
        self.send_input(InputEvent::SwitchBuffer { win, bufnr });
    }

    /// Opens, focuses or hides the terminal drawer in the tab (fire-and-forget via
    /// [`InputEvent::ToggleTerminal`]), by the cases `specs/terminal-panes.md#the-drawer` gives.
    ///
    /// Picks the drawer's terminal first: the one the drawer shows or last showed, while it
    /// runs and no pane shows it, else a new one of the user's shell in the tab's cwd. Starting one is a pty and a fork/exec on the calling thread, never an RPC, so it
    /// does not wait on Neovim; the toggle's pump event carries the id because the pump has
    /// no registry. The toggle is enqueued on the same ordered input channel as keystrokes and
    /// applied via the init.lua `wolf_toggle_terminal` helper.
    ///
    /// `false` when a terminal was needed and none could start, which is logged, so no
    /// `drawer_open` follows.
    pub fn toggle_terminal(&self) -> bool {
        self.toggle_drawer(None)
    }

    /// [`toggle_terminal`](Self::toggle_terminal), whose new terminal, when it starts one,
    /// takes `saved`'s number and name.
    pub(crate) fn toggle_drawer(&self, saved: Option<TerminalLabel>) -> bool {
        match self.terminals.drawer_pick(saved) {
            Ok(id) => {
                self.send_input(InputEvent::ToggleTerminal { id });
                true
            }
            Err(e) => {
                tracing::warn!("the terminal drawer could not start its terminal: {e}");
                false
            }
        }
    }

    /// The terminal the drawer shows or last showed, while its shell runs, whether or not the
    /// drawer is open. A brief lock, no RPC.
    #[must_use]
    pub fn drawer_terminal(&self) -> Option<TerminalId> {
        self.terminals.drawer()
    }

    /// Splits the active pane, as `:split` for [`Horizontal`](SplitOrientation::Horizontal)
    /// and `:vsplit` for [`Vertical`](SplitOrientation::Vertical) (fire-and-forget via
    /// [`InputEvent::SplitPane`]).
    ///
    /// Neovim decides the new pane's kind by its current window, behind any queued
    /// [`FocusWin`](InputEvent::FocusWin): a terminal pane splits through the terminal router
    /// into a new session, the drawer does not split, and anything else takes
    /// `wolf_do_split`, the `<C-w>s` / `<C-w>v` path. The result reaches the front-end as an
    /// ordinary [`LayoutIntent::Split`].
    pub fn split_pane(&self, orientation: SplitOrientation) {
        self.send_input(InputEvent::SplitPane { orientation });
    }

    /// Toggles the active buffer's content width between the default column cap
    /// (`PaneContainerView.maxGridCols` on macOS, `editor_inset::MAX_GRID_COLS` on GTK)
    /// and full pane width (fire-and-forget via [`InputEvent::ToggleFullWidth`]).
    ///
    /// Enqueued on the same ordered input channel as keystrokes; applied via the
    /// init.lua `wolf_toggle_full_width` helper, which flips `b:wolf_full_width` on
    /// the effective buffer (the SOURCE buffer when the active pane is a preview
    /// scratch) and re-emits the current-file / per-window full-width /
    /// previews notifications.
    pub fn toggle_full_width(&self) {
        self.send_input(InputEvent::ToggleFullWidth);
    }

    /// Drains and returns all pending layout intents (in arrival order). Returns an empty
    /// `Vec` if none are pending.
    ///
    /// A caller that reads [`pane_layout`](Self::pane_layout) never calls this: the pane model
    /// takes the same intents through [`sync_panes`](Self::sync_panes).
    #[must_use]
    pub fn drain_intents(&self) -> Vec<LayoutIntent> {
        self.intents.lock().drain()
    }

    /// Whether a layout intent waits for [`drain_intents`](Self::drain_intents). A wake that
    /// moved no `Snapshot.generation` can still bring one.
    #[must_use]
    pub fn has_pending_intents(&self) -> bool {
        !self.intents.lock().is_empty()
    }

    /// Drains and returns all pending commands (in arrival order).
    ///
    /// The front-end calls this on each wake to consume any user-triggered
    /// `wolf_command` commands (`:Wolf<Pascal>` Ex-commands / `require('wolf')`
    /// Lua calls) the redraw handler has pushed since the last drain, mapping each
    /// to a native action. Returns an empty `Vec` if none are pending — which,
    /// unlike layout intents, is always the case right after attach (commands are
    /// user-triggered only; there is no emit-on-attach).
    #[must_use]
    pub fn drain_commands(&self) -> Vec<Command> {
        let mut queue = self.commands.lock();
        queue.drain(..).collect()
    }

    /// Takes the session end a `wolf_end_session` notification asked for: `Some(force)`, forced
    /// when any request since the last take was, else `None`. A session server takes it on each
    /// wake (`specs/sessions.md#ending-from-neovim`).
    pub(crate) fn take_end_request(&self) -> Option<bool> {
        self.end_request.lock().take()
    }

    /// Focuses a specific Neovim window (e.g. click-to-focus, or after resolving a
    /// [`LayoutIntent::FocusDir`] into a concrete neighbour window).
    ///
    /// Enqueued on the same ordered input channel as keystrokes so it never races
    /// ahead of or behind pending input; applied via `nvim_set_current_win`.
    pub fn focus_win(&self, win: i64) {
        self.send_input(InputEvent::FocusWin { win });
    }

    /// Applies a saved cursor and top line to window `win` (fire-and-forget via
    /// [`InputEvent::SetWindowCursor`]), clamped as the layout rebuild clamps them.
    ///
    /// The rebuild applies a saved view at Neovim's own window size. A front-end that resizes
    /// the window's grid afterwards has it re-scrolled by Neovim (`splitkeep=cursor`), so it
    /// calls this once the grid has settled to apply the saved view again. Window `win` need
    /// not be current, and the current window is left alone; an invalid `win` does nothing.
    /// Enqueued on the ordered input channel, so it lands behind every resize and key queued
    /// before it.
    pub fn set_window_cursor(&self, win: i64, view: WindowCursor) {
        self.send_input(InputEvent::SetWindowCursor { win, view });
    }

    /// Scrolls window `win` so that screen row `row` of its document, 0-based and counted as
    /// [`Snapshot::scroll_rows`](crate::Snapshot::scroll_rows) counts it, is its first visible
    /// row, as a scrollbar's drag or click asks (fire-and-forget via
    /// [`InputEvent::ScrollToRow`]).
    ///
    /// Neovim scrolls by its own `<C-e>` or `<C-y>`, so the cursor moves only as a scroll moves
    /// it, and a row past the window's last screen, its document's rows less its height, scrolls
    /// to that screen. Window `win` need not be current; an invalid or floating one does nothing.
    /// It dismisses a showing toast as a [`Scroll`](InputEvent::Scroll) does. Enqueued on the
    /// ordered input channel behind the input queued before it, and dropped as typing is across
    /// a restart.
    pub fn scroll_to_row(&self, win: i64, row: u64) {
        self.send_input(InputEvent::ScrollToRow { win, row });
    }

    /// Forwards the OS window/app focus state to the captive Neovim UI via
    /// `nvim_ui_set_focus`, so `FocusGained` / `FocusLost` fire in the running app.
    ///
    /// This is the focus trigger of every front-end: it reports focus GAINED
    /// (`true`) when the tab this core serves gains focus, the app becoming active
    /// included, and focus LOST (`false`) when it loses it. `FocusGained` drives the
    /// init.lua `WolfAutoRead` augroup's `:checktime`, reloading an unmodified
    /// buffer that another tab's Neovim or an external tool changed on disk. nvim
    /// fires the autocmd on every call, with no de-duplication, so a front-end sends
    /// each edge once. Enqueued on the same ordered input channel as keystrokes so
    /// it never races pending input; applied via `nvim_ui_set_focus`.
    pub fn set_ui_focus(&self, gained: bool) {
        self.send_input(InputEvent::SetUiFocus { gained });
    }

    /// Forwards a mouse event (click / drag / release) to Neovim.
    ///
    /// Enqueued on the same ordered input channel as keystrokes so it never races
    /// ahead of or behind pending input; applied via `nvim_input_mouse` targeting
    /// [`MouseEvent::grid`] with grid-local row/col.
    pub fn send_mouse(&self, ev: MouseEvent) {
        self.send_input(InputEvent::Mouse(ev));
    }

    /// Forwards a scroll-wheel event to Neovim.
    ///
    /// Enqueued on the same ordered input channel as keystrokes so it never races
    /// ahead of or behind pending input; applied via `nvim_input_mouse("wheel", …)`
    /// targeting [`ScrollEvent::grid`] with grid-local row/col.
    pub fn send_scroll(&self, ev: ScrollEvent) {
        self.send_input(InputEvent::Scroll(ev));
    }

    /// Returns the most-recently-opened files (newest first), pruning any whose
    /// backing file no longer exists. See [`MruStore::recent`].
    ///
    /// The rows are filtered to nvim's LIVE cwd (the tracked cell, falling back to
    /// the configured `cwd` until nvim first reports) as the `directory` scope, so
    /// the entries' `display` strings relativize against the same directory the
    /// picker is rooted at. A disabled/unreadable store yields an empty result.
    #[must_use]
    pub fn mru_recent(&self) -> Vec<FileEntry> {
        let cwd = self
            .tracked_cwd
            .read()
            .clone()
            .unwrap_or_else(|| self.cwd.clone());
        self.mru.recent(&cwd)
    }

    /// Returns the global recent directories (newest first), capped at
    /// [`crate::RECENT_DIRS_LIMIT`]. See [`RecentDirs::recent`].
    ///
    /// These are the directories the captive Neovim has changed into with a typed
    /// `:cd`, recorded from the `wolf_cwd` notification, and the directories a
    /// front-end opened a folder on, recorded through
    /// [`record_recent_dir`](Self::record_recent_dir), all in the always-on
    /// `folder_mru` table of `<state_dir>/wolf.sqlite`. Returns an empty `Vec` when
    /// the store is disabled or unreadable.
    ///
    /// An entry that is not an existing directory at read time is omitted, but its
    /// row is never pruned from the store, so a folder that comes back (a remounted
    /// volume, a recreated directory) reappears in its old place. The cap applies
    /// before the filter. Each entry is stat'ed on the calling thread.
    #[must_use]
    pub fn recent_dirs(&self) -> Vec<PathBuf> {
        recent_dirs_in(&self.recent_dirs)
    }

    /// Records `dir` at the top of the global recent directories, canonicalized
    /// as the redraw handler's decode canonicalizes a `wolf_cwd` directory, falling back to
    /// the path as given.
    ///
    /// A front-end calls it when Open Folder lands a tab on `dir`
    /// (`specs/application-state.md` §6). That tab's Neovim starts in `dir`, and
    /// the launch directory's `wolf_cwd` emit is never recorded, so without this
    /// call an opened folder would never reach the list. Fire-and-forget, as
    /// [`RecentDirs::record`] is.
    pub fn record_recent_dir(&self, dir: &Path) {
        record_recent_dir_in(&self.recent_dirs, dir);
    }

    /// Returns a clone of the global command-palette MRU handle
    /// (the `command_mru` table of `<state_dir>/wolf.sqlite`, or a disabled no-op store).
    ///
    /// The clone is cheap (`Arc`-backed). The palette front-end reads
    /// [`CommandMru::recent`] to float recently-used commands to the top and calls
    /// [`CommandMru::record`] on activation. Nothing else records into this store.
    #[must_use]
    pub fn command_mru(&self) -> CommandMru {
        self.command_mru.clone()
    }

    /// The captive Neovim's LIVE working directory, or `None` until nvim first
    /// reports it.
    ///
    /// A cheap, synchronous main-thread read of the SAME `tracked_cwd` cell
    /// [`mru_recent`](Self::mru_recent) reads (a clone-out of the `RwLock` guard,
    /// no `getcwd()` RPC). The value is ALREADY canonicalized (the redraw handler's
    /// decode canonicalizes it before storing), so callers get a clean
    /// canonical path with no further work. Tracks `:cd`/`:lcd`/`:tcd` via the
    /// `wolf_cwd`/`DirChanged` notification; `None` until nvim first reports.
    #[must_use]
    pub fn live_cwd(&self) -> Option<PathBuf> {
        self.tracked_cwd.read().clone()
    }

    /// Computes the per-pane statusbar strings for the window drawing into `grid`.
    ///
    /// A terminal pane, whose window shows a session's placeholder, reports the terminal's
    /// name with empty paths, read from the terminals rather than a buffer name.
    ///
    /// Otherwise it joins `grid` → [`WinInfo::win`](crate::render::WinInfo) → the
    /// per-window buffer path in [`Snapshot::buffers`](crate::render::Snapshot::buffers), then
    /// formats it via the pure [`crate::pane_status()`] over the live cwd
    /// ([`live_cwd`](Self::live_cwd)) and the user's home directory. A window with
    /// no matching entry (an unnamed buffer, or a grid with no window) yields an
    /// empty buffer path, which the pure function maps to
    /// [`NO_NAME`](crate::pane_status::NO_NAME) with an empty display path.
    ///
    /// The snapshot read guard is DROPPED before reading `live_cwd` (which takes
    /// its own lock), mirroring [`mru_recent`](Self::mru_recent). The cwd is
    /// already canonical; the home directory is canonicalized here (falling back to
    /// the raw path) so `strip_prefix` lines up with the canonical buffer path.
    #[must_use]
    pub fn pane_status(&self, grid: u64) -> PaneStatus {
        // The read guard drops before `live_cwd()` takes its own lock.
        let (buf, terminal) = pane_buffer(&self.read_snapshot(), grid);
        if let Some(id) = terminal {
            return terminal_pane_status(self.terminals.name(id));
        }
        file_pane_status(&buf, self.live_cwd().as_deref())
    }

    /// Formats `abs_path` into the cwd/home-relative display path shown on a
    /// pane's secondary statusbar line, reusing the pure
    /// [`crate::pane_status::pane_status`] over the live cwd
    /// ([`live_cwd`](Self::live_cwd)) and the user's home directory. This is the
    /// display path only (the [`PaneStatus::display_path`](crate::pane_status::PaneStatus)
    /// field); the filename is derived separately by the caller. An empty
    /// `abs_path` yields an empty display path.
    #[must_use]
    pub fn display_path(&self, abs_path: &str) -> String {
        file_pane_status(abs_path, self.live_cwd().as_deref()).display_path
    }

    /// Starts a streaming file search rooted at the captive Neovim's live working
    /// directory, falling back to the configured cwd.
    ///
    /// The traversal root is resolved OUT-OF-BAND via
    /// [`resolve_search_root`](Self::resolve_search_root) — a cheap synchronous read
    /// of the tracked [`live_cwd`](Self::live_cwd), no nvim RPC — so it follows
    /// wherever Neovim currently is (`:cd`/`:lcd`/`:tcd`) and never blocks on a
    /// wedged nvim. Only before nvim first reports its cwd does it fall back to the
    /// configured `self.cwd`.
    ///
    /// The MRU cache is seeded SYNCHRONOUSLY before returning (so the very first
    /// [`FileSearch::read`] already shows recent files), then the async traversal
    /// is spawned on the core's tokio runtime; it publishes what it has found
    /// every [`files::SearchBounds::flush`] and once more when `complete`, each
    /// publish carrying the tree index ([`files::FileSearchState::tree`]),
    /// bumping `version` and calling `wake`. Dropping (or
    /// [`FileSearch::cancel`]-ing) the returned handle stops the traversal.
    ///
    /// The MRU seed FOLLOWS Neovim's live cwd: it is the global store's rows scoped
    /// to the resolved search root (`self.mru.recent(&root)` — the SAME resolved
    /// search root the traversal uses as the `directory` filter), so the seed's
    /// `display` strings relativize against exactly the directory being listed
    /// (root-relative, never absolute, and never relative to a stale configured
    /// cwd). When nvim is `:cd`'d into a different project, the seed comes from that
    /// directory's rows — per-project MRU isolation. A disabled/unreadable store
    /// yields an empty seed.
    ///
    /// What the traversal lists is `specs/project-files.md`'s. In a git working
    /// tree it takes the git rule, which has no cap. Outside one the walk is
    /// BOUNDED so it cannot run away on a large root (e.g. a
    /// fallback walk of the whole `$HOME` tree): [`files::SearchBounds`] caps the
    /// number of streamed entries, imposes a wall-clock budget, limits the walk
    /// depth, and prunes pathological home subtrees (`~/Library`, `~/.Trash`,
    /// `~/.cache`) outright. The three caps are tunable via `WOLF_SEARCH_MAX_ENTRIES`,
    /// `WOLF_SEARCH_BUDGET_MS`, and `WOLF_SEARCH_MAX_DEPTH` (defaults 50_000 / 5s /
    /// 64), read SYNCHRONOUSLY here on the calling thread — once per search. So is
    /// the publish interval, `WOLF_SEARCH_FLUSH_MS` (default
    /// `files::TRAVERSAL_FLUSH_DEFAULT`).
    ///
    /// The session's root is watched for external changes while the session
    /// lives, unless `WOLF_FS_WATCH=0`, which is read on the calling thread
    /// beside the caps. Off, a file created, renamed or deleted outside nvim
    /// reaches the session only through an nvim trigger.
    ///
    /// A watched session's listing first waits for that watch to go live, for at
    /// most `files::FS_WATCH_WAIT_DEFAULT`, which `WOLF_FS_WATCH_WAIT_MS`
    /// overrides when the core starts. A listing that starts first is listed again
    /// once the watch is live, unless it is a truncated walk or, off macOS, a git
    /// listing, which the repository-state poll covers: there a change made in
    /// between that leaves the repository's state alone waits for the next event
    /// that lists the session again.
    #[must_use]
    pub fn start_file_search(&self, wake: WakeFn) -> FileSearch {
        let root = self.resolve_search_root();
        start_file_search_in(
            root,
            &self.mru,
            &self.search_registry,
            self.runtime.handle(),
            wake,
        )
    }

    /// Hands `event` to the file-search registry's watcher as its backend's own: when it names a
    /// path under a watched root, it is judged and forwarded as a delivered event is.
    ///
    /// It is for the tests alone, and a front-end never calls it. Under `WOLF_FS_WATCH_FED=1`,
    /// read when the core starts, it is the watcher's only source, which the macOS tests use
    /// because FSEvents' delivery is not deterministic.
    pub fn feed_fs_event(&self, event: notify::Event) {
        self.search_registry.feed(event);
    }

    /// Starts a streaming, ripgrep-backed CONTENT search under the current search
    /// root, returning a live [`SearchSession`].
    ///
    /// The search root is resolved OUT-OF-BAND via
    /// [`resolve_search_root`](Self::resolve_search_root) (the tracked
    /// [`live_cwd`](Self::live_cwd), no nvim RPC), so it follows `:cd`/`:lcd`/`:tcd`
    /// and never blocks on a wedged nvim — exactly like the file picker.
    ///
    /// The pinned `rg` binary is located via `WOLF_RG_BIN` (set by the front-end
    /// from the bundled binary; the Nix devShell exports the Nixpkgs `ripgrep`).
    /// When it is unset/empty the search degrades GRACEFULLY to an
    /// immediately-complete session carrying an `error` (no results), rather than
    /// panicking. Otherwise the search runs on the core's tokio runtime; it streams
    /// matches into the shared state, bumping `version` and calling `wake` after
    /// each file's matches and once more when `complete`. Dropping (or
    /// [`SearchSession::cancel`]-ing) the returned handle kills the rg subprocess,
    /// as the [`crate::search`] module docs say.
    ///
    /// In a git working tree the search lists the project as a file search does,
    /// and runs `rg` over the listed files in batches
    /// (`specs/project-files.md#6-content-search`). `WOLF_RG_BATCH_BYTES` overrides
    /// the batch budget, and is read on the calling thread with the file search's
    /// `WOLF_SEARCH_*` caps, which bound that listing's fallback walk.
    #[must_use]
    pub fn start_search(&self, opts: SearchOptions, wake: WakeFn) -> SearchSession {
        start_search_in(
            || self.resolve_search_root(),
            opts,
            self.runtime.handle(),
            wake,
        )
    }

    /// Requests a grid resize. The authoritative size arrives via `grid_resize`.
    /// Enqueued on the same ordered channel as input so it never races ahead of
    /// or behind pending keystrokes.
    pub fn resize(&self, cols: u16, rows: u16) {
        self.send_input(InputEvent::Resize { cols, rows });
    }

    /// Requests a per-grid resize of a single window `grid` (in cells). The
    /// authoritative size arrives via `grid_resize`. Enqueued on the same ordered
    /// channel as input so it never races ahead of or behind pending keystrokes.
    ///
    /// The window's [`Snapshot::scroll_rows`](crate::Snapshot::scroll_rows) entry is counted
    /// again at the new size, on the same debounce as a count after an edit.
    pub fn resize_grid(&self, grid: u64, cols: u16, rows: u16) {
        self.send_input(InputEvent::ResizeGrid { grid, cols, rows });
    }

    /// Starts a terminal session running `command` (the user's shell for `None`) and shows
    /// it in `target`, returning its id, or `None` when the pty or the program cannot be
    /// started or the placeholder cannot be bound (the session is then hung up).
    ///
    /// The session starts in the tab's cwd, falling back to the live and then the
    /// configured cwd. Blocks on Neovim through
    /// [`block_on_rpc`](Self::block_on_rpc), reaching it at once, ahead of queued input
    /// (notes/wolf-core/threading.md#threading-and-locking); when it returns, the binding is in
    /// [`Snapshot::win_buffers`](crate::render::Snapshot::win_buffers) and the session's
    /// first frame is published.
    #[must_use]
    pub fn open_terminal(
        &self,
        target: TerminalTarget,
        command: Option<TerminalCommand>,
    ) -> Option<TerminalId> {
        let open = terminal::spawn_and_bind(
            self.terminals.clone(),
            self.nvim.borrow().handle(),
            command,
            None,
            target,
            None,
        );
        match self.block_on_rpc("open_terminal", open) {
            Ok(id) => id,
            Err(e) => {
                tracing::warn!("open_terminal could not show its terminal: {e}");
                None
            }
        }
    }

    /// Shows running session `id` in `target`, reusing its placeholder buffer when this
    /// Neovim has one, and moving it from any other window that shows it. Returns whether it
    /// was bound; `false` for an id with no running session. Blocks as
    /// [`open_terminal`](Self::open_terminal) does, reaching Neovim at once, ahead of queued
    /// input (notes/wolf-core/threading.md#threading-and-locking);
    /// [`queue_bind_terminal`](Self::queue_bind_terminal) is the ordered form.
    #[must_use]
    pub fn bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool {
        if !self.terminals.is_live(id) {
            return false;
        }
        let handle = self.nvim.borrow().handle();
        match self.block_on_rpc("terminal_bind", terminal::bind(handle, id, target)) {
            Ok(bound) => bound,
            Err(e) => {
                tracing::warn!("binding terminal {} failed: {e}", id.0);
                false
            }
        }
    }

    /// Queues a [`bind_terminal`](Self::bind_terminal) of running session `id` into `target`
    /// on the input channel, so it lands behind every input queued before it and never
    /// blocks. Returns `false`, queueing nothing, for an id with no running session.
    ///
    /// Core's pane model rebinds sessions this way after a [`restart_nvim`](Self::restart_nvim)
    /// (specs/pane-model.md#after-a-neovim-restart): a blocking bind would reach Neovim ahead
    /// of the reopened files queued before it, and the next `:edit` would replace the new
    /// placeholder, hiding the terminal again.
    /// [`show_terminal`](Self::show_terminal) is this call into the current window.
    #[must_use]
    pub fn queue_bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool {
        if !self.terminals.is_live(id) {
            return false;
        }
        self.send_input(InputEvent::BindTerminal { id, target });
        true
    }

    /// Shows running terminal `id` in the active pane, as Show Terminal does: a
    /// [`queue_bind_terminal`](Self::queue_bind_terminal) into Neovim's current window, which is
    /// the active pane behind every queued `FocusWin`, so with the drawer active it fills the
    /// drawer. A window that showed it falls back to its alternate buffer, or the drawer closes.
    /// Returns `false`, queueing nothing, for an id with no running terminal.
    #[must_use]
    pub fn show_terminal(&self, id: TerminalId) -> bool {
        self.queue_bind_terminal(id, TerminalTarget::Window(0))
    }

    /// New Terminal: opens a new terminal of the user's shell in Neovim's current window, the
    /// drawer included, as a typed `:terminal` does there (fire-and-forget via
    /// [`InputEvent::NewTerminal`]).
    ///
    /// Neovim's current window is the active pane behind every queued `FocusWin`. Core starts
    /// the terminal in the tab's cwd and binds it there once `init.lua`'s
    /// `wolf_terminal_open` notification arrives, so nothing here waits on the fork.
    pub fn new_terminal(&self) {
        self.send_input(InputEvent::NewTerminal);
    }

    /// Every running terminal, ascending by id, with its program, its name, its shell's
    /// directory as [`terminal_cwd`](Self::terminal_cwd) reads it, whether a program other than
    /// the shell holds its foreground, and the window showing it. Brief locks and one
    /// `tcgetpgrp` per terminal, no RPC.
    #[must_use]
    pub fn terminal_list(&self) -> Vec<TerminalInfo> {
        self.terminals.list()
    }

    /// Rename Terminal's call: names running terminal `id` `name`, trimmed of leading and
    /// trailing whitespace, or gives it back its default name when that leaves nothing. Another
    /// terminal may hold the same name. The tab is saved with the name. Returns `false`,
    /// renaming nothing, for an id with no running terminal. Brief locks, no RPC.
    #[must_use]
    pub fn rename_terminal(&self, id: TerminalId, name: &str) -> bool {
        if !self.terminals.rename(id, name) {
            return false;
        }
        self.save_tab();
        (self.wake)();
        true
    }

    /// Each running terminal's name, ascending by id, for the session state. Brief locks, no
    /// syscall and no RPC.
    pub(crate) fn terminal_names(&self) -> Vec<(TerminalId, String)> {
        self.terminals.names()
    }

    /// The program each running terminal runs in its foreground other than its shell, ascending
    /// by id: the name its foreground process group's leader was executed by, else the
    /// terminal's own program when that cannot be read. A session server answers it as
    /// `programs` (`specs/sessions.md#the-frozen-messages`). Brief locks, one `tcgetpgrp` per
    /// terminal and a read of each running one's leader; no RPC.
    #[must_use]
    pub(crate) fn running_programs(&self) -> Vec<String> {
        self.terminals.running_programs()
    }

    /// Gives the ID of the session this core runs in to the terminal sessions it starts after
    /// the call, panes and drawer alike, as `WOLF_SESSION_ID`; a session already running keeps
    /// the environment it started with. The ID survives [`restart_nvim`](Self::restart_nvim),
    /// which keeps the sessions' registry. Until the first call, sessions start with
    /// `WOLF_SESSION_ID` removed.
    pub fn set_session_id(&self, id: SessionId) {
        self.terminals.set_session_id(id);
    }

    /// The ID this core's terminals carry as `WOLF_SESSION_ID`: the last
    /// [`set_session_id`](Self::set_session_id), `None` before the first.
    #[must_use]
    pub fn session_id(&self) -> Option<SessionId> {
        self.terminals.session_id()
    }

    /// The directory session `id`'s shell is in, which a front-end persists as a terminal
    /// leaf's `path`: the directory of its last local `OSC 7` report once the session's reader
    /// has found that directory to exist, else the operating system's view of the shell's cwd,
    /// unchecked. `None` for an unknown session or an unreadable cwd. No RPC, and no path is
    /// checked on the calling thread.
    #[must_use]
    pub fn terminal_cwd(&self, id: TerminalId) -> Option<PathBuf> {
        self.terminals.shell_cwd(id)
    }

    /// Session `id`'s latest published frame, or `None` for an id no session has. A
    /// cheap read: no RPC and no wait on the session.
    #[must_use]
    pub fn terminal_frame(&self, id: TerminalId) -> Option<Arc<TerminalFrame>> {
        self.terminals.frame(id)
    }

    /// Sends a key press to session `id` through the `<C-w>` prefix router: `<C-w>` then
    /// `s`, `v`, `c`, `q`, `h`, `j`, `k`, `l` or an arrow splits, closes or moves focus
    /// from the session's pane, and any other key follows a `^W`. A `meta` chord is
    /// dropped. Never waits on Neovim.
    pub fn terminal_key(&self, id: TerminalId, key: crate::input::KeyEvent) {
        self.terminals.key(id, key);
    }

    /// Sends text to session `id` as typed, such as an input method's commit. Exactly one
    /// printable ASCII character (`' '..='~'`) goes through the `<C-w>` prefix router as a key
    /// with no modifier, as [`terminal_key`](Self::terminal_key) would send it; anything else,
    /// control characters included, goes as it is.
    pub fn terminal_text(&self, id: TerminalId, text: &str) {
        self.terminals.text(id, text);
    }

    /// Pastes text into session `id`, bracketed when its program set mode 2004, with no
    /// safety prompt.
    pub fn terminal_paste(&self, id: TerminalId, text: &str) {
        self.terminals.paste(id, text);
    }

    /// A mouse event over session `id`'s pane: reported to a program that tracks the mouse,
    /// unless Shift is held; otherwise a left drag selects and a press clears it.
    pub fn terminal_mouse(&self, id: TerminalId, event: TerminalMouseEvent) {
        self.terminals.mouse(id, event, (0, 0));
    }

    /// [`terminal_mouse`](Self::terminal_mouse) of a position at cells of `cell_px` pixels,
    /// which the session reads at its own cell size; a zero size reads that axis as it is.
    pub(crate) fn terminal_mouse_scaled(
        &self,
        id: TerminalId,
        event: TerminalMouseEvent,
        cell_px: (u32, u32),
    ) {
        self.terminals.mouse(id, event, cell_px);
    }

    /// A wheel scroll over session `id`'s pane: reported to a tracking program, arrow keys on
    /// the alternate screen with mode 1007, else a scroll through the scrollback that the
    /// next key, text or paste snaps back.
    pub fn terminal_scroll(&self, id: TerminalId, event: TerminalScrollEvent) {
        self.terminals.scroll(id, event, (0, 0));
    }

    /// [`terminal_scroll`](Self::terminal_scroll) of a position at cells of `cell_px` pixels,
    /// which the session reads at its own cell size; a zero size reads that axis as it is.
    pub(crate) fn terminal_scroll_scaled(
        &self,
        id: TerminalId,
        event: TerminalScrollEvent,
        cell_px: (u32, u32),
    ) {
        self.terminals.scroll(id, event, cell_px);
    }

    /// Scrolls session `id`'s viewport so that row `offset` of its scrollback, as its frame's
    /// [`TerminalScrollbar`](crate::TerminalScrollbar) counts rows, is its first, as
    /// a scrollbar's drag or click asks. An offset past the bottom shows the bottom, and the
    /// next key, text or paste snaps the viewport back as after a wheel scroll. It dismisses a
    /// showing toast as a wheel scroll does. No RPC; an unknown id is ignored.
    pub fn terminal_scroll_to(&self, id: TerminalId, offset: u64) {
        self.terminals.scroll_to(id, offset);
    }

    /// Reports session `id`'s pane gaining or losing focus, or the window's activation. A
    /// program that set mode 1004 gets a focus report; a loss also rescans the file tree.
    pub fn terminal_focus(&self, id: TerminalId, gained: bool) {
        self.terminals.focus(id, gained);
    }

    /// Marks session `id` shown or not, by whether a pane on screen displays it
    /// (`specs/terminal-panes.md#the-render-contract`). A session that is not shown feeds its
    /// emulator and answers its program, but builds no frame and fires no wake until it is
    /// shown again, which publishes a frame at once, or exits. Sessions start shown; an unknown
    /// id is ignored.
    pub fn set_terminal_shown(&self, id: TerminalId, shown: bool) {
        self.terminals.set_shown(id, shown);
    }

    /// Sizes session `id` from its pane's content area: `cols` by `rows` cells of
    /// `cell_w_px` by `cell_h_px` pixels. A zero size is ignored and a zero cell size keeps
    /// the previous one. A size its grid and pty already have, at the cell size it already
    /// has, changes nothing, so no frame is published and the shell gets no `SIGWINCH`: a
    /// front-end may resend a size freely.
    pub fn resize_terminal(
        &self,
        id: TerminalId,
        cols: u16,
        rows: u16,
        cell_w_px: u32,
        cell_h_px: u32,
    ) {
        self.terminals
            .resize(id, (cols, rows), (cell_w_px, cell_h_px));
    }

    /// Kill Terminal's call: hangs terminal `id` up, shown or hidden, after which its exit
    /// closes its pane and deletes its placeholder; forgets an exited one.
    pub fn close_terminal(&self, id: TerminalId) {
        self.terminals.close(id);
    }

    /// The running sessions, ascending.
    #[must_use]
    pub fn live_terminals(&self) -> Vec<TerminalId> {
        self.terminals.live()
    }

    /// The text of session `id`'s selection, for Copy; `None` when nothing is selected.
    #[must_use]
    pub fn terminal_selection_text(&self, id: TerminalId) -> Option<String> {
        self.terminals.selection_text(id)
    }

    /// Shuts down the terminal sessions and the captive Neovim, and tears down the runtime.
    ///
    /// Neovim quits with `qa!`, which discards every unsaved buffer and deletes its swap file, so
    /// this is for a close whose check passed or that the user forced; a close Neovim did not
    /// check takes [`kill`](Self::kill), which leaves the swap files.
    ///
    /// Every wait handed to [`wait_on`](Self::wait_on) that is still held ends with `1` first.
    /// Every session is hung up first, and this returns only once every shell is reaped,
    /// within one [`TERMINAL_HANGUP_GRACE`](crate::TERMINAL_HANGUP_GRACE) for all of them.
    /// Reaps the Neovim child even when it is WEDGED (the `shutdown` reap force-kills after
    /// a bounded `child.wait()`) or already dead (a crashed core still returns
    /// `Ok`).
    ///
    /// A store attached with [`save_tab_to`](Self::save_tab_to) forgets the tab, once the
    /// windows its front-end submits no longer name it.
    pub fn shutdown(self) -> Result<(), CoreError> {
        let WolfCore {
            runtime,
            nvim,
            terminals,
            waits,
            saved,
            ..
        } = self;
        saved.into_inner().forget();
        waits.end_all();
        terminals.shutdown();
        let nvim = nvim.into_inner();
        runtime.block_on(async move { nvim.shutdown().await })?;
        Ok(())
    }

    /// Shuts down as [`shutdown`](Self::shutdown) does, every wait ended with `1` and every
    /// session hung up, but force-kills Neovim, as
    /// [`NvimProcess::kill_in_place`](crate::nvim::NvimProcess::kill_in_place) does, rather than
    /// sending `qa!`, so the swap files of its unsaved buffers survive.
    ///
    /// It is for a close the tab's Neovim did not check: one that is not alive, or gave no
    /// answer. A Neovim that was only busy would obey a `qa!` once free. An attached store
    /// forgets the tab as on `shutdown`.
    pub fn kill(self) {
        let WolfCore {
            runtime,
            nvim,
            terminals,
            waits,
            saved,
            ..
        } = self;
        saved.into_inner().forget();
        waits.end_all();
        terminals.shutdown();
        let mut nvim = nvim.into_inner();
        runtime.block_on(nvim.kill_in_place());
    }

    /// The captive nvim's current [`Liveness`] — a cheap, lock-free atomic read
    /// (NOT an RPC).
    ///
    /// `Alive` normally; `NotResponding` after a synchronous RPC, or an input-pump
    /// call while no Neovim prompt is showing, outlasted the timeout budget (a
    /// stall — self-clears to `Alive` once nvim answers one); `Dead` after the supervisor observed an unexpected process death
    /// (terminal until [`restart_nvim`](Self::restart_nvim)).
    #[must_use]
    pub fn liveness(&self) -> Liveness {
        liveness::get(&self.liveness)
    }

    /// Whether a close request may ask Neovim: only one that is [`Liveness::Alive`], since asking
    /// a wedged or dead one costs the RPC timeout for an answer it cannot give. Logs `what` when
    /// it may not.
    fn may_ask(&self, what: &'static str) -> bool {
        let liveness = self.liveness();
        if liveness != Liveness::Alive {
            tracing::warn!("{what}: Neovim is {liveness:?}, so it is not asked");
        }
        liveness == Liveness::Alive
    }

    /// The tab's Tier-1 open-file mirror, or `None` until Neovim has reported it.
    ///
    /// A cheap, lock-free SNAPSHOT READ with NO nvim RPC, which a dead core still
    /// answers. [`Snapshot::open_files`] is maintained out-of-band by the
    /// `wolf_open_files` notification. [`restart_nvim`](Self::restart_nvim) reads it before
    /// the respawn, and reopens the files after it.
    #[must_use]
    pub fn open_files(&self) -> Option<TabFiles> {
        self.read_snapshot().open_files.clone()
    }

    /// Whether core restarts this tab's Neovim by itself, by [`RestartBudget::decide`]: `false`
    /// unless [`liveness`](Self::liveness) is `Dead`, and one answer per death. A front-end asks
    /// before it schedules an automatic restart, and never before the user's.
    #[must_use]
    pub fn may_auto_restart(&self) -> bool {
        let liveness = liveness::get(&self.liveness);
        self.restart_budget.lock().decide(liveness, Instant::now())
    }

    /// Restarts the captive Neovim IN PLACE after a crash or stall: force-kills the
    /// old process, respawns a fresh nvim in the same cwd, re-runs the full setup
    /// chain, swaps the new process + handle in, and reopens the open files, active last,
    /// in the directory Neovim had moved to.
    ///
    /// Returns whether an ACTUAL respawn happened:
    /// - `Ok(true)` — the old process was killed, a fresh nvim was spawned, the
    ///   full setup chain succeeded, and the new process + handle were swapped in.
    ///   Post-`Ok(true)` contract: [`liveness`](Self::liveness) is `Alive`
    ///   and [`list_buffers`](Self::list_buffers) holds the reopened files once their `Open`s
    ///   apply. The render snapshot starts over as at [`start`](Self::start), so
    ///   none of the dead nvim's windows, grids or command line is left: a fresh
    ///   nvim numbers its windows from 1000 again. It carries `seq`, which never goes
    ///   back, and [`Snapshot::open_files`] and [`Snapshot::tab_cwd`], which the fresh
    ///   nvim replaces during setup.
    ///   The layout intents and the navigation history are emptied. A caller that
    ///   holds a [`read_snapshot`](Self::read_snapshot) guard across this call gets
    ///   the reset at the next write instead. The [`open_files`](Self::open_files) and
    ///   [`live_cwd`](Self::live_cwd) read before the kill are put back as input queued to the
    ///   fresh nvim: an [`InputEvent::Chdir`] when the directory differs from the launch one,
    ///   then an [`InputEvent::Open`] per file, the active one last so it is current, ahead of
    ///   any rebind. Every wait handed to
    ///   [`wait_on`](Self::wait_on) has ended with `1`, since the dead nvim's buffers are gone.
    ///   Typing [`send_input`](Self::send_input) enqueued before the swap is dropped
    ///   rather than delivered to the fresh nvim, so a half-typed Ex command cannot
    ///   arrive as normal-mode keys, and a [`SaveBufferAs`](InputEvent::SaveBufferAs)
    ///   enqueued then writes nothing, since its buffer number may name another buffer;
    ///   other state input (resize, focus, ...) still applies.
    /// - `Ok(false)` — a NO-OP: either the current liveness is already `Alive` (a
    ///   redundant restart must NOT disturb a live nvim) or a restart is already in
    ///   flight (the `restarting` CAS was set). The process is left untouched.
    /// - `Err(_)` — the respawn or setup chain FAILED, or did not finish within
    ///   [`NvimConfig::start_timeout`] ([`NvimError::StartTimeout`]); the half-built
    ///   Neovim is killed before the error returns. Liveness is marked `Dead`
    ///   (never left stale-`Alive`) so the front-end keeps its crash overlay, the
    ///   `restarting` guard is released, and the error is returned.
    ///
    /// Every call that is not the `Ok(false)` no-op counts toward
    /// [`may_auto_restart`](Self::may_auto_restart)'s limit, a failed one included.
    pub fn restart_nvim(&self) -> Result<bool, CoreError> {
        // Reentrancy guard: only one restart proceeds at a time. A concurrent
        // request is a no-op (`Ok(false)`), NOT an actual restart.
        if self
            .restarting
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(false);
        }
        // Ensure the guard is cleared on every exit path.
        let result = self.restart_nvim_inner();
        self.restarting.store(false, Ordering::SeqCst);
        result
    }

    /// The body of [`restart_nvim`](Self::restart_nvim), run under the `restarting`
    /// guard. Returns `Ok(true)` on an actual respawn, `Ok(false)` on the Alive
    /// no-op, `Err` on a respawn/setup failure (with liveness marked `Dead`).
    fn restart_nvim_inner(&self) -> Result<bool, CoreError> {
        // Restarting a healthy core is a no-op that keeps its buffers; recovery only ever restarts
        // a Dead or NotResponding core.
        if liveness::get(&self.liveness) == Liveness::Alive {
            return Ok(false);
        }
        // Counted before the respawn, so a respawn that keeps failing meets the limit too.
        self.restart_budget.lock().record(Instant::now());
        // Read before the reset below, which hands the mirror to the fresh nvim to replace.
        let moved_to = self.live_cwd();
        let reopen = self
            .open_files()
            .map(|files| reopen_order(&files.files, files.active.as_deref()))
            .unwrap_or_default();

        // `shutting_down` is set first so the old supervisor does not re-fire Dead. The `RefMut`
        // stays in this sync frame, never across an `.await` (`clippy::await_holding_refcell_ref`).
        {
            let mut old = self.nvim.borrow_mut();
            self.runtime.block_on(old.kill_in_place());
        }

        // A fresh nvim numbers its windows from 1000 again, so nothing keyed by the dead one's
        // handles may survive; the kill above waited for its last notification.
        self.snapshot.reset_for_respawn();
        self.intents.lock().clear();
        *self.nav_history.lock() = crate::nav_history::NavHistory::default();
        self.waits.end_all();

        // Leave the terminal Dead state for the restart (Dead -> Alive), waking the
        // front-end. This is the ONLY exit from Dead (unconditional store-Alive).
        liveness::reset_alive(&self.liveness, &self.wake);

        // Reuse the config verbatim (state_root, swap_dir, cwd, initial size); the next
        // front-end resize restores the live grid size.
        let handler = self.handler.clone();
        let liveness_arc = self.liveness.clone();
        let wake = self.wake.clone();
        let spawned =
            self.runtime
                .block_on(nvim::launch(&self.nvim_cfg, handler, liveness_arc, wake));

        let new_proc = match spawned {
            Ok(proc) => proc,
            Err(e) => {
                // Undo the optimistic `reset_alive`, so the front-end keeps its crash overlay and
                // retry button.
                liveness::mark_dead(&self.liveness, &self.wake);
                return Err(CoreError::Nvim(e));
            }
        };

        // Swap in the fresh process + its handle (so the input pump picks it up), and bump the
        // generation under the same lock so the pump drops typing queued before this point.
        let new_handle = new_proc.handle();
        *self.nvim.borrow_mut() = new_proc;
        {
            let mut target = self.shared_handle.write();
            target.nvim = new_handle;
            target.generation += 1;
        }
        let launched = std::fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        if let Some(path) = moved_to.filter(|dir| *dir != launched) {
            self.send_input(InputEvent::Chdir { path });
        }
        for path in reopen {
            self.send_input(InputEvent::Open { path });
        }
        Ok(true)
    }

    /// Resolves the file-search traversal root OUT-OF-BAND: the captive Neovim's
    /// live working directory via [`live_cwd`](Self::live_cwd) (the `tracked_cwd`
    /// cell, fed by the `wolf_cwd`/`DirChanged` notification), falling back to the
    /// configured `self.cwd`.
    ///
    /// No nvim RPC is issued on this path. [`live_cwd`](Self::live_cwd) is a cheap
    /// synchronous read of the tracked-cwd cell, ALREADY canonicalized (the redraw
    /// handler's decode canonicalizes it before storing), so it is returned
    /// as-is with no further work. It follows `:cd`/`:lcd`/`:tcd`, and uses the
    /// last-known value if a directory change is still mid-flight (the notification
    /// has not landed yet). Only before nvim's first `wolf_cwd` emit — when
    /// [`live_cwd`](Self::live_cwd) is still `None` — does it fall back to
    /// canonicalizing the configured `self.cwd` (keeping the raw path if
    /// canonicalization fails). Because it never blocks on nvim, the picker is
    /// wedge-independent: it opens instantly from the last-known cwd even while a
    /// window's nvim is wedged.
    fn resolve_search_root(&self) -> PathBuf {
        if let Some(cwd) = self.live_cwd() {
            tracing::debug!(
                root = %cwd.display(),
                source = "live_cwd",
                "resolved file-search root"
            );
            return cwd;
        }
        let fallback = std::fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        tracing::debug!(
            root = %fallback.display(),
            source = "configured_cwd",
            "resolved file-search root"
        );
        fallback
    }

    /// Runs an interactive synchronous nvim RPC under the core's configured
    /// [`rpc_timeout`](Self::rpc_timeout) budget, delegating to the module-level
    /// [`timeout_block_on`].
    ///
    /// The central chokepoint, with [`block_on_queued`](Self::block_on_queued), for every
    /// interactive `block_on` on `self.nvim`:
    /// on elapse it logs a `warn!` and returns [`NvimError::Timeout`], which each
    /// call site already degrades to its documented fallback (`""`, `0`, `None`,
    /// an empty `Vec`, …) — so a wedged nvim yields a bounded stall instead of an
    /// unbounded main-thread hang. Deliberately NOT used for startup or shutdown
    /// (those have their own bounds).
    ///
    /// It first asks `nvim_get_mode`, through [`NvimProcess::waits_on_user`], because Neovim
    /// answers no ordinary request while it waits on a half-typed command, and runs one inside a
    /// prompt. When Neovim waits on the user it returns [`NvimError::WaitingOnUser`] at once and
    /// never sends `fut`. The probe and `fut` share one budget, and a probe answered past it
    /// sends nothing, so a check that timed out never runs once Neovim is free.
    ///
    /// Liveness is folded in here (a stall detector, as [`wait_turn`](Self::wait_turn) and
    /// the input pump are): a [`NvimError::Timeout`] escalates the shared liveness to
    /// `NotResponding` (via [`liveness::mark_not_responding`], `Alive ->
    /// NotResponding` only — never downgrading `Dead`); a SUCCESSFUL result, or a
    /// [`NvimError::WaitingOnUser`], whose probe Neovim answered, auto-clears a transient stall
    /// through [`liveness::clear_not_responding`], which never touches `Dead`, so a crashed
    /// core stays `Dead` until [`restart_nvim`](Self::restart_nvim).
    fn block_on_rpc<F, T>(&self, what: &'static str, fut: F) -> Result<T, NvimError>
    where
        F: std::future::Future<Output = Result<T, NvimError>> + Send + 'static,
        T: Send + 'static,
    {
        self.block_on_rpc_until(what, fut, std::time::Instant::now() + self.rpc_timeout)
    }

    /// [`block_on_rpc`](Self::block_on_rpc) with its budget ending at `deadline`, so a call that
    /// first waited for its turn spends only what is left of one budget.
    fn block_on_rpc_until<F, T>(
        &self,
        what: &'static str,
        fut: F,
        deadline: std::time::Instant,
    ) -> Result<T, NvimError>
    where
        F: std::future::Future<Output = Result<T, NvimError>> + Send + 'static,
        T: Send + 'static,
    {
        let budget = deadline.saturating_duration_since(std::time::Instant::now());
        let waits = self.nvim.borrow().waits_on_user();
        let guarded = async move {
            if waits.await? {
                return Err(NvimError::WaitingOnUser(what));
            }
            if std::time::Instant::now() >= deadline {
                return Err(NvimError::Timeout(what, budget));
            }
            fut.await
        };
        let result = timeout_block_on(&self.runtime, budget, what, guarded);
        match &result {
            Ok(_) | Err(NvimError::WaitingOnUser(_)) => {
                liveness::clear_not_responding(&self.liveness, &self.wake);
            }
            Err(NvimError::Timeout(_, _)) => {
                liveness::mark_not_responding(&self.liveness, &self.wake);
            }
            Err(_) => {}
        }
        result
    }

    /// Runs the blocking query `what`, `fut`, through [`block_on_queued`](Self::block_on_queued),
    /// and answers `fallback`, logged, on any error.
    ///
    /// Blocks briefly on the captive nvim, behind input queued before it, bounded by
    /// [`rpc_timeout`](Self::rpc_timeout) ([`RPC_TIMEOUT_DEFAULT`], `WOLF_RPC_TIMEOUT_MS`). An
    /// RPC error, a [`NvimError::Timeout`] on a wedged nvim and a Neovim waiting on the user
    /// ([`NvimError::WaitingOnUser`]) all answer `fallback`, so the caller gets a bounded stall
    /// and a neutral answer rather than a hang.
    fn query<F, T>(&self, what: &'static str, fallback: T, fut: F) -> T
    where
        F: std::future::Future<Output = Result<T, NvimError>> + Send + 'static,
        T: Send + 'static,
    {
        self.block_on_queued(what, fut).unwrap_or_else(|e| {
            tracing::warn!("{what} failed: {e}");
            fallback
        })
    }

    /// Runs `fut` as [`block_on_rpc`](Self::block_on_rpc) does, but only once the input pump has
    /// applied every input queued before the call, so the query sees what that input did.
    ///
    /// `fut` is not polled before its turn. The wait for the turn and the call share one
    /// [`rpc_timeout`](Self::rpc_timeout) budget. When the pump finds Neovim waiting on the user
    /// behind a call still ahead of the turn, this returns [`NvimError::WaitingOnUser`] at once
    /// and never sends `fut`.
    fn block_on_queued<F, T>(&self, what: &'static str, fut: F) -> Result<T, NvimError>
    where
        F: std::future::Future<Output = Result<T, NvimError>> + Send + 'static,
        T: Send + 'static,
    {
        let deadline = std::time::Instant::now() + self.rpc_timeout;
        self.wait_turn(what, deadline)?;
        self.block_on_rpc_until(what, fut, deadline)
    }

    /// Queues a turn for `what` and blocks until the input pump reaches it or `deadline` passes.
    ///
    /// A timeout marks the core [`NotResponding`](Liveness::NotResponding), as
    /// [`block_on_rpc`](Self::block_on_rpc)'s does. Its detached task keeps the receiver, so the
    /// pump's late answer lands there and sends nothing.
    fn wait_turn(&self, what: &'static str, deadline: std::time::Instant) -> Result<(), NvimError> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        if !self.enqueue(Queued::Turn(tx)) {
            return Err(NvimError::Rpc(format!(
                "nvim RPC '{what}' has no turn: core input pump is gone"
            )));
        }
        let budget = deadline.saturating_duration_since(std::time::Instant::now());
        let turn = async move {
            rx.await.map_err(|_| {
                NvimError::Rpc(format!(
                    "nvim RPC '{what}' lost its turn: core input pump is gone"
                ))
            })
        };
        match timeout_block_on(&self.runtime, budget, what, turn) {
            Ok(Turn::Go) => Ok(()),
            Ok(Turn::Waiting) => {
                liveness::clear_not_responding(&self.liveness, &self.wake);
                Err(NvimError::WaitingOnUser(what))
            }
            Err(e) => {
                if matches!(e, NvimError::Timeout(_, _)) {
                    liveness::mark_not_responding(&self.liveness, &self.wake);
                }
                Err(e)
            }
        }
    }
}

/// [`WolfCore::start_file_search`]'s search, rooted at `root`, seeded from `mru`, registered in
/// `registry` and walked on `runtime`.
pub(crate) fn start_file_search_in(
    root: PathBuf,
    mru: &MruStore,
    registry: &Arc<files::SearchRegistry>,
    runtime: &tokio::runtime::Handle,
    wake: WakeFn,
) -> FileSearch {
    let seed = mru.recent(&root);
    tracing::debug!(root = %root.display(), seed = seed.len(), "starting file search");
    let state = Arc::new(RwLock::new(FileSearchState::seeded(seed)));
    let cancel = Arc::new(AtomicBool::new(false));

    let bounds = listing_bounds();
    let watch = files::fs_watch_from_env();

    // Register before the traversal spawns so no `wolf_fs_changed` slips between walk and
    // registration; dropping the `FileSearch` sets `cancel`, which prunes the entry.
    let gate = registry.register(files::SessionEntry::new(
        state.clone(),
        cancel.clone(),
        root.clone(),
        bounds.clone(),
        wake.clone(),
        mru.clone(),
        watch,
    ));

    files::spawn_traversal(
        root,
        state.clone(),
        cancel.clone(),
        wake,
        runtime.clone(),
        bounds,
        gate,
    );

    FileSearch::from_parts(state, cancel)
}

/// The bounds of a project listing, read on the calling thread.
fn listing_bounds() -> files::SearchBounds {
    // Read the caps on the calling thread so tests setting them see them, then prune
    // pathological home subtrees such as `~/Library` from a fallback $HOME walk.
    let mut bounds = files::SearchBounds::from_env();
    if let Some(home) = canonical_home() {
        bounds.skip_dirs.insert(home.join("Library"));
        bounds.skip_dirs.insert(home.join(".Trash"));
        bounds.skip_dirs.insert(home.join(".cache"));
    }
    bounds
}

/// [`WolfCore::start_search`]'s search, under the root `root` resolves once `WOLF_RG_BIN` is
/// found, run on `runtime`.
pub(crate) fn start_search_in(
    root: impl FnOnce() -> PathBuf,
    opts: SearchOptions,
    runtime: &tokio::runtime::Handle,
    wake: WakeFn,
) -> SearchSession {
    let rg_bin = std::env::var("WOLF_RG_BIN")
        .ok()
        .filter(|v| !v.trim().is_empty());
    let Some(rg_bin) = rg_bin else {
        tracing::warn!("WOLF_RG_BIN unset; content search unavailable");
        let handles =
            search::SearchHandles::new(SearchState::errored("WOLF_RG_BIN unset".to_string()));
        wake();
        return SearchSession::from_parts(handles);
    };

    let setup = search::SearchSetup {
        rg: PathBuf::from(rg_bin),
        bounds: listing_bounds(),
        batch_bytes: search::batch_bytes_from_env(),
    };
    let root = root();
    tracing::debug!(root = %root.display(), query = %opts.query, "starting content search");
    let handles = search::SearchHandles::new(SearchState::new());

    search::spawn_search(root, opts, setup, &handles, wake, runtime.clone());

    SearchSession::from_parts(handles)
}

/// The source path of the page window `win` shows in `snap`: a preview window's source, or an
/// edit-in-place window's own buffer.
pub(crate) fn preview_source(snap: &Snapshot, win: i64) -> Option<PathBuf> {
    snap.previews
        .get(&win)
        .map(|p| p.source_path.clone())
        .or_else(|| snap.in_place.get(&win).map(|p| p.source_path.clone()))
}

/// [`WolfCore::preview_page`] around `body`, or the empty string for none.
pub(crate) fn preview_page_of(
    body: Option<&PreviewBody>,
    theme: PreviewTheme,
    root_style: &str,
) -> String {
    match body {
        Some(body) => crate::markdown::preview_page(theme, &body.body, root_style),
        None => String::new(),
    }
}

/// [`WolfCore::preview_asset`]'s image `uri` for a preview of `source`, read on the caller's
/// thread.
pub(crate) fn preview_asset_of(source: &Path, uri: &str) -> Option<PreviewAsset> {
    let root = asset_root(source)?;
    let path = asset_path_for(uri)?;
    let request = path.strip_prefix(&root).ok()?;
    let file = resolve_asset(&root, request)?;
    let mime = asset_mime(&file)?;
    let len = std::fs::metadata(&file).ok()?.len();
    if len > PREVIEW_ASSET_MAX_BYTES {
        return None;
    }
    let bytes = std::fs::read(&file).ok()?;
    Some(PreviewAsset { mime, bytes })
}

/// [`WolfCore::window_cursor`] of window `win`, read from `snap`.
pub(crate) fn window_cursor_in(snap: &Snapshot, win: i64) -> Option<WindowCursor> {
    if win <= 0 {
        return None;
    }
    let viewport = snap.windows.values().find(|info| info.win == win)?.viewport;
    Some(WindowCursor {
        cursor: crate::app_state::Cursor {
            line: u32::try_from(viewport.curline + 1).ok()?,
            col: u32::try_from(viewport.curcol).ok()?,
        },
        top_line: u32::try_from(viewport.topline + 1).ok()?,
    })
}

/// The buffer path, empty for none, and the terminal of the window drawing into `grid`, as
/// [`WolfCore::pane_status`] joins them in `snap`.
pub(crate) fn pane_buffer(snap: &Snapshot, grid: u64) -> (String, Option<TerminalId>) {
    let win = snap.windows.get(&grid).map(|w| w.win);
    let buf = win
        .and_then(|win| snap.buffers.get(&win))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let terminal = win
        .and_then(|win| snap.win_buffers.get(&win))
        .and_then(|b| b.terminal);
    (buf, terminal)
}

/// A terminal pane's status: its program's name `shell`, else
/// [`NO_NAME`](crate::pane_status::NO_NAME), and empty paths.
pub(crate) fn terminal_pane_status(shell: Option<String>) -> PaneStatus {
    PaneStatus {
        filename: shell.unwrap_or_else(|| crate::pane_status::NO_NAME.to_owned()),
        display_path: String::new(),
        abs_path: String::new(),
    }
}

/// The status of a pane showing `buf`, relative to `cwd` and the user's home directory.
pub(crate) fn file_pane_status(buf: &str, cwd: Option<&Path>) -> PaneStatus {
    crate::pane_status::pane_status(buf, cwd, canonical_home())
}

/// [`WolfCore::recent_dirs`] of `dirs`: its entries that are directories at read time.
pub(crate) fn recent_dirs_in(dirs: &RecentDirs) -> Vec<PathBuf> {
    dirs.recent().into_iter().filter(|p| p.is_dir()).collect()
}

/// [`WolfCore::record_recent_dir`] into `dirs`: `dir` canonicalized, else as given.
pub(crate) fn record_recent_dir_in(dirs: &RecentDirs, dir: &Path) {
    let canonical = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    dirs.record(&canonical);
}

/// Implements each listed [`CoreApi`] method by calling the inherent method of its name.
macro_rules! forward_to_inherent {
    ($(fn $name:ident(&self $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)?;)*) => {
        $(
            fn $name(&self $(, $arg: $ty)*) $(-> $ret)? {
                WolfCore::$name(self $(, $arg)*)
            }
        )*
    };
}

impl CoreApi for WolfCore {
    forward_to_inherent! {
        fn read_snapshot(&self) -> SnapshotReadGuard;
        fn send_input(&self, event: InputEvent);
        fn send_input_pinned(&self, generation: u64, event: InputEvent);
        fn restart_generation(&self) -> u64;
        fn wait_on(&self, path: &Path, wait: OpenWait);
        fn echo_error(&self, message: &str);
        fn copy_visual_selection(&self) -> Option<String>;
        fn paste(&self, text: String);
        fn open_at(&self, path: PathBuf, line: u64, col: u64);
        fn ignorecase(&self) -> bool;
        fn set_background(&self, dark: bool);
        fn list_buffers(&self) -> Vec<BufInfo>;
        fn preview_body(&self, source_bufnr: i64) -> Option<PreviewBody>;
        fn preview_page(&self, source_bufnr: i64, theme: PreviewTheme, root_style: &str) -> String;
        fn preview_asset(&self, win: i64, uri: &str) -> Option<PreviewAsset>;
        fn open_preview(&self) -> i64;
        fn request_close_tab(&self) -> CloseTabAnswer;
        fn request_unsaved(&self) -> UnsavedAnswer;
        fn show_unsaved(&self) -> bool;
        fn edit_source(&self) -> i64;
        fn preview_file(&self, win: i64, path: &str) -> i64;
        fn preview_buffer(&self, win: i64, bufnr: i64) -> i64;
        fn preview_in_other(&self, target_win: i64) -> i64;
        fn edit_in_other(&self, target_win: i64) -> i64;
        fn open_split_left(&self, path: &Path) -> i64;
        fn history_can_back(&self, win: i64) -> bool;
        fn history_can_forward(&self, win: i64) -> bool;
        fn history_back(&self, win: i64);
        fn history_forward(&self, win: i64);
        fn history_jump(&self, win: i64, index: usize);
        fn history_entries(&self, win: i64) -> Vec<MenuRow>;
        fn history_preview_scroll(&self, win: i64, source: &Path) -> Option<f64>;
        fn is_markdown_active(&self) -> bool;
        fn is_preview_active(&self) -> bool;
        fn is_full_width_active(&self) -> bool;
        fn full_width_for_win(&self, win: i64) -> bool;
        fn rebuild_layout(&self, spec_json: &str) -> Vec<i64>;
        fn window_cursor(&self, win: i64) -> Option<WindowCursor>;
        fn switch_buffer(&self, win: i64, bufnr: i64);
        fn toggle_terminal(&self) -> bool;
        fn drawer_terminal(&self) -> Option<TerminalId>;
        fn split_pane(&self, orientation: SplitOrientation);
        fn toggle_full_width(&self);
        fn drain_intents(&self) -> Vec<LayoutIntent>;
        fn has_pending_intents(&self) -> bool;
        fn drain_commands(&self) -> Vec<Command>;
        fn focus_win(&self, win: i64);
        fn set_window_cursor(&self, win: i64, view: WindowCursor);
        fn scroll_to_row(&self, win: i64, row: u64);
        fn set_ui_focus(&self, gained: bool);
        fn send_mouse(&self, ev: MouseEvent);
        fn send_scroll(&self, ev: ScrollEvent);
        fn mru_recent(&self) -> Vec<FileEntry>;
        fn recent_dirs(&self) -> Vec<PathBuf>;
        fn record_recent_dir(&self, dir: &Path);
        fn command_mru(&self) -> CommandMru;
        fn live_cwd(&self) -> Option<PathBuf>;
        fn pane_status(&self, grid: u64) -> PaneStatus;
        fn display_path(&self, abs_path: &str) -> String;
        fn start_file_search(&self, wake: WakeFn) -> FileSearch;
        fn start_search(&self, opts: SearchOptions, wake: WakeFn) -> SearchSession;
        fn resize(&self, cols: u16, rows: u16);
        fn resize_grid(&self, grid: u64, cols: u16, rows: u16);
        fn open_terminal(
            &self,
            target: TerminalTarget,
            command: Option<TerminalCommand>
        ) -> Option<TerminalId>;
        fn bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool;
        fn queue_bind_terminal(&self, id: TerminalId, target: TerminalTarget) -> bool;
        fn show_terminal(&self, id: TerminalId) -> bool;
        fn new_terminal(&self);
        fn terminal_list(&self) -> Vec<TerminalInfo>;
        fn rename_terminal(&self, id: TerminalId, name: &str) -> bool;
        fn set_session_id(&self, id: SessionId);
        fn session_id(&self) -> Option<SessionId>;
        fn terminal_cwd(&self, id: TerminalId) -> Option<PathBuf>;
        fn terminal_frame(&self, id: TerminalId) -> Option<Arc<TerminalFrame>>;
        fn terminal_key(&self, id: TerminalId, key: KeyEvent);
        fn terminal_text(&self, id: TerminalId, text: &str);
        fn terminal_paste(&self, id: TerminalId, text: &str);
        fn terminal_mouse(&self, id: TerminalId, event: TerminalMouseEvent);
        fn terminal_scroll(&self, id: TerminalId, event: TerminalScrollEvent);
        fn terminal_scroll_to(&self, id: TerminalId, offset: u64);
        fn terminal_focus(&self, id: TerminalId, gained: bool);
        fn set_terminal_shown(&self, id: TerminalId, shown: bool);
        fn resize_terminal(
            &self,
            id: TerminalId,
            cols: u16,
            rows: u16,
            cell_w_px: u32,
            cell_h_px: u32
        );
        fn close_terminal(&self, id: TerminalId);
        fn live_terminals(&self) -> Vec<TerminalId>;
        fn terminal_selection_text(&self, id: TerminalId) -> Option<String>;
        fn liveness(&self) -> Liveness;
        fn open_files(&self) -> Option<TabFiles>;
        fn may_auto_restart(&self) -> bool;
        fn restart_nvim(&self) -> Result<bool, CoreError>;
        fn sync_panes(&self) -> bool;
        fn pane_layout(&self) -> Arc<PaneLayout>;
        fn pane_op(&self, op: PaneOp);
        fn restore_panes(&self, content: &TabContent);
        fn place_file(&self, path: PathBuf, at: Option<(u64, u64)>, wait: Option<OpenWait>);
        fn other_pane_window(&self, side: OtherSide) -> Option<i64>;
        fn toggle_edit_in_place(&self) -> EditInPlaceToggle;
        fn is_edit_in_place_active(&self) -> bool;
        fn save_tab_to(&self, store: AppStateStore, id: TabId);
        fn seed_tab(&self, tab: Tab);
        fn set_has_folder(&self, has_folder: bool);
        fn set_sidebar(&self, sidebar: Sidebar);
        fn set_preview_scroll(&self, win: i64, scroll: f64);
        fn capture_views(&self);
        fn hold_view(&self, pane: PaneId, held: bool);
        fn saved_tab(&self) -> Option<Tab>;
    }

    fn shutdown(self) -> Result<(), CoreError> {
        WolfCore::shutdown(self)
    }

    fn kill(self) {
        WolfCore::kill(self);
    }
}

/// The order a restart reopens a tab's open `files` in: every file but `active`, in order,
/// then `active`, even when `files` lacks it. Each reopen is an `Open` on one ordered channel,
/// so the last is current. Every occurrence of `active` is moved, and other duplicates are
/// kept: `TabFiles::files` holds none, and collapsing them would hide a bug rather than fix it.
fn reopen_order(files: &[PathBuf], active: Option<&Path>) -> Vec<PathBuf> {
    let mut order: Vec<PathBuf> = files
        .iter()
        .filter(|path| Some(path.as_path()) != active)
        .cloned()
        .collect();
    if let Some(active) = active {
        order.push(active.to_path_buf());
    }
    order
}

/// Runs `fut` to completion on `runtime`, bounded by `timeout`.
///
/// Extracted as a free fn (rather than only a `&self` method) so the timeout
/// mechanism is unit-testable WITHOUT spawning a live nvim: a never-resolving
/// future under a short budget must map to [`NvimError::Timeout`] promptly. On
/// elapse it logs a `warn!` naming the wedged RPC and returns
/// `NvimError::Timeout(what, timeout)`; otherwise the inner `Result` (whether
/// `Ok` or a real RPC `Err`) passes through verbatim.
///
/// `fut` is SPAWNED as a runtime task (hence the `Send + 'static` bounds) rather
/// than driven inline, and on a timeout the task's
/// [`JoinHandle`](tokio::task::JoinHandle) is DROPPED — which DETACHES the task,
/// letting it run to completion in the background. This is load-bearing for
/// stall recovery: an nvim-rs call whose response channel receiver is dropped
/// mid-flight makes the io loop fail with "Could not send response" and DIE
/// (which the supervisor would misread as a crash). By detaching (not
/// aborting/dropping the future), the receiver stays alive until nvim eventually
/// answers, so a WEDGED-then-recovered nvim's io loop survives and the next call
/// succeeds (auto-clearing the transient `NotResponding`).
fn timeout_block_on<F, T>(
    runtime: &Runtime,
    timeout: Duration,
    what: &'static str,
    fut: F,
) -> Result<T, NvimError>
where
    F: std::future::Future<Output = Result<T, NvimError>> + Send + 'static,
    T: Send + 'static,
{
    let start = std::time::Instant::now();
    // The `timeout` future is constructed inside the runtime context, where its timer registers.
    let task = runtime.spawn(fut);
    match runtime.block_on(async move { tokio::time::timeout(timeout, task).await }) {
        Ok(Ok(inner)) => {
            let elapsed = start.elapsed();
            tracing::debug!(rpc = what, ?elapsed, "nvim RPC completed");
            inner
        }
        Ok(Err(join_err)) => {
            // The spawned RPC task panicked (should not happen); surface it as an
            // RPC error rather than a timeout.
            Err(NvimError::Rpc(format!(
                "nvim RPC '{what}' task failed: {join_err}"
            )))
        }
        Err(_elapsed) => {
            let elapsed = start.elapsed();
            tracing::warn!(
                rpc = what,
                ?elapsed,
                "nvim RPC '{what}' timed out after {timeout:?}"
            );
            // Dropping the `JoinHandle` detaches the task, so the late response reaches a live
            // receiver and the io loop survives.
            Err(NvimError::Timeout(what, timeout))
        }
    }
}

#[cfg(test)]
mod tests {
    //! Unit tests for the RPC-timeout chokepoint mechanism.
    //!
    //! These exercise the private free fn `timeout_block_on` DIRECTLY, with NO
    //! live nvim: the point of extracting the mechanism into a free fn (rather than
    //! only a `&self` method on `WolfCore`) is that its timeout behaviour can be
    //! pinned deterministically and fast, without spawning Neovim. The end-to-end
    //! behaviour against a real, wedged nvim is covered by
    //! `tests/rpc_timeout.rs`.

    use std::future;
    use std::time::Duration;

    use tokio::runtime::Builder;
    use tokio::time::Instant;

    use super::{timeout_block_on, NvimError};

    /// A short timeout for the never-resolving case: long enough to be a genuine
    /// bound, short enough to keep the test fast.
    const SHORT_TIMEOUT: Duration = Duration::from_millis(50);

    /// A generous timeout for the pass-through cases, where the future is already
    /// resolved so the timeout must NEVER fire.
    const GENEROUS_TIMEOUT: Duration = Duration::from_secs(30);

    /// Upper bound on how long `timeout_block_on` may take to return on a future
    /// that never resolves, far below a real unbounded hang. It is measured on
    /// tokio's paused clock, so it bounds the deadline the call honours, and a host
    /// stall, which moves only the wall clock, cannot count against it.
    const RETURN_BOUND: Duration = Duration::from_secs(2);

    /// The value carried by the ready-Ok pass-through future.
    const READY_VALUE: i32 = 7;

    /// Builds the current-thread runtime the unit tests drive `timeout_block_on`
    /// on. `enable_all()` is required so `tokio::time::timeout`'s timer is armed.
    fn rt() -> tokio::runtime::Runtime {
        Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to build current-thread runtime")
    }

    /// A future that never resolves must elapse the timeout and map to
    /// `NvimError::Timeout(what, timeout)` — returning PROMPTLY (bounded), never
    /// parking the caller indefinitely.
    #[test]
    fn timeout_block_on_times_out_on_never_resolving_future() {
        let rt = Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .expect("failed to build a paused current-thread runtime");

        let start = rt.block_on(async { Instant::now() });
        let result: Result<(), NvimError> = timeout_block_on(
            &rt,
            SHORT_TIMEOUT,
            "wedged",
            future::pending::<Result<(), NvimError>>(),
        );
        let elapsed = rt.block_on(async { Instant::now() }) - start;

        match result {
            Err(NvimError::Timeout(what, dur)) => {
                assert_eq!(what, "wedged", "the timeout error must carry the RPC label");
                assert_eq!(
                    dur, SHORT_TIMEOUT,
                    "the timeout error must carry the configured duration"
                );
            }
            other => panic!("expected Err(NvimError::Timeout(..)), got {other:?}"),
        }

        assert!(
            elapsed < RETURN_BOUND,
            "timeout_block_on must return promptly (bounded); took {elapsed:?}"
        );
    }

    /// An already-ready `Ok` future passes straight through under a generous
    /// timeout: the timeout is a backstop, not a delay.
    #[test]
    fn timeout_block_on_passes_through_ready_ok() {
        let rt = rt();

        let result: Result<i32, NvimError> = timeout_block_on(
            &rt,
            GENEROUS_TIMEOUT,
            "ready",
            future::ready(Ok(READY_VALUE)),
        );

        assert_eq!(
            result.expect("a ready Ok future must pass through as Ok"),
            READY_VALUE
        );
    }

    /// An inner `Err` is returned VERBATIM (not remapped to `Timeout`): the
    /// chokepoint only converts an ELAPSED timeout, never a real RPC failure.
    #[test]
    fn timeout_block_on_passes_through_inner_err() {
        let rt = rt();

        let result: Result<(), NvimError> = timeout_block_on(
            &rt,
            GENEROUS_TIMEOUT,
            "boom",
            future::ready(Err(NvimError::Rpc("boom".into()))),
        );

        match result {
            Err(NvimError::Rpc(msg)) => {
                assert_eq!(
                    msg, "boom",
                    "the inner Rpc error must pass through verbatim"
                );
            }
            other => panic!("expected the inner Err(NvimError::Rpc(\"boom\")), got {other:?}"),
        }
    }
}

#[cfg(test)]
mod descriptor_limit_tests {
    //! Unit tests of `raised_descriptor_limit`, the pure half of the descriptor-limit raise.
    //! `tests/descriptor_limit.rs` covers the raise itself in a started core.

    use super::{raised_descriptor_limit, DESCRIPTOR_SOFT_LIMIT};

    /// macOS's launchd soft limit, which the raise exists for.
    const LAUNCHD_SOFT_LIMIT: libc::rlim_t = 256;

    /// A hard limit below [`DESCRIPTOR_SOFT_LIMIT`].
    const LOW_HARD_LIMIT: libc::rlim_t = 4096;

    #[test]
    fn a_soft_limit_at_or_above_its_target_is_kept() {
        for (soft, hard) in [
            (DESCRIPTOR_SOFT_LIMIT, libc::RLIM_INFINITY),
            (1 << 20, libc::RLIM_INFINITY),
            (LOW_HARD_LIMIT, LOW_HARD_LIMIT),
        ] {
            assert_eq!(
                raised_descriptor_limit(soft, hard),
                None,
                "a soft limit of {soft} under a hard limit of {hard} must be kept"
            );
        }
    }

    #[test]
    fn a_low_soft_limit_rises_to_the_cap_or_the_hard_limit() {
        assert_eq!(
            raised_descriptor_limit(LAUNCHD_SOFT_LIMIT, libc::RLIM_INFINITY),
            Some(DESCRIPTOR_SOFT_LIMIT),
            "an unlimited hard limit must raise the soft limit to the cap"
        );
        assert_eq!(
            raised_descriptor_limit(LAUNCHD_SOFT_LIMIT, LOW_HARD_LIMIT),
            Some(LOW_HARD_LIMIT),
            "a hard limit below the cap must bound the raise"
        );
    }
}

#[cfg(test)]
mod reopen_order_tests {
    //! Unit tests of `reopen_order`, the order a restart reopens the open files in.
    //! `tests/nvim_restart.rs` covers the reopen itself in a restarted core.

    use std::path::{Path, PathBuf};

    use super::reopen_order;

    /// A file in the open-file set.
    const ALPHA: &str = "/w/alpha.md";
    /// A second file in the open-file set.
    const BRAVO: &str = "/w/bravo.md";
    /// A third file in the open-file set.
    const CHARLIE: &str = "/w/charlie.md";
    /// The never-saved startup buffer the restart tests see in a real open-file set.
    const UNTITLED: &str = "/w/Untitled.md";

    /// One `reopen_order` table row.
    struct ReopenCase {
        desc: &'static str,
        files: &'static [&'static str],
        active: Option<&'static str>,
        expected: &'static [&'static str],
    }

    /// The reopen-order scenarios, which `reopen_order_table` and `active_is_always_last` walk.
    const REOPEN_CASES: &[ReopenCase] = &[
        ReopenCase {
            desc: "an active file earlier in the set is moved to the end so it lands focused",
            files: &[ALPHA, UNTITLED],
            active: Some(ALPHA),
            expected: &[UNTITLED, ALPHA],
        },
        ReopenCase {
            desc: "the real crash-recovery set: [Untitled.md, bravo] with bravo active",
            files: &[UNTITLED, BRAVO],
            active: Some(BRAVO),
            expected: &[UNTITLED, BRAVO],
        },
        ReopenCase {
            desc: "an active file that is not a member of the set is appended anyway",
            files: &[ALPHA, BRAVO],
            active: Some(CHARLIE),
            expected: &[ALPHA, BRAVO, CHARLIE],
        },
        ReopenCase {
            desc: "no active file: the set is reopened verbatim",
            files: &[ALPHA, BRAVO, CHARLIE],
            active: None,
            expected: &[ALPHA, BRAVO, CHARLIE],
        },
        ReopenCase {
            desc: "an empty set with an active file yields just that file",
            files: &[],
            active: Some(ALPHA),
            expected: &[ALPHA],
        },
        ReopenCase {
            desc: "an empty set with no active file yields nothing to reopen",
            files: &[],
            active: None,
            expected: &[],
        },
        ReopenCase {
            desc: "every occurrence of the active path is filtered, not merely the first",
            files: &[ALPHA, BRAVO, ALPHA, CHARLIE, ALPHA],
            active: Some(ALPHA),
            expected: &[BRAVO, CHARLIE, ALPHA],
        },
        ReopenCase {
            desc: "non-active duplicates are kept: not deduplicating is a decision",
            files: &[BRAVO, ALPHA, BRAVO, CHARLIE],
            active: Some(ALPHA),
            expected: &[BRAVO, BRAVO, CHARLIE, ALPHA],
        },
        ReopenCase {
            desc: "the relative order of the non-active entries is preserved",
            files: &[CHARLIE, BRAVO, ALPHA, UNTITLED],
            active: Some(BRAVO),
            expected: &[CHARLIE, ALPHA, UNTITLED, BRAVO],
        },
        ReopenCase {
            desc: "the active file is the only entry",
            files: &[ALPHA],
            active: Some(ALPHA),
            expected: &[ALPHA],
        },
        ReopenCase {
            desc: "no active file: even a duplicate is reopened verbatim",
            files: &[ALPHA, ALPHA],
            active: None,
            expected: &[ALPHA, ALPHA],
        },
    ];

    /// A row's `files` in the owned form `reopen_order` takes.
    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().copied().map(PathBuf::from).collect()
    }

    #[test]
    fn reopen_order_table() {
        for case in REOPEN_CASES {
            let got = reopen_order(&paths(case.files), case.active.map(Path::new));
            assert_eq!(
                got,
                paths(case.expected),
                "reopen_order({:?}, {:?}) must reopen {:?}: {}",
                case.files,
                case.active,
                case.expected,
                case.desc
            );
        }
    }

    /// The rule every row keeps: each reopen is an `Open` on one ordered channel, so the active
    /// file, opened last and once, is the one left current.
    #[test]
    fn active_is_always_last() {
        for case in REOPEN_CASES {
            let files = paths(case.files);
            let got = reopen_order(&files, case.active.map(Path::new));
            let Some(active) = case.active.map(Path::new) else {
                assert_eq!(
                    got, files,
                    "with no active file the set must be reopened verbatim: {}",
                    case.desc
                );
                continue;
            };
            assert_eq!(
                got.last().map(PathBuf::as_path),
                Some(active),
                "reopen_order({:?}, {:?}) put {:?} last; the active path must be reopened last: {}",
                case.files,
                case.active,
                got.last(),
                case.desc
            );
            let hits = got.iter().filter(|path| path.as_path() == active).count();
            assert_eq!(
                hits, 1,
                "reopen_order({:?}, {:?}) reopened the active path {hits} times, not once: {}",
                case.files, case.active, case.desc
            );
        }
    }
}
